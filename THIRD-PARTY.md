# Third-party components

| Component | Use | Licence |
| --- | --- | --- |
| [Stockfish 19](https://github.com/official-stockfish/Stockfish) | Engine, separate process; unmodified official binary, source code under tag `sf_19` | GPL-3.0 |
| [GPUI 0.3.0](https://github.com/zed-industries/gpui) | User interface; `crates/app/src/input.rs` is derived from the example `input.rs` | Apache-2.0 |
| [shakmaty](https://crates.io/crates/shakmaty), [pgn-reader](https://crates.io/crates/pgn-reader) | Chess rules, PGN | GPL-3.0-or-later |
| [lichess-org/chess-openings](https://github.com/lichess-org/chess-openings) | Opening names | CC0-1.0 |
| [Lichess puzzles](https://database.lichess.org/#puzzles) | Selection in `crates/core/data/puzzles.csv` | CC0-1.0 |
| Pieces "cburnett" (Colin M. L. Burnett), "merida" (Armando Hernandez Marroquin) | `crates/core/assets/pieces` | GPL-2.0-or-later |
| Pieces ["chessnut"](https://github.com/LexLuengas/chessnut-pieces) (Alexis Luengas) | `crates/core/assets/pieces` | Apache-2.0 |
| [Inter](https://github.com/rsms/inter) | Font | OFL-1.1, see `crates/core/assets/fonts/Inter-LICENSE.txt` |
| [Lucide](https://lucide.dev) | Icons | ISC, see `crates/app/assets/lucide-LICENSE.txt` |

The app generates its move sounds itself. The logo and the move class symbols are original work.
All other Rust dependencies are listed with their versions in `Cargo.lock`.
