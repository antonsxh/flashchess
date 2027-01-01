//! flashchess-core: alles, was flashchess ohne Oberfläche kann.
//!
//! Partien (PGN/FEN), Stockfish über UCI, Partie-Review, Coach, Eröffnungen,
//! Aufgaben, Bibliothek und Export. Kein GPUI, damit alles testbar bleibt.

pub mod coach;
pub mod engine;
pub mod engine_install;
pub mod export;
pub mod game;
pub mod import;
pub mod lang;
pub mod library;
pub mod net;
pub mod openings;
pub mod play;
pub mod puzzles;
pub mod review;
pub mod settings;
pub mod stats;
pub mod tactics;

pub use shakmaty;
