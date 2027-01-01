//! Coach: explains moves in words, derived from engine lines and tactics.
//! Runs entirely locally, without a language model.

use shakmaty::{Chess, Color, Position, Role, Square};

use crate::{
    engine::Score,
    game::{Game, line_to_san, numbered_line, parse_uci, san_of},
    lang::Lang,
    review::{Class, MoveReview},
    tactics::{fork_targets, hanging, see, value},
};

pub fn role_name(lang: Lang, role: Role) -> &'static str {
    match (lang, role) {
        (Lang::De, Role::Pawn) => "Bauer",
        (Lang::De, Role::Knight) => "Springer",
        (Lang::De, Role::Bishop) => "Läufer",
        (Lang::De, Role::Rook) => "Turm",
        (Lang::De, Role::Queen) => "Dame",
        (Lang::De, Role::King) => "König",
        (Lang::En, r) => r.name(),
    }
}

/// "den Springer" / "the knight"
fn object(lang: Lang, role: Role) -> String {
    match lang {
        Lang::De if role == Role::Queen => "die Dame".into(),
        // Weak declension: "Bauer" takes an ending, the others do not.
        Lang::De if role == Role::Pawn => "den Bauern".into(),
        Lang::De => format!("den {}", role_name(lang, role)),
        Lang::En => format!("the {}", role_name(lang, role)),
    }
}

fn targets(lang: Lang, t: &[(Square, Role)]) -> String {
    let parts: Vec<_> = t.iter().take(3).map(|(_, r)| object(lang, *r)).collect();
    match parts.split_last() {
        Some((last, rest)) if !rest.is_empty() => {
            format!("{} {} {last}", rest.join(", "), lang.t("und", "and"))
        }
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

fn headline(lang: Lang, class: Class, san: &str) -> String {
    let (de, en) = match class {
        Class::Brilliant => ("ist brillant!", "is brilliant!"),
        Class::Great => ("ist ein großartiger Zug.", "is a great move."),
        Class::Best => ("ist der beste Zug.", "is the best move."),
        Class::Excellent => ("ist ausgezeichnet.", "is excellent."),
        Class::Good => ("ist solide.", "is solid."),
        Class::Book => ("ist Theorie.", "is a book move."),
        Class::Forced => ("ist der einzige legale Zug.", "is the only legal move."),
        Class::Inaccuracy => ("ist ungenau.", "is an inaccuracy."),
        Class::Mistake => ("ist ein Fehler.", "is a mistake."),
        Class::Miss => ("lässt eine Chance liegen.", "misses a chance."),
        Class::Blunder => ("ist ein grober Patzer.", "is a blunder."),
    };
    format!("{san} {}", lang.t(de, en))
}

/// What a good move actually achieves.
fn idea(lang: Lang, pos: &Chess, uci: &str) -> Option<String> {
    let m = parse_uci(pos, uci).ok()?;
    let us = pos.turn();
    let mut after = pos.clone();
    after.play_unchecked(m);
    if after.is_checkmate() {
        return Some(lang.t("setzt matt", "delivers checkmate").into());
    }
    if let Some(r) = m.promotion() {
        return Some(match lang {
            Lang::De => format!("verwandelt den Bauern ({})", role_name(lang, r)),
            Lang::En => format!("promotes the pawn ({})", role_name(lang, r)),
        });
    }
    let fork = fork_targets(pos, m);
    if !fork.is_empty() {
        return Some(match lang {
            Lang::De => format!("greift gleichzeitig {} an", targets(lang, &fork)),
            Lang::En => format!("attacks {} at once", targets(lang, &fork)),
        });
    }
    if let Some(captured) = m.capture()
        && see(pos.board(), m.to(), us) > 0
    {
        return Some(match lang {
            Lang::De => format!("gewinnt {} auf {}", object(lang, captured), m.to()),
            Lang::En => format!("wins {} on {}", object(lang, captured), m.to()),
        });
    }
    // Does the move save a piece that was hanging?
    let hung = threatened(pos, us);
    if let Some((sq, role)) = hung.first()
        && !threatened_after(&after, us).iter().any(|(_, r)| r == role)
    {
        return Some(match lang {
            Lang::De => format!("rettet {} auf {sq}", object(lang, *role)),
            Lang::En => format!("saves {} on {sq}", object(lang, *role)),
        });
    }
    let threat = hanging(&after, us.other());
    if let Some((sq, role, _)) = threat.first() {
        return Some(match lang {
            Lang::De => format!("droht, {} auf {sq} zu schlagen", object(lang, *role)),
            Lang::En => format!("threatens to take {} on {sq}", object(lang, *role)),
        });
    }
    if m.is_castle() {
        return Some(
            lang.t(
                "bringt den König in Sicherheit",
                "brings the king to safety",
            )
            .into(),
        );
    }
    if after.is_check() {
        return Some(
            lang.t(
                "gibt Schach und behält die Initiative",
                "gives check and keeps the initiative",
            )
            .into(),
        );
    }
    let minor = matches!(m.role(), Role::Knight | Role::Bishop);
    if minor && m.from().is_some_and(|s| s.rank() == us.backrank()) {
        return Some(lang.t("entwickelt eine Figur", "develops a piece").into());
    }
    None
}

/// Hanging pieces of the side to move (the opponent is only threatening yet).
fn threatened(pos: &Chess, us: Color) -> Vec<(Square, Role)> {
    hanging(pos, us)
        .into_iter()
        .map(|(s, r, _)| (s, r))
        .collect()
}

fn threatened_after(pos: &Chess, us: Color) -> Vec<(Square, Role)> {
    threatened(pos, us)
}

/// Names the colour instead of "you": the opponent's moves are explained too.
fn outlook(lang: Lang, score: Score) -> String {
    let white = score.win_percent();
    let (side, w) = if white >= 50.0 {
        (lang.t("Weiß", "White"), white)
    } else {
        (lang.t("Schwarz", "Black"), 100.0 - white)
    };
    let (de, en) = match w {
        w if w >= 90.0 => ("steht auf Gewinn.", "is winning."),
        w if w >= 75.0 => ("steht klar besser.", "is clearly better."),
        w if w >= 60.0 => ("steht etwas besser.", "is slightly better."),
        _ => {
            return lang
                .t(
                    "Die Stellung ist ausgeglichen.",
                    "The position is balanced.",
                )
                .into();
        }
    };
    format!("{side} {}", lang.t(de, en))
}

/// Explains a played move. `reply` is the best line in response.
pub fn explain(lang: Lang, before: &Chess, uci: &str, r: &MoveReview, reply: &[String]) -> String {
    let Ok(m) = parse_uci(before, uci) else {
        return String::new();
    };
    let us = before.turn();
    let san = lang.san(&san_of(before, m));
    let mut after = before.clone();
    after.play_unchecked(m);
    let mut out = vec![headline(lang, r.class, &san)];

    if r.class.is_error() {
        // 1. What goes wrong?
        let mated = match r.eval {
            Score::Mate(n) => us.fold_wb(n, -n) < 0,
            _ => false,
        };
        let reply_san = line_to_san(&after, reply, 1).first().map(|s| lang.san(s));
        let hung = hanging(&after, us);
        if mated {
            let n = match r.eval {
                Score::Mate(n) => n.unsigned_abs(),
                _ => 0,
            };
            out.push(match lang {
                Lang::De => format!("Der Gegner hat jetzt ein Matt in {n}."),
                Lang::En => format!("Your opponent now has mate in {n}."),
            });
        } else if r.class != Class::Inaccuracy
            && let Some((sq, role, _)) = hung.first().filter(|h| h.2 >= 2)
            && reply
                .first()
                .and_then(|u| parse_uci(&after, u).ok())
                .is_some_and(|m| m.to() == *sq)
        {
            out.push(match lang {
                Lang::De => format!("Er lässt {} auf {sq} hängen.", object(lang, *role)),
                Lang::En => format!("It leaves {} on {sq} hanging.", object(lang, *role)),
            });
        } else if let Some(what) = reply.first().and_then(|u| idea(lang, &after, u))
            && let Some(s) = &reply_san
        {
            out.push(match lang {
                Lang::De => format!("Der Gegner antwortet mit {s} und {what}."),
                Lang::En => format!("Your opponent replies {s} and {what}."),
            });
        } else if let Some(s) = &reply_san {
            out.push(match lang {
                Lang::De => format!("Nach {s} wird es unangenehm."),
                Lang::En => format!("After {s} things get uncomfortable."),
            });
        }
        // 2. What was better?
        if let Some(best) = r.best.first().and_then(|u| parse_uci(before, u).ok()) {
            let best_san = lang.san(&san_of(before, best));
            out.push(match (lang, idea(lang, before, &r.best[0])) {
                (Lang::De, Some(i)) => format!("Besser war {best_san}: Der Zug {i}."),
                (Lang::En, Some(i)) => format!("Better was {best_san}, which {i}."),
                (Lang::De, None) => format!("Besser war {best_san}."),
                (Lang::En, None) => format!("Better was {best_san}."),
            });
        }
    } else {
        match r.class {
            Class::Brilliant => out.push(
                lang.t(
                    "Du gibst Material und bekommst mehr dafür zurück.",
                    "You give up material and get more in return.",
                )
                .into(),
            ),
            Class::Great => out.push(
                lang.t(
                    "Jeder andere Zug wäre deutlich schwächer gewesen.",
                    "Every other move would have been clearly weaker.",
                )
                .into(),
            ),
            _ => {}
        }
        if r.class != Class::Forced
            && let Some(i) = idea(lang, before, uci)
        {
            out.push(match lang {
                Lang::De => format!("Der Zug {i}."),
                Lang::En => format!("It {i}."),
            });
        }
        if matches!(r.class, Class::Excellent | Class::Good)
            && let Some(best) = r.best.first().and_then(|u| parse_uci(before, u).ok())
        {
            let s = lang.san(&san_of(before, best));
            out.push(match lang {
                Lang::De => format!("Noch etwas genauer: {s}."),
                Lang::En => format!("Slightly more precise: {s}."),
            });
        }
    }
    if !matches!(r.class, Class::Book | Class::Forced) && !matches!(r.eval, Score::Mated(_)) {
        out.push(outlook(lang, r.eval));
    }
    out.join(" ")
}

/// The whole game in two or three sentences: how it went, the best moment and
/// what cost the most. `me` is the reader's colour, if it is known.
pub fn summary(lang: Lang, game: &Game, positions: &[Chess], me: Option<Color>) -> Option<String> {
    let r = game.review.as_ref()?;
    let name = |i: usize| {
        let san = lang.san(&game.plies[i].san);
        numbered_line(&positions[i], std::slice::from_ref(&san))
    };
    let by = |i: &usize| me.is_none_or(|me| positions[*i].turn() == me);
    let moves = || (0..r.moves.len().min(game.plies.len())).filter(by);
    let mut out = Vec::new();

    if let Some(me) = me {
        let (own, other) = (r.side(me).accuracy, r.side(me.other()).accuracy);
        let (de, en) = match own {
            a if a >= 90.0 => ("Stark gespielt", "Very well played"),
            a if a >= 80.0 => ("Solide gespielt", "A solid game"),
            a if a >= 65.0 => ("Eine umkämpfte Partie", "A hard-fought game"),
            _ => ("Eine schwierige Partie", "A difficult game"),
        };
        let more = match own - other {
            d if d >= 3.0 => lang.t(
                ", genauer als dein Gegner",
                ", more precise than your opponent",
            ),
            _ => "",
        };
        out.push(match lang {
            Lang::De => format!("{de}: {own:.1} % Genauigkeit{more}."),
            Lang::En => format!("{en}: {own:.1} % accuracy{more}."),
        });
    } else {
        let (w, b) = (r.white.accuracy, r.black.accuracy);
        let side = if w >= b {
            lang.t("Weiß", "White")
        } else {
            lang.t("Schwarz", "Black")
        };
        out.push(match lang {
            _ if (w - b).abs() < 3.0 => lang
                .t(
                    "Beide spielten ähnlich genau.",
                    "Both sides played with similar precision.",
                )
                .into(),
            Lang::De => format!("{side} spielte genauer."),
            Lang::En => format!("{side} played more precisely."),
        });
    }

    let best = moves()
        .find(|&i| r.moves[i].class == Class::Brilliant)
        .or_else(|| {
            moves()
                .filter(|&i| r.moves[i].class == Class::Great)
                .max_by(|&a, &b| r.moves[a].gap.total_cmp(&r.moves[b].gap))
        });
    if let Some(i) = best {
        let m = name(i);
        out.push(match (lang, me) {
            (Lang::De, Some(_)) => format!("Dein schönster Moment war {m}."),
            (Lang::En, Some(_)) => format!("Your finest moment was {m}."),
            (Lang::De, None) => format!("Der schönste Zug war {m}."),
            (Lang::En, None) => format!("The finest move was {m}."),
        });
    }

    let worst = moves()
        .filter(|&i| r.moves[i].class.is_serious())
        .max_by(|&a, &b| r.moves[a].loss.total_cmp(&r.moves[b].loss));
    out.push(match (lang, worst.map(name)) {
        (Lang::De, Some(m)) => {
            format!("Am meisten gekostet hat {m}, da lohnt sich ein zweiter Blick.")
        }
        (Lang::En, Some(m)) => format!("The costliest move was {m}, worth a second look."),
        (_, None) => lang
            .t(
                "Kein einziger schwerer Fehler!",
                "Not a single serious mistake!",
            )
            .into(),
    });
    Some(out.join(" "))
}

/// Hint for puzzles: names the piece, not the move.
pub fn hint(lang: Lang, pos: &Chess, uci: &str) -> String {
    let Ok(m) = parse_uci(pos, uci) else {
        return String::new();
    };
    let role = object(lang, m.role());
    let forcing = {
        let mut a = pos.clone();
        a.play_unchecked(m);
        a.is_check() || m.capture().is_some_and(|c| value(c) >= 3)
    };
    match (lang, forcing) {
        (Lang::De, true) => format!("Schau dir {role} an – es gibt einen zwingenden Zug."),
        (Lang::De, false) => format!("Schau dir {role} an."),
        (Lang::En, true) => format!("Look at {role} – there is a forcing move."),
        (Lang::En, false) => format!("Look at {role}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::parse_fen;

    fn review(class: Class, eval: Score, best: &[&str]) -> MoveReview {
        MoveReview {
            class,
            eval,
            loss: 30.0,
            accuracy: 20.0,
            best: best.iter().map(|s| (*s).to_owned()).collect(),
            gap: 0.0,
        }
    }

    #[test]
    fn names_the_hanging_piece_and_the_better_move() {
        // White moves the king, which leaves the queen on d4 hanging to the bishop.
        let pos = parse_fen("4k3/6b1/8/8/3Q4/8/8/4K3 w - - 0 1").unwrap();
        let r = review(Class::Blunder, Score::Cp(-600), &["d4g7"]);
        let t = explain(Lang::De, &pos, "e1e2", &r, &["g7d4".into()]);
        assert!(t.contains("die Dame auf d4 hängen"), "{t}");
        assert!(
            t.contains("Besser war Dxg7: Der Zug gewinnt den Läufer auf g7."),
            "{t}"
        );
        let t = explain(Lang::En, &pos, "e1e2", &r, &["g7d4".into()]);
        assert!(t.contains("leaves the queen on d4 hanging"), "{t}");
    }

    #[test]
    fn sums_up_a_game_from_the_readers_side() {
        let mut game = crate::game::parse_pgn("1. e4 e5 2. Nf3 Nc6 *")
            .games
            .remove(0);
        let positions = game.positions();
        let side = |accuracy| crate::review::SideReview {
            accuracy,
            ..Default::default()
        };
        game.review = Some(crate::review::Review {
            engine: "Test".into(),
            depth: 1,
            start_eval: Score::Cp(0),
            moves: vec![
                review(Class::Brilliant, Score::Cp(0), &[]),
                review(Class::Blunder, Score::Cp(0), &[]),
                review(Class::Best, Score::Cp(0), &[]),
                review(Class::Good, Score::Cp(0), &[]),
            ],
            white: side(92.0),
            black: side(60.0),
            eco: None,
            opening: None,
            middlegame: None,
            endgame: None,
        });
        let t = |lang, me| summary(lang, &game, &positions, me).unwrap();
        assert_eq!(
            t(Lang::En, Some(Color::White)),
            "Very well played: 92.0 % accuracy, more precise than your opponent. \
             Your finest moment was 1. e4. Not a single serious mistake!"
        );
        assert_eq!(
            t(Lang::De, Some(Color::Black)),
            "Eine schwierige Partie: 60.0 % Genauigkeit. \
             Am meisten gekostet hat 1… e5, da lohnt sich ein zweiter Blick."
        );
        assert!(t(Lang::En, None).starts_with("White played more precisely."));
        game.review = None;
        assert_eq!(summary(Lang::En, &game, &positions, None), None);
    }

    #[test]
    fn explains_forks() {
        let pos = parse_fen("r3k3/8/8/1N6/8/8/8/4K3 w - - 0 1").unwrap();
        let r = review(Class::Best, Score::Cp(400), &["b5c7"]);
        let t = explain(Lang::De, &pos, "b5c7", &r, &[]);
        assert!(t.contains("greift gleichzeitig"), "{t}");
    }
}
