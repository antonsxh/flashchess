//! Colours and everything a move class shows to the outside.

use flashchess_core::{lang::Lang, review::Class, settings::Naming};
use gpui::{App, Global, Hsla, rgb};

/// Neutral greys, so that the only colours are the yellow of the logo's bolt
/// and the ones that carry meaning: move classes, right and wrong.
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Hsla,
    pub panel: Hsla,
    pub raised: Hsla,
    pub hover: Hsla,
    /// Chosen tab, page, option or move.
    pub selected: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    /// Fill of primary buttons, switches and bars; `on_accent` goes on top.
    pub accent: Hsla,
    pub on_accent: Hsla,
    /// The same yellow for text, icons and lines, readable on `panel`.
    pub flash: Hsla,
    pub good: Hsla,
    pub bad: Hsla,
}

impl Global for Palette {}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

impl Palette {
    pub fn new(dark: bool) -> Palette {
        if dark {
            Palette {
                bg: c(0x141415),
                panel: c(0x1d1d1f),
                raised: c(0x29292c),
                hover: c(0x333337),
                selected: c(0x3e3e43),
                border: c(0x313135),
                text: c(0xededee),
                muted: c(0xa3a3a9),
                accent: c(0xf5b82e),
                on_accent: c(0x1f1700),
                flash: c(0xf5b82e),
                good: c(0x7dbb42),
                bad: c(0xe5534b),
            }
        } else {
            Palette {
                bg: c(0xf4f4f3),
                panel: c(0xffffff),
                raised: c(0xededeb),
                hover: c(0xe3e3e0),
                selected: c(0xd6d6d2),
                border: c(0xdadad6),
                text: c(0x1c1c1e),
                muted: c(0x63636a),
                accent: c(0xf5b82e),
                on_accent: c(0x1f1700),
                flash: c(0x8a5a00),
                good: c(0x4b8a1b),
                bad: c(0xc4342c),
            }
        }
    }
}

pub fn pal(cx: &App) -> Palette {
    *cx.global::<Palette>()
}

pub enum Mark {
    Text(&'static str),
    Icon(&'static str),
}

/// Light and dark side of evaluation bar, graph and score labels. They stand for
/// White and Black and are therefore the same in both themes.
pub const WHITE_SIDE: u32 = 0xf2f2f0;
pub const BLACK_SIDE: u32 = 0x3b3b3e;
pub const ON_WHITE_SIDE: u32 = 0x262628;

pub fn class_color(class: Class) -> Hsla {
    c(match class {
        Class::Brilliant => 0x1fb5a5,
        Class::Great => 0x4c8ee0,
        Class::Best => 0x6fae34,
        Class::Excellent => 0x85b84c,
        Class::Good => 0x93a86e,
        Class::Book => 0xa98560,
        Class::Forced => 0x88888f,
        Class::Inaccuracy => 0xe9b52b,
        Class::Mistake => 0xee8533,
        Class::Miss => 0xe8655a,
        Class::Blunder => 0xcf2f28,
    })
}

/// [`class_color`] for text: darker on light backgrounds.
pub fn class_text(class: Class, cx: &App) -> Hsla {
    let mut color = class_color(class);
    if pal(cx).panel.l > 0.5 {
        color.l *= 0.68;
    }
    color
}

pub fn class_mark(class: Class) -> Mark {
    match class {
        Class::Brilliant => Mark::Text("!!"),
        Class::Great => Mark::Text("!"),
        Class::Best => Mark::Icon("star.svg"),
        Class::Excellent => Mark::Icon("thumbs-up.svg"),
        Class::Good => Mark::Icon("check.svg"),
        Class::Book => Mark::Icon("book-open.svg"),
        Class::Forced => Mark::Icon("arrow-right.svg"),
        Class::Inaccuracy => Mark::Text("?!"),
        Class::Mistake => Mark::Text("?"),
        Class::Miss => Mark::Icon("x.svg"),
        Class::Blunder => Mark::Text("??"),
    }
}

pub fn class_name(class: Class, naming: Naming, l: Lang) -> &'static str {
    match naming {
        Naming::Classic => match class {
            Class::Brilliant => l.t("Brillant", "Brilliant"),
            Class::Great => l.t("Großartig", "Great"),
            Class::Best => l.t("Bester Zug", "Best"),
            Class::Excellent => l.t("Ausgezeichnet", "Excellent"),
            Class::Good => l.t("Gut", "Good"),
            Class::Book => l.t("Theorie", "Book"),
            Class::Forced => l.t("Erzwungen", "Forced"),
            Class::Inaccuracy => l.t("Ungenauigkeit", "Inaccuracy"),
            Class::Mistake => l.t("Fehler", "Mistake"),
            Class::Miss => l.t("Verpasst", "Miss"),
            Class::Blunder => l.t("Patzer", "Blunder"),
        },
        Naming::Storm => match class {
            Class::Brilliant => l.t("Donnerschlag", "Thunderclap"),
            Class::Great => l.t("Geistesblitz", "Flash of genius"),
            Class::Best => l.t("Volltreffer", "Direct hit"),
            Class::Excellent => l.t("Sonnig", "Sunny"),
            Class::Good => l.t("Heiter", "Fair"),
            Class::Book => l.t("Nach Vorhersage", "As forecast"),
            Class::Forced => l.t("Windstill", "Dead calm"),
            Class::Inaccuracy => l.t("Bewölkt", "Cloudy"),
            Class::Mistake => l.t("Regen", "Rain"),
            Class::Miss => l.t("Blitz verpasst", "Missed the flash"),
            Class::Blunder => l.t("Kurzschluss", "Short circuit"),
        },
    }
}
