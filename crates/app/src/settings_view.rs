//! Settings.

use flashchess_core::{
    engine_install::VERSION,
    lang::Lang,
    review::Class,
    settings::{BoardTheme, Naming, PieceSet, Settings},
    shakmaty::{Color, Piece, Role},
};
use gpui::{
    App, Context, Div, PathPromptOptions, Window, WindowAppearance, div, img, prelude::*, px, rgb,
};

use crate::{
    board::piece_image_from,
    game_view::view_toggles,
    store::{Install, StoreEvent, lang, st, store},
    theme::{class_name, pal},
    ui::{Button, Kind, badge, button, card, col, h1, h2, icon, muted, page, progress, row},
};

pub struct SettingsView;

impl SettingsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&store(cx), |_, _, cx| cx.notify()).detach();
        SettingsView
    }
}

fn set(cx: &mut gpui::App, f: impl FnOnce(&mut Settings)) {
    store(cx).update(cx, |s, cx| s.change(cx, f));
}

fn choice(id: &'static str, label: &str, on: bool, f: fn(&mut Settings)) -> Button {
    button(id, label.to_owned())
        .kind(Kind::Ghost)
        .selected(on)
        .on_click(move |_, _, cx| set(cx, f))
}

pub fn language_and_theme(cx: &App) -> Div {
    let s = &st(cx).settings;
    let l = s.lang;
    let fixed = !s.system_theme;
    row()
        .gap(px(4.))
        .child(
            choice("dark", l.t("Dunkel", "Dark"), fixed && s.dark, |s| {
                (s.dark, s.system_theme) = (true, false);
            })
            .icon("moon.svg"),
        )
        .child(
            choice("light", l.t("Hell", "Light"), fixed && !s.dark, |s| {
                (s.dark, s.system_theme) = (false, false);
            })
            .icon("sun.svg"),
        )
        .child(
            button("system", "System")
                .kind(Kind::Ghost)
                .selected(s.system_theme)
                .tip(l.t("Wie der Desktop", "Same as the desktop"))
                .on_click(|_, window, cx| {
                    let dark = is_dark(window);
                    set(cx, |s| (s.dark, s.system_theme) = (dark, true));
                }),
        )
        .child(div().w(px(16.)))
        .child(choice("de", "Deutsch", l == Lang::De, |s| {
            s.lang = Lang::De
        }))
        .child(choice("en", "English", l == Lang::En, |s| {
            s.lang = Lang::En
        }))
}

fn is_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Adopts the theme of the desktop if the settings say so.
pub fn follow_system_theme(window: &Window, cx: &mut App) {
    let dark = is_dark(window);
    let s = &st(cx).settings;
    if s.system_theme && s.dark != dark {
        set(cx, |s| s.dark = dark);
    }
}

pub fn boards(cx: &App) -> Div {
    let (l, p) = (lang(cx), pal(cx));
    let current = st(cx).settings.board;
    let boards = BoardTheme::ALL.map(|t| {
        let (a, b) = t.colors();
        let on = current == t;
        div()
            .id(t.name(Lang::En))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .child(
                div()
                    .size(px(68.))
                    .rounded(px(10.))
                    .overflow_hidden()
                    .border_2()
                    .border_color(if on { p.flash } else { p.border })
                    .flex()
                    .flex_wrap()
                    .child(div().size(px(32.)).bg(rgb(a)))
                    .child(div().size(px(32.)).bg(rgb(b)))
                    .child(div().size(px(32.)).bg(rgb(b)))
                    .child(div().size(px(32.)).bg(rgb(a))),
            )
            .child(muted(t.name(l), cx))
            .on_click(move |_, _, cx| set(cx, |s| s.board = t))
    });
    div().flex().gap(px(16.)).children(boards)
}

/// Download button for Stockfish with its progress.
pub fn engine_install(cx: &App) -> Div {
    let (l, p) = (lang(cx), pal(cx));
    let install = &st(cx).install;
    col()
        .map(|d| match install {
            Install::Running(f) => d
                .child(progress(*f, p.accent, cx))
                .child(muted(format!("{:.0} %", f * 100.), cx)),
            Install::Failed(e) => {
                d.child(div().text_size(px(14.)).text_color(p.bad).child(e.clone()))
            }
            Install::Idle => d,
        })
        .child(
            row().child(
                button(
                    "install",
                    match l {
                        Lang::De => format!("{VERSION} laden"),
                        Lang::En => format!("Download {VERSION}"),
                    },
                )
                .primary()
                .icon("download.svg")
                .disabled(matches!(install, Install::Running(_)))
                .on_click(|_, _, cx| store(cx).update(cx, |s, cx| s.install_engine(cx))),
            ),
        )
}

/// Number with minus and plus.
fn stepper(
    id: &'static str,
    label: &str,
    value: u32,
    (min, max, step): (u32, u32, u32),
    cx: &Context<SettingsView>,
    f: fn(&mut Settings, u32),
) -> Div {
    let down = value.saturating_sub(step).max(min);
    let up = (value + step).min(max);
    row()
        .h(px(40.))
        .child(div().flex_1().text_size(px(14.)).child(label.to_owned()))
        .child(
            button((id, 0_usize), "−")
                .disabled(value <= min)
                .on_click(move |_, _, cx| set(cx, |s| f(s, down))),
        )
        .child(
            div()
                .w(px(46.))
                .flex()
                .justify_center()
                .text_size(px(15.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(value.to_string()),
        )
        .child(
            button((id, 1_usize), "+")
                .disabled(value >= max)
                .on_click(move |_, _, cx| set(cx, |s| f(s, up))),
        )
        .text_color(pal(cx).text)
}

impl SettingsView {
    fn engine(&self, cx: &Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        let s = st(cx);
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get()) as u32;
        let (color, text) = match &s.engine {
            Some(path) => (p.good, path.display().to_string()),
            None => (
                p.bad,
                l.t(
                    "Noch keine Engine gefunden. Einmal laden (rund 80 MB), danach läuft alles offline.",
                    "No engine found yet. Download it once (about 80 MB), then everything runs offline.",
                )
                .to_owned(),
            ),
        };
        let choose = cx.listener(|_, _, _, cx| {
            let paths = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            cx.spawn(async move |_, cx| {
                let result = paths.await;
                cx.update(|cx| {
                    store(cx).update(cx, |s, cx| match result {
                        Ok(Ok(Some(mut p))) => s.set_engine_path(p.pop(), cx),
                        Ok(Err(e)) => s.notify_user(format!("{e:#}"), true, cx),
                        _ => {}
                    });
                });
            })
            .detach();
        });
        card(cx)
            .child(
                row()
                    .child(icon("cpu.svg", 20., color))
                    .child(h2("Stockfish")),
            )
            .child(muted(text, cx))
            .when(s.engine.is_none(), |d| d.child(engine_install(cx)))
            .child(
                row()
                    .child(
                        button(
                            "choose",
                            l.t("Eigene Engine wählen", "Choose another engine"),
                        )
                        .icon("folder-open.svg")
                        .on_click(choose),
                    )
                    .when(s.settings.engine_path.is_some(), |d| {
                        d.child(
                            button("default", l.t("Standard verwenden", "Use default"))
                                .kind(Kind::Ghost)
                                .on_click(|_, _, cx| {
                                    store(cx).update(cx, |s, cx| s.set_engine_path(None, cx))
                                }),
                        )
                    }),
            )
            .child(div().h(px(1.)).bg(p.border))
            .child(stepper(
                "depth",
                l.t("Tiefe im Partie-Review", "Review depth"),
                s.settings.review_depth,
                (8, 24, 1),
                cx,
                |s, v| s.review_depth = v,
            ))
            .child(stepper(
                "workers",
                l.t(
                    "Parallele Engines im Review",
                    "Parallel engines for reviews",
                ),
                s.settings.review_workers as u32,
                (1, cores, 1),
                cx,
                |s, v| s.review_workers = v as usize,
            ))
            .child(stepper(
                "live",
                l.t(
                    "Maximale Tiefe auf dem Analysebrett",
                    "Maximum depth on the analysis board",
                ),
                s.settings.live_depth,
                (10, 60, 2),
                cx,
                |s, v| s.live_depth = v,
            ))
            .child(stepper(
                "lines",
                l.t(
                    "Varianten auf dem Analysebrett",
                    "Lines on the analysis board",
                ),
                s.settings.live_lines,
                (1, 5, 1),
                cx,
                |s, v| s.live_lines = v,
            ))
            .child(stepper(
                "threads",
                l.t(
                    "Threads auf dem Analysebrett",
                    "Threads on the analysis board",
                ),
                s.settings.live_threads,
                (1, cores, 1),
                cx,
                |s, v| s.live_threads = v,
            ))
            .child(stepper(
                "hash",
                l.t("Hashtabelle je Engine (MB)", "Hash per engine (MB)"),
                s.settings.hash_mb,
                (16, 1024, 16),
                cx,
                |s, v| s.hash_mb = v,
            ))
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = lang(cx);
        let p = pal(cx);
        let s = st(cx).settings.clone();
        let mut sets = vec![];
        for set_id in PieceSet::ALL {
            let on = s.pieces == set_id;
            let image = |role| {
                piece_image_from(
                    set_id,
                    Piece {
                        color: Color::White,
                        role,
                    },
                    46.,
                    window,
                    cx,
                )
            };
            let pair = [Role::Knight, Role::Queen].map(image);
            sets.push(
                div()
                    .id(set_id.id())
                    .flex()
                    .p(px(6.))
                    .rounded(px(10.))
                    .border_2()
                    .border_color(if on { p.flash } else { p.border })
                    .bg(rgb(s.board.colors().1))
                    .cursor_pointer()
                    .children(pair.map(|i| img(i).size(px(46.))))
                    .on_click(move |_, _, cx| set(cx, |s| s.pieces = set_id)),
            );
        }
        let preview = [
            Class::Brilliant,
            Class::Best,
            Class::Inaccuracy,
            Class::Blunder,
        ];

        page(
            "settings",
            div()
                .child(h1(l.t("Einstellungen", "Settings")))
                .child(self.engine(cx))
                .child(
                    card(cx)
                        .child(h2(l.t("Aussehen", "Appearance")))
                        .child(language_and_theme(cx))
                        .child(muted(l.t("Brett", "Board"), cx))
                        .child(boards(cx))
                        .child(muted(l.t("Figuren", "Pieces"), cx))
                        .child(div().flex().gap(px(16.)).children(sets)),
                )
                .child(
                    card(cx)
                        .child(h2(l.t("Bezeichnung der Züge", "Move labels")))
                        .child(
                            row()
                                .child(choice("classic", l.t("Klassisch", "Classic"), s.naming == Naming::Classic, |s| s.naming = Naming::Classic))
                                .child(choice("storm", l.t("Gewitter", "Storm"), s.naming == Naming::Storm, |s| s.naming = Naming::Storm)),
                        )
                        .child(div().flex().gap(px(18.)).children(preview.map(|c| {
                            row().gap(px(7.)).child(badge(c, 20.)).child(div().text_size(px(14.)).child(class_name(c, s.naming, l)))
                        }))),
                )
                .child(card(cx).child(h2(l.t("Anzeige und Ton", "Display and sound"))).child(view_toggles(cx)))
                .child(
                    card(cx)
                        .child(h2(l.t("Über flashchess", "About flashchess")))
                        .child(muted(
                            format!(
                                "Version {} · GPL-3.0-or-later · {}",
                                env!("CARGO_PKG_VERSION"),
                                l.t(
                                    "Nutzt Stockfish, GPUI sowie Eröffnungs- und Aufgabendaten von Lichess. Nicht verbunden mit Chess.com, Lichess oder Chessigma.",
                                    "Uses Stockfish, GPUI, and opening and puzzle data from Lichess. Not affiliated with Chess.com, Lichess or Chessigma.",
                                )
                            ),
                            cx,
                        ))
                        .child(
                            row().child(
                                button("intro", l.t("Einführung erneut zeigen", "Show introduction again"))
                                    .icon("rotate-ccw.svg")
                                    .on_click(|_, _, cx| {
                                        store(cx).update(cx, |_, cx| cx.emit(StoreEvent::ShowOnboarding))
                                    }),
                            ),
                        ),
                ),
        )
    }
}
