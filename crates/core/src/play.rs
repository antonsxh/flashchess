//! Opponents of different strength.
//!
//! From 1320 up Stockfish limits itself. Below that flashchess picks randomly
//! from shallowly searched moves: the weaker the bot, the more generously.

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    sync::atomic::AtomicBool,
    time::Duration,
};

use anyhow::{Context, Result};
use shakmaty::{Chess, Position};

use crate::{
    engine::{Engine, Limit, Strength},
    game::uci_of,
    lang::Lang,
    tr,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bot {
    pub name: &'static str,
    pub elo: u32,
    de: &'static str,
    en: &'static str,
}

impl Bot {
    pub fn blurb(&self, l: Lang) -> &'static str {
        l.t(self.de, self.en)
    }
}

pub const BOTS: [Bot; 8] = [
    Bot {
        name: "Funke",
        elo: 400,
        de: "Lernt gerade die Regeln",
        en: "Just learned the rules",
    },
    Bot {
        name: "Docht",
        elo: 700,
        de: "Übersieht gern Figuren",
        en: "Tends to drop pieces",
    },
    Bot {
        name: "Kerze",
        elo: 1000,
        de: "Solide, aber kurzsichtig",
        en: "Solid but short-sighted",
    },
    Bot {
        name: "Laterne",
        elo: 1350,
        de: "Vereinsneuling",
        en: "New at the club",
    },
    Bot {
        name: "Fackel",
        elo: 1700,
        de: "Sucht den Angriff",
        en: "Looks for the attack",
    },
    Bot {
        name: "Blitz",
        elo: 2100,
        de: "Starker Vereinsspieler",
        en: "Strong club player",
    },
    Bot {
        name: "Gewitter",
        elo: 2600,
        de: "Großmeisterniveau",
        en: "Grandmaster level",
    },
    Bot {
        name: "Stockfish",
        elo: 3600,
        de: "Volle Stärke, keine Gnade",
        en: "Full strength, no mercy",
    },
];

pub fn random_unit() -> f64 {
    let mut h = RandomState::new().build_hasher();
    h.write_u8(0);
    (h.finish() >> 11) as f64 / (1_u64 << 53) as f64
}

pub fn choose_move(
    engine: &mut Engine,
    pos: &Chess,
    elo: u32,
    cancel: &AtomicBool,
) -> Result<String> {
    if elo >= 1320 {
        engine.set_strength(if elo > 3190 {
            Strength::Full
        } else {
            Strength::Elo(elo)
        })?;
        let limit = Limit::DepthOrTime(20, Duration::from_millis(700));
        return engine
            .analyse(pos, limit, 1, cancel)?
            .1
            .with_context(|| tr!("Engine lieferte keinen Zug", "The engine returned no move"));
    }
    engine.set_strength(Strength::Full)?;
    let legal = pos.legal_moves();
    // The weakest bot occasionally moves without any plan at all.
    let chaos = (f64::from(900_u32.saturating_sub(elo)) / 900.0) * 0.25;
    if random_unit() < chaos {
        let i = (random_unit() * legal.len() as f64) as usize;
        return Ok(uci_of(legal[i.min(legal.len() - 1)]));
    }
    let depth = 2 + elo / 300;
    let (a, best) = engine.analyse(pos, Limit::Depth(depth), legal.len() as u32, cancel)?;
    let us = pos.turn();
    let Some(top) = a.lines.first().map(|l| l.score.win_percent_for(us)) else {
        return best
            .with_context(|| tr!("Engine lieferte keinen Zug", "The engine returned no move"));
    };
    let temperature = (22.0 - f64::from(elo) / 65.0).max(2.5);
    let weights: Vec<f64> = a
        .lines
        .iter()
        .map(|l| (-(top - l.score.win_percent_for(us)).max(0.0) / temperature).exp())
        .collect();
    let mut pick = random_unit() * weights.iter().sum::<f64>();
    for (l, w) in a.lines.iter().zip(&weights) {
        pick -= w;
        if pick <= 0.0 {
            return Ok(l.pv[0].clone());
        }
    }
    Ok(a.lines[0].pv[0].clone())
}
