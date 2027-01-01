//! Eröffnungsnamen und Explorer aus dem eingebetteten Lichess-Datensatz (CC0).

use std::{collections::HashMap, sync::LazyLock};

use shakmaty::{Chess, EnPassantMode, Position, fen::Epd, san::SanPlus};

use crate::game::{parse_uci, uci_of};

const DATA: [&str; 5] = [
    include_str!("../data/openings/a.tsv"),
    include_str!("../data/openings/b.tsv"),
    include_str!("../data/openings/c.tsv"),
    include_str!("../data/openings/d.tsv"),
    include_str!("../data/openings/e.tsv"),
];

#[derive(Clone, Debug)]
pub struct Opening {
    pub eco: &'static str,
    pub name: &'static str,
    pub ucis: Vec<String>,
    pub sans: Vec<String>,
}

/// Ein Zug im Explorer.
#[derive(Clone, Debug)]
pub struct BookMove {
    pub uci: String,
    pub san: String,
    /// Anzahl der bekannten Varianten, die hier durchlaufen.
    pub lines: u32,
    pub name: Option<&'static str>,
}

pub struct Book {
    pub openings: Vec<Opening>,
    by_epd: HashMap<String, usize>,
    next: HashMap<String, Vec<BookMove>>,
}

static BOOK: LazyLock<Book> = LazyLock::new(Book::load);

pub fn book() -> &'static Book {
    &BOOK
}

fn epd(pos: &Chess) -> String {
    Epd::from_position(pos, EnPassantMode::Legal).to_string()
}

impl Book {
    fn load() -> Book {
        let mut openings = Vec::with_capacity(4000);
        let mut by_epd = HashMap::new();
        let mut next: HashMap<String, Vec<BookMove>> = HashMap::new();
        for line in DATA.iter().flat_map(|d| d.lines().skip(1)) {
            let mut cols = line.split('\t');
            let (Some(eco), Some(name), Some(pgn)) = (cols.next(), cols.next(), cols.next()) else {
                continue;
            };
            let mut pos = Chess::default();
            let (mut ucis, mut sans) = (Vec::new(), Vec::new());
            for token in pgn.split_whitespace().filter(|t| !t.ends_with('.')) {
                let Some(m) = token
                    .parse::<SanPlus>()
                    .ok()
                    .and_then(|s| s.san.to_move(&pos).ok())
                else {
                    break;
                };
                let (key, uci) = (epd(&pos), uci_of(m));
                let san = SanPlus::from_move_and_play_unchecked(&mut pos, m).to_string();
                let moves = next.entry(key).or_default();
                match moves.iter_mut().find(|b| b.uci == uci) {
                    Some(b) => b.lines += 1,
                    None => moves.push(BookMove {
                        uci: uci.clone(),
                        san: san.clone(),
                        lines: 1,
                        name: None,
                    }),
                }
                ucis.push(uci);
                sans.push(san);
            }
            by_epd.insert(epd(&pos), openings.len());
            openings.push(Opening {
                eco,
                name,
                ucis,
                sans,
            });
        }
        for moves in next.values_mut() {
            moves.sort_by(|a, b| b.lines.cmp(&a.lines).then(a.san.cmp(&b.san)));
        }
        Book {
            openings,
            by_epd,
            next,
        }
    }

    pub fn lookup(&self, pos: &Chess) -> Option<&Opening> {
        self.by_epd.get(&epd(pos)).map(|&i| &self.openings[i])
    }

    /// Theorie heißt: benannte Stellung oder Zwischenstation dorthin.
    pub fn contains(&self, pos: &Chess) -> bool {
        let key = epd(pos);
        self.by_epd.contains_key(&key) || self.next.contains_key(&key)
    }

    pub fn moves(&self, pos: &Chess) -> Vec<BookMove> {
        let mut moves = self.next.get(&epd(pos)).cloned().unwrap_or_default();
        for b in &mut moves {
            if let Ok(m) = parse_uci(pos, &b.uci) {
                let mut after = pos.clone();
                after.play_unchecked(m);
                b.name = self.lookup(&after).map(|o| o.name);
            }
        }
        moves
    }

    /// Letzte benannte Eröffnung entlang der Stellungen.
    pub fn name_game(&self, positions: &[Chess]) -> Option<&Opening> {
        positions.iter().take(40).rev().find_map(|p| self.lookup(p))
    }

    /// Verbreitete Eröffnungen zuerst: je Familie im Wechsel, große Familien
    /// voran, kurze Varianten vor langen.
    pub fn popular(&self, min_plies: usize) -> Vec<usize> {
        let family = crate::stats::family;
        let mut groups: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, o) in self.openings.iter().enumerate() {
            if o.ucis.len() >= min_plies {
                groups.entry(family(o.name)).or_default().push(i);
            }
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
        for (_, g) in &mut groups {
            g.sort_by_key(|&i| self.openings[i].ucis.len());
        }
        let longest = groups.first().map_or(0, |g| g.1.len());
        (0..longest)
            .flat_map(|n| groups.iter().filter_map(move |g| g.1.get(n).copied()))
            .collect()
    }

    pub fn search(&self, query: &str, min_plies: usize) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.openings
            .iter()
            .enumerate()
            .filter(|(_, o)| o.ucis.len() >= min_plies)
            .filter(|(_, o)| {
                let hay = format!("{} {}", o.eco, o.name).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .map(|(i, _)| i)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::parse_pgn;

    #[test]
    fn every_line_of_the_dataset_parses() {
        let rows: usize = DATA.iter().map(|d| d.lines().count() - 1).sum();
        assert_eq!(book().openings.len(), rows);
        for (o, line) in book()
            .openings
            .iter()
            .zip(DATA.iter().flat_map(|d| d.lines().skip(1)))
        {
            let moves = line
                .rsplit('\t')
                .next()
                .unwrap()
                .split_whitespace()
                .filter(|t| !t.ends_with('.'))
                .count();
            assert_eq!(o.sans.len(), moves, "{}", o.name);
        }
    }

    #[test]
    fn names_a_game_by_its_deepest_known_position() {
        let g = parse_pgn("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. h4 *")
            .games
            .remove(0);
        let o = book().name_game(&g.positions()).unwrap();
        assert!(o.name.starts_with("Ruy Lopez"), "{}", o.name);
        assert!(!book().moves(&Chess::default()).is_empty());
        let top = &book().openings[book().popular(5)[0]];
        assert!(top.name.starts_with("Sicilian Defense"), "{}", top.name);
    }
}
