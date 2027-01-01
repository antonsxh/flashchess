//! Small tactical tools for classification and coach.

use shakmaty::{Board, Chess, Color, Move, Position, Role, Square};

pub fn value(role: Role) -> i32 {
    match role {
        Role::Pawn => 1,
        Role::Knight | Role::Bishop => 3,
        Role::Rook => 5,
        Role::Queen => 9,
        Role::King => 100,
    }
}

pub fn material(board: &Board, color: Color) -> i32 {
    let m = board.material_side(color);
    i32::from(m.pawn)
        + 3 * i32::from(m.knight + m.bishop)
        + 5 * i32::from(m.rook)
        + 9 * i32::from(m.queen)
}

/// Static exchange: what can `attacker` win at most by starting to capture
/// on `target`? Pins are not taken into account.
pub fn see(board: &Board, target: Square, attacker: Color) -> i32 {
    fn go(board: &mut Board, target: Square, side: Color, standing: i32) -> i32 {
        let attackers = board.attacks_to(target, side, board.occupied());
        let Some((from, piece)) = attackers
            .into_iter()
            .filter_map(|s| Some((s, board.piece_at(s)?)))
            .min_by_key(|(_, p)| value(p.role))
        else {
            return 0;
        };
        // The king may not capture on a defended square.
        if piece.role == Role::King {
            let mut occ = board.occupied();
            occ.discard(from);
            if (board.attacks_to(target, side.other(), occ)).any() {
                return 0;
            }
        }
        board.discard_piece_at(from);
        board.set_piece_at(target, piece);
        let reply = go(board, target, side.other(), value(piece.role));
        (standing - reply).max(0)
    }
    match board.piece_at(target) {
        Some(p) if p.color != attacker => go(&mut board.clone(), target, attacker, value(p.role)),
        _ => 0,
    }
}

/// Pieces of `color` (without pawns and king) the opponent can capture at a
/// profit; greatest loss first.
pub fn hanging(pos: &Chess, color: Color) -> Vec<(Square, Role, i32)> {
    let board = pos.board();
    let mut out: Vec<_> = board
        .by_color(color)
        .into_iter()
        .filter_map(|s| {
            let role = board.role_at(s)?;
            if matches!(role, Role::Pawn | Role::King) {
                return None;
            }
            let loss = see(board, s, color.other());
            (loss > 0).then_some((s, role, loss))
        })
        .collect();
    // With the opponent to move, only captures that are really legal count.
    if pos.turn() != color {
        let legal = pos.capture_moves();
        out.retain(|(s, _, _)| legal.iter().any(|m| m.to() == *s));
    }
    out.sort_by_key(|(_, _, loss)| -loss);
    out
}

/// Net material offered by the mover with `m` (0 = no sacrifice).
pub fn sacrifice(before: &Chess, m: Move) -> i32 {
    let us = before.turn();
    let mut after = before.clone();
    after.play_unchecked(m);
    let offered = hanging(&after, us).first().map_or(0, |h| h.2);
    let gained =
        m.capture().map_or(0, value) + m.promotion().map_or(0, |r| value(r) - value(Role::Pawn));
    (offered - gained).max(0)
}

/// Enemy pieces that the move seriously attacks at the same time.
pub fn fork_targets(before: &Chess, m: Move) -> Vec<(Square, Role)> {
    let us = before.turn();
    let mut after = before.clone();
    after.play_unchecked(m);
    let board = after.board();
    let Some(piece) = board.piece_at(m.to()) else {
        return vec![];
    };
    // A fork only counts if the forking piece is not simply hanging.
    if see(board, m.to(), us.other()) > 0 {
        return vec![];
    }
    let targets: Vec<_> = board
        .attacks_from(m.to())
        .into_iter()
        .filter_map(|s| Some((s, board.piece_at(s)?)))
        .filter(|(s, p)| {
            p.color != us
                && p.role != Role::Pawn
                && (p.role == Role::King
                    || value(p.role) > value(piece.role)
                    || board
                        .attacks_to(*s, us.other(), board.occupied())
                        .is_empty())
        })
        .map(|(s, p)| (s, p.role))
        .collect();
    if targets.len() >= 2 { targets } else { vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{parse_fen, parse_uci};

    #[test]
    fn exchange_evaluation() {
        // Undefended knight on e5, attacked by a rook.
        let p = parse_fen("4k3/8/8/4n3/8/8/8/4R1K1 w - - 0 1").unwrap();
        assert_eq!(see(p.board(), Square::E5, Color::White), 3);
        // Defended by a pawn: rook for knight is not worth it.
        let p = parse_fen("4k3/8/3p4/4n3/8/8/8/4R1K1 w - - 0 1").unwrap();
        assert_eq!(see(p.board(), Square::E5, Color::White), 0);
    }

    #[test]
    fn detects_fork_and_sacrifice() {
        let p = parse_fen("r3k3/8/8/1N6/8/8/8/4K3 w - - 0 1").unwrap();
        let m = parse_uci(&p, "b5c7").unwrap();
        assert_eq!(fork_targets(&p, m).len(), 2);
        // Bxh7+ sacrifices the bishop for a pawn.
        let p = parse_fen("5rk1/5ppp/8/8/8/3B4/5PPP/6K1 w - - 0 1").unwrap();
        assert_eq!(sacrifice(&p, parse_uci(&p, "d3h7").unwrap()), 2);
        assert_eq!(sacrifice(&p, parse_uci(&p, "d3e4").unwrap()), 0);
    }
}
