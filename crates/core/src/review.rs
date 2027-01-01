//! Game review: evaluate every position, classify moves, compute accuracy.
//!
//! The formulas are publicly documented and deliberately easy to follow here:
//! winning chances and accuracy follow <https://lichess.org/page/accuracy>, the
//! thresholds of the move classes follow the Chess.com "Expected Points" model.

use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
};

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, KnownOutcome, Outcome, Position, Role};

use crate::{
    engine::{Engine, Limit, PvLine, Score},
    game::{Game, parse_uci},
    openings::book,
    tactics::{sacrifice, see},
    tr,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Class {
    Brilliant,
    Great,
    Best,
    Excellent,
    Good,
    Book,
    Forced,
    Inaccuracy,
    Mistake,
    Miss,
    Blunder,
}

impl Class {
    pub const ALL: [Class; 11] = [
        Class::Brilliant,
        Class::Great,
        Class::Best,
        Class::Excellent,
        Class::Good,
        Class::Book,
        Class::Forced,
        Class::Inaccuracy,
        Class::Mistake,
        Class::Miss,
        Class::Blunder,
    ];

    pub fn nag(self) -> Option<&'static str> {
        match self {
            Class::Brilliant => Some("$3"),
            Class::Great => Some("$1"),
            Class::Inaccuracy => Some("$6"),
            Class::Mistake | Class::Miss => Some("$2"),
            Class::Blunder => Some("$4"),
            _ => None,
        }
    }

    pub fn is_error(self) -> bool {
        matches!(
            self,
            Class::Inaccuracy | Class::Mistake | Class::Miss | Class::Blunder
        )
    }

    /// Worth a "find the better move" exercise.
    pub fn is_serious(self) -> bool {
        matches!(self, Class::Mistake | Class::Miss | Class::Blunder)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveReview {
    pub class: Class,
    /// Evaluation after the move.
    pub eval: Score,
    /// Winning chances lost, in percentage points.
    pub loss: f64,
    pub accuracy: f64,
    /// Best line from the position before the move.
    pub best: Vec<String>,
    /// Gap to the second-best move in percentage points.
    pub gap: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Phase {
    Opening,
    Middlegame,
    Endgame,
}

impl Phase {
    pub const ALL: [Phase; 3] = [Phase::Opening, Phase::Middlegame, Phase::Endgame];
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SideReview {
    pub accuracy: f64,
    /// Average centipawn loss.
    pub acpl: f64,
    /// Estimated playing strength in this one game.
    pub elo: u32,
    /// Order as in [`Class::ALL`].
    pub counts: [u32; 11],
    /// Order as in [`Phase::ALL`]; `None` if the phase did not occur.
    pub phases: [Option<f64>; 3],
}

impl SideReview {
    pub fn count(&self, class: Class) -> u32 {
        self.counts[class as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub engine: String,
    pub depth: u32,
    pub start_eval: Score,
    pub moves: Vec<MoveReview>,
    pub white: SideReview,
    pub black: SideReview,
    pub eco: Option<String>,
    pub opening: Option<String>,
    /// Ply at which the middlegame or endgame starts.
    pub middlegame: Option<usize>,
    pub endgame: Option<usize>,
}

impl Review {
    pub fn side(&self, c: Color) -> &SideReview {
        c.fold_wb(&self.white, &self.black)
    }

    /// Evaluation of the position after `ply` plies.
    pub fn eval_at(&self, ply: usize) -> Score {
        match ply {
            0 => self.start_eval,
            n => self.moves.get(n - 1).map_or(self.start_eval, |m| m.eval),
        }
    }

    pub fn phase_of(&self, ply: usize) -> Phase {
        phase_of(self.middlegame, self.endgame, ply)
    }

    /// How much a move deserves a stop while replaying, `None` for ordinary ones.
    /// Mistakes always outrank great moves, whose weight is at most 25.
    fn highlight_weight(m: &MoveReview) -> Option<f64> {
        match m.class {
            Class::Brilliant => Some(60.0),
            Class::Great => Some(m.gap / 4.0),
            c if c.is_serious() => Some(30.0 + m.loss),
            _ => None,
        }
    }

    /// Every move worth a stop, in game order.
    pub fn highlights(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        (0..self.moves.len()).filter(|&i| Self::highlight_weight(&self.moves[i]).is_some())
    }

    /// Ply of the closest highlight after (or before) the position at `ply`.
    pub fn highlight_from(&self, ply: usize, forward: bool) -> Option<usize> {
        let mut plies = self.highlights().map(|i| i + 1);
        if forward {
            plies.find(|&p| p > ply)
        } else {
            plies.rfind(|&p| p < ply)
        }
    }

    /// The `max` most important highlights, in game order.
    pub fn key_moments(&self, max: usize) -> Vec<usize> {
        let mut v: Vec<(usize, f64)> = self
            .highlights()
            .filter_map(|i| Some((i, Self::highlight_weight(&self.moves[i])?)))
            .collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v.truncate(max);
        let mut v: Vec<_> = v.into_iter().map(|(i, _)| i).collect();
        v.sort_unstable();
        v
    }
}

fn phase_of(mid: Option<usize>, end: Option<usize>, ply: usize) -> Phase {
    if end.is_some_and(|e| ply >= e) {
        Phase::Endgame
    } else if mid.is_some_and(|m| ply >= m) {
        Phase::Middlegame
    } else {
        Phase::Opening
    }
}

#[derive(Clone, Debug)]
pub struct ReviewConfig {
    pub engine: PathBuf,
    pub depth: u32,
    /// Engine processes running in parallel with one thread each.
    pub workers: usize,
    pub hash_mb: u32,
}

/// The engine's result for one position.
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluated {
    pub score: Score,
    pub lines: Vec<PvLine>,
}

/// Evaluates all positions in parallel. `progress` receives (done, total).
pub fn evaluate(
    positions: &[Chess],
    cfg: &ReviewConfig,
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<(Vec<Evaluated>, String)> {
    // Contiguous blocks make better use of the engine's hash table.
    const BLOCK: usize = 4;
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let abort = AtomicBool::new(false);
    let slots: Mutex<Vec<Option<Evaluated>>> = Mutex::new(vec![None; positions.len()]);
    let state: Mutex<(String, Option<anyhow::Error>)> = Mutex::new((String::new(), None));
    let workers = cfg.workers.clamp(1, positions.len().div_ceil(BLOCK).max(1));

    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                let run = || -> Result<()> {
                    let mut engine = Engine::spawn(&cfg.engine, 1, cfg.hash_mb)?;
                    state.lock().unwrap().0.clone_from(&engine.name);
                    loop {
                        let start = next.fetch_add(BLOCK, Ordering::Relaxed);
                        for i in start..(start + BLOCK).min(positions.len()) {
                            if cancel.load(Ordering::Relaxed) || abort.load(Ordering::Relaxed) {
                                return Ok(());
                            }
                            let e = evaluate_one(&mut engine, &positions[i], cfg.depth, cancel)?;
                            slots.lock().unwrap()[i] = Some(e);
                            progress(done.fetch_add(1, Ordering::Relaxed) + 1, positions.len());
                        }
                        if start >= positions.len() {
                            return Ok(());
                        }
                    }
                };
                if let Err(e) = run() {
                    abort.store(true, Ordering::Relaxed);
                    state.lock().unwrap().1.get_or_insert(e);
                }
            });
        }
    });

    let (name, error) = state.into_inner().unwrap();
    if let Some(e) = error {
        return Err(e);
    }
    if cancel.load(Ordering::Relaxed) {
        bail!(tr!("Analyse abgebrochen", "Analysis cancelled"));
    }
    let evals: Option<Vec<_>> = slots.into_inner().unwrap().into_iter().collect();
    Ok((
        evals.ok_or_else(|| anyhow!(tr!("Analyse unvollständig", "Analysis incomplete")))?,
        name,
    ))
}

fn evaluate_one(
    engine: &mut Engine,
    pos: &Chess,
    depth: u32,
    cancel: &AtomicBool,
) -> Result<Evaluated> {
    if let Some(score) = terminal_score(pos) {
        return Ok(Evaluated {
            score,
            lines: vec![],
        });
    }
    let (a, _) = engine.analyse(pos, Limit::Depth(depth), 2, cancel)?;
    match a.lines.first() {
        Some(l) => Ok(Evaluated {
            score: l.score,
            lines: a.lines,
        }),
        None if cancel.load(Ordering::Relaxed) => Ok(Evaluated {
            score: Score::Cp(0),
            lines: vec![],
        }),
        None => bail!(tr!(
            "Engine lieferte keine Bewertung",
            "The engine returned no evaluation"
        )),
    }
}

fn terminal_score(pos: &Chess) -> Option<Score> {
    match pos.outcome() {
        Outcome::Known(KnownOutcome::Decisive { winner }) => Some(Score::Mated(winner.is_white())),
        Outcome::Known(KnownOutcome::Draw) => Some(Score::Cp(0)),
        Outcome::Unknown => None,
    }
}

pub fn review_game(
    game: &Game,
    cfg: &ReviewConfig,
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<Review> {
    let positions = game.positions();
    if positions.len() < 2 {
        bail!(tr!("Partie enthält keine Züge", "The game has no moves"));
    }
    let (evals, engine) = evaluate(&positions, cfg, cancel, progress)?;
    Ok(build_review(game, &positions, &evals, engine, cfg.depth))
}

/// Pure evaluation without an engine, so it can be tested with fixed values.
pub fn build_review(
    game: &Game,
    positions: &[Chess],
    evals: &[Evaluated],
    engine: String,
    depth: u32,
) -> Review {
    let (middlegame, endgame) = divide(positions);
    let mut moves: Vec<MoveReview> = Vec::with_capacity(positions.len() - 1);
    let mut in_book = game.start_fen.is_none();
    for i in 0..positions.len() - 1 {
        in_book = in_book && book().contains(&positions[i + 1]);
        let m = review_move(
            &positions[i],
            &game.plies[i].uci,
            &evals[i],
            evals[i + 1].score,
            in_book,
            moves.last(),
        );
        // Whoever leaves the book with a mistake does not return to it.
        in_book = in_book && matches!(m.class, Class::Book | Class::Forced);
        moves.push(m);
    }

    let start_turn = positions[0].turn();
    let side = |color: Color| {
        let own = |i: usize| {
            (if i % 2 == 0 {
                start_turn
            } else {
                start_turn.other()
            }) == color
        };
        let mut s = SideReview::default();
        let (mut cp_loss, mut n) = (0.0, 0);
        for (i, m) in moves.iter().enumerate().filter(|(i, _)| own(*i)) {
            s.counts[m.class as usize] += 1;
            let clamp = |s: Score| f64::from(s.cp().clamp(-1000, 1000));
            let drop = clamp(evals[i].score) - clamp(m.eval);
            cp_loss += color.fold_wb(drop, -drop).max(0.0);
            n += 1;
        }
        s.acpl = if n > 0 { cp_loss / f64::from(n) } else { 0.0 };
        s.accuracy = game_accuracy(evals, &moves, &own, &|_| true).unwrap_or(0.0);
        s.elo = if n > 0 {
            estimate_elo(s.acpl, game.elo(color))
        } else {
            0
        };
        for (slot, phase) in s.phases.iter_mut().zip(Phase::ALL) {
            *slot = game_accuracy(evals, &moves, &own, &|i| {
                phase_of(middlegame, endgame, i) == phase
            });
        }
        s
    };
    let named = if game.start_fen.is_none() {
        book().name_game(positions)
    } else {
        None
    };
    let (white, black) = (side(Color::White), side(Color::Black));
    Review {
        engine,
        depth,
        start_eval: evals[0].score,
        moves,
        white,
        black,
        eco: named.map(|o| o.eco.to_owned()),
        opening: named.map(|o| o.name.to_owned()),
        middlegame,
        endgame,
    }
}

fn review_move(
    before: &Chess,
    uci: &str,
    eval: &Evaluated,
    after: Score,
    in_book: bool,
    previous: Option<&MoveReview>,
) -> MoveReview {
    let us = before.turn();
    let win_before = eval.score.win_percent_for(us);
    let win_after = after.win_percent_for(us);
    let best = eval.lines.first();
    let is_best = best.is_some_and(|l| l.pv[0] == uci);
    let loss = if is_best {
        0.0
    } else {
        (win_before - win_after).max(0.0)
    };
    let gap = eval
        .lines
        .get(1)
        .map_or(0.0, |l| (win_before - l.score.win_percent_for(us)).max(0.0));

    let class = if before.legal_moves().len() == 1 {
        Class::Forced
    } else if in_book && loss < 10.0 {
        Class::Book
    } else {
        classify(
            before, uci, loss, gap, is_best, win_before, win_after, previous, eval,
        )
    };
    MoveReview {
        class,
        eval: after,
        loss,
        accuracy: move_accuracy(loss),
        best: best
            .map(|l| l.pv.iter().take(12).cloned().collect())
            .unwrap_or_default(),
        gap,
    }
}

#[allow(clippy::too_many_arguments)]
fn classify(
    before: &Chess,
    uci: &str,
    loss: f64,
    gap: f64,
    is_best: bool,
    win_before: f64,
    win_after: f64,
    previous: Option<&MoveReview>,
    eval: &Evaluated,
) -> Class {
    let us = before.turn();
    let second_win = win_before - gap;
    if let Ok(m) = parse_uci(before, uci) {
        // Brilliant: a sound sacrifice that does more than decorate a won position.
        if loss <= 2.0 && win_after >= 45.0 && second_win < 97.0 && sacrifice(before, m) >= 2 {
            return Class::Brilliant;
        }
        // Great: the only good move; simply winning material does not count.
        let wins_material_plainly = m.is_capture() && see(before.board(), m.to(), us) >= 1;
        let mates = after_is_mate(before, m);
        if is_best && gap >= 10.0 && win_after >= 30.0 && !wins_material_plainly && !mates {
            return Class::Great;
        }
    }
    if is_best {
        return Class::Best;
    }
    // Miss: the opponent blundered or there was a mate on the board, and the
    // chance was passed up without the own position collapsing.
    let opponent_erred = previous.is_some_and(|p| p.loss >= 10.0);
    let missed_mate = match eval.score {
        Score::Mate(n) => us.fold_wb(n, -n) > 0 && win_after < 95.0,
        _ => false,
    };
    if (loss >= 10.0 && opponent_erred && win_after >= 35.0) || (missed_mate && win_after >= 50.0) {
        return Class::Miss;
    }
    match loss {
        l if l <= 2.0 => Class::Excellent,
        l if l <= 5.0 => Class::Good,
        l if l <= 10.0 => Class::Inaccuracy,
        l if l <= 20.0 => Class::Mistake,
        _ => Class::Blunder,
    }
}

fn after_is_mate(before: &Chess, m: shakmaty::Move) -> bool {
    let mut after = before.clone();
    after.play_unchecked(m);
    after.is_checkmate()
}

/// Accuracy of a move from the winning chances it lost.
pub fn move_accuracy(loss: f64) -> f64 {
    if loss <= 0.0 {
        return 100.0;
    }
    (103.1668 * (-0.04354 * loss).exp() - 3.1669 + 1.0).clamp(0.0, 100.0)
}

/// Mean of the volatility-weighted and the harmonic mean (Lichess).
fn game_accuracy(
    evals: &[Evaluated],
    moves: &[MoveReview],
    own: &dyn Fn(usize) -> bool,
    include: &dyn Fn(usize) -> bool,
) -> Option<f64> {
    let wins: Vec<f64> = evals.iter().map(|e| e.score.win_percent()).collect();
    let window = (moves.len() / 10).clamp(2, 8);
    let (mut sum, mut weights, mut inverse, mut n) = (0.0, 0.0, 0.0, 0.0);
    for (i, m) in moves.iter().enumerate() {
        if !own(i) || !include(i) {
            continue;
        }
        let end = (i + 2).max(window).min(wins.len());
        let slice = &wins[end.saturating_sub(window)..end];
        let mean = slice.iter().sum::<f64>() / slice.len() as f64;
        let var = slice.iter().map(|w| (w - mean).powi(2)).sum::<f64>() / slice.len() as f64;
        let weight = var.sqrt().clamp(0.5, 12.0);
        sum += m.accuracy * weight;
        weights += weight;
        inverse += 1.0 / m.accuracy.max(1.0);
        n += 1.0;
    }
    (n > 0.0).then(|| (sum / weights + n / inverse) / 2.0)
}

/// Rough strength from the average loss. A single game says little, so a
/// known rating pulls the estimate towards itself.
pub fn estimate_elo(acpl: f64, rating: Option<u32>) -> u32 {
    let raw = 3100.0 * (-0.01 * acpl).exp();
    let elo = match rating {
        Some(r) => {
            let r = f64::from(r.clamp(100, 3100));
            let expected = -100.0 * (r / 3100.0).ln();
            let diff = acpl - expected;
            if diff > 0.0 {
                r * (-0.005 * diff).exp()
            } else {
                // Capped by the unweighted estimate.
                (r / (0.005 * diff).exp()).min(raw.max(r))
            }
        }
        None => raw,
    };
    (elo.clamp(100.0, 3200.0) / 10.0).round() as u32 * 10
}

/// Start of middlegame and endgame, modelled on the Lichess divider.
fn divide(positions: &[Chess]) -> (Option<usize>, Option<usize>) {
    let pieces = |p: &Chess| {
        let b = p.board();
        (b.occupied() & !b.by_role(Role::Pawn) & !b.by_role(Role::King)).count()
    };
    let sparse_backrank = |p: &Chess| {
        [Color::White, Color::Black].iter().any(|&c| {
            (p.board().by_color(c) & shakmaty::Bitboard::from_rank(c.backrank())).count() < 4
        })
    };
    let mid = positions
        .iter()
        .position(|p| pieces(p) <= 10 || sparse_backrank(p));
    let end = positions.iter().position(|p| pieces(p) <= 6);
    (mid.filter(|m| end.is_none_or(|e| *m < e)), end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::parse_pgn;

    fn ev(cp: i32, pvs: &[(&str, i32)]) -> Evaluated {
        Evaluated {
            score: Score::Cp(cp),
            lines: pvs
                .iter()
                .map(|(m, c)| PvLine {
                    score: Score::Cp(*c),
                    depth: 14,
                    pv: vec![(*m).to_owned()],
                })
                .collect(),
        }
    }

    #[test]
    fn classifies_from_fixed_evaluations() {
        let g = parse_pgn("1. e4 e5 2. Nf3 Nc6 3. Nxe5 Nxe5 4. d4 Ng6 *")
            .games
            .remove(0);
        let pos = g.positions();
        let evals = [
            ev(30, &[("e2e4", 30), ("d2d4", 28)]),
            ev(30, &[("e7e5", 30), ("c7c5", 31)]),
            ev(30, &[("g1f3", 30), ("b1c3", 15)]),
            ev(30, &[("b8c6", 30), ("g8f6", 35)]),
            ev(30, &[("f1b5", 30), ("f1c4", 20)]),
            ev(-250, &[("c6e5", -250), ("d8e7", 100)]),
            ev(-250, &[("d2d4", -250), ("b1c3", -270)]),
            ev(-250, &[("e5g6", -250), ("e5c6", -245)]),
            ev(-250, &[("f1c4", -250), ("b1c3", -255)]),
        ];
        let r = build_review(&g, &pos, &evals, "Test".into(), 14);
        let classes: Vec<_> = r.moves.iter().map(|m| m.class).collect();
        assert_eq!(classes[..4], [Class::Book; 4]);
        assert_eq!(classes[4], Class::Blunder);
        // Simply recapturing is "Best", not "Great".
        assert_eq!(classes[5], Class::Best);
        assert!(r.black.accuracy > r.white.accuracy);
        assert!(r.white.acpl > 50.0);
        assert!(r.black.elo > r.white.elo);
        assert_eq!(r.key_moments(5), vec![4]);
        assert_eq!(r.white.counts.iter().sum::<u32>(), 4);
    }

    #[test]
    fn ignoring_an_opponents_blunder_is_a_miss() {
        let g = parse_pgn("1. e4 e5 2. Qh5 Ke7 3. a3 *").games.remove(0);
        let pos = g.positions();
        let evals = [
            ev(30, &[("e2e4", 30)]),
            ev(30, &[("e7e5", 30)]),
            ev(30, &[("g1f3", 30)]),
            ev(-20, &[("b8c6", -20)]),
            Evaluated {
                score: Score::Mate(1),
                lines: vec![PvLine {
                    score: Score::Mate(1),
                    depth: 14,
                    pv: vec!["h5e5".into()],
                }],
            },
            ev(40, &[("g8f6", 40)]),
        ];
        let r = build_review(&g, &pos, &evals, "Test".into(), 14);
        assert_eq!(r.moves[3].class, Class::Blunder);
        assert_eq!(r.moves[4].class, Class::Miss);
    }

    #[test]
    fn highlights_can_be_stepped_through_and_favour_mistakes() {
        let g = parse_pgn("1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 *")
            .games
            .remove(0);
        let evals: Vec<_> = (0..7).map(|_| ev(30, &[("a2a3", 30)])).collect();
        let mut r = build_review(&g, &g.positions(), &evals, "Test".into(), 14);
        for (i, class, gap, loss) in [
            (0, Class::Best, 0.0, 0.0),
            (1, Class::Great, 100.0, 0.0),
            (2, Class::Inaccuracy, 0.0, 8.0),
            (3, Class::Mistake, 0.0, 11.0),
            (4, Class::Good, 0.0, 0.0),
            (5, Class::Brilliant, 0.0, 0.0),
        ] {
            r.moves[i].class = class;
            r.moves[i].gap = gap;
            r.moves[i].loss = loss;
        }
        assert_eq!(r.highlights().collect::<Vec<_>>(), [1, 3, 5]);
        assert_eq!(r.key_moments(2), [3, 5]);
        assert_eq!(r.highlight_from(0, true), Some(2));
        assert_eq!(r.highlight_from(2, true), Some(4));
        assert_eq!(r.highlight_from(6, true), None);
        assert_eq!(r.highlight_from(6, false), Some(4));
        assert_eq!(r.highlight_from(2, false), None);
    }

    #[test]
    fn accuracy_and_elo_are_monotonic() {
        assert_eq!(move_accuracy(0.0), 100.0);
        assert!(move_accuracy(5.0) > move_accuracy(10.0));
        assert!(estimate_elo(20.0, None) > estimate_elo(60.0, None));
        assert!(estimate_elo(20.0, Some(1200)) > 1200);
        assert!(estimate_elo(200.0, Some(1200)) < 1200);
    }

    #[test]
    fn phases_follow_the_material() {
        let start = Chess::default();
        let end = crate::game::parse_fen("4k3/5ppp/8/8/8/8/5PPP/4K2R w K - 0 1").unwrap();
        assert_eq!(divide(std::slice::from_ref(&start)), (None, None));
        assert_eq!(divide(&[start, end]), (None, Some(1)));
    }
}
