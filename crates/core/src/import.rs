//! Loads games through the public APIs of Chess.com and Lichess.
//! Besides the engine setup this is the app's only network access.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::{
    game::{Game, Source, parse_pgn},
    net::agent,
    tr,
};

const LIMIT: u64 = 64 * 1024 * 1024;

fn get(url: &str, accept: &str) -> Result<String> {
    let agent = agent(Some(Duration::from_secs(90)));
    let mut res = agent
        .get(url)
        .header("Accept", accept)
        .call()
        .with_context(|| tr!("Keine Verbindung zum Server", "No connection to the server"))?;
    match res.status().as_u16() {
        200 => Ok(res.body_mut().with_config().limit(LIMIT).read_to_string()?),
        404 => bail!(tr!(
            "Nicht gefunden – stimmt der Name?",
            "Not found – is the name correct?"
        )),
        429 => bail!(tr!(
            "Zu viele Anfragen – bitte in einer Minute erneut versuchen",
            "Too many requests – please try again in a minute"
        )),
        s => bail!(tr!(
            "Server antwortet mit Status {s}",
            "The server responded with status {s}"
        )),
    }
}

/// User names end up in the URL and may only contain harmless characters.
fn check_user(user: &str) -> Result<&str> {
    let user = user.trim();
    let ok = (2..=40).contains(&user.len())
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !ok {
        bail!(tr!(
            "„{user}“ ist kein gültiger Benutzername",
            "“{user}” is not a valid user name"
        ));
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

/// The latest `max` standard games of a Chess.com account.
pub fn chesscom(user: &str, max: usize) -> Result<Vec<Game>> {
    let user = check_user(user)?.to_lowercase();
    let base = format!("https://api.chess.com/pub/player/{user}/games/");
    let list: Archives =
        serde_json::from_str(&get(&format!("{base}archives"), "application/json")?)?;
    let mut out = Vec::new();
    for url in list.archives.iter().rev() {
        // Only follow URLs that really belong to this account.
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

/// The latest `max` standard games of a Lichess account.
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

/// A single game by its Lichess link.
pub fn from_link(link: &str) -> Result<Vec<Game>> {
    let rest = link
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    if rest.contains("chess.com/") {
        bail!(tr!(
            "Chess.com gibt einzelne Partien nicht frei – bitte über den Benutzernamen laden",
            "Chess.com does not share single games – please load them by user name"
        ));
    }
    let Some(id) = lichess_id(rest) else {
        bail!(tr!(
            "Kein Link zu einer Lichess-Partie",
            "Not a link to a Lichess game"
        ));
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
