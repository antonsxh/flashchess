//! Training: Lichess-Aufgaben (CC0), eigene Fehler, Woodpecker, Eröffnungen.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::LazyLock,
};

use serde::{Deserialize, Serialize};
use shakmaty::Color;

use crate::{
    game::{Game, fen_of},
    lang::Lang,
    review::Class,
};

const DATA: &str = include_str!("../data/puzzles.csv");

#[derive(Clone, Debug, PartialEq)]
pub struct Puzzle {
    pub id: String,
    pub fen: String,
    /// UCI-Züge; der erste gehört dem Gegner und führt zur Aufgabenstellung.
    /// Ausnahme: `prelude == false`, dann beginnt sofort die Lösung.
    pub moves: Vec<String>,
    pub prelude: bool,
    pub rating: u32,
    pub themes: Vec<Theme>,
}

macro_rules! themes {
    ($($id:ident $key:literal $de:literal $en:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum Theme { $($id),* }
        impl Theme {
            pub const ALL: &'static [Theme] = &[$(Theme::$id),*];
            /// Schlüssel im Lichess-Datensatz.
            pub fn key(self) -> &'static str { match self { $(Theme::$id => $key),* } }
            pub fn name(self, l: Lang) -> &'static str {
                match self { $(Theme::$id => l.t($de, $en)),* }
            }
            pub fn from_key(k: &str) -> Option<Theme> {
                match k { $($key => Some(Theme::$id),)* _ => None }
            }
        }
    };
}

themes! {
    Fork "fork" "Gabel" "Fork";
    Pin "pin" "Fesselung" "Pin";
    Skewer "skewer" "Spieß" "Skewer";
    Discovered "discoveredAttack" "Abzug" "Discovered attack";
    Deflection "deflection" "Ablenkung" "Deflection";
    Defender "capturingDefender" "Verteidiger schlagen" "Capture the defender";
    Sacrifice "sacrifice" "Opfer" "Sacrifice";
    Hanging "hangingPiece" "Hängende Figur" "Hanging piece";
    Mate1 "mateIn1" "Matt in 1" "Mate in 1";
    Mate2 "mateIn2" "Matt in 2" "Mate in 2";
    Mate3 "mateIn3" "Matt in 3" "Mate in 3";
    BackRank "backRankMate" "Grundreihenmatt" "Back-rank mate";
    Trapped "trappedPiece" "Gefangene Figur" "Trapped piece";
    Quiet "quietMove" "Stiller Zug" "Quiet move";
    Defensive "defensiveMove" "Verteidigung" "Defence";
    Promotion "promotion" "Umwandlung" "Promotion";
    Endgame "endgame" "Endspiel" "Endgame";
}

static PUZZLES: LazyLock<Vec<Puzzle>> =
    LazyLock::new(|| DATA.lines().filter_map(parse_line).collect());
static BY_ID: LazyLock<HashMap<&'static str, usize>> = LazyLock::new(|| {
    all()
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect()
});

/// Format: `id,fen,züge,wertung,themen` – siehe `cargo xtask puzzles`.
fn parse_line(line: &str) -> Option<Puzzle> {
    let mut c = line.split(',');
    let (id, fen, moves, rating, themes) = (c.next()?, c.next()?, c.next()?, c.next()?, c.next()?);
    Some(Puzzle {
        id: id.into(),
        fen: fen.into(),
        moves: moves.split(' ').map(str::to_owned).collect(),
        prelude: true,
        rating: rating.parse().ok()?,
        themes: themes.split(' ').filter_map(Theme::from_key).collect(),
    })
}

pub fn all() -> &'static [Puzzle] {
    &PUZZLES
}

pub fn by_id(id: &str) -> Option<&'static Puzzle> {
    BY_ID.get(id).map(|&i| &all()[i])
}

/// Für jeden Tag dieselbe Aufgabe, auf jedem Rechner.
pub fn daily(day: i64) -> &'static Puzzle {
    let pool: Vec<&Puzzle> = all()
        .iter()
        .filter(|p| (1300..1900).contains(&p.rating))
        .collect();
    let i = (day.unsigned_abs().wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20) as usize;
    pool[i % pool.len()]
}

/// Aufgaben aus Fehlern in analysierten Partien.
pub fn from_game(game: &Game, side: Option<Color>) -> Vec<Puzzle> {
    let Some(review) = &game.review else {
        return vec![];
    };
    let positions = game.positions();
    let mut out = Vec::new();
    for (i, m) in review.moves.iter().enumerate() {
        let Some(pos) = positions.get(i) else { break };
        let turn = shakmaty::Position::turn(pos);
        // Nur Stellungen mit einer klaren Lösung taugen als Aufgabe.
        if !m.class.is_serious() || m.gap < 8.0 || side.is_some_and(|s| s != turn) {
            continue;
        }
        let Some(best) = m.best.first() else { continue };
        let (fen, moves, prelude) = match i.checked_sub(1) {
            Some(j) => (
                fen_of(&positions[j]),
                vec![game.plies[j].uci.clone(), best.clone()],
                true,
            ),
            None => (fen_of(pos), vec![best.clone()], false),
        };
        out.push(Puzzle {
            id: format!("{}-{i}", game.id),
            fen,
            moves,
            prelude,
            rating: match m.class {
                Class::Blunder => 1200,
                _ => 1500,
            },
            themes: vec![],
        });
    }
    out
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cycle {
    pub correct: u32,
    pub total: u32,
    pub seconds: u32,
}

/// Woodpecker-Methode: denselben Satz immer wieder lösen, jedes Mal schneller.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Woodpecker {
    pub theme: Option<Theme>,
    pub ids: Vec<String>,
    pub index: usize,
    pub current: Cycle,
    pub history: Vec<Cycle>,
}

impl Woodpecker {
    pub fn new(theme: Option<Theme>, rating: u32, size: usize) -> Woodpecker {
        let mut pool: Vec<&Puzzle> = all()
            .iter()
            .filter(|p| theme.is_none_or(|t| p.themes.contains(&t)))
            .collect();
        pool.sort_by_key(|p| p.rating.abs_diff(rating));
        pool.truncate(size);
        // Leicht beginnen und steigern.
        pool.sort_by_key(|p| p.rating);
        let ids: Vec<String> = pool.iter().map(|p| p.id.clone()).collect();
        Woodpecker {
            theme,
            index: 0,
            current: Cycle {
                correct: 0,
                total: ids.len() as u32,
                seconds: 0,
            },
            ids,
            history: vec![],
        }
    }

    pub fn puzzle(&self) -> Option<&'static Puzzle> {
        by_id(self.ids.get(self.index)?)
    }

    /// `true`, wenn damit ein Durchgang abgeschlossen ist.
    pub fn record(&mut self, correct: bool, seconds: u32) -> bool {
        self.current.correct += u32::from(correct);
        self.current.seconds += seconds;
        self.index += 1;
        if self.index < self.ids.len() {
            return false;
        }
        let total = self.ids.len() as u32;
        self.history.push(std::mem::replace(
            &mut self.current,
            Cycle {
                correct: 0,
                total,
                seconds: 0,
            },
        ));
        self.index = 0;
        true
    }
}

/// Lernstand einer Eröffnungsvariante (Leitner-Kästen).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LineProgress {
    pub level: u8,
    pub due_day: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Training {
    pub rating: f64,
    pub history: Vec<u32>,
    pub solved: HashSet<String>,
    pub attempts: u32,
    pub correct: u32,
    pub streak: u32,
    pub last_day: i64,
    pub daily_done: i64,
    pub woodpecker: Option<Woodpecker>,
    /// Schlüssel: Zugfolge der Variante in UCI.
    pub lines: BTreeMap<String, LineProgress>,
}

impl Default for Training {
    fn default() -> Self {
        Training {
            rating: 1200.0,
            history: vec![],
            solved: HashSet::new(),
            attempts: 0,
            correct: 0,
            streak: 0,
            last_day: 0,
            daily_done: 0,
            woodpecker: None,
            lines: BTreeMap::new(),
        }
    }
}

pub fn today() -> i64 {
    let today = jiff::Zoned::now().date();
    i64::from(
        jiff::civil::date(1970, 1, 1)
            .until(today)
            .map_or(0, |s| s.get_days()),
    )
}

impl Training {
    /// Tagesserie: jeder Tag mit mindestens einer Übung zählt.
    pub fn touch(&mut self, day: i64) {
        if day == self.last_day {
            return;
        }
        self.streak = if day == self.last_day + 1 {
            self.streak + 1
        } else {
            1
        };
        self.last_day = day;
    }

    /// Serie inklusive heute; verfällt, wenn gestern nichts passiert ist.
    pub fn current_streak(&self, day: i64) -> u32 {
        if day - self.last_day <= 1 {
            self.streak
        } else {
            0
        }
    }

    /// Elo-Update; eigene Fehler zählen nicht in die Wertung.
    pub fn record(&mut self, p: &Puzzle, correct: bool, rated: bool, day: i64) {
        self.touch(day);
        self.attempts += 1;
        self.correct += u32::from(correct);
        if rated {
            let expected = 1.0 / (1.0 + 10_f64.powf((f64::from(p.rating) - self.rating) / 400.0));
            let k = if self.history.len() < 30 { 48.0 } else { 20.0 };
            self.rating = (self.rating + k * (f64::from(u8::from(correct)) - expected)).max(300.0);
            self.history.push(self.rating.round() as u32);
        }
        if correct {
            self.solved.insert(p.id.clone());
        }
    }

    /// Nächste ungelöste Aufgabe nahe der eigenen Wertung.
    pub fn next(&self, theme: Option<Theme>, random: f64) -> &'static Puzzle {
        let mut pool: Vec<&'static Puzzle> = all()
            .iter()
            .filter(|p| theme.is_none_or(|t| p.themes.contains(&t)))
            .collect();
        if pool.iter().any(|p| !self.solved.contains(&p.id)) {
            pool.retain(|p| !self.solved.contains(&p.id));
        }
        pool.sort_by_key(|p| p.rating.abs_diff(self.rating as u32));
        let near = pool.len().min(25);
        pool[((random * near as f64) as usize).min(near - 1)]
    }

    pub fn record_line(&mut self, key: &str, perfect: bool, day: i64) {
        const DAYS: [i64; 6] = [0, 1, 3, 7, 16, 35];
        self.touch(day);
        let p = self.lines.entry(key.to_owned()).or_default();
        p.level = if perfect { (p.level + 1).min(5) } else { 1 };
        p.due_day = day + DAYS[p.level as usize];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{parse_fen, parse_uci};
    use shakmaty::Position;

    #[test]
    fn every_bundled_puzzle_is_playable() {
        assert!(all().len() > 3000);
        for p in all() {
            let mut pos = parse_fen(&p.fen).unwrap_or_else(|e| panic!("{}: {e}", p.id));
            assert_eq!(p.moves.len() % 2, 0, "{}", p.id);
            for m in &p.moves {
                let m = parse_uci(&pos, m).unwrap_or_else(|e| panic!("{}: {e}", p.id));
                pos.play_unchecked(m);
            }
        }
        for t in Theme::ALL {
            let n = all().iter().filter(|p| p.themes.contains(t)).count();
            assert!(n >= 50, "{t:?} hat nur {n} Aufgaben");
        }
    }

    #[test]
    fn rating_moves_in_the_right_direction() {
        let mut t = Training::default();
        let p = t.next(None, 0.5);
        t.record(p, true, true, 100);
        assert!(t.rating > 1200.0);
        let up = t.rating;
        t.record(p, false, true, 100);
        assert!(t.rating < up);
        assert!(t.solved.contains(&p.id));
    }

    #[test]
    fn streak_counts_days_and_expires() {
        let mut t = Training::default();
        t.touch(10);
        t.touch(10);
        t.touch(11);
        assert_eq!(t.current_streak(12), 2);
        assert_eq!(t.current_streak(13), 0);
        t.touch(20);
        assert_eq!(t.streak, 1);
    }

    #[test]
    fn woodpecker_cycles() {
        let mut w = Woodpecker::new(Some(Theme::Fork), 1200, 3);
        assert!(w.puzzle().is_some());
        assert!(!w.record(true, 5));
        assert!(!w.record(false, 5));
        assert!(w.record(true, 5));
        assert_eq!(
            w.history,
            [Cycle {
                correct: 2,
                total: 3,
                seconds: 15
            }]
        );
        assert_eq!(w.index, 0);
    }
}
