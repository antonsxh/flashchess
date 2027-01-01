//! Auswertung über alle analysierten Partien.

use std::{collections::HashMap, sync::Arc};

use shakmaty::Color;

use crate::{
    game::{Game, Source, Speed},
    review::{Class, Phase},
    settings::Settings,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    accuracy_sum: f64,
    reviewed: u32,
}

impl Tally {
    fn add(&mut self, outcome: Option<bool>, decided: bool, accuracy: Option<f64>) {
        match outcome {
            Some(true) => self.wins += 1,
            Some(false) => self.losses += 1,
            None if decided => self.draws += 1,
            None => {}
        }
        if let Some(a) = accuracy {
            self.accuracy_sum += a;
            self.reviewed += 1;
        }
    }

    pub fn games(&self) -> u32 {
        self.wins + self.draws + self.losses
    }

    /// Punkte in Prozent.
    pub fn score(&self) -> f64 {
        let n = self.games();
        if n == 0 {
            return 0.0;
        }
        (f64::from(self.wins) + f64::from(self.draws) / 2.0) / f64::from(n) * 100.0
    }

    pub fn accuracy(&self) -> Option<f64> {
        (self.reviewed > 0).then(|| self.accuracy_sum / f64::from(self.reviewed))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Insights {
    pub total: Tally,
    pub reviewed: u32,
    pub by_color: [Tally; 2],
    pub by_speed: Vec<(Speed, Tally)>,
    /// Häufigste Eröffnungsfamilien.
    pub openings: Vec<(String, Tally)>,
    pub phases: [Option<f64>; 3],
    /// Reihenfolge wie [`Class::ALL`].
    pub counts: [u32; 11],
    pub moves: u32,
    /// Ernste Fehler je Phase.
    pub errors_by_phase: [u32; 3],
    /// Partien mit klarer Gewinnstellung und wie viele davon gewonnen wurden.
    pub winning: u32,
    pub converted: u32,
    /// Partien mit klarer Verluststellung und wie viele gerettet wurden.
    pub losing: u32,
    pub saved: u32,
    /// Ernste Fehler mit weniger als 10 % der Bedenkzeit.
    pub errors_low_time: u32,
    pub errors_with_clock: u32,
    /// (Genauigkeit, geschätzte Stärke) in zeitlicher Reihenfolge.
    pub trend: Vec<(f64, u32)>,
}

/// Eigene Farbe; bei Bot-Partien steht der Mensch als „Du“/„You“ drin.
pub fn my_color(g: &Game, s: &Settings) -> Option<Color> {
    let me = |n: &str| s.is_me(n) || (g.source == Source::Bot && matches!(n, "Du" | "You"));
    if me(&g.white) {
        Some(Color::White)
    } else if me(&g.black) {
        Some(Color::Black)
    } else {
        None
    }
}

/// `Sicilian Defense: Najdorf` → `Sicilian Defense`
pub fn family(name: &str) -> &str {
    name.split([':', ',']).next().unwrap_or(name).trim()
}

pub fn insights(games: &[Arc<Game>], settings: &Settings) -> Insights {
    let mut out = Insights::default();
    let mut speeds: HashMap<Speed, Tally> = HashMap::new();
    let mut openings: HashMap<String, Tally> = HashMap::new();
    let mut phase_sum = [(0.0, 0_u32); 3];
    // `games` ist neueste zuerst; der Trend läuft andersherum.
    for g in games.iter().rev() {
        let Some(me) = my_color(g, settings) else {
            continue;
        };
        let won = g.winner().map(|w| w == me);
        let decided = g.result != "*";
        let accuracy = g.review.as_ref().map(|r| r.side(me).accuracy);
        out.total.add(won, decided, accuracy);
        out.by_color[me.is_black() as usize].add(won, decided, accuracy);
        speeds
            .entry(g.speed())
            .or_default()
            .add(won, decided, accuracy);
        let Some(r) = &g.review else { continue };
        out.reviewed += 1;
        if let Some(name) = &r.opening {
            openings
                .entry(family(name).to_owned())
                .or_default()
                .add(won, decided, accuracy);
        }
        let side = r.side(me);
        out.trend.push((side.accuracy, side.elo));
        for (sum, a) in out.counts.iter_mut().zip(side.counts) {
            *sum += a;
            out.moves += a;
        }
        for (acc, p) in phase_sum.iter_mut().zip(side.phases) {
            if let Some(p) = p {
                acc.0 += p;
                acc.1 += 1;
            }
        }
        let start = shakmaty::Position::turn(&g.start());
        let (mut best, mut worst): (f64, f64) = (0.0, 100.0);
        let initial = g.plies.iter().find_map(|p| p.clock).unwrap_or(0.0);
        for (i, m) in r.moves.iter().enumerate() {
            let w = m.eval.win_percent_for(me);
            best = best.max(w);
            worst = worst.min(w);
            let mover = if i % 2 == 0 { start } else { start.other() };
            if mover == me && m.class.is_serious() {
                out.errors_by_phase[r.phase_of(i) as usize] += 1;
                if let Some(c) = g.plies[i].clock.filter(|_| initial > 0.0) {
                    out.errors_with_clock += 1;
                    out.errors_low_time += u32::from(c < initial * 0.1);
                }
            }
        }
        if decided && best >= 85.0 {
            out.winning += 1;
            out.converted += u32::from(won == Some(true));
        }
        if decided && worst <= 15.0 {
            out.losing += 1;
            out.saved += u32::from(won != Some(false));
        }
    }
    for (slot, (sum, n)) in out.phases.iter_mut().zip(phase_sum) {
        *slot = (n > 0).then(|| sum / f64::from(n));
    }
    out.by_speed = speeds.into_iter().filter(|(_, t)| t.games() > 0).collect();
    out.by_speed.sort_by_key(|(s, _)| *s as u8);
    out.openings = openings.into_iter().collect();
    out.openings
        .sort_by(|a, b| b.1.games().cmp(&a.1.games()).then(a.0.cmp(&b.0)));
    out.openings.truncate(8);
    out
}

impl Insights {
    pub fn per_game(&self, class: Class) -> f64 {
        if self.reviewed == 0 {
            return 0.0;
        }
        f64::from(self.counts[class as usize]) / f64::from(self.reviewed)
    }

    /// Phase mit der niedrigsten Genauigkeit – dort lohnt Training am meisten.
    pub fn weakest_phase(&self) -> Option<Phase> {
        Phase::ALL
            .into_iter()
            .zip(self.phases)
            .filter_map(|(p, a)| Some((p, a?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(p, _)| p)
    }
}

/// Erwartete Punktzahl und Elo-Änderung für den Rechner.
pub fn elo_change(own: f64, opponent: f64, score: f64, k: f64) -> (f64, f64) {
    let expected = 1.0 / (1.0 + 10_f64.powf((opponent - own) / 400.0));
    (expected, k * (score - expected))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::parse_pgn;

    #[test]
    fn counts_only_my_games() {
        let pgn = "[White \"me\"]\n[Black \"x\"]\n[Result \"1-0\"]\n\n1. e4 1-0\n\n\
                   [White \"y\"]\n[Black \"ME\"]\n[Result \"1/2-1/2\"]\n\n1. d4 1/2-1/2\n\n\
                   [White \"y\"]\n[Black \"z\"]\n[Result \"1-0\"]\n\n1. c4 1-0\n";
        let games: Vec<_> = parse_pgn(pgn).games.into_iter().map(Arc::new).collect();
        let s = Settings {
            lichess_user: "me".into(),
            ..Settings::default()
        };
        let i = insights(&games, &s);
        assert_eq!((i.total.wins, i.total.draws, i.total.losses), (1, 1, 0));
        assert_eq!(i.total.score(), 75.0);
        assert_eq!(i.reviewed, 0);
    }

    #[test]
    fn elo_formula() {
        let (e, d) = elo_change(1500.0, 1500.0, 1.0, 20.0);
        assert_eq!((e, d), (0.5, 10.0));
    }
}
