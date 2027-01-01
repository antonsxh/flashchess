//! Playing against bots.

use std::{
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::Duration,
};

use flashchess_core::{
    engine::Engine,
    game::{Game, Source, game_from_ucis, parse_uci, result_of, san_of},
    openings::book,
    play::{BOTS, Bot, choose_move, random_unit},
    shakmaty::{Chess, Color, Position},
};
use gpui::{Context, Entity, FontWeight, Window, div, prelude::*, px};

use crate::{
    board::{Board, BoardEvent, Input, squares},
    sound::Sound,
    store::{Page, StoreEvent, go, lang, move_sound, play_sound, st, store},
    theme::pal,
    ui::{button, card, col, h1, h2, icon, muted, page, row},
};

struct Match {
    bot: Bot,
    me: Color,
    ucis: Vec<String>,
    sans: Vec<String>,
    positions: Vec<Chess>,
    thinking: bool,
    /// Result, once the game is over.
    result: Option<&'static str>,
    saved: Option<String>,
    /// Invalidates answers that belong to a position that was taken back.
    serial: u64,
}

pub struct PlayView {
    board: Entity<Board>,
    game: Option<Match>,
    side: Option<Color>,
    engine: Arc<Mutex<Option<Engine>>>,
    serial: u64,
    /// The first click on "Resign" asks, the second one resigns.
    resigning: bool,
}

impl PlayView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let board = cx.new(|_| Board::new());
        cx.subscribe(&board, |this, _, e, cx| {
            if let BoardEvent::Move(uci) = e {
                this.human(uci, cx);
            }
        })
        .detach();
        cx.observe(&store(cx), |_, _, cx| cx.notify()).detach();
        PlayView {
            board,
            game: None,
            side: Some(Color::White),
            engine: Arc::default(),
            serial: 0,
            resigning: false,
        }
    }

    fn start(&mut self, bot: Bot, cx: &mut Context<Self>) {
        let me = self.side.unwrap_or(if random_unit() < 0.5 {
            Color::White
        } else {
            Color::Black
        });
        self.serial += 1;
        self.resigning = false;
        self.game = Some(Match {
            bot,
            me,
            ucis: vec![],
            sans: vec![],
            positions: vec![Chess::default()],
            thinking: false,
            result: None,
            saved: None,
            serial: self.serial,
        });
        self.board.update(cx, |b, cx| {
            b.flipped = me.is_black();
            b.input = Input::Side(me);
            b.show(&Chess::default(), None, None, cx);
        });
        self.bot_turn(cx);
        cx.notify();
    }

    fn human(&mut self, uci: &str, cx: &mut Context<Self>) {
        if self
            .game
            .as_ref()
            .is_none_or(|g| g.result.is_some() || g.thinking)
        {
            return;
        }
        self.resigning = false;
        self.apply(uci, None, cx);
        self.bot_turn(cx);
    }

    fn apply(
        &mut self,
        uci: &str,
        slide: Option<(
            flashchess_core::shakmaty::Square,
            flashchess_core::shakmaty::Square,
        )>,
        cx: &mut Context<Self>,
    ) {
        let Some(g) = &mut self.game else { return };
        let mut pos = g.positions.last().cloned().unwrap_or_default();
        let Ok(m) = parse_uci(&pos, uci) else { return };
        let san = san_of(&pos, m);
        pos.play_unchecked(m);
        g.ucis.push(uci.to_owned());
        g.sans.push(san.clone());
        // Threefold repetition and the 50-move rule end the game as well.
        let seen = g
            .positions
            .iter()
            .filter(|p| {
                p.board() == pos.board()
                    && p.turn() == pos.turn()
                    && p.castles().castling_rights() == pos.castles().castling_rights()
            })
            .count();
        g.result =
            result_of(&pos).or_else(|| (seen >= 2 || pos.halfmoves() >= 100).then_some("1/2-1/2"));
        g.positions.push(pos.clone());
        let over = g.result.is_some();
        move_sound(&san, cx);
        self.board.update(cx, |b, cx| {
            if over {
                b.input = Input::None;
            }
            b.show(&pos, Some(uci), slide, cx);
        });
        if over {
            self.finish(cx);
        }
        cx.notify();
    }

    fn bot_turn(&mut self, cx: &mut Context<Self>) {
        let Some(g) = &mut self.game else { return };
        let pos = g.positions.last().cloned().unwrap_or_default();
        if g.result.is_some() || pos.turn() == g.me {
            return;
        }
        let Some(path) = st(cx).engine.clone() else {
            return;
        };
        g.thinking = true;
        let (elo, serial) = (g.bot.elo, g.serial);
        let engine = self.engine.clone();
        let task = cx.background_executor().spawn(async move {
            // Whoever knows the openings also plays them.
            let moves = book().moves(&pos);
            let knows = (f64::from(elo) / 2200.).min(0.95);
            if pos.fullmoves().get() <= 6 && !moves.is_empty() && random_unit() < knows {
                let total: u32 = moves.iter().map(|m| m.lines).sum();
                let mut pick = (random_unit() * f64::from(total)) as u32;
                for m in moves {
                    if pick < m.lines {
                        return Ok(m.uci);
                    }
                    pick -= m.lines;
                }
            }
            let mut slot = engine
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut e = match slot.take() {
                Some(e) => e,
                None => Engine::spawn(&path, 1, 32)?,
            };
            // On an error the engine is dropped and restarted later.
            let m = choose_move(&mut e, &pos, elo, &AtomicBool::new(false))?;
            *slot = Some(e);
            anyhow::Ok(m)
        });
        let pause = cx.background_executor().timer(Duration::from_millis(450));
        cx.spawn(async move |this, cx| {
            let result = task.await;
            pause.await;
            let _ = this.update(cx, |t, cx| {
                let Some(g) = t.game.as_mut().filter(|g| g.serial == serial && g.thinking) else {
                    return;
                };
                g.thinking = false;
                match result {
                    Ok(uci) => t.apply(&uci, squares(&uci), cx),
                    Err(e) => {
                        store(cx).update(cx, |s, cx| s.notify_user(format!("{e:#}"), true, cx))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(g) = &mut self.game else { return };
        if g.result.is_some() {
            return;
        }
        // Back to the user's last move.
        let mine = |n: usize| (n % 2 == 0) == g.me.is_white();
        let mut n = g.ucis.len();
        while n > 0 {
            n -= 1;
            if mine(n) {
                break;
            }
        }
        if !mine(n) {
            return;
        }
        self.serial += 1;
        g.serial = self.serial;
        g.thinking = false;
        g.ucis.truncate(n);
        g.sans.truncate(n);
        g.positions.truncate(n + 1);
        let (pos, last) = (g.positions[n].clone(), g.ucis.last().cloned());
        self.board
            .update(cx, |b, cx| b.show(&pos, last.as_deref(), None, cx));
        cx.notify();
    }

    fn resign(&mut self, cx: &mut Context<Self>) {
        if !self.resigning {
            self.resigning = true;
            return cx.notify();
        }
        self.resigning = false;
        let Some(g) = &mut self.game else { return };
        g.result = Some(g.me.fold_wb("0-1", "1-0"));
        g.thinking = false;
        self.board.update(cx, |b, _| b.input = Input::None);
        self.finish(cx);
        cx.notify();
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        play_sound(Sound::End, cx);
        let l = lang(cx);
        let Some(g) = &mut self.game else { return };
        if g.ucis.is_empty() {
            return;
        }
        let Ok(mut game) = game_from_ucis(&Chess::default(), &g.ucis) else {
            return;
        };
        let you = l.t("Du", "You").to_owned();
        let bot = format!("{} (Bot)", g.bot.name);
        (game.white, game.black) = g.me.fold_wb((you.clone(), bot.clone()), (bot, you));
        let elo = Some(g.bot.elo);
        (game.white_elo, game.black_elo) = g.me.fold_wb((None, elo), (elo, None));
        game.source = Source::Bot;
        game.event = "flashchess".into();
        game.date = flashchess_core::settings::today_string();
        game.time = flashchess_core::settings::now_string();
        if let Some(r) = g.result {
            game.result = r.into();
        }
        game.url = format!("bot-{}-{}", g.serial, (random_unit() * 1e9) as u64);
        game.id = game.compute_id();
        game.url.clear();
        g.saved = Some(game.id.clone());
        store(cx).update(cx, |s, cx| s.save_game(Game::clone(&game), cx));
    }

    fn setup(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let l = lang(cx);
        let p = pal(cx);
        let ready = st(cx).engine.is_some();
        let side = |id: &'static str, label: &str, c: Option<Color>| {
            button(id, label.to_owned())
                .selected(self.side == c)
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.side = c;
                    cx.notify();
                }))
        };
        let bots = BOTS.map(|bot| {
            let strength = (bot.elo as f32 / 3600.).min(1.);
            card(cx)
                .id(bot.name)
                .gap(px(6.))
                .when(!ready, |d| d.opacity(0.5))
                .when(ready, |d| {
                    d.cursor_pointer()
                        .hover(move |s| s.border_color(p.flash))
                        .on_click(cx.listener(move |t, _, _, cx| t.start(bot, cx)))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(46.))
                        .rounded(px(12.))
                        .bg(p.flash.opacity(0.1 + strength * 0.25))
                        .child(icon(
                            if bot.elo < 1300 {
                                "flame.svg"
                            } else {
                                "zap.svg"
                            },
                            18. + strength * 12.,
                            p.flash,
                        )),
                )
                .child(
                    row().child(h2(bot.name)).child(div().flex_1()).child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.flash)
                            .child(if bot.elo > 3190 {
                                "max".into()
                            } else {
                                bot.elo.to_string()
                            }),
                    ),
                )
                .child(muted(bot.blurb(l), cx))
        });
        page(
            "play",
            div()
                .child(h1(l.t("Gegen Bots spielen", "Play against bots")))
                .when(!ready, |d| {
                    d.child(
                        card(cx)
                            .child(muted(
                                l.t("Die Bots brauchen Stockfish.", "The bots need Stockfish."),
                                cx,
                            ))
                            .child(
                                row().child(
                                    button("setup", l.t("Einrichten", "Set up"))
                                        .primary()
                                        .on_click(|_, _, cx| go(Page::Settings, cx)),
                                ),
                            ),
                    )
                })
                .child(
                    row()
                        .child(muted(l.t("Deine Farbe", "Your colour"), cx))
                        .child(side("w", l.t("Weiß", "White"), Some(Color::White)))
                        .child(side("b", l.t("Schwarz", "Black"), Some(Color::Black)))
                        .child(side("r", l.t("Zufall", "Random"), None)),
                )
                .child(div().grid().grid_cols(4).gap(px(14.)).children(bots)),
        )
        .into_any_element()
    }
}

impl Render for PlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(g) = &self.game else {
            return self.setup(cx);
        };
        let l = lang(cx);
        let p = pal(cx);
        let view = window.viewport_size();
        let side = (view.height.as_f32() - 120.)
            .min(view.width.as_f32() - crate::sidebar_width(window) - 420.)
            .clamp(280., 1100.);
        let side = (side / 8.).floor() * 8.;
        self.board.update(cx, |b, _| b.side = side);
        let status = match g.result {
            Some("1/2-1/2") => l.t("Remis", "Draw").to_owned(),
            Some(r) if (r == "1-0") == g.me.is_white() => {
                l.t("Du hast gewonnen!", "You won!").to_owned()
            }
            Some(_) => format!("{} {}", g.bot.name, l.t("gewinnt", "wins")),
            None if g.thinking => {
                format!("{} {}", g.bot.name, l.t("denkt nach …", "is thinking …"))
            }
            None => l.t("Du bist am Zug", "Your move").to_owned(),
        };
        let over = g.result.is_some();
        let untouched = g.ucis.is_empty();
        let bot = g.bot;
        let saved = g.saved.clone();
        let rows = g.sans.chunks(2).enumerate().map(|(i, pair)| {
            div()
                .flex()
                .h(px(27.))
                .flex_none()
                .items_center()
                .text_size(px(14.))
                .child(
                    div()
                        .w(px(36.))
                        .text_color(p.muted)
                        .child(format!("{}.", i + 1)),
                )
                .children(pair.iter().map(|s| div().w(px(90.)).child(l.san(s))))
        });
        div()
            .size_full()
            .flex()
            .justify_center()
            .gap(px(22.))
            .p(px(20.))
            .child(
                col()
                    .flex_none()
                    .child(
                        row()
                            .h(px(28.))
                            .child(icon("zap.svg", 16., p.flash))
                            .child(h2(bot.name))
                            .child(muted(
                                if bot.elo > 3190 {
                                    "max".to_owned()
                                } else {
                                    bot.elo.to_string()
                                },
                                cx,
                            )),
                    )
                    .child(self.board.clone())
                    .child(row().h(px(28.)).child(h2(l.t("Du", "You")))),
            )
            .child(
                col()
                    .w(px(340.))
                    .h_full()
                    .child(
                        card(cx)
                            .flex_none()
                            .when(over, |d| d.border_color(p.flash))
                            .child(h2(status))
                            .child(
                                row()
                                    .flex_wrap()
                                    .when(!over, |d| {
                                        d.child(
                                            button("undo", l.t("Zurücknehmen", "Take back"))
                                                .icon("rotate-ccw.svg")
                                                .on_click(cx.listener(|t, _, _, cx| t.undo(cx))),
                                        )
                                        .child(
                                            if self.resigning {
                                                button(
                                                    "resign",
                                                    l.t("Wirklich aufgeben?", "Really resign?"),
                                                )
                                                .danger()
                                            } else {
                                                button("resign", l.t("Aufgeben", "Resign"))
                                            }
                                                .on_click(cx.listener(|t, _, _, cx| t.resign(cx))),
                                        )
                                    })
                                    .when_some(saved.filter(|_| over), |d, id| {
                                        d.child(
                                            button(
                                                "analyse",
                                                l.t("Partie analysieren", "Review game"),
                                            )
                                            .primary()
                                            .icon("zap.svg")
                                            .on_click(
                                                move |_, _, cx| {
                                                    store(cx).update(cx, |s, cx| {
                                                        if let Some(g) = s.library.get(&id).cloned()
                                                        {
                                                            s.review([id.clone()], cx);
                                                            cx.emit(StoreEvent::OpenGame(g));
                                                        }
                                                    });
                                                },
                                            ),
                                        )
                                    })
                                    .when(over, |d| {
                                        d.child(
                                            button("again", l.t("Revanche", "Rematch")).on_click(
                                                cx.listener(move |t, _, _, cx| t.start(bot, cx)),
                                            ),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        card(cx)
                            .flex_1()
                            .min_h_0()
                            .when(untouched, |d| {
                                d.child(muted(
                                    l.t(
                                        "Hier erscheinen die Züge. Nach der Partie kannst du sie analysieren.",
                                        "The moves show up here. You can review them after the game.",
                                    ),
                                    cx,
                                ))
                            })
                            .child(
                            div()
                                .id("moves")
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .children(rows),
                        ),
                    )
                    // Leaving in the middle would throw the game away without a word.
                    .when(over || untouched, |d| {
                        d.child(
                            button("quit", l.t("Anderer Gegner", "Another opponent"))
                                .full()
                                .on_click(cx.listener(|t, _, _, cx| {
                                    t.game = None;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .into_any_element()
    }
}
