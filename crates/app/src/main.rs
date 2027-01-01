//! flashchess: understand your chess games, locally.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// Shortcut with the usual modifier: ⌘ on macOS, Ctrl elsewhere.
macro_rules! secondary {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

mod assets;
mod board;
mod game_view;
mod home;
mod input;
mod insights_view;
mod library_view;
mod onboarding;
mod play_view;
mod self_test;
mod settings_view;
mod sound;
mod store;
mod theme;
mod tools_view;
mod training_view;
mod ui;

use std::borrow::Cow;

use flashchess_core::{
    export::{FONT_BOLD, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD},
    settings::WindowSize,
};
use gpui::{
    App, Bounds, Context, CursorStyle, Decorations, Entity, Focusable, FontWeight, KeyBinding,
    MouseButton, QuitMode, ResizeEdge, TitlebarOptions, Window, WindowBounds, WindowOptions,
    actions, div, prelude::*, px, size,
};

use crate::{
    assets::Assets,
    game_view::GameView,
    home::Home,
    insights_view::InsightsView,
    library_view::LibraryView,
    onboarding::Onboarding,
    play_view::PlayView,
    settings_view::{SettingsView, follow_system_theme},
    store::{Page, StoreEvent, Toast, go, lang, st, store},
    theme::pal,
    tools_view::ToolsView,
    training_view::TrainingView,
    ui::{icon, icon_button, logo, progress},
};

actions!(
    flashchess,
    [
        Quit,
        ToggleShortcuts,
        CloseShortcuts,
        GoHome,
        GoLibrary,
        GoBoard,
        GoPlay,
        GoTraining,
        GoInsights,
        GoTools,
        GoSettings
    ]
);

struct Shell {
    page: Page,
    home: Entity<Home>,
    library: Entity<LibraryView>,
    game: Entity<GameView>,
    play: Entity<PlayView>,
    training: Entity<TrainingView>,
    insights: Entity<InsightsView>,
    tools: Entity<ToolsView>,
    settings: Entity<SettingsView>,
    onboarding: Entity<Onboarding>,
    /// Whether the introduction was visible at the last change of the store.
    introducing: bool,
    shortcuts: bool,
}

/// Narrow windows only keep the icons.
pub fn sidebar_width(window: &Window) -> f32 {
    if window.viewport_size().width < px(1180.) {
        68.
    } else {
        204.
    }
}

impl Shell {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Shell {
        cx.subscribe_in(&store(cx), window, |this, _, e, window, cx| match e {
            StoreEvent::ShowOnboarding => {
                store(cx).update(cx, |s, cx| s.change(cx, |s| s.onboarded = false));
                this.onboarding.update(cx, |v, cx| v.restart(window, cx));
            }
            StoreEvent::ToggleShortcuts => {
                this.shortcuts = !this.shortcuts;
                cx.notify();
            }
            StoreEvent::CloseShortcuts => {
                this.shortcuts = false;
                cx.notify();
            }
            // Imports normally lead to the games; here they lead to the next step.
            _ if !st(cx).settings.onboarded => {
                this.onboarding
                    .update(cx, |v, cx| v.games_loaded(window, cx));
            }
            StoreEvent::Navigate(p) => this.navigate(*p, window, cx),
            StoreEvent::OpenGame(g) => {
                let g = g.clone();
                this.game.update(cx, |v, cx| v.open(g, cx));
                this.navigate(Page::Board, window, cx);
            }
            StoreEvent::OpenFen(f) => {
                this.game.update(cx, |v, cx| v.open_fen(f, cx));
                this.navigate(Page::Board, window, cx);
            }
        })
        .detach();
        cx.observe(&store(cx), |this, _, cx| {
            let introducing = !st(cx).settings.onboarded;
            if this.introducing && !introducing {
                // Picks up the user name from the introduction.
                this.home = cx.new(Home::new);
            }
            this.introducing = introducing;
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |_, window, cx| follow_system_theme(window, cx))
            .detach();
        cx.observe_window_bounds(window, |_, window, cx| {
            let (bounds, maximized) = match window.window_bounds() {
                WindowBounds::Windowed(b) => (b, false),
                WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
            };
            let size = WindowSize {
                width: bounds.size.width.as_f32(),
                height: bounds.size.height.as_f32(),
                maximized,
            };
            store(cx).update(cx, |s, cx| s.remember_window(size, cx));
        })
        .detach();
        follow_system_theme(window, cx);
        let onboarding = cx.new(|cx| Onboarding::new(window, cx));
        let introducing = !st(cx).settings.onboarded;
        if introducing {
            let handle = onboarding.focus_handle(cx);
            window.focus(&handle, cx);
        }
        Shell {
            onboarding,
            introducing,
            shortcuts: false,
            page: Page::Home,
            home: cx.new(Home::new),
            library: cx.new(LibraryView::new),
            game: cx.new(GameView::new),
            play: cx.new(PlayView::new),
            training: cx.new(TrainingView::new),
            insights: cx.new(InsightsView::new),
            tools: cx.new(ToolsView::new),
            settings: cx.new(SettingsView::new),
        }
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.page, page);
        if page == Page::Board {
            self.game.update(cx, |v, cx| {
                if old == Page::Settings {
                    v.settings_changed(cx);
                } else {
                    v.resume(cx);
                }
            });
            let handle = self.game.focus_handle(cx);
            window.focus(&handle, cx);
        } else {
            self.game.update(cx, |v, _| v.pause());
        }
        let viewing = (page == Page::Board).then(|| self.game.read(cx).id().to_owned());
        store(cx).update(cx, |s, _| s.viewing = viewing);
        if page == Page::Training {
            self.training.update(cx, |v, cx| v.refresh(cx));
            let handle = self.training.focus_handle(cx);
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    fn sidebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let l = lang(cx);
        let width = sidebar_width(window);
        let wide = width > 100.;
        let items = [
            (Page::Home, "house.svg", l.t("Start", "Home")),
            (Page::Library, "library.svg", l.t("Partien", "Games")),
            (Page::Board, "search-check.svg", l.t("Analyse", "Analysis")),
            (Page::Play, "swords.svg", l.t("Spielen", "Play")),
            (Page::Training, "puzzle.svg", "Training"),
            (
                Page::Insights,
                "chart-column.svg",
                l.t("Statistik", "Insights"),
            ),
            (Page::Tools, "wrench.svg", l.t("Werkzeuge", "Tools")),
            (
                Page::Settings,
                "settings.svg",
                l.t("Einstellungen", "Settings"),
            ),
        ];
        let s = st(cx);
        let job =
            s.job.as_ref().map(|j| {
                let waiting = s.queue.len();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(10.))
                    .rounded(px(10.))
                    .bg(p.raised)
                    .when(wide, |d| {
                        d.child(div().text_size(px(12.)).text_color(p.muted).child(
                            if waiting > 0 {
                                format!("{} (+{waiting})", l.t("Analyse läuft", "Reviewing"))
                            } else {
                                l.t("Analyse läuft", "Reviewing").to_owned()
                            },
                        ))
                    })
                    .child(progress(j.done as f32 / j.total.max(1) as f32, p.flash, cx))
            });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width))
            .h_full()
            .p(px(12.))
            .gap(px(4.))
            .bg(p.panel)
            .border_r_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .pb(px(14.))
                    .pt(px(6.))
                    .when(!wide, |d| d.justify_center())
                    .child(logo(34.))
                    .when(wide, |d| {
                        d.child(
                            div()
                                .text_size(px(19.))
                                .font_weight(FontWeight::BOLD)
                                .child("flashchess"),
                        )
                    }),
            )
            .children(items.map(|(page, image, label)| {
                let on = self.page == page;
                div()
                    .id(label)
                    .role(gpui::accesskit::Role::Button)
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(42.))
                    .px(px(12.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .text_size(px(15.))
                    .text_color(if on { p.text } else { p.muted })
                    .when(on, |d| d.bg(p.raised).font_weight(FontWeight::SEMIBOLD))
                    .hover(move |s| s.bg(p.raised))
                    .when(!wide, |d| d.justify_center().px_0().tooltip(ui::tip(label)))
                    .child(icon(image, 20., if on { p.flash } else { p.muted }))
                    .when(wide, |d| d.child(label))
                    .on_click(move |_, _, cx| go(page, cx))
            }))
            .child(div().flex_1())
            .children(job)
            .child(
                div().flex().when(!wide, |d| d.justify_center()).child(
                    icon_button(
                        "shortcuts",
                        "keyboard.svg",
                        l.t("Tastenkürzel (F1)", "Keyboard shortcuts (F1)"),
                    )
                    .on_click(|_, _, cx| {
                        store(cx).update(cx, |_, cx| cx.emit(StoreEvent::ToggleShortcuts));
                    }),
                ),
            )
    }

    fn shortcut_sheet(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = pal(cx);
        let l = lang(cx);
        let modifier = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            l.t("Strg", "Ctrl")
        };
        let shift = l.t("Umschalt", "Shift");
        let groups = [
            (
                l.t("Review und Analyse", "Review and analysis"),
                vec![
                    (
                        "N".to_owned(),
                        l.t("Nächster Schlüsselmoment", "Next key moment"),
                    ),
                    (
                        format!("{shift} N"),
                        l.t("Vorheriger Schlüsselmoment", "Previous key moment"),
                    ),
                    (
                        l.t("← →, Mausrad", "← →, mouse wheel").to_owned(),
                        l.t("Zug zurück oder vor", "Step back or forward"),
                    ),
                    (
                        "↑ ↓".to_owned(),
                        l.t("Zum Anfang oder Ende", "To the start or end"),
                    ),
                    ("F".to_owned(), l.t("Brett drehen", "Flip the board")),
                    (
                        l.t("Leertaste", "Space").to_owned(),
                        l.t("Engine an oder aus", "Engine on or off"),
                    ),
                    (format!("{modifier} C"), l.t("FEN kopieren", "Copy FEN")),
                    (
                        l.t("Rechte Maustaste", "Right mouse button").to_owned(),
                        l.t("Pfeile zeichnen", "Draw arrows"),
                    ),
                ],
            ),
            (
                l.t("Überall", "Everywhere"),
                vec![
                    (
                        format!("{modifier} 1–8"),
                        l.t("Seite wechseln", "Switch page"),
                    ),
                    (
                        l.t("Eingabetaste", "Enter").to_owned(),
                        l.t("Nächste Aufgabe im Training", "Next puzzle in training"),
                    ),
                    ("F1".to_owned(), l.t("Diese Übersicht", "This overview")),
                    (format!("{modifier} Q"), l.t("Beenden", "Quit")),
                ],
            ),
        ];
        let sheet = ui::card(cx)
            .w(px(520.))
            .shadow_lg()
            .child(ui::h2(l.t("Tastenkürzel", "Keyboard shortcuts")))
            .children(groups.into_iter().map(|(title, keys)| {
                ui::col()
                    .gap(px(7.))
                    .child(ui::muted(title, cx))
                    .children(keys.into_iter().map(|(key, text)| {
                        ui::row()
                            .child(
                                div().w(px(190.)).flex_none().flex().child(
                                    div()
                                        .px(px(8.))
                                        .py(px(2.))
                                        .rounded(px(6.))
                                        .bg(p.raised)
                                        .border_1()
                                        .border_color(p.border)
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(key),
                                ),
                            )
                            .child(div().text_size(px(14.)).child(text))
                    }))
            }));
        div()
            .id("shortcut-sheet")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.5))
            .on_click(cx.listener(|t, _, _, cx| {
                t.shortcuts = false;
                cx.notify();
            }))
            .child(sheet)
    }

    /// Own title bar in case the desktop draws none (e.g. GNOME/Wayland).
    fn titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let l = lang(cx);
        div()
            .id("titlebar")
            .flex()
            .flex_none()
            .items_center()
            .h(px(40.))
            .pl(px(14.))
            .pr(px(4.))
            .bg(p.panel)
            .border_b_1()
            .border_color(p.border)
            .on_mouse_down(MouseButton::Left, |e, window, _| {
                if e.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            .child(
                div()
                    .flex_1()
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .child("flashchess"),
            )
            .child(
                div()
                    .flex()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        icon_button("min", "chevron-down.svg", l.t("Minimieren", "Minimise"))
                            .on_click(|_, w, _| w.minimize_window()),
                    )
                    .child(
                        icon_button("max", "maximize-2.svg", l.t("Maximieren", "Maximise"))
                            .on_click(|_, w, _| w.zoom_window()),
                    )
                    .child(
                        icon_button("close", "x.svg", l.t("Schließen", "Close"))
                            .on_click(|_, _, cx| cx.quit()),
                    ),
            )
    }
}

fn resize_edges(window: &Window) -> Vec<gpui::Div> {
    const T: f32 = 6.;
    let size = window.viewport_size();
    let (w, h) = (size.width.as_f32(), size.height.as_f32());
    let c = T * 2.;
    use CursorStyle as C;
    use ResizeEdge as E;
    [
        (E::Top, C::ResizeUpDown, c, 0., w - 2. * c, T),
        (E::Bottom, C::ResizeUpDown, c, h - T, w - 2. * c, T),
        (E::Left, C::ResizeLeftRight, 0., c, T, h - 2. * c),
        (E::Right, C::ResizeLeftRight, w - T, c, T, h - 2. * c),
        (E::TopLeft, C::ResizeUpLeftDownRight, 0., 0., c, c),
        (E::BottomRight, C::ResizeUpLeftDownRight, w - c, h - c, c, c),
        (E::TopRight, C::ResizeUpRightDownLeft, w - c, 0., c, c),
        (E::BottomLeft, C::ResizeUpRightDownLeft, 0., h - c, c, c),
    ]
    .map(|(edge, cursor, x, y, w, h)| {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
    })
    .into()
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let own_frame = matches!(window.window_decorations(), Decorations::Client { .. });
        let content = match self.page {
            Page::Home => self.home.clone().into_any_element(),
            Page::Library => self.library.clone().into_any_element(),
            Page::Board => self.game.clone().into_any_element(),
            Page::Play => self.play.clone().into_any_element(),
            Page::Training => self.training.clone().into_any_element(),
            Page::Insights => self.insights.clone().into_any_element(),
            Page::Tools => self.tools.clone().into_any_element(),
            Page::Settings => self.settings.clone().into_any_element(),
        };
        let onboarded = st(cx).settings.onboarded;
        let l = lang(cx);
        let toast = st(cx).toast.clone().map(|Toast { text, error, link }| {
            let color = if error { p.bad } else { p.good };
            div()
                .absolute()
                .bottom(px(24.))
                .left_0()
                .w_full()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("toast")
                        .cursor_pointer()
                        .on_click(|_, _, cx| store(cx).update(cx, |s, cx| s.dismiss_toast(cx)))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .max_w(px(640.))
                        .px(px(18.))
                        .py(px(12.))
                        .rounded(px(12.))
                        .bg(p.raised)
                        .border_1()
                        .border_color(color)
                        .shadow_lg()
                        .text_size(px(14.))
                        .child(icon(
                            if error { "circle-x.svg" } else { "check.svg" },
                            18.,
                            color,
                        ))
                        .child(div().min_w_0().child(text))
                        .when(link.is_some(), |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_color(p.flash)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(l.t("Ansehen", "View")),
                            )
                        }),
                )
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(p.bg)
            .text_color(p.text)
            .font_family("Inter")
            .when(own_frame, |d| d.child(self.titlebar(cx)))
            .child(div().flex().flex_1().min_h_0().map(|d| {
                if onboarded {
                    d.child(self.sidebar(window, cx))
                        .child(div().flex_1().min_w_0().h_full().child(content))
                } else {
                    d.child(self.onboarding.clone())
                }
            }))
            .children(toast)
            .children(self.shortcuts.then(|| self.shortcut_sheet(cx)))
            .when(own_frame && !window.is_maximized(), |d| {
                d.children(resize_edges(window))
            })
    }
}

fn main() {
    // More detail with RUST_LOG=info.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let self_test = std::env::args().nth(1).as_deref() == Some("--self-test");
    if self_test {
        self_test::watchdog();
    }
    let app = gpui_platform::application()
        .with_assets(Assets)
        .with_quit_mode(QuitMode::LastWindowClosed);
    app.run(move |cx: &mut App| {
        let fonts = [FONT_REGULAR, FONT_MEDIUM, FONT_SEMIBOLD, FONT_BOLD].map(Cow::Borrowed);
        if let Err(e) = cx.text_system().add_fonts(fonts.into()) {
            log::error!("Could not load the fonts: {e:#}");
        }
        input::bind_keys(cx);
        game_view::bind_keys(cx);
        tools_view::bind_keys(cx);
        onboarding::bind_keys(cx);
        training_view::bind_keys(cx);
        bind_global_keys(cx);
        store::init(cx);

        cx.open_window(
            WindowOptions {
                window_bounds: Some(window_bounds(cx)),
                window_min_size: Some(size(px(940.), px(640.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("flashchess".into()),
                    ..Default::default()
                }),
                app_id: Some("flashchess".into()),
                icon: window_icon(),
                ..Default::default()
            },
            move |window, cx| {
                // PGN files as arguments: "Open with flashchess".
                let files: Vec<_> = std::env::args_os().skip(1).map(Into::into).collect();
                if !files.is_empty() {
                    // Opened with a game: show it. Not saved, just for this start.
                    store(cx).update(cx, |s, _| s.settings.onboarded = true);
                }
                let shell = cx.new(|cx| Shell::new(window, cx));
                if self_test {
                    self_test::start(window, cx);
                } else if !files.is_empty() {
                    store(cx).update(cx, |s, cx| s.import_files(files, cx));
                }
                shell
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

fn bind_global_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(secondary!("q"), Quit, None),
        KeyBinding::new("f1", ToggleShortcuts, None),
        KeyBinding::new("escape", CloseShortcuts, None),
        KeyBinding::new(secondary!("1"), GoHome, None),
        KeyBinding::new(secondary!("2"), GoLibrary, None),
        KeyBinding::new(secondary!("3"), GoBoard, None),
        KeyBinding::new(secondary!("4"), GoPlay, None),
        KeyBinding::new(secondary!("5"), GoTraining, None),
        KeyBinding::new(secondary!("6"), GoInsights, None),
        KeyBinding::new(secondary!("7"), GoTools, None),
        KeyBinding::new(secondary!("8"), GoSettings, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &ToggleShortcuts, cx| {
        store(cx).update(cx, |_, cx| cx.emit(StoreEvent::ToggleShortcuts));
    });
    cx.on_action(|_: &CloseShortcuts, cx| {
        store(cx).update(cx, |_, cx| cx.emit(StoreEvent::CloseShortcuts));
    });
    // The introduction has no pages to switch between.
    let jump = |page: Page, cx: &mut App| {
        if st(cx).settings.onboarded {
            go(page, cx);
        }
    };
    cx.on_action(move |_: &GoHome, cx| jump(Page::Home, cx));
    cx.on_action(move |_: &GoLibrary, cx| jump(Page::Library, cx));
    cx.on_action(move |_: &GoBoard, cx| jump(Page::Board, cx));
    cx.on_action(move |_: &GoPlay, cx| jump(Page::Play, cx));
    cx.on_action(move |_: &GoTraining, cx| jump(Page::Training, cx));
    cx.on_action(move |_: &GoInsights, cx| jump(Page::Insights, cx));
    cx.on_action(move |_: &GoTools, cx| jump(Page::Tools, cx));
    cx.on_action(move |_: &GoSettings, cx| jump(Page::Settings, cx));
}

/// The size from last time, as far as it fits the screen.
fn window_bounds(cx: &App) -> WindowBounds {
    let last = st(cx).settings.window;
    let (mut w, mut h) = last.map_or((1360., 880.), |s| (s.width, s.height));
    if let Some(d) = cx.primary_display() {
        let screen = d.bounds().size;
        w = w.min(screen.width.as_f32());
        h = h.min(screen.height.as_f32());
    }
    let bounds = Bounds::centered(None, size(px(w.max(940.)), px(h.max(640.))), cx);
    if last.is_some_and(|s| s.maximized) {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

fn window_icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    let rgba = flashchess_core::export::svg_rgba(assets::LOGO, 128).ok()?;
    image::RgbaImage::from_raw(128, 128, rgba).map(Into::into)
}
