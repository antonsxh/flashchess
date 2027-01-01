# Chessigma-Funktionen, lokal in Rust

Grundlage ist eine Recherche der öffentlichen Seiten und des ausgelieferten JavaScripts von
<https://www.chessigma.com> (Stand 1. Januar 2027). Die Adresse `chesssigma.com` mit drei „s“ gehört nicht dazu.

Chessigma rechnet Stockfish im Browser. Partien speichern und Coach-Texte laufen laut Bundle über eigene
Server-Schnittstellen; die Formeln für Genauigkeit, Zugklassen und Spielstärke sind im Bundle nicht zu finden.
flashchess setzt dafür öffentlich dokumentierte Modelle ein. Die Werte sind deshalb vergleichbar, aber nicht identisch.

## Umgesetzt

| Chessigma | flashchess | Technik |
| --- | --- | --- |
| Import per Chess.com-/Lichess-Name | ja, dazu Lichess-Links | öffentliche APIs über `ureq` (`core/import.rs`) |
| PGN einfügen oder hochladen; kein Sammelimport | auch viele Partien auf einmal, Ziehen und Ablegen | `pgn-reader`, `shakmaty` (`core/game.rs`) |
| Stockfish 17.1 als WebAssembly, ein Thread | Stockfish 19 nativ, mehrere Prozesse parallel | UCI über stdin/stdout (`core/engine.rs`) |
| Review mit Tiefe 14 | Tiefe 8–24, Standard 14 | `core/review.rs` |
| Zugklassen mit wählbaren Namen | elf Klassen, Namen „Klassisch“ und „Gewitter“ | Schwellen siehe unten |
| Genauigkeit, geschätzte Elo | ja, zusätzlich nach Partiephase | siehe unten |
| Verlaufsgraph, beste und schlechteste Züge | Graph mit Schlüsselmomenten, Bewertungsbalken, Pfeile | GPUI-`canvas` |
| Coach-Kommentare vom Server | regelbasiert, offline, deutsch und englisch | `core/coach.rs`, `core/tactics.rs` |
| Live-Engine, MultiPV bis 5, Drohungsmodus | ja | eigener Engine-Thread |
| Eröffnungserkennung, Eröffnungstrainer (5 Varianten frei) | 3.865 benannte Varianten, Explorer, Trainer ohne Limit | Lichess-Datensatz, Leitner-Kästen |
| Aufgaben, Motive, Tagesaufgabe, Serie | 4.901 Aufgaben, 17 Motive | Lichess-Datensatz (`core/puzzles.rs`) |
| Woodpecker (1 Satz frei) | beliebig viele Durchgänge | `core/puzzles.rs` |
| Blunder Training aus eigenen Partien | „Eigene Fehler“ und „Fehler wiederholen“ | Stellungen aus den Reviews |
| Bots (2 frei) | acht Stärken | `UCI_Elo`, darunter gewichtete Zufallswahl (`core/play.rs`) |
| Chess-DNA-Report | Statistikseite: Phasen, Fehlerquellen, Zeitnot, Chancenverwertung, Eröffnungen | `core/stats.rs` |
| Brett-Editor, Schachuhr, Elo-Rechner, bester Zug zu FEN | ja | `app/tools_view.rs`, Analysebrett |
| Themen, Töne | hell/dunkel, 5 Bretter, 3 Figurensätze, erzeugte Klänge | `rodio` |
| GIF-, Bild-, PGN-Export (bei Chessigma nicht gefunden) | ja | `resvg`, `image` |

## Bewusst nicht enthalten

Konten, Abos, Werbung, Shop, öffentliche Ranglisten und geteilte Links brauchen einen Server.
Noch offen und lokal machbar wären: Brain Games, Kurse, Endspiel- und Verwertungstrainer, Jahresrückblick,
FIDE-/USCF-Turnierrechner, Rundenturnier-Generator und weitere Sprachen.

## Formeln

**Gewinnwahrscheinlichkeit** (Lichess): `50 + 50 · (2 / (1 + e^(−0,00368208 · cp)) − 1)`. Matt zählt als 0 oder 100.

**Zugklassen** nach Verlust an Gewinnwahrscheinlichkeit, in Prozentpunkten (Schwellen nach dem „Expected Points“-Modell von Chess.com):

| Klasse | Bedingung |
| --- | --- |
| Theorie | Stellung im Eröffnungsbuch und Verlust unter 10; nach einem Fehler nicht mehr |
| Erzwungen | einziger legaler Zug |
| Brillant | Verlust ≤ 2, mindestens zwei Bauerneinheiten geopfert, danach ≥ 45 %, nicht ohnehin gewonnen |
| Großartig | bester Zug, zweitbester mindestens 10 schlechter, kein simples Zurückschlagen |
| Bester Zug | erste Wahl der Engine |
| Ausgezeichnet / Gut | ≤ 2 / ≤ 5 |
| Ungenauigkeit / Fehler / Patzer | ≤ 10 / ≤ 20 / darüber |
| Verpasst | Gegner hat gerade gepatzt oder ein Matt war möglich, und die Chance blieb liegen |

**Genauigkeit** (Lichess): je Zug `103,1668 · e^(−0,04354 · Verlust) − 3,1669 + 1`; die Partie ist das Mittel aus
volatilitätsgewichtetem und harmonischem Mittel.

**Spielstärke:** `3100 · e^(−0,01 · ACPL)`, bei bekannter Wertung zu dieser hingezogen. Eine einzelne Partie ergibt nur eine grobe Schätzung.

## Aufbau

- `crates/core` kennt keine Oberfläche und ist deshalb ohne Display testbar.
- Stockfish bleibt ein eigener Prozess. Es ist das einzige Programm im Paket, das nicht in Rust geschrieben ist.
  Gesucht wird in dieser Reihenfolge: eigene Wahl, `FLASHCHESS_STOCKFISH`, neben dem Programm, Datenordner, `PATH`.
- Daten liegen als JSON im üblichen Datenordner des Systems, eine Datei je Partie. `FLASHCHESS_DATA` verlegt ihn.
