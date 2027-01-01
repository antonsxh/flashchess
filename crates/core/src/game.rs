//! Games: data model, reading and writing PGN, FEN.

use std::{io::Cursor, ops::ControlFlow};

use anyhow::{Context, Result, anyhow, bail};
use pgn_reader::{RawComment, RawTag, Reader, SanPlus, Visitor};
use serde::{Deserialize, Serialize};
use shakmaty::{
    CastlingMode, Chess, Color, EnPassantMode, KnownOutcome, Move, Outcome, Position, fen::Fen,
    uci::UciMove,
};

use crate::review::Review;
use crate::tr;

/// One played ply.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ply {
    pub uci: String,
    pub san: String,
    /// Seconds left on the clock after the move, if the PGN has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    #[default]
    Pgn,
    ChessCom,
    Lichess,
    Bot,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub source: Source,
    pub white: String,
    pub black: String,
    pub white_elo: Option<u32>,
    pub black_elo: Option<u32>,
    /// `1-0`, `0-1`, `1/2-1/2` or `*`
    pub result: String,
    /// `YYYY.MM.DD` as in PGN.
    pub date: String,
    /// `HH:MM:SS`, only used to sort within a day.
    #[serde(default)]
    pub time: String,
    pub event: String,
    pub time_control: String,
    pub url: String,
    /// Only set if the game does not start from the initial position.
    pub start_fen: Option<String>,
    pub plies: Vec<Ply>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Speed {
    Bullet,
    Blitz,
    Rapid,
    Classical,
    Daily,
    Unknown,
}

impl Game {
    pub fn start(&self) -> Chess {
        self.start_fen
            .as_deref()
            .and_then(|f| parse_fen(f).ok())
            .unwrap_or_default()
    }

    /// All positions; index 0 is the starting position.
    pub fn positions(&self) -> Vec<Chess> {
        let mut pos = self.start();
        let mut out = vec![pos.clone()];
        for ply in &self.plies {
            let Ok(m) = parse_uci(&pos, &ply.uci) else {
                break;
            };
            pos.play_unchecked(m);
            out.push(pos.clone());
        }
        out
    }

    pub fn player(&self, color: Color) -> &str {
        color.fold_wb(&self.white, &self.black)
    }

    pub fn elo(&self, color: Color) -> Option<u32> {
        color.fold_wb(self.white_elo, self.black_elo)
    }

    /// Colour of the player with this name (case-insensitive).
    pub fn color_of(&self, name: &str) -> Option<Color> {
        let name = name.trim();
        if name.is_empty() {
            None
        } else if self.white.eq_ignore_ascii_case(name) {
            Some(Color::White)
        } else if self.black.eq_ignore_ascii_case(name) {
            Some(Color::Black)
        } else {
            None
        }
    }

    pub fn winner(&self) -> Option<Color> {
        match self.result.as_str() {
            "1-0" => Some(Color::White),
            "0-1" => Some(Color::Black),
            _ => None,
        }
    }

    /// Same categories as Lichess: base time + 40 × increment.
    pub fn speed(&self) -> Speed {
        if self.time_control.contains('/') {
            return Speed::Daily;
        }
        let mut parts = self.time_control.split('+');
        let Some(base) = parts.next().and_then(|s| s.trim().parse::<u32>().ok()) else {
            return Speed::Unknown;
        };
        let inc = parts
            .next()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(0);
        match base + 40 * inc {
            0..180 => Speed::Bullet,
            180..480 => Speed::Blitz,
            480..1500 => Speed::Rapid,
            _ => Speed::Classical,
        }
    }

    /// Stable ID from players, date and moves; detects duplicate imports.
    pub fn compute_id(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        for part in [&self.white, &self.black, &self.date, &self.url] {
            h.update(part.as_bytes());
            h.update([0]);
        }
        h.update(self.start_fen.as_deref().unwrap_or("").as_bytes());
        for p in &self.plies {
            h.update(p.uci.as_bytes());
        }
        h.finalize()[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// PGN; with `annotate` including evaluations and symbols from the review.
    pub fn to_pgn(&self, annotate: bool) -> String {
        let mut out = String::new();
        let mut tag = |k: &str, v: &str| {
            let v = v.replace('\\', "\\\\").replace('"', "\\\"");
            out.push_str(&format!("[{k} \"{v}\"]\n"));
        };
        let or = |s: &str, d: &str| {
            if s.is_empty() {
                d.to_owned()
            } else {
                s.to_owned()
            }
        };
        tag("Event", &or(&self.event, "?"));
        tag("Site", &or(&self.url, "?"));
        tag("Date", &or(&self.date, "????.??.??"));
        tag("Round", "?");
        tag("White", &or(&self.white, "?"));
        tag("Black", &or(&self.black, "?"));
        tag("Result", &or(&self.result, "*"));
        if let Some(e) = self.white_elo {
            tag("WhiteElo", &e.to_string());
        }
        if let Some(e) = self.black_elo {
            tag("BlackElo", &e.to_string());
        }
        if !self.time_control.is_empty() {
            tag("TimeControl", &self.time_control);
        }
        if let Some(f) = &self.start_fen {
            tag("SetUp", "1");
            tag("FEN", f);
        }
        out.push('\n');

        let start = self.start();
        let mut number = start.fullmoves().get();
        let mut turn = start.turn();
        let mut force_number = true;
        let mut tokens = Vec::new();
        for (i, ply) in self.plies.iter().enumerate() {
            if turn.is_white() {
                tokens.push(format!("{number}."));
            } else if force_number {
                tokens.push(format!("{number}..."));
            }
            force_number = false;
            let reviewed = self.review.as_ref().and_then(|r| r.moves.get(i));
            tokens.push(ply.san.clone());
            if annotate && let Some(r) = reviewed {
                if let Some(nag) = r.class.nag() {
                    tokens.push(nag.to_owned());
                }
                tokens.push(format!("{{ [%eval {}] }}", r.eval.pgn()));
                force_number = true;
            } else if let Some(c) = ply.clock {
                let s = c as u32;
                tokens.push(format!(
                    "{{ [%clk {}:{:02}:{:02}] }}",
                    s / 3600,
                    s / 60 % 60,
                    s % 60
                ));
                force_number = true;
            }
            if turn.is_black() {
                number += 1;
            }
            turn = turn.other();
        }
        tokens.push(or(&self.result, "*"));
        let mut line = 0;
        for t in tokens {
            if line > 0 && line + t.len() + 1 > 80 {
                out.push('\n');
                line = 0;
            } else if line > 0 {
                out.push(' ');
                line += 1;
            }
            line += t.len();
            out.push_str(&t);
        }
        out.push('\n');
        out
    }
}

pub fn parse_fen(fen: &str) -> Result<Chess> {
    let fen: Fen = fen
        .trim()
        .parse()
        .with_context(|| tr!("FEN ist ungültig", "The FEN is invalid"))?;
    fen.into_position::<Chess>(CastlingMode::Standard)
        .or_else(|e| e.ignore_invalid_castling_rights())
        .or_else(|e| e.ignore_invalid_ep_square())
        .or_else(|e| e.ignore_too_much_material())
        .map_err(|e| {
            anyhow!(tr!(
                "Stellung ist nicht erlaubt: {e}",
                "Illegal position: {e}"
            ))
        })
}

pub fn fen_of(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}

pub fn parse_uci(pos: &Chess, uci: &str) -> Result<Move> {
    Ok(uci.parse::<UciMove>()?.to_move(pos)?)
}

pub fn uci_of(m: Move) -> String {
    UciMove::from_standard(m).to_string()
}

pub fn san_of(pos: &Chess, m: Move) -> String {
    SanPlus::from_move(pos.clone(), m).to_string()
}

/// Converts a UCI line to SAN; stops at the first illegal move.
pub fn line_to_san(pos: &Chess, ucis: &[String], max: usize) -> Vec<String> {
    let mut pos = pos.clone();
    let mut out = Vec::new();
    for u in ucis.iter().take(max) {
        let Ok(m) = parse_uci(&pos, u) else { break };
        out.push(SanPlus::from_move_and_play_unchecked(&mut pos, m).to_string());
    }
    out
}

/// Numbers a line starting at `pos`, like `12. Nf3`.
pub fn numbered_line(pos: &Chess, sans: &[String]) -> String {
    let mut n = pos.fullmoves().get();
    let mut turn = pos.turn();
    let mut out = String::new();
    for (i, s) in sans.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if turn.is_white() {
            out.push_str(&format!("{n}. "));
        } else if i == 0 {
            out.push_str(&format!("{n}… "));
        }
        out.push_str(s);
        if turn.is_black() {
            n += 1;
        }
        turn = turn.other();
    }
    out
}

pub fn result_of(pos: &Chess) -> Option<&'static str> {
    match pos.outcome() {
        Outcome::Known(KnownOutcome::Decisive {
            winner: Color::White,
        }) => Some("1-0"),
        Outcome::Known(KnownOutcome::Decisive {
            winner: Color::Black,
        }) => Some("0-1"),
        Outcome::Known(KnownOutcome::Draw) => Some("1/2-1/2"),
        Outcome::Unknown => None,
    }
}

struct Collector;

struct Building {
    game: Game,
    pos: Chess,
    error: Option<String>,
}

impl Visitor for Collector {
    type Tags = (Game, Option<String>);
    type Movetext = Building;
    type Output = Result<Game>;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue((
            Game {
                result: "*".into(),
                ..Game::default()
            },
            None,
        ))
    }

    fn tag(
        &mut self,
        (game, variant): &mut Self::Tags,
        name: &[u8],
        value: RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        let v = value.decode_utf8_lossy().trim().to_owned();
        let v = if v == "?" { String::new() } else { v };
        match name {
            b"White" => game.white = v,
            b"Black" => game.black = v,
            b"WhiteElo" => game.white_elo = v.parse().ok(),
            b"BlackElo" => game.black_elo = v.parse().ok(),
            b"Result" if !v.is_empty() => game.result = v,
            b"UTCDate" => game.date = v,
            b"Date" if game.date.is_empty() => game.date = v,
            b"UTCTime" => game.time = v,
            b"Event" => game.event = v,
            b"TimeControl" => game.time_control = v,
            b"Link" => game.url = v,
            b"Site" if game.url.is_empty() && v.starts_with("http") => game.url = v,
            b"FEN" if !v.is_empty() => game.start_fen = Some(v),
            b"Variant" => *variant = Some(v),
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(
        &mut self,
        (mut game, variant): Self::Tags,
    ) -> ControlFlow<Self::Output, Self::Movetext> {
        if let Some(v) = variant
            && !matches!(
                v.to_ascii_lowercase().as_str(),
                "" | "standard" | "chess" | "from position"
            )
        {
            return ControlFlow::Break(Err(anyhow!(tr!(
                "Variante „{v}“ wird nicht unterstützt",
                "The variant “{v}” is not supported"
            ))));
        }
        let pos = match &game.start_fen {
            Some(f) => match parse_fen(f) {
                Ok(p) => p,
                Err(e) => return ControlFlow::Break(Err(e)),
            },
            None => Chess::default(),
        };
        if pos == Chess::default() {
            game.start_fen = None;
        }
        ControlFlow::Continue(Building {
            game,
            pos,
            error: None,
        })
    }

    fn san(&mut self, b: &mut Self::Movetext, san: SanPlus) -> ControlFlow<Self::Output> {
        if b.error.is_some() {
            return ControlFlow::Continue(());
        }
        match san.san.to_move(&b.pos) {
            Ok(m) => {
                let uci = uci_of(m);
                let san = SanPlus::from_move_and_play_unchecked(&mut b.pos, m).to_string();
                b.game.plies.push(Ply {
                    uci,
                    san,
                    clock: None,
                });
            }
            Err(e) => {
                let n = b.game.plies.len() / 2 + 1;
                b.error = Some(tr!("Zug {n} „{san}“: {e}", "Move {n} “{san}”: {e}"));
            }
        }
        ControlFlow::Continue(())
    }

    fn comment(&mut self, b: &mut Self::Movetext, c: RawComment<'_>) -> ControlFlow<Self::Output> {
        let text = String::from_utf8_lossy(c.as_bytes()).into_owned();
        if let Some(clock) = parse_clock(&text)
            && let Some(last) = b.game.plies.last_mut()
        {
            last.clock = Some(clock);
        }
        ControlFlow::Continue(())
    }

    fn outcome(&mut self, b: &mut Self::Movetext, outcome: Outcome) -> ControlFlow<Self::Output> {
        if b.game.result == "*" {
            b.game.result = outcome.to_string();
        }
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, mut b: Self::Movetext) -> Self::Output {
        if let Some(e) = b.error {
            bail!(e);
        }
        if b.game.plies.is_empty() && b.game.start_fen.is_none() {
            bail!(tr!("Partie enthält keine Züge", "The game has no moves"));
        }
        b.game.id = b.game.compute_id();
        Ok(b.game)
    }
}

/// `[%clk 0:09:58.7]` → seconds
fn parse_clock(comment: &str) -> Option<f32> {
    let rest = comment.split("[%clk").nth(1)?;
    let value = rest.split(']').next()?.trim();
    value
        .split(':')
        .try_fold(0.0, |acc, p| Some(acc * 60.0 + p.parse::<f32>().ok()?))
}

/// Result of a (bulk) import. Broken games do not hold back the good ones.
#[derive(Default)]
pub struct ParsedPgn {
    pub games: Vec<Game>,
    pub errors: Vec<String>,
}

pub fn parse_pgn(text: &str) -> ParsedPgn {
    let mut out = ParsedPgn::default();
    let mut reader = Reader::new(Cursor::new(text.trim_start_matches('\u{feff}')));
    let mut index = 0;
    loop {
        index += 1;
        match reader.read_game(&mut Collector) {
            Ok(Some(Ok(game))) => out.games.push(game),
            Ok(Some(Err(e))) => out.errors.push(format!("#{index}: {e}")),
            Ok(None) => break,
            Err(e) => {
                out.errors.push(format!("#{index}: {e}"));
                break;
            }
        }
    }
    out
}

/// Builds a game from UCI moves, for example after playing a bot.
pub fn game_from_ucis(start: &Chess, ucis: &[String]) -> Result<Game> {
    let mut pos = start.clone();
    let mut game = Game {
        result: "*".into(),
        ..Game::default()
    };
    if *start != Chess::default() {
        game.start_fen = Some(fen_of(start));
    }
    for u in ucis {
        let m = parse_uci(&pos, u)?;
        let san = SanPlus::from_move_and_play_unchecked(&mut pos, m).to_string();
        game.plies.push(Ply {
            uci: uci_of(m),
            san,
            clock: None,
        });
    }
    if let Some(r) = result_of(&pos) {
        game.result = r.into();
    }
    game.id = game.compute_id();
    Ok(game)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PGN: &str = r#"[Event "Live Chess"]
[Site "Chess.com"]
[Date "2024.05.01"]
[White "anna"]
[Black "ben"]
[Result "0-1"]
[WhiteElo "1210"]
[TimeControl "180+2"]
[Link "https://www.chess.com/game/live/1"]

1. f3 {[%clk 0:02:59.1]} 1... e5 {[%clk 0:03:00]} 2. g4 (2. e4 Nf6) 2... Qh4# 0-1

[Event "kaputt"]

1. e4 e5 2. Ke3 *

[Event "Endspiel"]
[SetUp "1"]
[FEN "8/8/8/4k3/8/4K3/4P3/8 w - - 0 1"]

1. Kd3 Kd5 *
"#;

    #[test]
    fn reads_multiple_games_and_reports_broken_ones() {
        let p = parse_pgn(PGN);
        assert_eq!(p.games.len(), 2, "{:?}", p.errors);
        assert_eq!(p.errors.len(), 1);
        let g = &p.games[0];
        assert_eq!(g.plies.len(), 4);
        assert_eq!(g.plies[3].san, "Qh4#");
        assert!((g.plies[0].clock.unwrap() - 179.1).abs() < 0.01);
        assert_eq!(g.speed(), Speed::Blitz);
        assert_eq!(g.winner(), Some(Color::Black));
        assert_eq!(g.color_of("ANNA"), Some(Color::White));
        assert_eq!(g.positions().len(), 5);
        assert!(p.games[1].start_fen.is_some());
    }

    #[test]
    fn pgn_roundtrip_keeps_moves_and_clocks() {
        for g in parse_pgn(PGN).games {
            let again = parse_pgn(&g.to_pgn(false)).games.remove(0);
            assert_eq!(g.plies.len(), again.plies.len());
            assert_eq!(g.plies[0].san, again.plies[0].san);
            assert_eq!(g.start_fen, again.start_fen);
            assert_eq!(g.result, again.result);
        }
    }

    #[test]
    fn numbers_lines_from_black() {
        let mut pos = Chess::default();
        pos.play_unchecked(parse_uci(&pos, "e2e4").unwrap());
        let sans = line_to_san(&pos, &["e7e5".into(), "g1f3".into()], 9);
        assert_eq!(numbered_line(&pos, &sans), "1… e5 2. Nf3");
    }

    #[test]
    fn rejects_illegal_positions() {
        assert!(parse_fen("8/8/8/8/8/8/8/8 w - - 0 1").is_err());
        assert!(parse_fen("quatsch").is_err());
    }
}
