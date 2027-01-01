//! Wiederverwendbare Bausteine der Oberfläche.

use flashchess_core::review::Class;
use gpui::{
    AnyView, App, ClickEvent, Div, ElementId, FontWeight, Hsla, SharedString, Stateful, Svg,
    Window, div, img, prelude::*, px, relative, svg, white,
};

use crate::theme::{Mark, class_color, class_mark, pal};

pub type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub fn icon(name: &'static str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(name)
        .size(px(size))
        .flex_none()
        .text_color(color)
}

pub fn logo(size: f32) -> impl IntoElement {
    img("logo.svg").size(px(size)).flex_none()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Normal,
    Ghost,
    Danger,
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    icon: Option<&'static str>,
    kind: Kind,
    selected: bool,
    disabled: bool,
    full: bool,
    compact: bool,
    tip: Option<SharedString>,
    click: Option<Click>,
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button {
        id: id.into(),
        label: label.into(),
        icon: None,
        kind: Kind::Normal,
        selected: false,
        disabled: false,
        full: false,
        compact: false,
        tip: None,
        click: None,
    }
}

pub fn icon_button(
    id: impl Into<ElementId>,
    icon: &'static str,
    tip: impl Into<SharedString>,
) -> Button {
    let mut b = button(id, "").icon(icon).kind(Kind::Ghost);
    b.tip = Some(tip.into());
    b
}

impl Button {
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }
    pub fn primary(self) -> Self {
        self.kind(Kind::Primary)
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn danger(self) -> Self {
        self.kind(Kind::Danger)
    }
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    pub fn full(mut self) -> Self {
        self.full = true;
        self
    }
    pub fn tip(mut self, text: impl Into<SharedString>) -> Self {
        self.tip = Some(text.into());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = pal(cx);
        let (bg, hover, fg) = match (self.kind, self.selected) {
            (Kind::Primary, _) => (p.accent, p.accent.opacity(0.88), p.on_accent),
            (Kind::Danger, _) => (p.bad, p.bad.opacity(0.88), p.on_accent),
            (_, true) => (p.accent.opacity(0.24), p.accent.opacity(0.3), p.text),
            (Kind::Normal, _) => (p.raised, p.hover, p.text),
            (Kind::Ghost, _) => (p.raised.opacity(0.0), p.hover, p.muted),
        };
        let only_icon = self.label.is_empty();
        let name = if only_icon {
            self.tip.clone()
        } else {
            Some(self.label.clone())
        };
        div()
            .id(self.id)
            .role(gpui::accesskit::Role::Button)
            .when_some(name, |d, n| d.aria_label(n))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .h(px(36.))
            .rounded(px(9.))
            .map(|d| {
                if only_icon {
                    d.w(px(36.))
                } else {
                    d.px(px(if self.compact { 9. } else { 14. }))
                }
            })
            .when(self.full, |d| d.w_full())
            .bg(bg)
            .text_color(fg)
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .when(self.disabled, |d| d.opacity(0.4))
            .when(!self.disabled, |d| {
                d.cursor_pointer().hover(move |s| s.bg(hover))
            })
            .when_some(self.icon, |d, i| d.child(icon(i, 17., fg)))
            .when(!only_icon, |d| d.child(self.label))
            .when_some(self.tip, |d, t| d.tooltip(tip(t)))
            .when_some(self.click.filter(|_| !self.disabled), |d, f| d.on_click(f))
    }
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        div()
            .mt(px(10.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(7.))
            .bg(p.raised)
            .border_1()
            .border_color(p.border)
            .text_color(p.text)
            .text_size(px(13.))
            .shadow_md()
            .child(self.0.clone())
    }
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

pub fn card(cx: &App) -> Div {
    let p = pal(cx);
    div()
        .flex()
        .flex_col()
        .p(px(18.))
        .gap(px(12.))
        .rounded(px(14.))
        .bg(p.panel)
        .border_1()
        .border_color(p.border)
}

pub fn h1(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(26.))
        .line_height(px(32.))
        .font_weight(FontWeight::BOLD)
        .child(text.into())
}

pub fn h2(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

pub fn muted(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(19.))
        .text_color(pal(cx).muted)
        .child(text.into())
}

pub fn row() -> Div {
    div().flex().items_center().gap(px(10.))
}

pub fn col() -> Div {
    div().flex().flex_col().gap(px(10.))
}

/// Kennzahl mit Beschriftung.
pub fn stat(value: impl Into<SharedString>, label: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(24.))
                .line_height(px(30.))
                .font_weight(FontWeight::BOLD)
                .child(value.into()),
        )
        .child(muted(label, cx))
}

/// Scrollbare Seite mit begrenzter Inhaltsbreite.
pub fn page(id: &'static str, content: Div) -> Stateful<Div> {
    div().id(id).size_full().overflow_y_scroll().child(
        div().w_full().flex().justify_center().child(
            content
                .flex()
                .flex_col()
                .gap(px(18.))
                .w_full()
                .max_w(px(1080.))
                .p(px(28.)),
        ),
    )
}

pub fn progress(fraction: f32, color: Hsla, cx: &App) -> Div {
    div()
        .h(px(8.))
        .w_full()
        .rounded_full()
        .bg(pal(cx).raised)
        .child(
            div()
                .h_full()
                .rounded_full()
                .bg(color)
                .w(relative(fraction.clamp(0., 1.))),
        )
}

pub fn badge(class: Class, size: f32) -> Div {
    let d = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .bg(class_color(class));
    match class_mark(class) {
        Mark::Text(t) => d
            .text_color(white())
            .text_size(px(size * 0.58))
            .line_height(px(size))
            .font_weight(FontWeight::BOLD)
            .child(t),
        Mark::Icon(i) => d.child(icon(i, size * 0.6, white())),
    }
}

pub fn toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    cx: &App,
    f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let p = pal(cx);
    let label = label.into();
    div()
        .id(id)
        .role(gpui::accesskit::Role::Switch)
        .aria_label(label.clone())
        .aria_toggled(if on {
            gpui::accesskit::Toggled::True
        } else {
            gpui::accesskit::Toggled::False
        })
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .py(px(4.))
        .cursor_pointer()
        .child(div().text_size(px(14.)).child(label))
        .child(
            div()
                .flex()
                .flex_none()
                .w(px(40.))
                .h(px(23.))
                .p(px(3.))
                .rounded_full()
                .bg(if on { p.accent } else { p.hover })
                .when(on, |d| d.justify_end())
                .child(div().size(px(17.)).rounded_full().bg(white())),
        )
        .on_click(f)
}
