//! Tools: board editor, chess clock, Elo calculator.

use std::time::{Duration, Instant};

use flashchess_core::{
    game::{fen_of, parse_fen},
    shakmaty::{
        self, Bitboard, CastlingMode, Chess, Color, FromSetup, Piece, Position, Role, Setup, Square,
    },
    stats::elo_change,
};
use gpui::{
    ClipboardItem, Context, Div, Entity, FontWeight, KeyBinding, Window, actions, div, img,
    prelude::*, px,
};

use crate::{
    board::{Board, BoardEvent, Input, piece_image},
    input::{InputEvent, TextInput},
    sound::Sound,
    store::{StoreEvent, lang, play_sound, store},
    theme::pal,
    ui::{Kind, button, card, col, h2, icon_button, muted, row, stat, toggle},
};

actions!(tools, [PressClock]);

pub fn bind_keys(cx: &mut gpui::App) {
    cx.bind_keys([KeyBinding::new("space", PressClock, Some("Clock"))]);
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Editor,
    Clock,
    Elo,
}

#[derive(Clone, Copy, PartialEq)]
enum Brush {
    Hand,
    Put(Piece),
    Erase,
}

struct Clock {
    minutes: u32,
    increment: u32,
    left: [Duration; 2],
    /// Who is thinking, and since when.
    running: Option<(usize, Instant)>,
    /// Side that continues after a pause.
    paused: Option<usize>,
    flagged: Option<usize>,
}

impl Clock {
    fn new(minutes: u32, increment: u32) -> Clock {
        let t = Duration::from_secs(u64::from(minutes) * 60);
        Clock {
            minutes,
            increment,
            left: [t; 2],
            running: None,
            paused: None,
            flagged: None,
        }
    }

    fn remaining(&self, side: usize) -> Duration {
        match self.running {
            Some((s, since)) if s == side => self.left[side].saturating_sub(since.elapsed()),
            _ => self.left[side],
        }
    }

    /// `side` has moved, now the other clock runs.
    fn press(&mut self, side: usize) {
        if self.flagged.is_some() {
            return;
        }
        match self.running {
            Some((s, _)) if s == side => {
                self.left[side] = self.remaining(side) + Duration::from_secs(self.increment.into());
            }
            Some(_) => return,
            None => {}
        }
        self.paused = None;
        self.running = Some((1 - side, Instant::now()));
    }

    fn pause(&mut self) {
        if let Some((s, _)) = self.running {
            self.left[s] = self.remaining(s);
            self.running = None;
            self.paused = Some(s);
        } else if let Some(s) = self.paused.take() {
            self.running = Some((s, Instant::now()));
        }
    }
}

pub struct ToolsView {
    tab: Tab,
    board: Entity<Board>,
    setup: Setup,
    brush: Brush,
    clock: Clock,
    ticking: bool,
    focus: gpui::FocusHandle,
    own: Entity<TextInput>,
    opponent: Entity<TextInput>,
    k: f64,
}

impl ToolsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let board = cx.new(|_| {
            let mut b = Board::new();
            b.input = Input::Edit;
            b
        });
        cx.subscribe(&board, |this, _, e, cx| {
            match e {
                BoardEvent::Drag { from, to } => {
                    if let Some(p) = this.setup.board.piece_at(*from) {
                        this.setup.board.discard_piece_at(*from);
                        if let Some(to) = to {
                            this.setup.board.set_piece_at(*to, p);
                        }
                    }
                }
                BoardEvent::Click(sq) => match this.brush {
                    Brush::Hand => {}
                    Brush::Erase => this.setup.board.discard_piece_at(*sq),
                    Brush::Put(p) if this.setup.board.piece_at(*sq) == Some(p) => {
                        this.setup.board.discard_piece_at(*sq)
                    }
                    Brush::Put(p) => {
                        // Each side has exactly one king: the old one gives way.
                        if p.role == Role::King
                            && let Some(old) = this.setup.board.king_of(p.color)
                        {
                            this.setup.board.discard_piece_at(old);
                        }
                        this.setup.board.set_piece_at(*sq, p);
                    }
                },
                BoardEvent::Move(_) => {}
            }
            this.show(cx);
        })
        .detach();
        let own = cx.new(|cx| TextInput::new(("1500", "1500"), "1500", cx));
        let opponent = cx.new(|cx| TextInput::new(("1600", "1600"), "1600", cx));
        for i in [&own, &opponent] {
            cx.subscribe(i, |_, _, e, cx| {
                if matches!(e, InputEvent::Changed) {
                    cx.notify();
                }
            })
            .detach();
        }
        ToolsView {
            tab: Tab::Editor,
            board,
            setup: Setup::initial(),
            brush: Brush::Hand,
            clock: Clock::new(5, 3),
            ticking: false,
            focus: cx.focus_handle(),
            own,
            opponent,
            k: 20.,
        }
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        let b = self.setup.board.clone();
        self.board.update(cx, |v, cx| v.show_setup(&b, cx));
        cx.notify();
    }

    fn position(&self) -> Result<Chess, String> {
        let mut s = self.setup.clone();
        s.ep_square = None;
        // Castling rights without a rook on its square are meaningless.
        s.castling_rights &= s.board.by_role(Role::Rook);
        Chess::from_setup(s, CastlingMode::Standard)
            .or_else(|e| e.ignore_invalid_castling_rights())
            .or_else(|e| e.ignore_too_much_material())
            .map_err(|e| e.to_string())
    }

    fn editor(&self, side: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        self.board.update(cx, |b, _| b.side = side);
        let roles = [
            Role::King,
            Role::Queen,
            Role::Rook,
            Role::Bishop,
            Role::Knight,
            Role::Pawn,
        ];
        let mut palette = vec![];
        for color in [Color::White, Color::Black] {
            let mut line = vec![];
            for role in roles {
                let piece = Piece { color, role };
                let on = self.brush == Brush::Put(piece);
                let image = piece_image(piece, 44., window, cx);
                line.push(
                    div()
                        .id(gpui::SharedString::from(format!(
                            "{}-{}",
                            color.char(),
                            role.char()
                        )))
                        .size(px(50.))
                        .p(px(3.))
                        .rounded(px(9.))
                        .bg(if on {
                            p.accent
                        } else {
                            gpui::rgb(crate::store::st(cx).settings.board.colors().1).into()
                        })
                        .cursor_pointer()
                        .child(img(image).size(px(44.)))
                        .on_click(cx.listener(move |t, _, _, cx| {
                            t.brush = if on { Brush::Hand } else { Brush::Put(piece) };
                            cx.notify();
                        })),
                );
            }
            palette.push(div().flex().gap(px(6.)).children(line));
        }
        let castle = |id: &'static str, label: &str, sq: Square| {
            let on = self.setup.castling_rights.contains(sq);
            toggle(
                id,
                label.to_owned(),
                on,
                cx,
                cx.listener(move |t, _, _, cx| {
                    t.setup.castling_rights.toggle(sq);
                    t.show(cx);
                }),
            )
        };
        let turn = |id: &'static str, label: &str, c: Color| {
            button(id, label.to_owned())
                .selected(self.setup.turn == c)
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.setup.turn = c;
                    t.show(cx);
                }))
        };
        let result = self.position();
        let fen = result.as_ref().ok().map(fen_of);
        div()
            .flex()
            .justify_center()
            .gap(px(22.))
            .child(self.board.clone())
            .child(
                col()
                    .w(px(360.))
                    .child(
                        card(cx).children(palette).child(
                            row()
                                .child(
                                    button("erase", l.t("Radierer", "Eraser")).icon("trash-2.svg").selected(self.brush == Brush::Erase).on_click(
                                        cx.listener(|t, _, _, cx| {
                                            t.brush = if t.brush == Brush::Erase { Brush::Hand } else { Brush::Erase };
                                            cx.notify();
                                        }),
                                    ),
                                )
                                .child(button("clear", l.t("Leeren", "Clear")).on_click(cx.listener(|t, _, _, cx| {
                                    t.setup.board = shakmaty::Board::empty();
                                    t.setup.castling_rights = Bitboard::EMPTY;
                                    t.show(cx);
                                })))
                                .child(icon_button("reset", "rotate-ccw.svg", l.t("Grundstellung", "Starting position")).on_click(cx.listener(
                                    |t, _, _, cx| {
                                        t.setup = Setup::initial();
                                        t.show(cx);
                                    },
                                )))
                                .child(icon_button("flip", "flip-vertical-2.svg", l.t("Brett drehen", "Flip board")).on_click(cx.listener(
                                    |t, _, _, cx| {
                                        t.board.update(cx, |b, _| b.flipped = !b.flipped);
                                        cx.notify();
                                    },
                                ))),
                        ),
                    )
                    .child(
                        card(cx)
                            .child(
                                row()
                                    .child(turn("tw", l.t("Weiß am Zug", "White to move"), Color::White))
                                    .child(turn("tb", l.t("Schwarz am Zug", "Black to move"), Color::Black)),
                            )
                            .child(castle("K", l.t("Weiß: kurze Rochade", "White castles short"), Square::H1))
                            .child(castle("Q", l.t("Weiß: lange Rochade", "White castles long"), Square::A1))
                            .child(castle("k", l.t("Schwarz: kurze Rochade", "Black castles short"), Square::H8))
                            .child(castle("q", l.t("Schwarz: lange Rochade", "Black castles long"), Square::A8)),
                    )
                    .child(match fen {
                        Some(fen) => {
                            let copy = fen.clone();
                            card(cx).child(muted(fen.clone(), cx)).child(
                                row()
                                    .child(button("analyse", l.t("Analysieren", "Analyse")).primary().icon("search-check.svg").on_click(
                                        move |_, _, cx| {
                                            let fen = fen.clone();
                                            store(cx).update(cx, |_, cx| cx.emit(StoreEvent::OpenFen(fen)));
                                        },
                                    ))
                                    .child(button("copy", l.t("FEN kopieren", "Copy FEN")).icon("copy.svg").on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                    }))
                                    .child(icon_button("paste", "upload.svg", l.t("FEN einfügen", "Paste FEN")).on_click(cx.listener(
                                        |t, _, _, cx| {
                                            let text = cx.read_from_clipboard().as_ref().and_then(ClipboardItem::text).unwrap_or_default();
                                            match parse_fen(&text) {
                                                Ok(p) => {
                                                    t.setup = p.to_setup(shakmaty::EnPassantMode::Legal);
                                                    t.show(cx);
                                                }
                                                Err(e) => store(cx).update(cx, |s, cx| s.notify_user(format!("{e:#}"), true, cx)),
                                            }
                                        },
                                    ))),
                            )
                        }
                        None => card(cx).border_color(p.bad).child(muted(
                            l.t(
                                "Diese Stellung ist nicht möglich: Beide Seiten brauchen genau einen König, und wer nicht am Zug ist, darf nicht im Schach stehen.",
                                "This position is impossible: each side needs exactly one king, and the side not to move cannot be in check.",
                            ),
                            cx,
                        )),
                    }),
            )
    }

    /// Updates the display while the clock is running.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let go_on = this.update(cx, |t, cx| {
                    if let Some((s, _)) = t.clock.running
                        && t.clock.remaining(s).is_zero()
                    {
                        t.clock.left[s] = Duration::ZERO;
                        t.clock.running = None;
                        t.clock.flagged = Some(s);
                        play_sound(Sound::End, cx);
                    }
                    cx.notify();
                    t.ticking = t.clock.running.is_some();
                    t.ticking
                });
                if !matches!(go_on, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn press(&mut self, side: usize, cx: &mut Context<Self>) {
        let before = self.clock.running.map(|r| r.0);
        self.clock.press(side);
        if self.clock.running.map(|r| r.0) != before {
            play_sound(Sound::Move, cx);
        }
        self.tick(cx);
        cx.notify();
    }

    fn clock_view(&self, cx: &mut Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        let face = |side: usize, name: &str| {
            let t = self.clock.remaining(side);
            let secs = t.as_secs();
            let text = if secs < 20 && !t.is_zero() {
                format!("{}:{:02}.{}", secs / 60, secs % 60, t.subsec_millis() / 100)
            } else {
                format!("{}:{:02}", secs / 60, secs % 60)
            };
            let active = self.clock.running.is_some_and(|r| r.0 == side);
            let flagged = self.clock.flagged == Some(side);
            let (bg, fg) = if flagged {
                (p.bad, gpui::white())
            } else if active {
                (p.accent, p.on_accent)
            } else {
                (p.panel, p.text)
            };
            div()
                .id(("face", side))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .flex_1()
                .h(px(300.))
                .rounded(px(20.))
                .bg(bg)
                .text_color(fg)
                .border_1()
                .border_color(p.border)
                .cursor_pointer()
                .child(
                    div()
                        .text_size(px(84.))
                        .line_height(px(96.))
                        .font_weight(FontWeight::BOLD)
                        .child(text),
                )
                .child(div().text_size(px(15.)).opacity(0.8).child(name.to_owned()))
                .on_click(cx.listener(move |t, _, _, cx| t.press(side, cx)))
        };
        let presets = [(1, 0), (3, 2), (5, 3), (10, 0), (15, 10), (30, 0), (90, 30)];
        div()
            .key_context("Clock")
            .track_focus(&self.focus)
            .on_action(cx.listener(|t, _: &PressClock, _, cx| {
                let side = t.clock.running.map_or(1, |r| r.0);
                t.press(side, cx);
            }))
            .flex()
            .flex_col()
            .gap(px(18.))
            .w_full()
            .max_w(px(900.))
            .child(div().flex().gap(px(18.)).child(face(0, l.t("Weiß", "White"))).child(face(1, l.t("Schwarz", "Black"))))
            .child(
                row()
                    .flex_wrap()
                    .justify_center()
                    .children(presets.map(|(m, i)| {
                        let on = self.clock.minutes == m && self.clock.increment == i;
                        button(("preset", m), format!("{m}+{i}")).selected(on).on_click(cx.listener(move |t, _, _, cx| {
                            t.clock = Clock::new(m, i);
                            cx.notify();
                        }))
                    }))
                    .child(
                        button("pause", if self.clock.paused.is_some() { l.t("Weiter", "Resume") } else { "Pause" })
                            .icon(if self.clock.paused.is_some() { "play.svg" } else { "pause.svg" })
                            .on_click(cx.listener(|t, _, _, cx| {
                                t.clock.pause();
                                t.tick(cx);
                                cx.notify();
                            })),
                    )
                    .child(button("reset", l.t("Zurücksetzen", "Reset")).icon("rotate-ccw.svg").on_click(cx.listener(|t, _, _, cx| {
                        t.clock = Clock::new(t.clock.minutes, t.clock.increment);
                        cx.notify();
                    }))),
            )
            .child(
                div().flex().justify_center().child(muted(
                    l.t(
                        "Nach dem eigenen Zug auf die eigene Seite klicken oder die Leertaste drücken. Schwarz startet die Uhr von Weiß.",
                        "After your move, click your side or press space. Black starts White’s clock.",
                    ),
                    cx,
                )),
            )
    }

    fn elo(&self, cx: &mut Context<Self>) -> Div {
        let l = lang(cx);
        let read = |e: &Entity<TextInput>| {
            e.read(cx)
                .text()
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| (0. ..=4000.).contains(v))
        };
        let values = read(&self.own).zip(read(&self.opponent));
        let ks = [
            (40., l.t("neu / U18", "new / U18")),
            (20., l.t("Standard", "standard")),
            (10., "2400+"),
        ];
        card(cx)
            .w_full()
            .max_w(px(620.))
            .child(h2(l.t("Elo-Rechner", "Elo calculator")))
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(
                        col()
                            .flex_1()
                            .child(muted(l.t("Deine Wertung", "Your rating"), cx))
                            .child(self.own.clone()),
                    )
                    .child(
                        col()
                            .flex_1()
                            .child(muted(l.t("Gegner", "Opponent"), cx))
                            .child(self.opponent.clone()),
                    ),
            )
            .child(row().child(muted("K", cx)).children(ks.map(|(k, name)| {
                button(("k", k as usize), format!("{k} ({name})"))
                    .kind(Kind::Ghost)
                    .selected(self.k == k)
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.k = k;
                        cx.notify();
                    }))
            })))
            .child(match values {
                Some((own, opp)) => {
                    let show =
                        |score: f64| format!("{:+.1}", elo_change(own, opp, score, self.k).1);
                    div()
                        .flex()
                        .justify_between()
                        .child(stat(
                            format!("{:.0} %", elo_change(own, opp, 1., self.k).0 * 100.),
                            l.t("Erwartung", "Expected"),
                            cx,
                        ))
                        .child(stat(show(1.), l.t("Sieg", "Win"), cx))
                        .child(stat(show(0.5), l.t("Remis", "Draw"), cx))
                        .child(stat(show(0.), l.t("Niederlage", "Loss"), cx))
                }
                None => muted(
                    l.t(
                        "Bitte zwei Zahlen zwischen 0 und 4000 eingeben.",
                        "Please enter two numbers between 0 and 4000.",
                    ),
                    cx,
                ),
            })
    }
}

impl Render for ToolsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = lang(cx);
        let view = window.viewport_size();
        let side = (view.height.as_f32() - 110.)
            .min(view.width.as_f32() - crate::sidebar_width(window) - 440.)
            .clamp(280., 1000.);
        let side = (side / 8.).floor() * 8.;
        let tab = |id: &'static str, label: &str, t: Tab| {
            button(id, label.to_owned())
                .kind(Kind::Ghost)
                .selected(self.tab == t)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tab = t;
                    cx.notify();
                }))
        };
        let tabs = row()
            .gap(px(4.))
            .flex_none()
            .child(tab("t1", l.t("Brett-Editor", "Board editor"), Tab::Editor))
            .child(tab("t2", l.t("Schachuhr", "Chess clock"), Tab::Clock))
            .child(tab("t3", l.t("Elo-Rechner", "Elo calculator"), Tab::Elo));
        let body = match self.tab {
            Tab::Editor => self.editor(side, window, cx),
            Tab::Clock => self.clock_view(cx),
            Tab::Elo => self.elo(cx),
        };
        div()
            .id("tools")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.))
            .p(px(20.))
            .child(tabs)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_switches_adds_increment_and_pauses() {
        let mut c = Clock::new(1, 5);
        c.press(1);
        assert_eq!(c.running.unwrap().0, 0);
        // The wrong side cannot press.
        c.press(1);
        assert_eq!(c.running.unwrap().0, 0);
        c.press(0);
        assert_eq!(c.running.unwrap().0, 1);
        assert!(c.left[0] > Duration::from_secs(64));
        c.pause();
        assert!(c.running.is_none());
        c.pause();
        assert_eq!(c.running.unwrap().0, 1);
    }
}
