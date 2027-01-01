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
    Flash,
    Forest,
    Walnut,
    Ocean,
    Slate,
}

impl BoardTheme {
    pub const ALL: [BoardTheme; 5] = [
        BoardTheme::Flash,
        BoardTheme::Forest,
        BoardTheme::Walnut,
        BoardTheme::Ocean,
        BoardTheme::Slate,
    ];

    /// (light square, dark square)
    pub fn colors(self) -> (u32, u32) {
        match self {
            BoardTheme::Flash => (0xe9e6f5, 0x7d72b8),
            BoardTheme::Forest => (0xecedd2, 0x6f9156),
            BoardTheme::Walnut => (0xeed9b6, 0xae8560),
            BoardTheme::Ocean => (0xdfe8ef, 0x6a90b0),
            BoardTheme::Slate => (0xd6d8dd, 0x767c88),
        }
    }

    pub fn name(self, l: Lang) -> &'static str {
        match self {
            BoardTheme::Flash => "Flash",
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub lang: Lang,
    pub dark: bool,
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

impl Default for Settings {
    fn default() -> Self {
        Settings {
            lang: Lang::system(),
            dark: true,
            board: BoardTheme::Flash,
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
    jiff::Zoned::now().strftime("%Y.%m.%d").to_string()
}

pub fn now_string() -> String {
    jiff::Zoned::now().strftime("%H:%M:%S").to_string()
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
