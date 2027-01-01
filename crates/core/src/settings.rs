//! Settings and storage locations.

use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::lang::Lang;
use crate::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoardTheme {
    /// "Flash" was the purple default of 0.1.0, saved even if nobody chose it.
    #[serde(alias = "Flash")]
    Walnut,
    Forest,
    Ocean,
    Slate,
    Violet,
}

impl BoardTheme {
    pub const ALL: [BoardTheme; 5] = [
        BoardTheme::Walnut,
        BoardTheme::Forest,
        BoardTheme::Ocean,
        BoardTheme::Slate,
        BoardTheme::Violet,
    ];

    /// (light square, dark square)
    pub fn colors(self) -> (u32, u32) {
        match self {
            BoardTheme::Violet => (0xe9e6f5, 0x7d72b8),
            BoardTheme::Forest => (0xecedd2, 0x6f9156),
            BoardTheme::Walnut => (0xeed9b6, 0xae8560),
            BoardTheme::Ocean => (0xdfe8ef, 0x6a90b0),
            BoardTheme::Slate => (0xd6d8dd, 0x767c88),
        }
    }

    pub fn name(self, l: Lang) -> &'static str {
        match self {
            BoardTheme::Violet => l.t("Violett", "Violet"),
            BoardTheme::Forest => l.t("Wald", "Forest"),
            BoardTheme::Walnut => l.t("Nussbaum", "Walnut"),
            BoardTheme::Ocean => l.t("Ozean", "Ocean"),
            BoardTheme::Slate => l.t("Schiefer", "Slate"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PieceSet {
    Cburnett,
    Merida,
    Chessnut,
}

impl PieceSet {
    pub const ALL: [PieceSet; 3] = [PieceSet::Cburnett, PieceSet::Merida, PieceSet::Chessnut];

    pub fn id(self) -> &'static str {
        match self {
            PieceSet::Cburnett => "cburnett",
            PieceSet::Merida => "merida",
            PieceSet::Chessnut => "chessnut",
        }
    }
}

/// Names of the move classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Naming {
    Classic,
    Storm,
}

/// Size of the window when it was last used, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Files written before the introduction existed belong to people who know
    /// their way around, so a missing value does not mean `false` here.
    #[serde(default = "yes")]
    pub onboarded: bool,
    pub lang: Lang,
    pub dark: bool,
    /// Keeps `dark` in line with the desktop.
    pub system_theme: bool,
    pub window: Option<WindowSize>,
    pub board: BoardTheme,
    pub pieces: PieceSet,
    pub naming: Naming,
    pub sound: bool,
    pub coordinates: bool,
    pub legal_dots: bool,
    pub show_arrows: bool,
    pub show_eval_bar: bool,
    pub chesscom_user: String,
    pub lichess_user: String,
    pub engine_path: Option<PathBuf>,
    pub review_depth: u32,
    pub review_workers: usize,
    pub live_depth: u32,
    pub live_lines: u32,
    pub live_threads: u32,
    pub hash_mb: u32,
}

/// Leaves the rest of the system some headroom.
fn default_workers() -> usize {
    let cores = thread::available_parallelism().map_or(2, |n| n.get());
    (cores * 3 / 4).clamp(1, 8)
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            onboarded: false,
            lang: Lang::system(),
            dark: true,
            system_theme: false,
            window: None,
            board: BoardTheme::Walnut,
            pieces: PieceSet::Cburnett,
            naming: Naming::Classic,
            sound: true,
            coordinates: true,
            legal_dots: true,
            show_arrows: true,
            show_eval_bar: true,
            chesscom_user: String::new(),
            lichess_user: String::new(),
            engine_path: None,
            review_depth: 14,
            review_workers: default_workers(),
            live_depth: 22,
            live_lines: 3,
            live_threads: (default_workers() as u32 / 2).clamp(1, 4),
            hash_mb: 64,
        }
    }
}

impl Settings {
    pub fn is_me(&self, name: &str) -> bool {
        let eq = |u: &str| !u.trim().is_empty() && u.trim().eq_ignore_ascii_case(name);
        eq(&self.chesscom_user) || eq(&self.lichess_user)
    }
}

/// `FLASHCHESS_DATA` allows portable installs and separate test data.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("FLASHCHESS_DATA") {
        return dir.into();
    }
    ProjectDirs::from("", "", "flashchess").map_or_else(
        || PathBuf::from("flashchess-data"),
        |d| d.data_dir().to_owned(),
    )
}

/// Today's date in PGN format.
pub fn today_string() -> String {
    jiff::ZonedDateTime::now().strftime("%Y.%m.%d").to_string()
}

pub fn now_string() -> String {
    jiff::ZonedDateTime::now().strftime("%H:%M:%S").to_string()
}

/// A missing file yields the default. An unreadable file is set aside instead
/// of being overwritten, so that no user data is lost.
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(bytes) = fs::read(path) else {
        return T::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        let _ = fs::rename(path, path.with_extension("broken.json"));
        T::default()
    })
}

/// Writes next to the file first, then swaps.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(value)?)
        .and_then(|()| fs::rename(&tmp, path))
        .with_context(|| {
            let path = path.display();
            tr!("{path} ist nicht beschreibbar", "{path} is not writable")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_purple_default_becomes_the_new_one() {
        let old: Settings = serde_json::from_str(r#"{"board":"Flash","sound":false}"#).unwrap();
        assert_eq!(old.board, BoardTheme::Walnut);
        assert!(!old.sound);
        assert!(old.onboarded);
        assert!(!Settings::default().onboarded);
        for t in BoardTheme::ALL {
            let text = serde_json::to_string(&t).unwrap();
            assert_eq!(serde_json::from_str::<BoardTheme>(&text).unwrap(), t);
        }
    }
}
