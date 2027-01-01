//! Partien über die öffentlichen Schnittstellen von Chess.com und Lichess laden.
//! Das ist neben der Engine-Einrichtung der einzige Netzwerkzugriff der App.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::{
    game::{Game, Source, parse_pgn},
    net::agent,
};

const LIMIT: u64 = 64 * 1024 * 1024;

fn get(url: &str, accept: &str) -> Result<String> {
    let agent = agent(Some(Duration::from_secs(90)));
    let mut res = agent
        .get(url)
        .header("Accept", accept)
        .call()
        .context("Keine Verbindung zum Server")?;
    match res.status().as_u16() {
        200 => Ok(res.body_mut().with_config().limit(LIMIT).read_to_string()?),
        404 => bail!("Nicht gefunden – stimmt der Name?"),
        429 => bail!("Zu viele Anfragen – bitte in einer Minute erneut versuchen"),
        s => bail!("Server antwortet mit Status {s}"),
    }
}

/// Nutzernamen landen in der URL und dürfen nur aus harmlosen Zeichen bestehen.
fn check_user(user: &str) -> Result<&str> {
    let user = user.trim();
    let ok = (2..=40).contains(&user.len())
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !ok {
        bail!("„{user}“ ist kein gültiger Benutzername");
    }
    Ok(user)
}

#[derive(Deserialize)]
struct Archives {
    archives: Vec<String>,
}

#[derive(Deserialize)]
struct Month {
    games: Vec<ChessComGame>,
}

#[derive(Deserialize)]
struct ChessComGame {
    #[serde(default)]
    pgn: String,
    #[serde(default)]
    rules: String,
}

/// Die neuesten `max` Standardpartien eines Chess.com-Kontos.
pub fn chesscom(user: &str, max: usize) -> Result<Vec<Game>> {
    let user = check_user(user)?.to_lowercase();
    let base = format!("https://api.chess.com/pub/player/{user}/games/");
    let list: Archives =
        serde_json::from_str(&get(&format!("{base}archives"), "application/json")?)?;
    let mut out = Vec::new();
    for url in list.archives.iter().rev() {
        // Nur URLs verfolgen, die wirklich zu diesem Konto gehören.
        if !url.to_lowercase().starts_with(&base) {
            continue;
        }
        let month: Month = serde_json::from_str(&get(url, "application/json")?)?;
        for g in month.games.iter().rev().filter(|g| g.rules == "chess") {
            for mut game in parse_pgn(&g.pgn).games {
                game.source = Source::ChessCom;
                out.push(game);
            }
            if out.len() >= max {
                return Ok(out);
            }
        }
    }
    Ok(out)
}

/// Die neuesten `max` Standardpartien eines Lichess-Kontos.
pub fn lichess(user: &str, max: usize) -> Result<Vec<Game>> {
    let user = check_user(user)?;
    let url = format!(
        "https://lichess.org/api/games/user/{user}?max={max}&clocks=true&evals=false\
         &perfType=ultraBullet,bullet,blitz,rapid,classical,correspondence"
    );
    Ok(tag_lichess(&get(&url, "application/x-chess-pgn")?))
}

fn tag_lichess(pgn: &str) -> Vec<Game> {
    let mut games = parse_pgn(pgn).games;
    for g in &mut games {
        g.source = Source::Lichess;
    }
    games
}

/// Einzelne Partie über ihren Lichess-Link.
pub fn from_link(link: &str) -> Result<Vec<Game>> {
    let rest = link
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    if rest.contains("chess.com/") {
        bail!("Chess.com gibt einzelne Partien nicht frei – bitte über den Benutzernamen laden");
    }
    let Some(id) = lichess_id(rest) else {
        bail!("Kein Link zu einer Lichess-Partie");
    };
    let url = format!("https://lichess.org/game/export/{id}?clocks=true&evals=false");
    Ok(tag_lichess(&get(&url, "application/x-chess-pgn")?))
}

fn lichess_id(rest: &str) -> Option<&str> {
    let path = rest.strip_prefix("lichess.org/")?;
    let id = path.split(['/', '?', '#']).next()?.get(..8)?;
    id.bytes().all(|b| b.is_ascii_alphanumeric()).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_names_cannot_change_the_url() {
        assert!(check_user("magnus-carlsen_1").is_ok());
        assert!(check_user("a/../../b").is_err());
        assert!(check_user("x?y=1").is_err());
        assert!(check_user("").is_err());
    }

    #[test]
    fn extracts_lichess_ids() {
        assert_eq!(
            lichess_id("lichess.org/q7ZvsdUF/black#12"),
            Some("q7ZvsdUF")
        );
        assert_eq!(lichess_id("lichess.org/q7ZvsdUFabcd"), Some("q7ZvsdUF"));
        assert_eq!(lichess_id("lichess.org/tv"), None);
        assert_eq!(lichess_id("example.org/q7ZvsdUF"), None);
    }
}
