//! Bilingual texts without translation files: both versions sit next to each
//! other in the code, so a translation can never be missing.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

static GERMAN: AtomicBool = AtomicBool::new(false);

/// Language of messages created by [`tr!`]. Errors arise deep in the core and
/// on worker threads, where the settings are out of reach.
pub fn set_current(lang: Lang) {
    GERMAN.store(lang == Lang::De, Ordering::Relaxed);
}

pub fn current() -> Lang {
    if GERMAN.load(Ordering::Relaxed) {
        Lang::De
    } else {
        Lang::En
    }
}

/// `format!` with a German and an English template, for error messages.
#[macro_export]
macro_rules! tr {
    ($de:literal, $en:literal $(,)?) => {
        match $crate::lang::current() {
            $crate::lang::Lang::De => format!($de),
            $crate::lang::Lang::En => format!($en),
        }
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    De,
    #[default]
    En,
}

impl Lang {
    /// German on a German system, English everywhere else.
    pub fn system() -> Lang {
        Lang::from_locale(&sys_locale::get_locale().unwrap_or_default())
    }

    fn from_locale(locale: &str) -> Lang {
        match locale.split(['-', '_', '.']).next() {
            Some(l) if l.eq_ignore_ascii_case("de") => Lang::De,
            _ => Lang::En,
        }
    }

    pub fn t<'a>(self, de: &'a str, en: &'a str) -> &'a str {
        match self {
            Lang::De => de,
            Lang::En => en,
        }
    }

    /// SAN with the piece letters of the language: `Nf3` → `Sf3`.
    pub fn san(self, san: &str) -> String {
        if self == Lang::En || san.starts_with('O') {
            return san.to_owned();
        }
        san.chars()
            .map(|c| match c {
                'Q' => 'D',
                'R' => 'T',
                'B' => 'L',
                'N' => 'S',
                c => c,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_german_locales_select_german() {
        for l in ["de", "de-DE", "de_AT.UTF-8", "DE-ch"] {
            assert_eq!(Lang::from_locale(l), Lang::De, "{l}");
        }
        for l in ["", "C", "en-US", "den-CA", "fr_FR"] {
            assert_eq!(Lang::from_locale(l), Lang::En, "{l}");
        }
    }
}
