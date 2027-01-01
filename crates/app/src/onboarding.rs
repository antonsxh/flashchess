//! First start: language and look, load games, straight into the first review.

use flashchess_core::{
    game::{Source, parse_pgn},
    review::Class,
};
use gpui::{
    Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyBinding, Window, actions, div,
    prelude::*, px,
};

use crate::{
    board::{Board, Input, squares},
    input::{InputEvent, TextInput},
    settings_view::{boards, engine_install, language_and_theme},
    store::{lang, st, store},
    theme::{class_name, pal},
    ui::{Kind, badge, button, card, col, icon, logo, muted, row},
};

actions!(onboarding, [Continue]);

pub fn bind_keys(cx: &mut gpui::App) {
    cx.bind_keys([KeyBinding::new("enter", Continue, Some("Onboarding"))]);
}

/// Morphy's Opera Game: short, famous and with a move of almost every class.
const EXAMPLE: &str = r#"[Event "Paris Opera"]
[Date "1858.11.02"]
[White "Paul Morphy"]
[Black "Duke Karl / Count Isouard"]
[Result "1-0"]

1. e4 e5 2. Nf3 d6 3. d4 Bg4 4. dxe5 Bxf3 5. Qxf3 dxe5 6. Bc4 Nf6 7. Qb3 Qe7
8. Nc3 c6 9. Bg5 b5 10. Nxb5 cxb5 11. Bxb5+ Nbd7 12. O-O-O Rd8 13. Rxd7 Rxd7
14. Rd1 Qe6 15. Bxd7+ Nxd7 16. Qb8+ Nxb8 17. Rd8# 1-0"#;
/// Ply of 16. Qb8+, shown next to the steps.
const HIGHLIGHT: usize = 31;
const COUNT: usize = 50;

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Look,
    Games,
    Review,
}

pub struct Onboarding {
    step: Step,
    source: Source,
    user: Entity<TextInput>,
    board: Entity<Board>,
    focus: FocusHandle,
}

impl Onboarding {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let user = cx.new(|cx| TextInput::new(("Benutzername", "Username"), "", cx));
        cx.subscribe_in(&user, window, |t, _, e, window, cx| {
            if matches!(e, InputEvent::Submitted) {
                t.advance(window, cx);
            }
        })
        .detach();
        cx.observe(&user, |_, _, cx| cx.notify()).detach();
        cx.observe(&store(cx), |_, _, cx| cx.notify()).detach();
        let board = cx.new(|cx| {
            let game = parse_pgn(EXAMPLE).games.remove(0);
            let uci = &game.plies[HIGHLIGHT - 1].uci;
            let mut b = Board::new();
            b.input = Input::None;
            b.show(&game.positions()[HIGHLIGHT], Some(uci), None, cx);
            b.badge = squares(uci).map(|(_, to)| (to, Class::Brilliant));
            b
        });
        Onboarding {
            step: Step::Look,
            source: Source::ChessCom,
            user,
            board,
            focus: cx.focus_handle(),
        }
    }

    pub fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.goto(Step::Look, window, cx);
    }

    /// The games asked for in the second step have arrived.
    pub fn games_loaded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.goto(Step::Review, window, cx);
    }

    fn goto(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.step = step;
        let focus = if step == Step::Games {
            self.user.focus_handle(cx)
        } else {
            self.focus.clone()
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn ready(&self, cx: &gpui::App) -> bool {
        let s = st(cx);
        match self.step {
            Step::Look => true,
            Step::Games => !s.importing && !self.user.read(cx).text().trim().is_empty(),
            Step::Review => s.engine.is_some(),
        }
    }

    /// What the primary button does.
    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        match self.step {
            Step::Look => self.goto(Step::Games, window, cx),
            Step::Games => {
                let user = self.user.read(cx).text().trim().to_owned();
                let source = self.source;
                store(cx).update(cx, |s, cx| {
                    s.change(cx, |s| match source {
                        Source::ChessCom => s.chesscom_user = user.clone(),
                        _ => s.lichess_user = user.clone(),
                    });
                    s.import_online(source, user, COUNT, cx);
                });
            }
            Step::Review => store(cx).update(cx, |s, cx| {
                let game = match s.library.games().first() {
                    Some(g) => g.id.clone(),
                    None => {
                        let game = parse_pgn(EXAMPLE).games.remove(0);
                        let id = game.id.clone();
                        if let Err(e) = s.library.add(vec![game]) {
                            return s.notify_user(format!("{e:#}"), true, cx);
                        }
                        id
                    }
                };
                s.finish_onboarding(Some(&game), cx);
            }),
        }
    }

    fn look(&self, cx: &Context<Self>) -> Div {
        let l = lang(cx);
        col()
            .gap(px(18.))
            .child(language_and_theme(cx))
            .child(muted(l.t("Brett", "Board"), cx))
            .child(boards(cx))
    }

    fn games(&self, cx: &Context<Self>) -> Div {
        let source = |id: &'static str, label: &'static str, source: Source| {
            button(id, label)
                .kind(Kind::Ghost)
                .selected(self.source == source)
                .on_click(cx.listener(move |t, _, window, cx| {
                    t.source = source;
                    t.goto(Step::Games, window, cx);
                }))
        };
        col()
            .gap(px(14.))
            .child(
                row()
                    .gap(px(4.))
                    .child(source("chesscom", "Chess.com", Source::ChessCom))
                    .child(source("lichess", "Lichess", Source::Lichess)),
            )
            .child(self.user.clone())
    }

    fn review(&self, cx: &Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        let s = st(cx);
        let naming = s.settings.naming;
        let classes = [
            Class::Brilliant,
            Class::Best,
            Class::Inaccuracy,
            Class::Blunder,
        ];
        col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(18.))
                    .children(classes.map(|c| {
                        row().gap(px(7.)).child(badge(c, 20.)).child(
                            div()
                                .text_size(px(14.))
                                .child(class_name(c, naming, l)),
                        )
                    })),
            )
            .child(
                row()
                    .child(icon("zap.svg", 20., p.flash))
                    .child(div().flex_1().min_w_0().text_size(px(14.)).child(l.t(
                        "Mit N springst du im Review zum nächsten Schlüsselmoment.",
                        "Press N in a review to jump to the next key moment.",
                    ))),
            )
            .when(s.engine.is_none(), |d| {
                d.child(
                    card(cx)
                        .child(muted(
                            l.t(
                                "Für Reviews fehlt noch Stockfish. Einmal laden (rund 80 MB), danach läuft alles offline.",
                                "Reviews need Stockfish. Download it once (about 80 MB), then everything runs offline.",
                            ),
                            cx,
                        ))
                        .child(engine_install(cx)),
                )
            })
    }
}

impl Focusable for Onboarding {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = lang(cx);
        let p = pal(cx);
        let s = st(cx);
        let latest = s.library.games().first();
        let count = s.library.games().len();

        let (title, text, body) = match self.step {
            Step::Look => (
                l.t("Willkommen bei flashchess", "Welcome to flashchess"),
                l.t(
                    "Versteh jede deiner Partien, mit Stockfish direkt auf deinem Rechner. Wie soll es aussehen?",
                    "Understand every game you play, with Stockfish right on your computer. How should it look?",
                )
                .to_owned(),
                self.look(cx),
            ),
            Step::Games => (
                l.t("Hol deine Partien", "Get your games"),
                l.t(
                    "Dein Benutzername genügt, ein Passwort ist nicht nötig. Geladen werden deine 50 neuesten öffentlichen Partien.",
                    "Your username is enough, no password needed. This loads your 50 latest public games.",
                )
                .to_owned(),
                self.games(cx),
            ),
            Step::Review => (
                l.t("Bereit für dein erstes Review", "Ready for your first review"),
                match count {
                    0 => l
                        .t(
                            "Noch keine eigenen Partien? Dann schau dir an, wie Paul Morphy 1858 in der Pariser Oper gewann.",
                            "No games of your own yet? See how Paul Morphy won at the Paris Opera in 1858.",
                        )
                        .to_owned(),
                    1 => l
                        .t(
                            "Deine Partie ist da. Stockfish bewertet darin jeden Zug.",
                            "Your game is here. Stockfish rates every move in it.",
                        )
                        .to_owned(),
                    n => format!(
                        "{n} {}",
                        l.t(
                            "Partien sind da. Stockfish bewertet darin jeden Zug.",
                            "games are here. Stockfish rates every move in them.",
                        )
                    ),
                },
                self.review(cx),
            ),
        };
        let (primary, image) = match self.step {
            Step::Look => (l.t("Weiter", "Continue"), "arrow-right.svg"),
            Step::Games if s.importing => (l.t("Lädt …", "Loading …"), "download.svg"),
            Step::Games => (l.t("Partien laden", "Load games"), "download.svg"),
            Step::Review => (
                match latest {
                    None => l.t("Beispielpartie analysieren", "Review the example"),
                    Some(g) if g.review.is_some() => {
                        l.t("Neueste Partie öffnen", "Open latest game")
                    }
                    Some(_) => l.t("Neueste Partie analysieren", "Review latest game"),
                },
                "zap.svg",
            ),
        };
        let back = match self.step {
            Step::Look => None,
            Step::Games => Some(Step::Look),
            Step::Review => Some(Step::Games),
        };
        let skip = match self.step {
            Step::Look => l.t("Überspringen", "Skip"),
            Step::Games => l.t("Ohne Partien weiter", "Continue without games"),
            Step::Review => l.t("Zur Startseite", "Go to home page"),
        };
        let dots = [Step::Look, Step::Games, Step::Review].map(|step| {
            div()
                .h(px(4.))
                .w(px(36.))
                .rounded_full()
                .bg(if step as u8 <= self.step as u8 {
                    p.accent
                } else {
                    p.hover
                })
        });

        let view = window.viewport_size();
        let (w, h) = (view.width.as_f32(), view.height.as_f32());
        let preview = w >= 1100.;
        if preview {
            let side = ((h - 200.).min(w - 680.).clamp(320., 560.) / 8.).floor() * 8.;
            self.board.update(cx, |b, _| b.side = side);
        }

        div()
            .key_context("Onboarding")
            .track_focus(&self.focus)
            .on_action(cx.listener(|t, _: &Continue, window, cx| t.advance(window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(64.))
            .p(px(28.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(480.))
                    .min_h(px(480.))
                    .gap(px(22.))
                    .child(
                        row()
                            .child(logo(44.))
                            .child(div().flex_1())
                            .child(row().gap(px(6.)).children(dots)),
                    )
                    .child(
                        div()
                            .text_size(px(30.))
                            .line_height(px(38.))
                            .font_weight(FontWeight::BOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .line_height(px(23.))
                            .text_color(p.muted)
                            .child(text),
                    )
                    .child(body)
                    .child(div().flex_1())
                    .child(
                        row()
                            .gap(px(8.))
                            .children(back.map(|step| {
                                button("back", l.t("Zurück", "Back"))
                                    .kind(Kind::Ghost)
                                    .icon("arrow-left.svg")
                                    .on_click(
                                        cx.listener(move |t, _, window, cx| {
                                            t.goto(step, window, cx)
                                        }),
                                    )
                            }))
                            .child(div().flex_1())
                            .child(button("skip", skip).kind(Kind::Ghost).on_click(cx.listener(
                                |t, _, window, cx| match t.step {
                                    Step::Games => t.goto(Step::Review, window, cx),
                                    _ => {
                                        store(cx).update(cx, |s, cx| s.finish_onboarding(None, cx))
                                    }
                                },
                            )))
                            .child(
                                button("next", primary)
                                    .primary()
                                    .icon(image)
                                    .disabled(!self.ready(cx))
                                    .on_click(
                                        cx.listener(|t, _, window, cx| t.advance(window, cx)),
                                    ),
                            ),
                    ),
            )
            .when(preview, |d| d.child(self.board.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_shows_the_queen_sacrifice() {
        let game = parse_pgn(EXAMPLE).games.remove(0);
        assert_eq!(game.plies.len(), 33);
        assert_eq!(game.plies[HIGHLIGHT - 1].san, "Qb8+");
    }
}
