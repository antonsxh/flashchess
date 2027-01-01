//! Game collection with filters and bulk analysis.

use std::sync::Arc;

use flashchess_core::{
    game::{Game, Source, Speed},
    lang::Lang,
    review::Class,
    shakmaty::Color,
    stats::my_color,
};
use gpui::{App, Context, Entity, FontWeight, Stateful, Window, div, prelude::*, px, uniform_list};

use crate::{
    input::{InputEvent, TextInput},
    store::{StoreEvent, lang, st, store},
    theme::pal,
    ui::{Kind, badge, button, col, h1, icon, icon_button, muted, progress, row},
};

pub fn speed_name(s: Speed, l: Lang) -> &'static str {
    match s {
        Speed::Bullet => "Bullet",
        Speed::Blitz => "Blitz",
        Speed::Rapid => "Rapid",
        Speed::Classical => l.t("Klassisch", "Classical"),
        Speed::Daily => l.t("Fernschach", "Daily"),
        Speed::Unknown => l.t("Ohne Uhr", "Untimed"),
    }
}

fn speed_icon(s: Speed) -> &'static str {
    match s {
        Speed::Bullet | Speed::Blitz => "zap.svg",
        Speed::Daily => "calendar-days.svg",
        _ => "clock.svg",
    }
}

pub fn game_row(g: &Arc<Game>, cx: &App) -> Stateful<gpui::Div> {
    let p = pal(cx);
    let l = lang(cx);
    let s = st(cx);
    let me = my_color(g, &s.settings);
    let color = match (g.winner(), me) {
        (Some(w), Some(m)) if w == m => p.good,
        (Some(_), Some(_)) => p.bad,
        _ => p.muted,
    };
    let side = |c: Color| {
        let won = g.winner() == Some(c);
        row()
            .gap(px(7.))
            .child(
                div()
                    .flex_none()
                    .size(px(10.))
                    .rounded(px(2.))
                    .border_1()
                    .border_color(p.muted)
                    .bg(c.fold_wb(gpui::rgb(0xffffff), gpui::rgb(0x1a1a1a))),
            )
            .child(
                div()
                    .truncate()
                    .text_size(px(14.))
                    .when(won, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(match g.player(c) {
                        "" => "?".to_owned(),
                        n => n.to_owned(),
                    }),
            )
            .when_some(g.elo(c), |d, e| d.child(muted(format!("({e})"), cx)))
    };
    let running = s.job.as_ref().filter(|j| j.id == g.id);
    let queued = s.queue.contains(&g.id);
    let status = if let Some(r) = &g.review {
        let c = me.unwrap_or(Color::White);
        let (a, b) = (r.side(c), r.side(c.other()));
        let highlights = [Class::Brilliant, Class::Mistake, Class::Blunder];
        row()
            .justify_end()
            .gap(px(12.))
            .children(highlights.into_iter().filter(|k| a.count(*k) > 0).map(|k| {
                row()
                    .gap(px(4.))
                    .child(badge(k, 17.))
                    .child(muted(a.count(k).to_string(), cx))
            }))
            .child(
                div()
                    .min_w(px(58.))
                    .flex()
                    .justify_end()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if me.is_some() {
                        format!("{:.1} %", a.accuracy)
                    } else {
                        format!("{:.0} / {:.0} %", a.accuracy, b.accuracy)
                    }),
            )
    } else if let Some(j) = running {
        row().child(div().w(px(120.)).child(progress(
            j.done as f32 / j.total.max(1) as f32,
            p.accent,
            cx,
        )))
    } else if queued {
        row().child(muted(l.t("wartet", "queued"), cx))
    } else {
        let id = g.id.clone();
        row().child(
            button("review", l.t("Analysieren", "Review"))
                .icon("zap.svg")
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    store(cx).update(cx, |s, cx| s.review([id.clone()], cx));
                }),
        )
    };
    let game = g.clone();
    let delete = g.id.clone();
    let confirming = s.confirm_delete.as_ref() == Some(&g.id);
    div()
        .id(gpui::SharedString::from(g.id.clone()))
        .group("row")
        .flex()
        .items_center()
        .gap(px(14.))
        .h(px(62.))
        .w_full()
        .px(px(14.))
        .rounded(px(10.))
        .bg(p.panel)
        .border_1()
        .border_color(p.border)
        .cursor_pointer()
        .hover(move |s| s.bg(p.raised))
        .child(
            div()
                .flex_none()
                .w(px(4.))
                .h(px(34.))
                .rounded_full()
                .bg(color),
        )
        .child(icon(speed_icon(g.speed()), 18., p.muted))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(side(Color::White))
                .child(side(Color::Black)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .text_color(p.muted)
                .child(s.opening(g).unwrap_or("")),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .w(px(92.))
                .flex_none()
                .gap(px(3.))
                .child(div().text_size(px(13.)).child(match g.result.as_str() {
                    "1/2-1/2" => "½–½".to_owned(),
                    r => r.replace('-', "–"),
                }))
                .child(muted(g.date.replace('.', "-"), cx)),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .justify_end()
                .w(px(200.))
                .child(status),
        )
        .child(
            div()
                .flex_none()
                // Only the row under the mouse offers to delete.
                .when(!confirming, |d| {
                    d.opacity(0.).group_hover("row", |s| s.opacity(1.))
                })
                .child(
                    if confirming {
                        button("delete", l.t("Löschen?", "Delete?")).danger()
                    } else {
                        icon_button("delete", "trash-2.svg", l.t("Löschen", "Delete"))
                    }
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        store(cx).update(cx, |s, cx| s.delete_game(&delete, cx));
                    }),
                ),
        )
        .on_click(move |_, _, cx| {
            let g = game.clone();
            store(cx).update(cx, |s, cx| {
                s.confirm_delete = None;
                cx.emit(StoreEvent::OpenGame(g));
            });
        })
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Won,
    Drawn,
    Lost,
}

pub struct LibraryView {
    search: Entity<TextInput>,
    source: Option<Source>,
    speed: Option<Speed>,
    color: Option<Color>,
    outcome: Option<Outcome>,
    reviewed: Option<bool>,
}

impl LibraryView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            TextInput::new(
                ("Spieler, Eröffnung oder Datum", "Player, opening or date"),
                "",
                cx,
            )
        });
        cx.subscribe(&search, |_, _, e, cx| {
            if matches!(e, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&store(cx), |_, _, cx| cx.notify()).detach();
        LibraryView {
            search,
            source: None,
            speed: None,
            color: None,
            outcome: None,
            reviewed: None,
        }
    }

    fn filtered(&self, cx: &App) -> Vec<Arc<Game>> {
        let s = st(cx);
        let query = self.search.read(cx).text().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        s.library
            .games()
            .iter()
            .filter(|g| self.source.is_none_or(|x| g.source == x))
            .filter(|g| self.speed.is_none_or(|x| g.speed() == x))
            .filter(|g| self.reviewed.is_none_or(|x| g.review.is_some() == x))
            .filter(|g| {
                if self.color.is_none() && self.outcome.is_none() {
                    return true;
                }
                let Some(me) = my_color(g, &s.settings) else {
                    return false;
                };
                let outcome = match g.winner() {
                    Some(w) if w == me => Some(Outcome::Won),
                    Some(_) => Some(Outcome::Lost),
                    None => (g.result == "1/2-1/2").then_some(Outcome::Drawn),
                };
                self.color.is_none_or(|c| c == me)
                    && (self.outcome.is_none() || self.outcome == outcome)
            })
            .filter(|g| {
                if words.is_empty() {
                    return true;
                }
                let opening = s.opening(g).unwrap_or("");
                let hay = format!("{} {} {} {} {opening}", g.white, g.black, g.date, g.event)
                    .to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .cloned()
            .collect()
    }
}

impl Render for LibraryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = lang(cx);
        let p = pal(cx);
        let games = self.filtered(cx);
        let s = st(cx);
        let total = s.library.games().len();
        let pending = s.queue.len() + usize::from(s.job.is_some());
        let open: Vec<String> = games
            .iter()
            .filter(|g| g.review.is_none())
            .map(|g| g.id.clone())
            .collect();

        macro_rules! chip {
            ($id:expr, $label:expr, $field:ident, $value:expr) => {{
                let on = self.$field == Some($value);
                button($id, $label)
                    .kind(Kind::Ghost)
                    .compact()
                    .selected(on)
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.$field = if on { None } else { Some($value) };
                        cx.notify();
                    }))
            }};
        }
        let separator = || div().w(px(1.)).h(px(20.)).bg(p.border);
        let filters = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(2.))
            .child(chip!("cc", "Chess.com", source, Source::ChessCom))
            .child(chip!("li", "Lichess", source, Source::Lichess))
            .child(chip!("bot", "Bots", source, Source::Bot))
            .child(chip!("pgn", "PGN", source, Source::Pgn))
            .child(separator())
            .child(chip!("bullet", "Bullet", speed, Speed::Bullet))
            .child(chip!("blitz", "Blitz", speed, Speed::Blitz))
            .child(chip!("rapid", "Rapid", speed, Speed::Rapid))
            .child(chip!(
                "classic",
                speed_name(Speed::Classical, l),
                speed,
                Speed::Classical
            ))
            .child(separator())
            .child(chip!("white", l.t("Weiß", "White"), color, Color::White))
            .child(chip!("black", l.t("Schwarz", "Black"), color, Color::Black))
            .child(separator())
            .child(chip!("won", l.t("Gewonnen", "Won"), outcome, Outcome::Won))
            .child(chip!("draw", l.t("Remis", "Draw"), outcome, Outcome::Drawn))
            .child(chip!(
                "lost",
                l.t("Verloren", "Lost"),
                outcome,
                Outcome::Lost
            ))
            .child(separator())
            .child(chip!(
                "open",
                l.t("Nicht analysiert", "Not reviewed"),
                reviewed,
                false
            ));

        let count = games.len();
        let list = uniform_list("games", count, move |range, _, cx| {
            range
                .map(|i| div().w_full().pb(px(6.)).child(game_row(&games[i], cx)))
                .collect()
        })
        .flex_1()
        .min_h_0();

        div().size_full().flex().justify_center().child(
            col()
                .gap(px(14.))
                .size_full()
                .max_w(px(1080.))
                .p(px(28.))
                .child(
                    row()
                        .child(h1(l.t("Partien", "Games")))
                        .child(muted(format!("{count} / {total}"), cx))
                        .child(div().flex_1())
                        .when(pending > 0, |d| {
                            d.child(muted(
                                format!("{pending} {}", l.t("in Arbeit", "in progress")),
                                cx,
                            ))
                            .child(
                                button("stop", l.t("Anhalten", "Stop"))
                                    .icon("pause.svg")
                                    .on_click(|_, _, cx| {
                                        store(cx).update(cx, |s, cx| s.cancel_reviews(cx))
                                    }),
                            )
                        })
                        .when(!open.is_empty(), |d| {
                            let label = match l {
                                Lang::De => format!("{} analysieren", open.len()),
                                Lang::En => format!("Review {}", open.len()),
                            };
                            d.child(
                                button("review-all", label)
                                    .primary()
                                    .icon("zap.svg")
                                    .on_click(move |_, _, cx| {
                                        let ids = open.clone();
                                        store(cx).update(cx, |s, cx| s.review(ids, cx));
                                    }),
                            )
                        }),
                )
                .child(self.search.clone())
                .child(filters)
                .when(count == 0, |d| {
                    d.child(muted(
                        if total == 0 {
                            l.t(
                                "Noch keine Partien. Lade welche auf der Startseite.",
                                "No games yet. Load some from the home page.",
                            )
                        } else {
                            l.t(
                                "Kein Treffer für diese Filter.",
                                "Nothing matches these filters.",
                            )
                        },
                        cx,
                    ))
                })
                .child(list),
        )
    }
}
