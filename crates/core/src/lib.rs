//! flashchess-core: everything flashchess can do without a user interface.
//!
//! Games (PGN/FEN), Stockfish over UCI, game review, coach, openings,
//! puzzles, library and export. No GPUI, so that everything stays testable.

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
