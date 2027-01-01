//! Game review and analysis board in one view.

use std::{path::PathBuf, sync::Arc, sync::atomic::AtomicBool};

use flashchess_core::{
    coach,
    engine::{Analysis, LiveEngine, LiveRequest, LiveUpdate, PvLine, Score},
    export::{Look, board_png, game_gif},
    game::{Game, fen_of, line_to_san, numbered_line, parse_fen, parse_uci, san_of},
    openings::book,
    review::{Class, Phase, Review, ReviewConfig, evaluate},
    shakmaty::{self, Chess, Color, Position},
    stats::my_color,
    tactics::material,
};
use futures::{StreamExt, channel::mpsc};
use gpui::{
    Bounds, ClipboardItem, Context, Div, Entity, FocusHandle, Focusable, FontWeight, Hsla,
    KeyBinding, MouseButton, PathBuilder, Pixels, ScrollDelta, ScrollEvent, ScrollHandle,
    SharedString, Stateful, Window, actions, canvas, div, fill, point, prelude::*, px, relative,
    rgb, size,
};

use crate::{
    board::{Arrow, Board, BoardEvent, Input, squares},
    sound::Sound,
    store::{Page, go, lang, move_sound, play_sound, st, store},
    theme::{BLACK_SIDE, ON_WHITE_SIDE, WHITE_SIDE, class_color, class_name, class_text, pal},
    ui::{Kind, badge, button, card, col, h2, icon, icon_button, muted, progress, row, toggle},
};

actions!(
    game_view,
    [
        Previous,
        Next,
        First,
        Last,
        PreviousHighlight,
        NextHighlight,
        Flip,
        ToggleEngine,
        CopyFen
    ]
);

pub fn bind_keys(cx: &mut gpui::App) {
    let c = Some("GameView");
    cx.bind_keys([
        KeyBinding::new("left", Previous, c),
        KeyBinding::new("right", Next, c),
        KeyBinding::new("home", First, c),
        KeyBinding::new("up", First, c),
        KeyBinding::new("end", Last, c),
        KeyBinding::new("down", Last, c),
        KeyBinding::new("n", NextHighlight, c),
        KeyBinding::new("shift-n", PreviousHighlight, c),
        KeyBinding::new("f", Flip, c),
        KeyBinding::new("space", ToggleEngine, c),
        KeyBinding::new(secondary!("c"), CopyFen, c),
    ]);
}

/// The user's own moves away from the game.
struct Branch {
    /// Ply of the game at which the variation starts.
    base: usize,
    ucis: Vec<String>,
    sans: Vec<String>,
    positions: Vec<Chess>,
    /// How many moves of the variation are currently played.
    at: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Report,
    Moves,
    Explorer,
}

#[derive(Clone, Copy, PartialEq)]
enum Verdict {
    Waiting,
    Checking,
    Right,
    Wrong,
    Shown,
}

/// "Retry mistakes": improve on the user's own mistakes one by one.
struct Retry {
    plies: Vec<usize>,
    index: usize,
    verdict: Verdict,
    hint: bool,
}

enum Export {
    Pgn,
    Png,
    Gif,
}

pub struct GameView {
    board: Entity<Board>,
    focus: FocusHandle,
    game: Arc<Game>,
    positions: Vec<Chess>,
    ply: usize,
    branch: Option<Branch>,
    tab: Tab,
    live: Option<LiveEngine>,
    live_on: bool,
    threat: bool,
    live_tag: u64,
    analysis: Analysis,
    analysed: Option<Chess>,
    retry: Option<Retry>,
    exporting: bool,
    moves_scroll: ScrollHandle,
    /// Wheel movement that does not add up to a whole notch yet.
    scrolled: f32,
}

impl Focusable for GameView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl GameView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let board = cx.new(|_| Board::new());
        cx.subscribe(&board, |this, _, e, cx| {
            if let BoardEvent::Move(uci) = e {
                this.play(uci, cx);
            }
        })
        .detach();
        cx.observe(&store(cx), |this, store, cx| {
            // Pick up a fresh review as soon as it is saved.
            let fresh = store.read(cx).library.get(&this.game.id).cloned();
            if let Some(g) = fresh
                && !Arc::ptr_eq(&g, &this.game)
            {
                let gained = g.review.is_some() && this.game.review.is_none();
                this.game = g;
                if gained {
                    this.tab = Tab::Report;
                }
                this.sync(None, cx);
            }
            cx.notify();
        })
        .detach();
        let game = Arc::new(Game::default());
        GameView {
            board,
            focus: cx.focus_handle(),
            positions: game.positions(),
            game,
            ply: 0,
            branch: None,
            tab: Tab::Moves,
            live: None,
            live_on: true,
            threat: false,
            live_tag: 0,
            analysis: Analysis::default(),
            analysed: None,
            retry: None,
            exporting: false,
            moves_scroll: ScrollHandle::new(),
            scrolled: 0.,
        }
    }

    pub fn open(&mut self, game: Arc<Game>, cx: &mut Context<Self>) {
        let me = my_color(&game, &st(cx).settings);
        self.positions = game.positions();
        self.tab = if game.review.is_some() {
            Tab::Report
        } else {
            Tab::Moves
        };
        self.game = game;
        self.ply = 0;
        self.branch = None;
        self.retry = None;
        self.board
            .update(cx, |b, _| b.flipped = me == Some(Color::Black));
        self.sync(None, cx);
    }

    pub fn open_fen(&mut self, fen: &str, cx: &mut Context<Self>) {
        let start = parse_fen(fen).ok();
        let game = Game {
            result: "*".into(),
            start_fen: start.filter(|p| *p != Chess::default()).map(|p| fen_of(&p)),
            ..Game::default()
        };
        self.open(Arc::new(game), cx);
        self.live_on = true;
        self.sync(None, cx);
    }

    pub fn id(&self) -> &str {
        &self.game.id
    }

    /// The mouse wheel turns the pages of the game: one notch, one move.
    fn scroll(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        if self.retry.is_some() {
            return;
        }
        let notches = match e.delta {
            ScrollDelta::Lines(d) if d.y.abs() >= 1. => d.y.signum(),
            // High-resolution wheels and touchpads send many small steps.
            ScrollDelta::Lines(d) => d.y / 3.,
            ScrollDelta::Pixels(d) => d.y.as_f32() / 60.,
        };
        if notches * self.scrolled < 0. {
            self.scrolled = 0.;
        }
        self.scrolled += notches;
        if self.scrolled.abs() >= 1. {
            let forward = self.scrolled < 0.;
            self.scrolled = 0.;
            self.step(forward, cx);
        }
    }

    /// Stop the engine while the view is not visible.
    pub fn pause(&mut self) {
        if let Some(l) = &self.live {
            l.stop();
        }
        self.live_tag += 1;
        self.analysed = None;
    }

    pub fn resume(&mut self, cx: &mut Context<Self>) {
        self.request(cx);
    }

    fn pos(&self) -> &Chess {
        match &self.branch {
            Some(b) if b.at > 0 => &b.positions[b.at - 1],
            _ => &self.positions[self.ply],
        }
    }

    fn last_uci(&self) -> Option<&str> {
        match &self.branch {
            Some(b) if b.at > 0 => Some(&b.ucis[b.at - 1]),
            _ => Some(&self.game.plies.get(self.ply.checked_sub(1)?)?.uci),
        }
    }

    fn on_main_line(&self) -> bool {
        self.branch.as_ref().is_none_or(|b| b.at == 0)
    }

    /// Review of the game move currently shown.
    fn reviewed(&self) -> Option<(&Review, usize)> {
        let r = self.game.review.as_ref()?;
        let i = self.ply.checked_sub(1)?;
        (self.on_main_line() && i < r.moves.len()).then_some((r, i))
    }

    fn goto(&mut self, ply: usize, cx: &mut Context<Self>) {
        let ply = ply.min(self.positions.len() - 1);
        let from = self.ply;
        self.branch = None;
        self.retry = None;
        self.ply = ply;
        let slide = if ply == from + 1 {
            squares(&self.game.plies[from].uci)
        } else if ply + 1 == from {
            squares(&self.game.plies[ply].uci).map(|(a, b)| (b, a))
        } else {
            None
        };
        if ply > 0 && ply != from {
            move_sound(&self.game.plies[ply - 1].san, cx);
        }
        self.moves_scroll.scroll_to_item(ply.saturating_sub(1) / 2);
        self.sync(slide, cx);
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(b) = &mut self.branch {
            let slide = if forward {
                if b.at >= b.ucis.len() {
                    return;
                }
                b.at += 1;
                move_sound(&b.sans[b.at - 1], cx);
                squares(&b.ucis[b.at - 1])
            } else if b.at > 0 {
                b.at -= 1;
                squares(&b.ucis[b.at]).map(|(x, y)| (y, x))
            } else {
                self.branch = None;
                return self.step(forward, cx);
            };
            self.sync(slide, cx);
        } else if forward {
            if self.ply + 1 < self.positions.len() {
                self.goto(self.ply + 1, cx);
            }
        } else if self.ply > 0 {
            self.goto(self.ply - 1, cx);
        }
    }

    /// The closest key moment in that direction, unless mistakes are being retried.
    fn highlight(&self, forward: bool) -> Option<usize> {
        if self.retry.is_some() {
            return None;
        }
        self.game.review.as_ref()?.highlight_from(self.ply, forward)
    }

    fn goto_highlight(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(ply) = self.highlight(forward) {
            // The report hides the coach, who explains what makes the move special.
            if self.tab == Tab::Report {
                self.tab = Tab::Moves;
            }
            self.goto(ply, cx);
        }
    }

    /// A move from the board or from a clicked line.
    fn play(&mut self, uci: &str, cx: &mut Context<Self>) {
        if self.retry.is_some() {
            return self.try_retry(uci, cx);
        }
        let pos = self.pos().clone();
        let Ok(m) = parse_uci(&pos, uci) else { return };
        let san = san_of(&pos, m);
        if self.branch.is_none() && self.game.plies.get(self.ply).is_some_and(|p| p.uci == uci) {
            return self.goto(self.ply + 1, cx);
        }
        let mut after = pos;
        after.play_unchecked(m);
        let base = self.ply;
        let b = self.branch.get_or_insert_with(|| Branch {
            base,
            ucis: vec![],
            sans: vec![],
            positions: vec![],
            at: 0,
        });
        if b.ucis.get(b.at).is_none_or(|u| u != uci) {
            b.ucis.truncate(b.at);
            b.sans.truncate(b.at);
            b.positions.truncate(b.at);
            b.ucis.push(uci.to_owned());
            b.sans.push(san.clone());
            b.positions.push(after);
        }
        b.at += 1;
        move_sound(&san, cx);
        self.sync(None, cx);
    }

    fn sync(
        &mut self,
        slide: Option<(shakmaty::Square, shakmaty::Square)>,
        cx: &mut Context<Self>,
    ) {
        let pos = self.pos().clone();
        let last = self.last_uci().map(str::to_owned);
        let in_retry = self.retry.is_some();
        let badge = self
            .reviewed()
            .filter(|_| !in_retry)
            .and_then(|(r, i)| Some((squares(last.as_deref()?)?.1, r.moves[i].class)));
        self.board.update(cx, |b, cx| {
            b.badge = badge;
            b.input = Input::Both;
            b.show(&pos, last.as_deref(), slide, cx);
        });
        self.request(cx);
        self.update_arrows(cx);
        cx.notify();
    }

    fn update_arrows(&mut self, cx: &mut Context<Self>) {
        let s = &st(cx).settings;
        let mut arrows = Vec::new();
        if s.show_arrows && self.retry.is_none() {
            let green: Hsla = rgb(0x4f9a2f).into();
            // If the game move was not the best, an arrow shows the alternative.
            if let Some((r, i)) = self.reviewed()
                && r.moves[i].class.is_error()
                && let Some((from, to)) = r.moves[i].best.first().and_then(|u| squares(u))
            {
                arrows.push(Arrow {
                    from,
                    to,
                    color: class_color(Class::Best).opacity(0.85),
                    width: 0.2,
                });
            } else if self.live_on {
                for (i, l) in self.analysis.lines.iter().take(3).enumerate() {
                    if let Some((from, to)) = l.pv.first().and_then(|u| squares(u)) {
                        let (color, alpha) = if self.threat {
                            (pal(cx).bad, 0.75)
                        } else {
                            (green, [0.8, 0.4, 0.25][i])
                        };
                        let width = [0.2, 0.14, 0.11][i];
                        arrows.push(Arrow {
                            from,
                            to,
                            color: color.opacity(alpha),
                            width,
                        });
                    }
                }
            }
        }
        self.board.update(cx, |b, cx| {
            b.arrows = arrows;
            cx.notify();
        });
    }

    // ------------------------------------------------------- Live engine

    fn request(&mut self, cx: &mut Context<Self>) {
        let pos = self.pos().clone();
        let wanted = self.live_on && self.retry.is_none() && !pos.legal_moves().is_empty();
        let Some(path) = st(cx).engine.clone().filter(|_| wanted) else {
            self.pause();
            self.analysis = Analysis::default();
            return;
        };
        // For threats the opponent moves again, which is impossible while in check.
        let target = if self.threat && !pos.is_check() {
            let mut setup = pos.to_setup(shakmaty::EnPassantMode::Legal);
            setup.turn = setup.turn.other();
            setup.ep_square = None;
            shakmaty::FromSetup::from_setup(setup, shakmaty::CastlingMode::Standard).unwrap_or(pos)
        } else {
            pos
        };
        if self.analysed.as_ref() == Some(&target) {
            return;
        }
        if self.live.is_none() {
            let (tx, mut rx) = mpsc::unbounded();
            self.live = Some(LiveEngine::start(path, move |u| {
                let _ = tx.unbounded_send(u);
            }));
            cx.spawn(async move |this, cx| {
                while let Some(u) = rx.next().await {
                    if this.update(cx, |t, cx| t.on_live(u, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        self.live_tag += 1;
        self.analysis = Analysis::default();
        let s = &st(cx).settings;
        let req = LiveRequest {
            tag: self.live_tag,
            fen: fen_of(&target),
            multipv: s.live_lines,
            depth: s.live_depth,
            threads: s.live_threads,
            hash_mb: s.hash_mb,
        };
        self.analysed = Some(target);
        if self.live.as_ref().is_some_and(|l| !l.search(req)) {
            // The thread has ended: start a new one next time.
            self.live = None;
            self.analysed = None;
        }
    }

    fn on_live(&mut self, u: LiveUpdate, cx: &mut Context<Self>) {
        match u {
            LiveUpdate::Info { tag, analysis } | LiveUpdate::Done { tag, analysis } => {
                if tag == self.live_tag {
                    self.analysis = analysis;
                    self.update_arrows(cx);
                    cx.notify();
                }
            }
            LiveUpdate::Failed(e) => {
                self.live = None;
                self.live_on = false;
                self.analysed = None;
                store(cx).update(cx, |s, cx| s.notify_user(e, true, cx));
                cx.notify();
            }
        }
    }

    pub fn settings_changed(&mut self, cx: &mut Context<Self>) {
        self.live = None;
        self.analysed = None;
        self.sync(None, cx);
    }

    fn toggle_live(&mut self, cx: &mut Context<Self>) {
        self.live_on = !self.live_on;
        self.analysed = None;
        self.request(cx);
        self.update_arrows(cx);
        cx.notify();
    }

    fn eval(&self) -> Option<Score> {
        if let Some(r) = self.game.review.as_ref().filter(|_| self.on_main_line()) {
            return Some(r.eval_at(self.ply));
        }
        let pos = self.pos();
        if pos.is_checkmate() {
            return Some(Score::Mated(pos.turn().is_black()));
        }
        if pos.legal_moves().is_empty() {
            return Some(Score::Cp(0));
        }
        self.analysis.lines.first().map(|l| l.score)
    }

    // ---------------------------------------------------- Retry mistakes

    fn start_retry(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.game.review else { return };
        let me = flashchess_core::stats::my_color(&self.game, &st(cx).settings);
        let start = self.positions[0].turn();
        let plies: Vec<usize> = r
            .moves
            .iter()
            .enumerate()
            .filter(|(i, m)| {
                let mover = if i % 2 == 0 { start } else { start.other() };
                m.class.is_serious() && me.is_none_or(|c| c == mover)
            })
            .map(|(i, _)| i)
            .collect();
        if plies.is_empty() {
            let t = lang(cx).t(
                "Keine groben Fehler – stark gespielt!",
                "No serious mistakes – well played!",
            );
            store(cx).update(cx, |s, cx| s.notify_user(t, false, cx));
            return;
        }
        self.show_retry(
            Retry {
                plies,
                index: 0,
                verdict: Verdict::Waiting,
                hint: false,
            },
            cx,
        );
    }

    fn show_retry(&mut self, r: Retry, cx: &mut Context<Self>) {
        self.ply = r.plies[r.index];
        self.branch = None;
        let mover = self.positions[self.ply].turn();
        self.board.update(cx, |b, _| b.flipped = mover.is_black());
        self.retry = Some(r);
        self.sync(None, cx);
    }

    fn try_retry(&mut self, uci: &str, cx: &mut Context<Self>) {
        let (Some(r), Some(review)) = (&mut self.retry, &self.game.review) else {
            return;
        };
        if matches!(
            r.verdict,
            Verdict::Right | Verdict::Checking | Verdict::Shown
        ) {
            return;
        }
        let i = r.plies[r.index];
        let before = self.positions[i].clone();
        let Ok(m) = parse_uci(&before, uci) else {
            return;
        };
        let mover = before.turn();
        let mut after = before.clone();
        after.play_unchecked(m);
        self.board
            .update(cx, |b, cx| b.show(&after, Some(uci), None, cx));
        if review.moves[i].best.first().is_some_and(|b| b == uci) {
            return self.judge(true, cx);
        }
        // Other moves count too if the engine considers them practically equal.
        let Some(engine) = st(cx).engine.clone() else {
            return self.judge(false, cx);
        };
        r.verdict = Verdict::Checking;
        cx.notify();
        let target = review.eval_at(i).win_percent_for(mover);
        let cfg = ReviewConfig {
            engine,
            depth: review.depth,
            workers: 1,
            hash_mb: 32,
        };
        let index = r.index;
        let task = cx.background_executor().spawn(async move {
            evaluate(&[after], &cfg, &AtomicBool::new(false), &|_, _| {})
                .is_ok_and(|(e, _)| target - e[0].score.win_percent_for(mover) <= 3.)
        });
        cx.spawn(async move |this, cx| {
            let ok = task.await;
            let _ = this.update(cx, |t, cx| {
                if t.retry
                    .as_ref()
                    .is_some_and(|r| r.index == index && r.verdict == Verdict::Checking)
                {
                    t.judge(ok, cx);
                }
            });
        })
        .detach();
    }

    fn judge(&mut self, ok: bool, cx: &mut Context<Self>) {
        let Some(r) = &mut self.retry else { return };
        r.verdict = if ok { Verdict::Right } else { Verdict::Wrong };
        play_sound(if ok { Sound::Success } else { Sound::Fail }, cx);
        if !ok {
            let pos = self.positions[r.plies[r.index]].clone();
            let last = self
                .ply
                .checked_sub(1)
                .map(|i| self.game.plies[i].uci.clone());
            self.board
                .update(cx, |b, cx| b.show(&pos, last.as_deref(), None, cx));
        }
        cx.notify();
    }

    fn reveal(&mut self, cx: &mut Context<Self>) {
        let (Some(r), Some(review)) = (&mut self.retry, &self.game.review) else {
            return;
        };
        r.verdict = Verdict::Shown;
        if let Some((from, to)) = review.moves[r.plies[r.index]]
            .best
            .first()
            .and_then(|u| squares(u))
        {
            self.board.update(cx, |b, cx| {
                b.arrows = vec![Arrow {
                    from,
                    to,
                    color: class_color(Class::Best),
                    width: 0.2,
                }];
                cx.notify();
            });
        }
        cx.notify();
    }

    fn next_retry(&mut self, cx: &mut Context<Self>) {
        let Some(mut r) = self.retry.take() else {
            return;
        };
        r.index += 1;
        if r.index < r.plies.len() {
            r.verdict = Verdict::Waiting;
            r.hint = false;
            self.show_retry(r, cx);
        } else {
            let t = lang(cx).t("Alle Fehler durchgearbeitet", "All mistakes reviewed");
            store(cx).update(cx, |s, cx| s.notify_user(t, false, cx));
            self.goto(self.ply, cx);
        }
    }

    // ------------------------------------------------------------ Export

    fn copy(&self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let t = lang(cx).t("Kopiert", "Copied");
        store(cx).update(cx, |s, cx| s.notify_user(t, false, cx));
    }

    fn export(&mut self, kind: Export, cx: &mut Context<Self>) {
        let s = &st(cx).settings;
        let look = Look {
            theme: s.board,
            pieces: s.pieces,
            flipped: self.board.read(cx).flipped,
        };
        let clean = |n: &str| -> String {
            n.chars()
                .filter(|c| c.is_alphanumeric() || "-_".contains(*c))
                .collect()
        };
        let base = match (clean(&self.game.white), clean(&self.game.black)) {
            (w, b) if w.is_empty() && b.is_empty() => "flashchess".to_owned(),
            (w, b) => format!("{w}-{b}"),
        };
        let game = self.game.clone();
        let (pos, last) = (self.pos().clone(), self.last_uci().map(str::to_owned));
        let name = match kind {
            Export::Pgn => format!("{base}.pgn"),
            Export::Png => format!("{base}-{}.png", self.ply),
            Export::Gif => format!("{base}.gif"),
        };
        let dir = std::env::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let target = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn(async move |this, cx| {
            let path = match target.await {
                Ok(Ok(Some(p))) => p,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(e)) => {
                    let _ = this.update(cx, |_, cx| {
                        store(cx).update(cx, |s, cx| s.notify_user(format!("{e:#}"), true, cx));
                    });
                    return;
                }
            };
            let _ = this.update(cx, |t, cx| {
                t.exporting = true;
                cx.notify();
            });
            let result = cx
                .background_executor()
                .spawn(async move {
                    let bytes = match kind {
                        Export::Pgn => game.to_pgn(true).into_bytes(),
                        Export::Png => board_png(&pos, last.as_deref(), look)?,
                        Export::Gif => game_gif(&game, look)?,
                    };
                    std::fs::write(&path, bytes)?;
                    anyhow::Ok(path)
                })
                .await;
            let _ = this.update(cx, |t, cx| {
                t.exporting = false;
                let l = lang(cx);
                let (text, bad) = match result {
                    Ok(p) => (
                        format!("{} {}", l.t("Gespeichert:", "Saved:"), p.display()),
                        false,
                    ),
                    Err(e) => (format!("{e:#}"), true),
                };
                store(cx).update(cx, |s, cx| s.notify_user(text, bad, cx));
                cx.notify();
            });
        })
        .detach();
    }

    // --------------------------------------------------------- Rendering

    fn name_row(&self, color: Color, cx: &Context<Self>) -> Div {
        let p = pal(cx);
        let l = lang(cx);
        let name = match self.game.player(color) {
            "" => color
                .fold_wb(l.t("Weiß", "White"), l.t("Schwarz", "Black"))
                .to_owned(),
            n => n.to_owned(),
        };
        let board = self.pos().board();
        let ahead = material(board, color) - material(board, color.other());
        let clock = self.on_main_line().then(|| {
            self.game.plies[..self.ply]
                .iter()
                .enumerate()
                .rev()
                .find(|(i, _)| {
                    (if i % 2 == 0 {
                        self.positions[0].turn()
                    } else {
                        self.positions[0].turn().other()
                    }) == color
                })
                .and_then(|(_, p)| p.clock)
        });
        row()
            .h(px(26.))
            .w_full()
            .child(
                div()
                    .size(px(12.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(p.muted)
                    .bg(color.fold_wb(rgb(0xffffff), rgb(0x1a1a1a))),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(name),
            )
            .when_some(self.game.elo(color), |d, e| {
                d.child(muted(e.to_string(), cx))
            })
            .when(ahead > 0, |d| d.child(muted(format!("+{ahead}"), cx)))
            .child(div().flex_1())
            .when_some(clock.flatten(), |d, c| {
                let s = c as u32;
                d.child(
                    row()
                        .gap(px(5.))
                        .child(icon("clock.svg", 13., p.muted))
                        .child(muted(format!("{}:{:02}", s / 60, s % 60), cx)),
                )
            })
    }

    fn eval_bar(&self, height: f32, flipped: bool, cx: &Context<Self>) -> Div {
        let p = pal(cx);
        let eval = self.eval();
        let white = eval
            .map_or(0.5, |e| e.win_percent() as f32 / 100.)
            .clamp(0.02, 0.98);
        let label = eval.map_or(String::new(), |e| e.label().replace(['+', '-'], ""));
        let white_wins = white >= 0.5;
        let (top, bottom) = if flipped {
            (true, false)
        } else {
            (false, true)
        };
        let text = |on: bool, c: u32| {
            div()
                .absolute()
                .left_0()
                .w_full()
                .flex()
                .justify_center()
                .text_size(px(10.))
                .line_height(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(c))
                .child(if on { label.clone() } else { String::new() })
        };
        div()
            .relative()
            .flex_none()
            .w(px(26.))
            .h(px(height))
            .rounded(px(5.))
            .overflow_hidden()
            .bg(rgb(BLACK_SIDE))
            .border_1()
            .border_color(p.border)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .w_full()
                    .h(relative(white))
                    .bg(rgb(WHITE_SIDE))
                    .map(|d| if bottom { d.bottom_0() } else { d.top_0() }),
            )
            .child(
                text(white_wins, ON_WHITE_SIDE)
                    .map(|d| if bottom { d.bottom_0() } else { d.top_0() }),
            )
            .child(
                text(!white_wins, WHITE_SIDE).map(|d| if top { d.bottom_0() } else { d.top_0() }),
            )
    }

    fn graph(&self, width: f32, cx: &Context<Self>) -> Option<Stateful<Div>> {
        const H: f32 = 76.;
        let r = self.game.review.as_ref()?;
        let n = r.moves.len();
        let wins: Vec<f32> = (0..=n)
            .map(|i| r.eval_at(i).win_percent() as f32 / 100.)
            .collect();
        let dots: Vec<(usize, Hsla)> = r
            .highlights()
            .map(|i| (i + 1, class_color(r.moves[i].class)))
            .collect();
        let phases: Vec<usize> = [r.middlegame, r.endgame]
            .into_iter()
            .flatten()
            .filter(|i| *i > 0)
            .collect();
        let current = self.ply;
        let step = width / n as f32;
        let (accent, edge) = (pal(cx).accent, pal(cx).border);
        let chart = canvas(
            |_, _, _| (),
            move |b: Bounds<Pixels>, (), window, _| {
                let at = |i: usize, w: f32| b.origin + point(px(i as f32 * step), px((1. - w) * H));
                window.paint_quad(fill(b, rgb(BLACK_SIDE)).corner_radii(px(8.)));
                let mut area = PathBuilder::fill();
                area.move_to(b.origin + point(px(0.), px(H)));
                for (i, w) in wins.iter().enumerate() {
                    area.line_to(at(i, *w));
                }
                area.line_to(b.origin + point(px(n as f32 * step), px(H)));
                area.close();
                if let Ok(path) = area.build() {
                    window.paint_path(path, rgb(WHITE_SIDE));
                }
                window.paint_quad(gpui::outline(b, edge, gpui::BorderStyle::Solid));
                let line = |x: f32, w: f32| {
                    Bounds::new(b.origin + point(px(x), px(0.)), size(px(w), px(H)))
                };
                let mid = Bounds::new(
                    b.origin + point(px(0.), px(H / 2.)),
                    size(b.size.width, px(1.)),
                );
                window.paint_quad(fill(mid, rgb(0x8c8c90).opacity(0.7)));
                for i in phases {
                    window.paint_quad(fill(line(i as f32 * step, 1.), rgb(0x8c8c90).opacity(0.7)));
                }
                window.paint_quad(fill(line(current as f32 * step - 1., 2.), accent));
                for (i, c) in dots {
                    let d = Bounds::centered_at(at(i, wins[i]), size(px(9.), px(9.)));
                    window.paint_quad(
                        fill(d, c)
                            .corner_radii(px(5.))
                            .border_widths(px(1.))
                            .border_color(gpui::white()),
                    );
                }
            },
        )
        .size_full();
        let bounds: std::rc::Rc<std::cell::Cell<Pixels>> = std::rc::Rc::default();
        let origin = bounds.clone();
        Some(
            div()
                .id("graph")
                .relative()
                .w(px(width))
                .h(px(H))
                .cursor_pointer()
                .child(chart)
                .child(
                    canvas(move |b, _, _| origin.set(b.origin.x), |_, (), _, _| {})
                        .absolute()
                        .size_full(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                        let x = (e.position.x - bounds.get()).as_f32();
                        this.goto((x / step).round().max(0.) as usize, cx);
                    }),
                ),
        )
    }

    fn coach_card(&self, cx: &Context<Self>) -> Option<Div> {
        let l = lang(cx);
        let (r, i) = self.reviewed()?;
        let m = &r.moves[i];
        let reply = r.moves.get(i + 1).map_or(&[][..], |n| &n.best);
        let text = coach::explain(l, &self.positions[i], &self.game.plies[i].uci, m, reply);
        let naming = st(cx).settings.naming;
        Some(
            card(cx)
                .p(px(14.))
                .gap(px(8.))
                .border_color(class_color(m.class).opacity(0.6))
                .child(
                    row()
                        .child(badge(m.class, 24.))
                        .child(h2(format!(
                            "{} · {}",
                            l.san(&self.game.plies[i].san),
                            class_name(m.class, naming, l)
                        )))
                        .child(div().flex_1())
                        .child(div().font_weight(FontWeight::BOLD).child(m.eval.label())),
                )
                .child(div().text_size(px(14.)).line_height(px(21.)).child(text)),
        )
    }

    fn retry_card(&self, cx: &Context<Self>) -> Option<Div> {
        let l = lang(cx);
        let p = pal(cx);
        let r = self.retry.as_ref()?;
        let i = r.plies[r.index];
        let review = self.game.review.as_ref()?;
        let best = &review.moves[i].best;
        let before = &self.positions[i];
        let played = l.san(&self.game.plies[i].san);
        let text = match r.verdict {
            Verdict::Waiting if r.hint => coach::hint(l, before, best.first()?),
            Verdict::Waiting => match l {
                flashchess_core::lang::Lang::De => {
                    format!("Du hast {played} gespielt. Finde einen besseren Zug!")
                }
                flashchess_core::lang::Lang::En => {
                    format!("You played {played}. Find a better move!")
                }
            },
            Verdict::Checking => l.t("Wird geprüft …", "Checking …").into(),
            Verdict::Right => l
                .t(
                    "Genau! Das ist ein guter Zug.",
                    "Exactly! That is a good move.",
                )
                .into(),
            Verdict::Wrong => l
                .t("Noch nicht – versuch es erneut.", "Not yet – try again.")
                .into(),
            Verdict::Shown => {
                let sans = line_to_san(before, best, 5);
                l.san(&numbered_line(before, &sans))
            }
        };
        let finished = matches!(r.verdict, Verdict::Right | Verdict::Shown);
        let color = match r.verdict {
            Verdict::Right => p.good,
            Verdict::Wrong => p.bad,
            _ => p.flash,
        };
        Some(
            card(cx)
                .border_color(color)
                .child(
                    row()
                        .child(icon("target.svg", 18., color))
                        .child(h2(l.t("Fehler wiederholen", "Retry mistakes")))
                        .child(div().flex_1())
                        .child(muted(format!("{} / {}", r.index + 1, r.plies.len()), cx)),
                )
                .child(div().text_size(px(15.)).line_height(px(22.)).child(text))
                .child(
                    row()
                        .flex_wrap()
                        .when(!finished, |d| {
                            d.child(
                                button("hint", l.t("Tipp", "Hint"))
                                    .icon("lightbulb.svg")
                                    .on_click(cx.listener(|t, _, _, cx| {
                                        if let Some(r) = &mut t.retry {
                                            r.hint = true;
                                            r.verdict = Verdict::Waiting;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                button("solution", l.t("Lösung", "Solution"))
                                    .icon("eye.svg")
                                    .on_click(cx.listener(|t, _, _, cx| t.reveal(cx))),
                            )
                        })
                        .when(finished, |d| {
                            d.child(
                                button("next-retry", l.t("Weiter", "Next"))
                                    .primary()
                                    .icon("arrow-right.svg")
                                    .on_click(cx.listener(|t, _, _, cx| t.next_retry(cx))),
                            )
                        })
                        .child(div().flex_1())
                        .child(
                            button("end-retry", l.t("Beenden", "Quit"))
                                .kind(Kind::Ghost)
                                .on_click(cx.listener(|t, _, _, cx| t.goto(t.ply, cx))),
                        ),
                ),
        )
    }

    fn engine_card(&self, cx: &Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        let base = self.analysed.as_ref();
        let has_engine = st(cx).engine.is_some();
        let info = if self.analysis.depth > 0 {
            format!(
                "{} {} · {:.1} Mn/s",
                l.t("Tiefe", "Depth"),
                self.analysis.depth,
                self.analysis.nps as f64 / 1e6
            )
        } else {
            String::new()
        };
        card(cx)
            .p(px(14.))
            .gap(px(6.))
            .child(
                row()
                    .child(icon(
                        "cpu.svg",
                        17.,
                        if self.live_on { p.flash } else { p.muted },
                    ))
                    .child(h2("Stockfish"))
                    .child(muted(info, cx))
                    .child(div().flex_1())
                    .child(
                        icon_button(
                            "threat",
                            "crosshair.svg",
                            l.t("Drohung zeigen", "Show threat"),
                        )
                        .selected(self.threat)
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.threat = !t.threat;
                            t.request(cx);
                            t.update_arrows(cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        icon_button(
                            "live",
                            if self.live_on {
                                "pause.svg"
                            } else {
                                "play.svg"
                            },
                            l.t("Engine an/aus (Leertaste)", "Engine on/off (space)"),
                        )
                        .on_click(cx.listener(|t, _, _, cx| t.toggle_live(cx))),
                    ),
            )
            .when(!has_engine, |d| {
                d.child(muted(
                    l.t(
                        "Stockfish ist noch nicht eingerichtet.",
                        "Stockfish is not set up yet.",
                    ),
                    cx,
                ))
                .child(
                    button("setup", l.t("Einrichten", "Set up"))
                        .on_click(|_, _, cx| go(Page::Settings, cx)),
                )
            })
            .when(self.live_on && has_engine, |d| {
                // Fixed height: the move list should not jump while stepping through.
                let rows = st(cx).settings.live_lines as usize;
                d.child(div().flex().flex_col().h(px(rows as f32 * 27.)).children(
                    base.into_iter().flat_map(|pos| {
                        self.analysis
                            .lines
                            .iter()
                            .take(rows)
                            .enumerate()
                            .map(|(i, line)| self.pv_row(i, pos, line, cx))
                    }),
                ))
            })
    }

    fn pv_row(&self, i: usize, pos: &Chess, line: &PvLine, cx: &Context<Self>) -> Stateful<Div> {
        let p = pal(cx);
        let l = lang(cx);
        let sans = line_to_san(pos, &line.pv, 9);
        let white = line.score.cp() >= 0;
        let first = line.pv.first().cloned();
        let threat = self.threat;
        div()
            .id(("pv", i))
            .flex()
            .items_center()
            .gap(px(9.))
            .h(px(27.))
            .px(px(4.))
            .rounded(px(6.))
            .when(!threat, |d| {
                d.cursor_pointer().hover(move |s| s.bg(p.hover))
            })
            .child(
                div()
                    .flex_none()
                    .w(px(50.))
                    .rounded(px(5.))
                    .py(px(1.))
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .border_1()
                    .border_color(p.border)
                    .bg(if white {
                        rgb(WHITE_SIDE)
                    } else {
                        rgb(BLACK_SIDE)
                    })
                    .text_color(if white {
                        rgb(ON_WHITE_SIDE)
                    } else {
                        rgb(WHITE_SIDE)
                    })
                    .child(line.score.label()),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_size(px(13.))
                    .child(l.san(&numbered_line(pos, &sans))),
            )
            .on_click(cx.listener(move |t, _, _, cx| {
                if let Some(u) = first.as_ref().filter(|_| !threat) {
                    t.play(u, cx);
                }
            }))
    }

    fn moves_list(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = pal(cx);
        let l = lang(cx);
        let start = &self.positions[0];
        let offset = usize::from(start.turn().is_black());
        let first_no = start.fullmoves().get() as usize;
        let n = self.game.plies.len();
        let rows = (n + offset).div_ceil(2);
        let cell = |i: usize| {
            let ply = &self.game.plies[i];
            let class = self
                .game
                .review
                .as_ref()
                .and_then(|r| r.moves.get(i))
                .map(|m| m.class);
            let current = self.on_main_line() && self.ply == i + 1;
            div()
                .id(("ply", i))
                .flex()
                .items_center()
                .gap(px(6.))
                .flex_1()
                .h(px(28.))
                .px(px(7.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(current, |d| d.bg(p.selected))
                .hover(move |s| s.bg(p.hover))
                .when_some(class, |d, c| d.child(badge(c, 16.)))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .when_some(class.filter(|c| c.is_error()), |d, c| {
                            d.text_color(class_text(c, cx))
                        })
                        .child(l.san(&ply.san)),
                )
                .on_click(cx.listener(move |t, _, _, cx| t.goto(i + 1, cx)))
        };
        div()
            .id("moves")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(90.))
            .overflow_y_scroll()
            .track_scroll(&self.moves_scroll)
            .children((0..rows).map(|r| {
                let left = (r * 2).checked_sub(offset);
                let right = r * 2 + 1 - offset;
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .child(div().w(px(34.)).text_size(px(13.)).text_color(p.muted).child(format!("{}.", first_no + r)))
                    .child(match left {
                        Some(i) => cell(i).into_any_element(),
                        None => div().flex_1().px(px(7.)).child("…").into_any_element(),
                    })
                    .child(if right < n { cell(right).into_any_element() } else { div().flex_1().into_any_element() })
            }))
            .when(n == 0, |d| {
                d.child(muted(
                    l.t(
                        "Zieh Figuren auf dem Brett, um Varianten auszuprobieren. Rechtsklick zeichnet Pfeile.",
                        "Move pieces on the board to explore lines. Right-drag to draw arrows.",
                    ),
                    cx,
                ))
            })
    }

    fn branch_card(&self, cx: &Context<Self>) -> Option<Div> {
        let b = self.branch.as_ref()?;
        let p = pal(cx);
        let l = lang(cx);
        let has_game = !self.game.plies.is_empty();
        let base = &self.positions[b.base];
        let mut number = base.fullmoves().get();
        let mut turn = base.turn();
        let items: Vec<_> = b
            .sans
            .iter()
            .enumerate()
            .map(|(i, san)| {
                let prefix = match (turn, i) {
                    (Color::White, _) => format!("{number}. "),
                    (_, 0) => format!("{number}… "),
                    _ => String::new(),
                };
                if turn.is_black() {
                    number += 1;
                }
                turn = turn.other();
                div()
                    .id(("branch", i))
                    .px(px(5.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .when(b.at == i + 1, |d| d.bg(p.selected))
                    .hover(move |s| s.bg(p.hover))
                    .child(format!("{prefix}{}", l.san(san)))
                    .on_click(cx.listener(move |t, _, _, cx| {
                        if let Some(b) = &mut t.branch {
                            b.at = i + 1;
                        }
                        t.sync(None, cx);
                    }))
            })
            .collect();
        Some(
            card(cx)
                .p(px(12.))
                .gap(px(6.))
                .child(
                    row()
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(p.muted)
                                .child(l.t("Variante", "Variation")),
                        )
                        .child(div().flex_1())
                        .child(
                            icon_button(
                                "leave",
                                "x.svg",
                                if has_game {
                                    l.t("Zurück zur Partie", "Back to the game")
                                } else {
                                    l.t("Züge löschen", "Clear moves")
                                },
                            )
                            .on_click(cx.listener(|t, _, _, cx| t.goto(t.ply, cx))),
                        ),
                )
                .child(div().flex().flex_wrap().gap(px(2.)).children(items)),
        )
    }

    fn explorer(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = pal(cx);
        let l = lang(cx);
        let moves = book().moves(self.pos());
        let total: u32 = moves.iter().map(|m| m.lines).sum();
        let empty = moves.is_empty();
        div()
            .id("explorer")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(90.))
            .overflow_y_scroll()
            .children(moves.into_iter().enumerate().map(|(i, m)| {
                let uci = m.uci.clone();
                div()
                    .id(("book", i))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .h(px(34.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .child(
                        div()
                            .w(px(46.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child(l.san(&m.san)),
                    )
                    .child(div().w(px(70.)).child(progress(
                        m.lines as f32 / total as f32,
                        p.accent,
                        cx,
                    )))
                    .child(
                        div()
                            .w(px(34.))
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child(m.lines.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .child(m.name.unwrap_or("")),
                    )
                    .on_click(cx.listener(move |t, _, _, cx| t.play(&uci, cx)))
            }))
            .when(empty, |d| {
                d.child(muted(
                    l.t(
                        "Diese Stellung ist keine bekannte Theorie mehr.",
                        "This position is out of book.",
                    ),
                    cx,
                ))
            })
    }

    fn report(&self, r: &Review, cx: &Context<Self>) -> Stateful<Div> {
        let p = pal(cx);
        let l = lang(cx);
        let naming = st(cx).settings.naming;
        let me = my_color(&self.game, &st(cx).settings);
        let summary = coach::summary(l, &self.game, &self.positions, me);
        let head = |c: Color| {
            let s = r.side(c);
            let (bg, fg) = c.fold_wb(
                (rgb(WHITE_SIDE), rgb(ON_WHITE_SIDE)),
                (rgb(BLACK_SIDE), rgb(WHITE_SIDE)),
            );
            div()
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .items_center()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .p(px(12.))
                .rounded(px(10.))
                .bg(bg)
                .text_color(fg)
                .child(
                    div().max_w_full().truncate().text_size(px(13.)).child(
                        match self.game.player(c) {
                            "" => c
                                .fold_wb(l.t("Weiß", "White"), l.t("Schwarz", "Black"))
                                .to_owned(),
                            n => n.to_owned(),
                        },
                    ),
                )
                .child(
                    div()
                        .text_size(px(26.))
                        .line_height(px(32.))
                        .font_weight(FontWeight::BOLD)
                        .child(format!("{:.1} %", s.accuracy)),
                )
                .child(div().text_size(px(12.)).opacity(0.75).child(format!(
                    "{} ~{}",
                    l.t("Spielstärke", "Performance"),
                    s.elo
                )))
        };
        let line = |label: gpui::AnyElement, a: String, b: String, color: Hsla| {
            div()
                .flex()
                .items_center()
                .h(px(25.))
                .child(
                    div()
                        .w(px(64.))
                        .flex()
                        .justify_center()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color)
                        .child(a),
                )
                .child(div().flex_1().flex().justify_center().child(label))
                .child(
                    div()
                        .w(px(64.))
                        .flex()
                        .justify_center()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color)
                        .child(b),
                )
        };
        let classes = Class::ALL
            .into_iter()
            .filter(|c| r.white.count(*c) + r.black.count(*c) > 0)
            .map(|c| {
                let label = row()
                    .gap(px(7.))
                    .child(badge(c, 18.))
                    .child(div().text_size(px(13.)).child(class_name(c, naming, l)));
                line(
                    label.into_any_element(),
                    r.white.count(c).to_string(),
                    r.black.count(c).to_string(),
                    class_text(c, cx),
                )
            });
        let phase_name = |p: Phase| match p {
            Phase::Opening => l.t("Eröffnung", "Opening"),
            Phase::Middlegame => l.t("Mittelspiel", "Middlegame"),
            Phase::Endgame => l.t("Endspiel", "Endgame"),
        };
        let pct = |v: Option<f64>| v.map_or("–".to_owned(), |v| format!("{v:.0} %"));
        let phases = Phase::ALL.into_iter().enumerate().map(|(i, ph)| {
            line(
                muted(phase_name(ph), cx).into_any_element(),
                pct(r.white.phases[i]),
                pct(r.black.phases[i]),
                p.text,
            )
        });
        let moments = r.key_moments(8).into_iter().map(|i| {
            let c = r.moves[i].class;
            let pos = &self.positions[i];
            let text = numbered_line(pos, std::slice::from_ref(&self.game.plies[i].san));
            div()
                .id(("moment", i))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(9.))
                .py(px(5.))
                .rounded(px(8.))
                .bg(p.raised)
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover))
                .child(badge(c, 16.))
                .child(div().text_size(px(13.)).child(l.san(&text)))
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.tab = Tab::Moves;
                    t.goto(i + 1, cx);
                }))
        });
        div()
            .id("report")
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(10.))
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(head(Color::White))
                    .child(head(Color::Black)),
            )
            .children(summary.map(|t| {
                div()
                    .flex_none()
                    .text_size(px(14.))
                    .line_height(px(21.))
                    .child(t)
            }))
            .child(muted(l.t("Schlüsselmomente", "Key moments"), cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(moments),
            )
            .child(
                button("retry", l.t("Fehler wiederholen", "Retry mistakes"))
                    .full()
                    .icon("target.svg")
                    .on_click(cx.listener(|t, _, _, cx| t.start_retry(cx))),
            )
            .child(div().flex().flex_col().flex_none().children(classes))
            .child(div().h(px(1.)).flex_none().bg(p.border))
            .child(div().flex().flex_col().flex_none().children(phases))
            .child(muted(
                format!("{} · {} {}", r.engine, l.t("Tiefe", "depth"), r.depth),
                cx,
            ))
    }

    fn review_prompt(&self, cx: &Context<Self>) -> Option<Div> {
        if self.game.review.is_some() || self.game.plies.is_empty() {
            return None;
        }
        let l = lang(cx);
        let p = pal(cx);
        let s = st(cx);
        let id = self.game.id.clone();
        if let Some(j) = s.job.as_ref().filter(|j| j.id == id) {
            let f = j.done as f32 / j.total.max(1) as f32;
            return Some(
                card(cx)
                    .child(h2(l.t("Partie wird analysiert …", "Reviewing the game …")))
                    .child(progress(f, p.accent, cx))
                    .child(
                        row()
                            .child(muted(format!("{} / {}", j.done, j.total), cx))
                            .child(div().flex_1())
                            .child(button("cancel", l.t("Abbrechen", "Cancel")).on_click(
                                |_, _, cx| {
                                    store(cx).update(cx, |s, cx| s.cancel_reviews(cx));
                                },
                            )),
                    ),
            );
        }
        let queued = s.queue.contains(&id);
        Some(
            card(cx)
                .child(h2(l.t(
                    "Diese Partie ist noch nicht analysiert",
                    "This game has no review yet",
                )))
                .child(
                    button(
                        "review",
                        if queued {
                            l.t("In der Warteschlange", "Queued")
                        } else {
                            l.t("Partie analysieren", "Review game")
                        },
                    )
                    .primary()
                    .full()
                    .icon("zap.svg")
                    .disabled(queued)
                    .on_click(move |_, _, cx| {
                        store(cx).update(cx, |s, cx| s.review([id.clone()], cx));
                    }),
                ),
        )
    }

    fn opening_line(&self) -> Option<SharedString> {
        if let Some(r) = &self.game.review
            && let (Some(e), Some(n)) = (&r.eco, &r.opening)
            && self.branch.is_none()
        {
            return Some(format!("{e} · {n}").into());
        }
        let mut line: Vec<Chess> = self.positions[..=self.ply].to_vec();
        if let Some(b) = &self.branch {
            line.extend_from_slice(&b.positions[..b.at]);
        }
        let line = &line[line.len().saturating_sub(40)..];
        book()
            .name_game(line)
            .map(|o| format!("{} · {}", o.eco, o.name).into())
    }
}

impl Render for GameView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const PANEL: f32 = 410.;
        let p = pal(cx);
        let l = lang(cx);
        let view = window.viewport_size();
        let s = &st(cx).settings;
        let bar = s.show_eval_bar;
        let has_graph = self.game.review.is_some();
        let chrome_h = 130. + if has_graph { 88. } else { 0. };
        let chrome_w = crate::sidebar_width(window) + PANEL + 76. + if bar { 34. } else { 0. };
        let side = (view.height.as_f32() - chrome_h)
            .min(view.width.as_f32() - chrome_w)
            .clamp(280., 1100.);
        // Whole square sizes avoid half pixels between squares.
        let side = (side / 8.).floor() * 8.;
        let flipped = self.board.update(cx, |b, _| {
            b.side = side;
            b.flipped
        });
        let (top, bottom) = if flipped {
            (Color::White, Color::Black)
        } else {
            (Color::Black, Color::White)
        };
        let tab_button = |id: &'static str, label: &str, tab: Tab, on: bool| {
            button(id, label.to_owned())
                .kind(Kind::Ghost)
                .selected(on)
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.tab = tab;
                    cx.notify();
                }))
        };
        let game = self.game.clone();

        let left = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(8.))
            .child(self.name_row(top, cx))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .when(bar, |d| d.child(self.eval_bar(side, flipped, cx)))
                    .child(
                        div()
                            .on_scroll(cx.listener(|t, e: &ScrollEvent, _, cx| t.scroll(e, cx)))
                            .child(self.board.clone()),
                    ),
            )
            .child(self.name_row(bottom, cx))
            .children(self.graph(side + if bar { 34. } else { 0. }, cx));

        let highlights = (self.retry.is_none())
            .then_some(game.review.as_ref())
            .flatten()
            .filter(|r| r.highlights().next().is_some())
            .map(|_| {
                row()
                    .gap(px(8.))
                    .flex_none()
                    .child(
                        icon_button(
                            "prev-highlight",
                            "arrow-left.svg",
                            l.t(
                                "Vorheriger Schlüsselmoment (Umschalt+N)",
                                "Previous key moment (Shift+N)",
                            ),
                        )
                        .kind(Kind::Normal)
                        .disabled(self.highlight(false).is_none())
                        .on_click(cx.listener(|t, _, _, cx| t.goto_highlight(false, cx))),
                    )
                    .child(
                        div().flex_1().child(
                            button(
                                "next-highlight",
                                l.t("Nächster Schlüsselmoment", "Next key moment"),
                            )
                            .primary()
                            .full()
                            .icon("zap.svg")
                            .tip(l.t("Taste N", "Press N"))
                            .disabled(self.highlight(true).is_none())
                            .on_click(cx.listener(|t, _, _, cx| t.goto_highlight(true, cx))),
                        ),
                    )
            });

        let nav = row()
            .gap(px(4.))
            .flex_none()
            .child(
                icon_button("first", "chevrons-left.svg", l.t("Anfang", "Start"))
                    .on_click(cx.listener(|t, _, _, cx| t.goto(0, cx))),
            )
            .child(
                icon_button("prev", "chevron-left.svg", l.t("Zurück (←)", "Back (←)"))
                    .on_click(cx.listener(|t, _, _, cx| t.step(false, cx))),
            )
            .child(
                icon_button("next", "chevron-right.svg", l.t("Vor (→)", "Forward (→)"))
                    .on_click(cx.listener(|t, _, _, cx| t.step(true, cx))),
            )
            .child(
                icon_button("last", "chevrons-right.svg", l.t("Ende", "End"))
                    .on_click(cx.listener(|t, _, _, cx| t.goto(usize::MAX, cx))),
            )
            .child(div().flex_1())
            .child(
                icon_button(
                    "flip",
                    "flip-vertical-2.svg",
                    l.t("Brett drehen (F)", "Flip board (F)"),
                )
                .on_click(cx.listener(|t, _, _, cx| {
                    t.board.update(cx, |b, _| b.flipped = !b.flipped);
                    cx.notify();
                })),
            )
            .child(
                icon_button("fen", "copy.svg", l.t("FEN kopieren", "Copy FEN"))
                    .on_click(cx.listener(|t, _, _, cx| t.copy(fen_of(t.pos()), cx))),
            )
            .child(
                icon_button(
                    "png",
                    "image.svg",
                    l.t("Stellung als Bild", "Save position as image"),
                )
                .on_click(cx.listener(|t, _, _, cx| t.export(Export::Png, cx))),
            )
            .when(!game.plies.is_empty(), |d| {
                d.child(
                    icon_button("gif", "film.svg", l.t("Partie als GIF", "Save game as GIF"))
                        .disabled(self.exporting)
                        .on_click(cx.listener(|t, _, _, cx| t.export(Export::Gif, cx))),
                )
                .child(
                    icon_button(
                        "pgn",
                        "download.svg",
                        l.t("PGN mit Bewertungen speichern", "Save annotated PGN"),
                    )
                    .on_click(cx.listener(|t, _, _, cx| t.export(Export::Pgn, cx))),
                )
            });

        let tab = if self.game.review.is_none() && self.tab == Tab::Report {
            Tab::Moves
        } else {
            self.tab
        };
        let content = match tab {
            Tab::Report => match &self.game.review {
                Some(r) => self.report(r, cx),
                None => self.moves_list(cx),
            },
            Tab::Moves => self.moves_list(cx),
            Tab::Explorer => self.explorer(cx),
        };
        let in_report = tab == Tab::Report && self.retry.is_none() && self.on_main_line();
        let panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(PANEL))
            .max_w(px(560.))
            .h_full()
            .min_h_0()
            .gap(px(10.))
            .children(self.review_prompt(cx).map(|c| c.flex_none()))
            .children(self.retry_card(cx).map(|c| c.flex_none()))
            .when(self.retry.is_none(), |d| {
                d.when(!in_report, |d| {
                    d.children(self.coach_card(cx).map(|c| c.flex_none()))
                        .child(self.engine_card(cx).flex_none())
                })
                .children(self.branch_card(cx).map(|c| c.flex_none()))
                .child(
                    card(cx)
                        .flex_1()
                        .min_h_0()
                        .p(px(12.))
                        .gap(px(8.))
                        .child(
                            row()
                                .gap(px(4.))
                                .flex_none()
                                .when(has_graph, |d| {
                                    d.child(tab_button(
                                        "t-report",
                                        l.t("Bericht", "Report"),
                                        Tab::Report,
                                        tab == Tab::Report,
                                    ))
                                })
                                .child(tab_button(
                                    "t-moves",
                                    l.t("Züge", "Moves"),
                                    Tab::Moves,
                                    tab == Tab::Moves,
                                ))
                                .child(tab_button(
                                    "t-book",
                                    l.t("Eröffnungen", "Openings"),
                                    Tab::Explorer,
                                    tab == Tab::Explorer,
                                )),
                        )
                        .children(self.opening_line().map(|t| {
                            div()
                                .flex_none()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(p.flash)
                                .child(t)
                        }))
                        .child(content),
                )
            })
            .children(highlights)
            .child(nav);

        div()
            .key_context("GameView")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .justify_center()
            .gap(px(22.))
            .p(px(20.))
            .on_action(cx.listener(|t, _: &Previous, _, cx| t.step(false, cx)))
            .on_action(cx.listener(|t, _: &Next, _, cx| t.step(true, cx)))
            .on_action(cx.listener(|t, _: &First, _, cx| t.goto(0, cx)))
            .on_action(cx.listener(|t, _: &Last, _, cx| t.goto(usize::MAX, cx)))
            .on_action(cx.listener(|t, _: &NextHighlight, _, cx| t.goto_highlight(true, cx)))
            .on_action(cx.listener(|t, _: &PreviousHighlight, _, cx| t.goto_highlight(false, cx)))
            .on_action(cx.listener(|t, _: &Flip, _, cx| {
                t.board.update(cx, |b, _| b.flipped = !b.flipped);
                cx.notify();
            }))
            .on_action(cx.listener(|t, _: &ToggleEngine, _, cx| t.toggle_live(cx)))
            .on_action(cx.listener(|t, _: &CopyFen, _, cx| t.copy(fen_of(t.pos()), cx)))
            .child(left)
            .child(panel)
    }
}

/// View switches, used in the settings.
pub fn view_toggles(cx: &Context<impl Sized>) -> Div {
    let l = lang(cx);
    let s = &st(cx).settings;
    type Field = fn(&mut flashchess_core::settings::Settings) -> &mut bool;
    let items: [(&'static str, &str, bool, Field); 5] = [
        (
            "coords",
            l.t("Koordinaten anzeigen", "Show coordinates"),
            s.coordinates,
            |s| &mut s.coordinates,
        ),
        (
            "dots",
            l.t("Mögliche Züge anzeigen", "Show legal moves"),
            s.legal_dots,
            |s| &mut s.legal_dots,
        ),
        (
            "arrows",
            l.t("Engine-Pfeile anzeigen", "Show engine arrows"),
            s.show_arrows,
            |s| &mut s.show_arrows,
        ),
        (
            "bar",
            l.t("Bewertungsbalken anzeigen", "Show evaluation bar"),
            s.show_eval_bar,
            |s| &mut s.show_eval_bar,
        ),
        (
            "sound",
            l.t("Töne abspielen", "Play sounds"),
            s.sound,
            |s| &mut s.sound,
        ),
    ];
    col().children(items.map(|(id, label, on, field)| {
        toggle(id, label.to_owned(), on, cx, move |_, _, cx| {
            store(cx).update(cx, |s, cx| {
                s.change(cx, |s| {
                    let f = field(s);
                    *f = !*f;
                });
            });
        })
    }))
}
