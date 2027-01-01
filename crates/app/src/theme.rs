//! Colours and everything a move class shows to the outside.

use flashchess_core::{lang::Lang, review::Class, settings::Naming};
use gpui::{App, Global, Hsla, rgb};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Hsla,
    pub panel: Hsla,
    pub raised: Hsla,
    pub hover: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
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
                bg: c(0x131219),
                panel: c(0x1b1a24),
                raised: c(0x262432),
                hover: c(0x312e40),
                border: c(0x322f42),
                text: c(0xeceaf4),
                muted: c(0xa09cb3),
                accent: c(0x7455f2),
                on_accent: c(0xffffff),
                flash: c(0xffc531),
                good: c(0x7dbb42),
                bad: c(0xe5534b),
            }
        } else {
            Palette {
                bg: c(0xf3f1f8),
                panel: c(0xffffff),
                raised: c(0xeeebf6),
                hover: c(0xe3dff0),
                border: c(0xdcd7ea),
                text: c(0x1e1a30),
                muted: c(0x6a647f),
                accent: c(0x5f3fe0),
                on_accent: c(0xffffff),
                flash: c(0xb87900),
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

pub fn class_color(class: Class) -> Hsla {
    c(match class {
        Class::Brilliant => 0x1fb5a5,
        Class::Great => 0x4c8ee0,
        Class::Best => 0x6fae34,
        Class::Excellent => 0x85b84c,
        Class::Good => 0x93a86e,
        Class::Book => 0xa98560,
        Class::Forced => 0x858aa0,
        Class::Inaccuracy => 0xe9b52b,
        Class::Mistake => 0xee8533,
        Class::Miss => 0xe8655a,
        Class::Blunder => 0xcf2f28,
    })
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
