//! Zweisprachige Texte ohne Übersetzungsdateien: beide Fassungen stehen
//! nebeneinander im Code, eine fehlende Übersetzung ist so nicht möglich.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    De,
    En,
}

impl Lang {
    pub fn t<'a>(self, de: &'a str, en: &'a str) -> &'a str {
        match self {
            Lang::De => de,
            Lang::En => en,
        }
    }

    /// SAN mit den Figurenbuchstaben der Sprache: `Nf3` → `Sf3`.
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
