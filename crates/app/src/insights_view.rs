//! Statistics about the user's own games.

use flashchess_core::{
    lang::Lang,
    review::{Class, Phase},
    stats::{Insights, Tally, insights, my_color},
};
use gpui::{
    Bounds, Context, Div, FontWeight, Hsla, PathBuilder, Window, canvas, div, fill, point,
    prelude::*, px, relative, size,
};

use crate::{
    library_view::speed_name,
    store::{Page, go, lang, st, store},
    theme::{class_color, class_name, pal},
    ui::{badge, button, card, h1, h2, muted, page, row, stat},
};

/// Reviews it takes for averages that mean something.
const SOLID: usize = 10;

pub struct InsightsView {
    data: Insights,
    /// (number of games, number of reviews, user names) at the last computation.
    key: (usize, usize, String),
}

impl InsightsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&store(cx), |t: &mut Self, _, cx| t.refresh(cx))
            .detach();
        let mut v = InsightsView {
            data: Insights::default(),
            key: (usize::MAX, 0, String::new()),
        };
        v.refresh(cx);
        v
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let s = st(cx);
        let games = s.library.games();
        let key = (
            games.len(),
            games.iter().filter(|g| g.review.is_some()).count(),
            format!("{}|{}", s.settings.chesscom_user, s.settings.lichess_user),
        );
        if key != self.key {
            self.data = insights(games, &s.settings);
            self.key = key;
        }
        cx.notify();
    }
}

fn bar_row(
    label: String,
    fraction: f64,
    value: String,
    color: Hsla,
    cx: &Context<InsightsView>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .h(px(26.))
        .child(
            div()
                .w(px(150.))
                .flex_none()
                .truncate()
                .text_size(px(13.))
                .child(label),
        )
        .child(crate::ui::progress(fraction as f32, color, cx).flex_1())
        .child(
            div()
                .w(px(112.))
                .flex_none()
                .flex()
                .justify_end()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(value),
        )
}

fn wdl(t: &Tally, cx: &Context<InsightsView>) -> Div {
    let p = pal(cx);
    let n = t.games().max(1) as f32;
    let part = |k: u32, c: Hsla| div().h_full().w(relative(k as f32 / n)).bg(c);
    div()
        .flex()
        .h(px(10.))
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .child(part(t.wins, p.good))
        .child(part(t.draws, p.muted))
        .child(part(t.losses, p.bad))
}

fn trend(values: Vec<f64>, cx: &Context<InsightsView>) -> Div {
    let p = pal(cx);
    let low = values.iter().copied().fold(100., f64::min).min(95.);
    let low = ((low - 3.) / 10.).floor() * 10.;
    // A moving average over five games smooths outliers.
    let smooth: Vec<f64> = (0..values.len())
        .map(|i| {
            let w = &values[i.saturating_sub(4)..=i];
            w.iter().sum::<f64>() / w.len() as f64
        })
        .collect();
    let chart = canvas(
        |_, _, _| (),
        move |b, (), window, _| {
            let n = values.len().max(2) - 1;
            let (w, h) = (b.size.width.as_f32() - 10., b.size.height.as_f32() - 10.);
            let at = |i: usize, v: f64| {
                let y = ((v - low) / (100. - low)).clamp(0., 1.) as f32;
                b.origin + point(px(5. + w * i as f32 / n as f32), px(5. + h * (1. - y)))
            };
            for i in 0..=4 {
                let y = b.origin.y + px(5. + h * i as f32 / 4.);
                window.paint_quad(fill(
                    Bounds::new(point(b.origin.x, y), size(b.size.width, px(1.))),
                    p.border,
                ));
            }
            for (i, v) in values.iter().enumerate() {
                let d = Bounds::centered_at(at(i, *v), size(px(5.), px(5.)));
                window.paint_quad(fill(d, p.muted.opacity(0.6)).corner_radii(px(3.)));
            }
            if smooth.len() > 1 {
                let mut line = PathBuilder::stroke(px(2.5));
                line.move_to(at(0, smooth[0]));
                for (i, v) in smooth.iter().enumerate().skip(1) {
                    line.line_to(at(i, *v));
                }
                if let Ok(path) = line.build() {
                    window.paint_path(path, p.flash);
                }
            }
        },
    )
    .size_full();
    div()
        .flex()
        .gap(px(8.))
        .h(px(170.))
        .child(
            div()
                .flex()
                .flex_col()
                .justify_between()
                .child(muted("100 %", cx))
                .child(muted(format!("{low:.0} %"), cx)),
        )
        .child(div().flex_1().child(chart))
}

impl Render for InsightsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = lang(cx);
        let p = pal(cx);
        let d = &self.data;
        let naming = st(cx).settings.naming;
        if d.total.games() == 0 {
            return page(
                "insights",
                div().child(h1(l.t("Statistik", "Insights"))).child(
                    card(cx)
                        .child(muted(
                            l.t(
                                "Lade Partien mit deinem Chess.com- oder Lichess-Namen, dann entsteht hier dein Profil.",
                                "Load games with your Chess.com or Lichess name to build your profile here.",
                            ),
                            cx,
                        ))
                        .child(row().child(
                            button("load", l.t("Partien laden", "Load games")).primary().on_click(|_, _, cx| go(Page::Home, cx)),
                        )),
                ),
            );
        }
        let pct = |v: Option<f64>| v.map_or("–".into(), |v| format!("{v:.1} %"));
        let phase_name = |p: Phase| match p {
            Phase::Opening => l.t("Eröffnung", "Opening"),
            Phase::Middlegame => l.t("Mittelspiel", "Middlegame"),
            Phase::Endgame => l.t("Endspiel", "Endgame"),
        };
        let ratio = |a: u32, b: u32| {
            if b == 0 {
                "–".to_owned()
            } else {
                format!("{:.0} %", f64::from(a) / f64::from(b) * 100.)
            }
        };
        let tally_row = |name: String, t: &Tally| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .h(px(30.))
                .child(
                    div()
                        .w(px(190.))
                        .flex_none()
                        .truncate()
                        .text_size(px(13.))
                        .child(name),
                )
                .child(div().flex_1().child(wdl(t, cx)))
                .child(
                    div()
                        .w(px(70.))
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(p.muted)
                        .child(format!("{}×", t.games())),
                )
                .child(
                    div()
                        .w(px(56.))
                        .flex_none()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(format!("{:.0} %", t.score())),
                )
        };

        // A profile built on two games says nothing, so say that and offer the rest.
        let s = st(cx);
        let missing: Vec<String> = s
            .library
            .games()
            .iter()
            .filter(|g| g.review.is_none() && my_color(g, &s.settings).is_some())
            .take(SOLID.saturating_sub(d.reviewed as usize))
            .map(|g| g.id.clone())
            .collect();
        let foundation = (!missing.is_empty()).then(|| {
            let n = d.reviewed;
            let text = match l {
                Lang::De if n == 1 => "Genauigkeit und Zugqualität beruhen erst auf einer analysierten Partie. Ab etwa zehn werden sie aussagekräftig.".to_owned(),
                Lang::De => format!("Genauigkeit und Zugqualität beruhen erst auf {n} analysierten Partien. Ab etwa zehn werden sie aussagekräftig."),
                Lang::En if n == 1 => "Accuracy and move quality are based on a single reviewed game. They become meaningful from about ten.".to_owned(),
                Lang::En => format!("Accuracy and move quality are based on {n} reviewed games. They become meaningful from about ten."),
            };
            let pending = s.queue.len() + usize::from(s.job.is_some());
            let count = missing.len();
            let label = match l {
                _ if pending > 0 => format!("{pending} {}", l.t("in Arbeit", "in progress")),
                Lang::De => format!("{count} weitere analysieren"),
                Lang::En => format!("Review {count} more"),
            };
            card(cx).child(
                row()
                    .gap(px(16.))
                    .child(div().flex_1().min_w_0().text_size(px(14.)).line_height(px(21.)).child(text))
                    .child(
                        button("more-reviews", label)
                            .primary()
                            .icon("zap.svg")
                            .disabled(pending > 0)
                            .on_click(move |_, _, cx| {
                                let ids = missing.clone();
                                store(cx).update(cx, |s, cx| s.review(ids, cx));
                            }),
                    ),
            )
        });

        let advice = d.weakest_phase().filter(|_| d.reviewed >= 3).map(|ph| {
            let text = match ph {
                Phase::Opening => l.t("Die Eröffnung kostet dich am meisten. Übe deine Varianten im Eröffnungstraining.", "The opening costs you the most. Drill your lines in the opening trainer."),
                Phase::Middlegame => l.t("Im Mittelspiel verlierst du am meisten. Taktikaufgaben helfen hier am schnellsten.", "You lose the most in the middlegame. Tactics puzzles are the fastest fix."),
                Phase::Endgame => l.t("Im Endspiel verlierst du am meisten. Übe das Motiv „Endspiel“ bei den Aufgaben.", "You lose the most in the endgame. Practise the “Endgame” puzzle theme."),
            };
            card(cx).border_color(p.flash).child(row().child(crate::ui::icon("lightbulb.svg", 20., p.flash)).child(div().flex_1().text_size(px(15.)).child(text)))
        });

        page(
            "insights",
            div()
                .child(h1(l.t("Statistik", "Insights")))
                .children(foundation)
                .child(
                    card(cx)
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .child(stat(
                                    d.total.games().to_string(),
                                    l.t("Partien", "Games"),
                                    cx,
                                ))
                                .child(stat(
                                    d.reviewed.to_string(),
                                    l.t("Analysiert", "Reviewed"),
                                    cx,
                                ))
                                .child(stat(
                                    format!("{:.0} %", d.total.score()),
                                    l.t("Punkte", "Score"),
                                    cx,
                                ))
                                .child(stat(
                                    pct(d.total.accuracy()),
                                    l.t("Genauigkeit", "Accuracy"),
                                    cx,
                                ))
                                .child(stat(
                                    ratio(d.converted, d.winning),
                                    l.t(
                                        "Gewinnstellungen verwertet",
                                        "Winning positions converted",
                                    ),
                                    cx,
                                ))
                                .child(stat(
                                    ratio(d.saved, d.losing),
                                    l.t("Verluststellungen gerettet", "Lost positions saved"),
                                    cx,
                                )),
                        )
                        .child(wdl(&d.total, cx)),
                )
                .children(advice)
                .when(d.trend.len() > 1, |x| {
                    x.child(
                        card(cx)
                            .child(h2(l.t("Genauigkeit im Verlauf", "Accuracy over time")))
                            .child(trend(d.trend.iter().map(|t| t.0).collect(), cx)),
                    )
                })
                .when(d.reviewed > 0, |x| {
                    let errors: u32 = d.errors_by_phase.iter().sum();
                    x.child(
                        div()
                            .flex()
                            .gap(px(18.))
                            .child(
                                card(cx)
                                    .flex_1()
                                    .child(h2(l.t("Genauigkeit je Phase", "Accuracy by phase")))
                                    .children(Phase::ALL.into_iter().zip(d.phases).map(
                                        |(ph, v)| {
                                            bar_row(
                                                phase_name(ph).into(),
                                                v.unwrap_or(0.) / 100.,
                                                pct(v),
                                                p.accent,
                                                cx,
                                            )
                                        },
                                    ))
                                    .child(h2(l.t(
                                        "Wo schwere Fehler passieren",
                                        "Where serious mistakes happen",
                                    )))
                                    .children(Phase::ALL.into_iter().zip(d.errors_by_phase).map(
                                        |(ph, n)| {
                                            bar_row(
                                                phase_name(ph).into(),
                                                f64::from(n) / f64::from(errors.max(1)),
                                                n.to_string(),
                                                p.bad,
                                                cx,
                                            )
                                        },
                                    ))
                                    .when(d.errors_with_clock > 0, |c| {
                                        c.child(muted(
                                            format!(
                                                "{} {}",
                                                ratio(d.errors_low_time, d.errors_with_clock),
                                                l.t(
                                                    "davon bei weniger als 10 % Restzeit",
                                                    "of them with less than 10% of the clock left"
                                                )
                                            ),
                                            cx,
                                        ))
                                    }),
                            )
                            .child(
                                card(cx)
                                    .flex_1()
                                    .child(h2(
                                        l.t("Zugqualität pro Partie", "Move quality per game")
                                    ))
                                    .children(Class::ALL.into_iter().map(|c| {
                                        row()
                                            .h(px(25.))
                                            .child(badge(c, 18.))
                                            .child(
                                                div()
                                                    .w(px(118.))
                                                    .flex_none()
                                                    .text_size(px(13.))
                                                    .child(class_name(c, naming, l)),
                                            )
                                            .child(
                                                crate::ui::progress(
                                                    d.counts[c as usize] as f32
                                                        / d.moves.max(1) as f32,
                                                    class_color(c),
                                                    cx,
                                                )
                                                .flex_1(),
                                            )
                                            .child(
                                                div()
                                                    .w(px(40.))
                                                    .flex()
                                                    .justify_end()
                                                    .text_size(px(13.))
                                                    .child(format!("{:.1}", d.per_game(c))),
                                            )
                                    })),
                            ),
                    )
                })
                .child(
                    card(cx)
                        .child(h2(
                            l.t("Nach Farbe und Bedenkzeit", "By colour and time control")
                        ))
                        .child(tally_row(l.t("Weiß", "White").into(), &d.by_color[0]))
                        .child(tally_row(l.t("Schwarz", "Black").into(), &d.by_color[1]))
                        .children(
                            d.by_speed
                                .iter()
                                .map(|(s, t)| tally_row(speed_name(*s, l).into(), t)),
                        ),
                )
                .when(!d.openings.is_empty(), |x| {
                    x.child(
                        card(cx)
                            .child(h2(l.t("Häufigste Eröffnungen", "Most played openings")))
                            .children(d.openings.iter().map(|(n, t)| tally_row(n.clone(), t))),
                    )
                }),
        )
    }
}
