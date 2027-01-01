# Fremde Bestandteile

| Bestandteil | Verwendung | Lizenz |
| --- | --- | --- |
| [Stockfish 19](https://github.com/official-stockfish/Stockfish) | Engine, eigener Prozess; unveränderte offizielle Programmdatei, Quellcode unter Tag `sf_19` | GPL-3.0 |
| [GPUI 0.3.0](https://github.com/zed-industries/gpui) | Oberfläche; `crates/app/src/input.rs` ist vom Beispiel `input.rs` abgeleitet | Apache-2.0 |
| [shakmaty](https://crates.io/crates/shakmaty), [pgn-reader](https://crates.io/crates/pgn-reader) | Schachregeln, PGN | GPL-3.0-or-later |
| [lichess-org/chess-openings](https://github.com/lichess-org/chess-openings) | Eröffnungsnamen | CC0-1.0 |
| [Lichess-Aufgaben](https://database.lichess.org/#puzzles) | Auswahl in `crates/core/data/puzzles.csv` | CC0-1.0 |
| Figuren „cburnett“ (Colin M. L. Burnett), „merida“ (Armando Hernandez Marroquin) | `crates/core/assets/pieces` | GPL-2.0-or-later |
| Figuren [„chessnut“](https://github.com/LexLuengas/chessnut-pieces) (Alexis Luengas) | `crates/core/assets/pieces` | Apache-2.0 |
| [Inter](https://github.com/rsms/inter) | Schrift | OFL-1.1, siehe `crates/core/assets/fonts/Inter-LICENSE.txt` |
| [Lucide](https://lucide.dev) | Symbole | ISC, siehe `crates/app/assets/lucide-LICENSE.txt` |

Die Zuggeräusche erzeugt die App selbst. Logo und Zugsymbole sind eigene Arbeit.
Alle weiteren Rust-Abhängigkeiten stehen mit Version in `Cargo.lock`.
