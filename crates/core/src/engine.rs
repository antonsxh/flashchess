//! Stockfish als Kindprozess, gesteuert über das UCI-Protokoll.

use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position};

use crate::game::{fen_of, parse_fen};

/// Bewertung, immer aus Sicht von Weiß.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Score {
    Cp(i32),
    /// Positiv: Weiß setzt in n Zügen matt. Negativ: Schwarz.
    /// Steht das Matt schon auf dem Brett, gilt ±0 – siehe [`Score::Mated`].
    Mate(i32),
    /// Matt auf dem Brett, `true` = Weiß hat gewonnen.
    Mated(bool),
}

impl Score {
    /// Bewertung in Bauerneinheiten ×100, Matt als ±10000.
    pub fn cp(self) -> i32 {
        match self {
            Score::Cp(c) => c,
            Score::Mate(n) => 10_000 * n.signum(),
            Score::Mated(w) => 10_000 * if w { 1 } else { -1 },
        }
    }

    /// Gewinnwahrscheinlichkeit für Weiß in Prozent (Lichess-Modell).
    pub fn win_percent(self) -> f64 {
        match self {
            Score::Cp(c) => {
                let c = f64::from(c.clamp(-1500, 1500));
                50.0 + 50.0 * (2.0 / (1.0 + (-0.003_682_08 * c).exp()) - 1.0)
            }
            other => {
                if other.cp() > 0 {
                    100.0
                } else {
                    0.0
                }
            }
        }
    }

    pub fn win_percent_for(self, color: Color) -> f64 {
        color.fold_wb(self.win_percent(), 100.0 - self.win_percent())
    }

    /// Anzeige: `+1.3`, `0.0`, `M4`, `-M2`, `#`
    pub fn label(self) -> String {
        match self {
            Score::Cp(c) => {
                let p = (f64::from(c) / 10.0).round() / 10.0;
                if p == 0.0 {
                    "0.0".into()
                } else {
                    format!("{p:+.1}")
                }
            }
            Score::Mate(n) if n < 0 => format!("-M{}", -n),
            Score::Mate(n) => format!("M{n}"),
            Score::Mated(_) => "#".into(),
        }
    }

    pub fn pgn(self) -> String {
        match self {
            Score::Cp(c) => format!("{:.2}", f64::from(c) / 100.0),
            Score::Mate(n) => format!("#{n}"),
            Score::Mated(w) => if w { "#0" } else { "#-0" }.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PvLine {
    pub score: Score,
    pub depth: u32,
    pub pv: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    /// Sortiert, beste Variante zuerst.
    pub lines: Vec<PvLine>,
    pub depth: u32,
    pub nodes: u64,
    pub nps: u64,
}

#[derive(Clone, Copy, Debug)]
pub enum Limit {
    Depth(u32),
    /// Tiefe oder Zeit, was zuerst erreicht ist.
    DepthOrTime(u32, Duration),
}

/// Spielstärke der Engine im Spiel gegen Bots.
#[derive(Clone, Copy, Debug)]
pub enum Strength {
    Full,
    /// Stockfishs eigene Drosselung, gültig für 1320–3190.
    Elo(u32),
}

pub struct Engine {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    pub name: String,
}

const STARTUP_TIMEOUT: Duration = Duration::from_secs(20);

impl Engine {
    pub fn spawn(path: &Path, threads: u32, hash_mb: u32) -> Result<Engine> {
        let mut cmd = Command::new(path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .spawn()
            .with_context(|| format!("Engine {} startet nicht", path.display()))?;
        let stdin = child.stdin.take().context("stdin der Engine fehlt")?;
        let stdout = child.stdout.take().context("stdout der Engine fehlt")?;
        let (tx, lines) = mpsc::channel();
        thread::Builder::new()
            .name("uci-reader".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            })?;
        let mut engine = Engine {
            child,
            stdin,
            lines,
            name: "UCI-Engine".into(),
        };
        engine.send("uci")?;
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        loop {
            let line = engine.recv_until(deadline)?;
            if let Some(name) = line.strip_prefix("id name ") {
                engine.name = name.to_owned();
            } else if line.trim() == "uciok" {
                break;
            }
        }
        engine.set_option("Threads", threads.max(1))?;
        engine.set_option("Hash", hash_mb.max(1))?;
        engine.sync()?;
        Ok(engine)
    }

    fn send(&mut self, cmd: &str) -> Result<()> {
        writeln!(self.stdin, "{cmd}").context("Engine antwortet nicht mehr")?;
        self.stdin.flush().context("Engine antwortet nicht mehr")
    }

    fn recv_until(&self, deadline: Instant) -> Result<String> {
        match self
            .lines
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            Ok(l) => Ok(l),
            Err(RecvTimeoutError::Timeout) => {
                bail!("Zeitüberschreitung beim Warten auf die Engine")
            }
            Err(RecvTimeoutError::Disconnected) => bail!("Engine wurde beendet"),
        }
    }

    pub fn set_option(&mut self, name: &str, value: impl std::fmt::Display) -> Result<()> {
        self.send(&format!("setoption name {name} value {value}"))
    }

    pub fn set_strength(&mut self, s: Strength) -> Result<()> {
        match s {
            Strength::Full => self.set_option("UCI_LimitStrength", "false"),
            Strength::Elo(e) => {
                self.set_option("UCI_LimitStrength", "true")?;
                self.set_option("UCI_Elo", e.clamp(1320, 3190))
            }
        }
    }

    fn sync(&mut self) -> Result<()> {
        self.send("isready")?;
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        while self.recv_until(deadline)?.trim() != "readyok" {}
        Ok(())
    }

    pub fn new_game(&mut self) -> Result<()> {
        self.send("ucinewgame")?;
        self.sync()
    }

    fn start(&mut self, fen: &str, limit: Limit, multipv: u32) -> Result<()> {
        self.set_option("MultiPV", multipv.max(1))?;
        self.send(&format!("position fen {fen}"))?;
        match limit {
            Limit::Depth(d) => self.send(&format!("go depth {d}")),
            Limit::DepthOrTime(d, t) => {
                self.send(&format!("go depth {d} movetime {}", t.as_millis().max(1)))
            }
        }
    }

    /// Rechnet blockierend. Liefert Bewertung und den gespielten `bestmove`.
    pub fn analyse(
        &mut self,
        pos: &Chess,
        limit: Limit,
        multipv: u32,
        cancel: &AtomicBool,
    ) -> Result<(Analysis, Option<String>)> {
        self.start(&fen_of(pos), limit, multipv)?;
        let mut acc = Accumulator::new(pos.turn());
        let mut stopping = false;
        loop {
            match self.lines.recv_timeout(Duration::from_millis(50)) {
                Ok(line) => {
                    if let Some(best) = line.strip_prefix("bestmove") {
                        let best = best
                            .split_whitespace()
                            .next()
                            .filter(|m| *m != "(none)")
                            .map(str::to_owned);
                        return Ok((acc.finish(), best));
                    }
                    acc.feed(&line);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => bail!("Engine wurde beendet"),
            }
            if !stopping && cancel.load(Ordering::Relaxed) {
                self.send("stop")?;
                stopping = true;
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.send("quit");
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Sammelt `info`-Zeilen zu einer [`Analysis`].
struct Accumulator {
    turn: Color,
    current: Analysis,
}

impl Accumulator {
    fn new(turn: Color) -> Self {
        Accumulator {
            turn,
            current: Analysis::default(),
        }
    }

    /// `true`, wenn sich eine Variante geändert hat.
    fn feed(&mut self, line: &str) -> bool {
        let Some(info) = parse_info(line, self.turn) else {
            return false;
        };
        let a = &mut self.current;
        a.nodes = info.nodes.unwrap_or(a.nodes);
        a.nps = info.nps.unwrap_or(a.nps);
        let Some(pv) = info.line else { return false };
        a.depth = a.depth.max(pv.depth);
        let i = info.multipv.saturating_sub(1);
        if i < a.lines.len() {
            a.lines[i] = pv;
        } else if i == a.lines.len() {
            a.lines.push(pv);
        } else {
            return false;
        }
        true
    }

    fn finish(self) -> Analysis {
        self.current
    }
}

struct Info {
    multipv: usize,
    nodes: Option<u64>,
    nps: Option<u64>,
    line: Option<PvLine>,
}

fn parse_info(line: &str, turn: Color) -> Option<Info> {
    let mut words = line.strip_prefix("info ")?.split_whitespace();
    let mut info = Info {
        multipv: 1,
        nodes: None,
        nps: None,
        line: None,
    };
    let (mut depth, mut score, mut bound) = (0, None, false);
    let sign = turn.fold_wb(1, -1);
    while let Some(w) = words.next() {
        match w {
            "string" => return None,
            "depth" => depth = words.next()?.parse().ok()?,
            "multipv" => info.multipv = words.next()?.parse().ok()?,
            "nodes" => info.nodes = words.next()?.parse().ok(),
            "nps" => info.nps = words.next()?.parse().ok(),
            "lowerbound" | "upperbound" => bound = true,
            "score" => {
                score = match (words.next()?, words.next()?.parse::<i32>().ok()?) {
                    ("cp", v) => Some(Score::Cp(v * sign)),
                    // „mate 0“ heißt: wer am Zug ist, ist bereits matt.
                    ("mate", 0) => Some(Score::Mated(turn.is_black())),
                    ("mate", v) => Some(Score::Mate(v * sign)),
                    _ => None,
                }
            }
            "pv" => {
                let pv: Vec<String> = words.by_ref().map(str::to_owned).collect();
                if let Some(score) = score
                    && !bound
                    && !pv.is_empty()
                {
                    info.line = Some(PvLine { score, depth, pv });
                }
            }
            _ => {}
        }
    }
    Some(info)
}

// ---------------------------------------------------------------- Live-Engine

#[derive(Clone, Debug)]
pub struct LiveRequest {
    /// Kommt in jedem Update zurück; veraltete Antworten lassen sich so verwerfen.
    pub tag: u64,
    pub fen: String,
    pub multipv: u32,
    pub depth: u32,
    pub threads: u32,
    pub hash_mb: u32,
}

#[derive(Clone, Debug)]
pub enum LiveUpdate {
    Info { tag: u64, analysis: Analysis },
    Done { tag: u64, analysis: Analysis },
    Failed(String),
}

enum LiveCmd {
    Search(LiveRequest),
    Stop,
}

/// Dauerhaft laufende Engine für das Analysebrett.
pub struct LiveEngine {
    tx: Sender<LiveCmd>,
}

impl LiveEngine {
    /// `on_update` läuft im Engine-Thread.
    pub fn start(path: PathBuf, on_update: impl Fn(LiveUpdate) + Send + 'static) -> LiveEngine {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            if let Err(e) = live_loop(&path, &rx, &on_update) {
                on_update(LiveUpdate::Failed(format!("{e:#}")));
            }
        });
        LiveEngine { tx }
    }

    /// `false`, wenn der Engine-Thread nicht mehr lebt.
    pub fn search(&self, req: LiveRequest) -> bool {
        self.tx.send(LiveCmd::Search(req)).is_ok()
    }

    pub fn stop(&self) {
        let _ = self.tx.send(LiveCmd::Stop);
    }
}

fn live_loop(path: &Path, rx: &Receiver<LiveCmd>, on_update: &impl Fn(LiveUpdate)) -> Result<()> {
    let mut engine = Engine::spawn(path, 1, 16)?;
    let mut config = (1, 16);
    let mut pending: Option<LiveRequest> = None;
    loop {
        let req = match pending.take() {
            Some(r) => r,
            None => match rx.recv() {
                Ok(LiveCmd::Search(r)) => r,
                Ok(LiveCmd::Stop) => continue,
                Err(_) => return Ok(()),
            },
        };
        if config != (req.threads, req.hash_mb) {
            engine.set_option("Threads", req.threads.max(1))?;
            engine.set_option("Hash", req.hash_mb.max(1))?;
            config = (req.threads, req.hash_mb);
        }
        let pos = parse_fen(&req.fen)?;
        if pos.legal_moves().is_empty() {
            on_update(LiveUpdate::Done {
                tag: req.tag,
                analysis: Analysis::default(),
            });
            continue;
        }
        engine.start(&req.fen, Limit::Depth(req.depth), req.multipv)?;
        let mut acc = Accumulator::new(pos.turn());
        let mut last_sent = Instant::now() - Duration::from_secs(1);
        let (mut dirty, mut stopped) = (false, false);
        loop {
            match engine.lines.recv_timeout(Duration::from_millis(15)) {
                Ok(line) if line.starts_with("bestmove") => break,
                Ok(line) => dirty |= acc.feed(&line),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => bail!("Engine wurde beendet"),
            }
            loop {
                match rx.try_recv() {
                    Ok(cmd) => {
                        pending = match cmd {
                            LiveCmd::Search(r) => Some(r),
                            LiveCmd::Stop => None,
                        };
                        if !stopped {
                            engine.send("stop")?;
                            stopped = true;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                }
            }
            if dirty && !stopped && last_sent.elapsed() > Duration::from_millis(90) {
                on_update(LiveUpdate::Info {
                    tag: req.tag,
                    analysis: acc.current.clone(),
                });
                last_sent = Instant::now();
                dirty = false;
            }
        }
        if !stopped {
            on_update(LiveUpdate::Done {
                tag: req.tag,
                analysis: acc.finish(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_scores_are_from_whites_view() {
        let l =
            "info depth 9 seldepth 14 multipv 2 score cp 29 nodes 26555 nps 856612 pv e7e5 g1f3";
        let i = parse_info(l, Color::Black).unwrap();
        assert_eq!(i.multipv, 2);
        assert_eq!(i.line.unwrap().score, Score::Cp(-29));
        let m = parse_info("info depth 5 score mate -3 pv a2a3", Color::White).unwrap();
        assert_eq!(m.line.unwrap().score, Score::Mate(-3));
    }

    #[test]
    fn bounds_and_strings_are_ignored() {
        let b = "info depth 9 score cp 50 lowerbound nodes 1 pv e2e4";
        assert!(parse_info(b, Color::White).unwrap().line.is_none());
        assert!(parse_info("info string NNUE evaluation", Color::White).is_none());
    }

    #[test]
    fn labels() {
        assert_eq!(Score::Cp(3).label(), "0.0");
        assert_eq!(Score::Cp(-134).label(), "-1.3");
        assert_eq!(Score::Mate(-2).label(), "-M2");
        assert_eq!(Score::Mate(4).win_percent_for(Color::Black), 0.0);
        assert!((Score::Cp(0).win_percent() - 50.0).abs() < 1e-9);
    }
}
