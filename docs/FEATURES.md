# Chessigma's features, locally in Rust

Based on research into the public pages and the shipped JavaScript of <https://www.chessigma.com>
(as of 1 January 2027). The address `chesssigma.com` with three "s" is unrelated.

Chessigma runs Stockfish in the browser. According to the bundle, saving games and coach texts use its own server
APIs; the formulas for accuracy, move classes and playing strength are not in the bundle. flashchess uses publicly
documented models instead, so the values are comparable but not identical.

## Implemented

| Chessigma | flashchess | Technology |
| --- | --- | --- |
| Import by Chess.com/Lichess name | yes, plus Lichess links | public APIs via `ureq` (`core/import.rs`) |
| Paste or upload PGN; no bulk import | many games at once, drag and drop | `pgn-reader`, `shakmaty` (`core/game.rs`) |
| Stockfish 17.1 as WebAssembly, one thread | Stockfish 19 native, several processes in parallel | UCI over stdin/stdout (`core/engine.rs`) |
| Review at depth 14 | depth 8–24, default 14 | `core/review.rs` |
| Move classes with selectable names | eleven classes, names "Classic" and "Storm" | thresholds see below |
| Accuracy, estimated Elo | yes, also per game phase | see below |
| Evaluation graph, best and worst moves | graph with key moments, a button to step through them, evaluation bar, arrows | GPUI `canvas` |
| Coach comments from the server | rule-based, offline, English and German | `core/coach.rs`, `core/tactics.rs` |
| Live engine, MultiPV up to 5, threat mode | yes | dedicated engine thread |
| Opening detection, opening trainer (5 lines free) | 3,865 named lines, explorer, trainer without limits | Lichess dataset, Leitner boxes |
| Puzzles, themes, daily puzzle, streak | 4,901 puzzles, 17 themes | Lichess dataset (`core/puzzles.rs`) |
| Woodpecker (1 set free) | any number of cycles | `core/puzzles.rs` |
| Blunder training from your own games | "My mistakes" and "Retry mistakes" | positions from the reviews |
| Bots (2 free) | eight strengths | `UCI_Elo`, below that weighted random choice (`core/play.rs`) |
| Chess DNA report | statistics page: phases, sources of mistakes, time trouble, conversion, openings | `core/stats.rs` |
| Board editor, chess clock, Elo calculator, best move for a FEN | yes | `app/tools_view.rs`, analysis board |
| Themes, sounds | light/dark, 5 boards, 3 piece sets, generated sounds | `rodio` |
| GIF, image and PGN export (not found on Chessigma) | yes | `resvg`, `image` |

## Deliberately left out

Accounts, subscriptions, ads, a shop, public leaderboards and shared links need a server.
Still open and possible locally: brain games, courses, endgame and conversion trainers, a yearly recap,
FIDE/USCF tournament calculators, a round-robin generator and more languages.

## Formulas

**Winning chances** (Lichess): `50 + 50 · (2 / (1 + e^(−0.00368208 · cp)) − 1)`. Mate counts as 0 or 100.

**Move classes** by winning chances lost, in percentage points (thresholds based on the Chess.com "Expected Points" model):

| Class | Condition |
| --- | --- |
| Book | position is in the opening book and the loss is below 10; no longer after a mistake |
| Forced | only legal move |
| Brilliant | loss ≤ 2, at least two pawns' worth sacrificed, ≥ 45 % afterwards, not already won anyway |
| Great | best move, second-best at least 10 worse, not a simple recapture |
| Best | the engine's first choice |
| Excellent / Good | ≤ 2 / ≤ 5 |
| Inaccuracy / Mistake / Blunder | ≤ 10 / ≤ 20 / above |
| Miss | the opponent just blundered or a mate was possible, and the chance was passed up |

**Key moments** are all brilliant and great moves plus every mistake, miss and blunder.

**Accuracy** (Lichess): per move `103.1668 · e^(−0.04354 · loss) − 3.1669 + 1`; the game is the average of the
volatility-weighted and the harmonic mean.

**Playing strength:** `3100 · e^(−0.01 · ACPL)`, pulled towards the player's rating if it is known. A single game only
gives a rough estimate.

## Structure

- `crates/core` knows nothing about the user interface and can therefore be tested without a display.
- Stockfish remains a separate process. It is the only program in the package not written in Rust.
  Search order: the user's choice, `FLASHCHESS_STOCKFISH`, next to the program, data folder, `PATH`.
- Data is stored as JSON in the system's usual data folder, one file per game. `FLASHCHESS_DATA` moves it.
