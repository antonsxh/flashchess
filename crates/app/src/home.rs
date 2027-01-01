//! Startseite: Partien holen und dort weitermachen, wo man aufgehört hat.

use flashchess_core::{
    game::{Source, parse_fen},
    puzzles::today,
};
use gpui::{
    ClipboardItem, Context, Div, Entity, ExternalPaths, FontWeight, PathPromptOptions, Window, div,
    prelude::*, px,
};

use crate::{
    input::{InputEvent, TextInput},
    library_view::game_row,
    store::{Page, StoreEvent, go, lang, st, store},
    theme::pal,
    ui::{Kind, button, card, col, h2, icon, logo, muted, page, row},
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    ChessCom,
    Lichess,
    Pgn,
    Fen,
}

const COUNTS: [usize; 4] = [20, 50, 100, 300];

pub struct Home {
    tab: Tab,
    count: usize,
    chesscom: Entity<TextInput>,
    lichess: Entity<TextInput>,
    fen: Entity<TextInput>,
}

impl Home {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let s = st(cx).settings.clone();
        let l = s.lang;
        let user = l.t("Benutzername", "Username");
        let chesscom = cx.new(|cx| TextInput::new(user, s.chesscom_user.clone(), cx));
        let lichess = cx.new(|cx| TextInput::new(user, s.lichess_user.clone(), cx));
        let fen = cx
            .new(|cx| TextInput::new(l.t("FEN oder Lichess-Link", "FEN or Lichess link"), "", cx));
        for input in [&chesscom, &lichess, &fen] {
            cx.subscribe(input, |this, _, e, cx| {
                if matches!(e, InputEvent::Submitted) {
                    this.load(cx);
                }
            })
            .detach();
        }
        cx.observe(&store(cx), |_, _, cx| cx.notify()).detach();
        let tab = if s.chesscom_user.is_empty() && !s.lichess_user.is_empty() {
            Tab::Lichess
        } else {
            Tab::ChessCom
        };
        Home {
            tab,
            count: 50,
            chesscom,
            lichess,
            fen,
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let count = self.count;
        match self.tab {
            Tab::ChessCom | Tab::Lichess => {
                let chesscom = self.tab == Tab::ChessCom;
                let input = if chesscom {
                    &self.chesscom
                } else {
                    &self.lichess
                };
                let user = input.read(cx).text().trim().to_owned();
                store(cx).update(cx, |s, cx| {
                    s.change(cx, |s| {
                        *(if chesscom {
                            &mut s.chesscom_user
                        } else {
                            &mut s.lichess_user
                        }) = user.clone();
                    });
                    s.import_online(
                        if chesscom {
                            Source::ChessCom
                        } else {
                            Source::Lichess
                        },
                        user,
                        count,
                        cx,
                    );
                });
            }
            Tab::Pgn => self.paste(cx),
            Tab::Fen => {
                let text = self.fen.read(cx).text().trim().to_owned();
                store(cx).update(cx, |s, cx| {
                    if text.contains("://")
                        || text.contains("lichess.org")
                        || text.contains("chess.com")
                    {
                        s.import_link(text, cx);
                    } else if let Err(e) = parse_fen(&text) {
                        s.notify_user(format!("{e:#}"), true, cx);
                    } else {
                        cx.emit(StoreEvent::OpenFen(text));
                    }
                });
            }
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .as_ref()
            .and_then(ClipboardItem::text)
            .unwrap_or_default();
        store(cx).update(cx, |s, cx| s.import_pgn(&text, cx));
    }

    fn import_card(&self, cx: &Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        let busy = st(cx).importing;
        let tab = |id: &'static str, label: &str, t: Tab| {
            button(id, label.to_owned())
                .kind(Kind::Ghost)
                .selected(self.tab == t)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.tab = t;
                    cx.notify();
                }))
        };
        let online = |input: &Entity<TextInput>| {
            col()
                .child(
                    row().child(input.clone()).child(
                        button(
                            "load",
                            if busy {
                                l.t("Lädt …", "Loading …")
                            } else {
                                l.t("Partien laden", "Load games")
                            },
                        )
                        .primary()
                        .icon("download.svg")
                        .disabled(busy)
                        .on_click(cx.listener(|t, _, _, cx| t.load(cx))),
                    ),
                )
                .child(
                    row()
                        .gap(px(6.))
                        .child(muted(l.t("Neueste", "Latest"), cx))
                        .children(COUNTS.map(|n| {
                            button(("count", n), n.to_string())
                                .kind(Kind::Ghost)
                                .selected(self.count == n)
                                .on_click(cx.listener(move |t, _, _, cx| {
                                    t.count = n;
                                    cx.notify();
                                }))
                        })),
                )
        };
        let body = match self.tab {
            Tab::ChessCom => online(&self.chesscom),
            Tab::Lichess => online(&self.lichess),
            Tab::Pgn => div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.))
                .p(px(18.))
                .rounded(px(12.))
                .border_2()
                .border_dashed()
                .border_color(p.border)
                .child(muted(
                    l.t("PGN-Datei hierher ziehen oder", "Drop a PGN file here or"),
                    cx,
                ))
                .child(
                    row()
                        .child(
                            button("paste", l.t("Aus Zwischenablage", "From clipboard"))
                                .primary()
                                .icon("copy.svg")
                                .on_click(cx.listener(|t, _, _, cx| t.paste(cx))),
                        )
                        .child(
                            button("file", l.t("Datei öffnen", "Open file"))
                                .icon("folder-open.svg")
                                .on_click(cx.listener(|_, _, _, cx| {
                                    let paths = cx.prompt_for_paths(PathPromptOptions {
                                        files: true,
                                        directories: false,
                                        multiple: true,
                                        prompt: None,
                                    });
                                    cx.spawn(async move |_, cx| {
                                        let result = paths.await;
                                        cx.update(|cx| {
                                            store(cx).update(cx, |s, cx| match result {
                                                Ok(Ok(Some(p))) => s.import_files(p, cx),
                                                Ok(Err(e)) => {
                                                    s.notify_user(format!("{e:#}"), true, cx)
                                                }
                                                _ => {}
                                            });
                                        });
                                    })
                                    .detach();
                                })),
                        ),
                ),
            Tab::Fen => row().child(self.fen.clone()).child(
                button("open", l.t("Öffnen", "Open"))
                    .primary()
                    .disabled(busy)
                    .on_click(cx.listener(|t, _, _, cx| t.load(cx))),
            ),
        };
        card(cx)
            .p(px(22.))
            .child(
                row()
                    .gap(px(4.))
                    .child(tab("t-cc", "Chess.com", Tab::ChessCom))
                    .child(tab("t-li", "Lichess", Tab::Lichess))
                    .child(tab("t-pgn", "PGN", Tab::Pgn))
                    .child(tab("t-fen", l.t("FEN / Link", "FEN / link"), Tab::Fen)),
            )
            .child(body)
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = lang(cx);
        let p = pal(cx);
        let s = st(cx);
        let recent: Vec<_> = s.library.games().iter().take(6).cloned().collect();
        let streak = s.training.current_streak(today());
        let daily_done = s.training.daily_done == today();
        let tile =
            |id: &'static str, image: &'static str, title: &str, text: String, target: Page| {
                card(cx)
                    .id(id)
                    .flex_1()
                    .gap(px(6.))
                    .cursor_pointer()
                    .hover(move |s| s.border_color(p.accent))
                    .child(icon(image, 22., p.flash))
                    .child(h2(title.to_owned()))
                    .child(muted(text, cx))
                    .on_click(move |_, _, cx| go(target, cx))
            };
        let streak_text = match streak {
            0 => l
                .t("Starte heute eine neue Serie", "Start a new streak today")
                .to_owned(),
            1 => l.t("1 Tag in Folge", "1 day streak").to_owned(),
            n => format!("{n} {}", l.t("Tage in Folge", "day streak")),
        };
        page(
            "home",
            div()
                .child(
                    row()
                        .gap(px(18.))
                        .child(logo(64.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(30.))
                                        .line_height(px(38.))
                                        .font_weight(FontWeight::BOLD)
                                        .child(l.t("Versteh jede deiner Partien", "Understand every game you play")),
                                )
                                .child(muted(
                                    l.t(
                                        "Unbegrenzte Analyse mit Stockfish – direkt auf deinem Rechner.",
                                        "Unlimited analysis with Stockfish – right on your computer.",
                                    ),
                                    cx,
                                )),
                        ),
                )
                .child(self.import_card(cx))
                .child(
                    div()
                        .flex()
                        .gap(px(14.))
                        .child(tile(
                            "daily",
                            "calendar-days.svg",
                            l.t("Aufgabe des Tages", "Daily puzzle"),
                            if daily_done { l.t("Heute schon gelöst", "Solved today").into() } else { streak_text },
                            Page::Training,
                        ))
                        .child(tile(
                            "bots",
                            "swords.svg",
                            l.t("Gegen Bots spielen", "Play against bots"),
                            l.t("Acht Gegner von 400 bis Stockfish", "Eight opponents from 400 to Stockfish").into(),
                            Page::Play,
                        ))
                        .child(tile(
                            "analyse",
                            "search-check.svg",
                            l.t("Analysebrett", "Analysis board"),
                            l.t("Stellungen frei untersuchen", "Explore any position").into(),
                            Page::Board,
                        )),
                )
                .when(!recent.is_empty(), |d| {
                    d.child(
                        row()
                            .child(h2(l.t("Zuletzt", "Recent games")))
                            .child(div().flex_1())
                            .child(
                                button("all", l.t("Alle Partien", "All games"))
                                    .kind(Kind::Ghost)
                                    .on_click(|_, _, cx| go(Page::Library, cx)),
                            ),
                    )
                    .child(div().flex().flex_col().gap(px(6.)).children(recent.iter().map(|g| game_row(g, cx))))
                }),
        )
        .on_drop(|paths: &ExternalPaths, _, cx| {
            let paths = paths.paths().to_vec();
            store(cx).update(cx, |s, cx| s.import_files(paths, cx));
        })
    }
}
