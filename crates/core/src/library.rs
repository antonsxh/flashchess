//! Local game collection: one JSON file per game.

use std::{collections::HashMap, fs, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};

use crate::{game::Game, settings::save_json, tr};

pub struct Library {
    dir: PathBuf,
    /// Newest first.
    games: Vec<Arc<Game>>,
    index: HashMap<String, usize>,
}

impl Library {
    pub fn open(dir: PathBuf) -> Library {
        let mut games: Vec<Arc<Game>> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| serde_json::from_slice::<Game>(&fs::read(e.path()).ok()?).ok())
            .filter(|g| valid_id(&g.id))
            .map(Arc::new)
            .collect();
        games.sort_by(newest_first);
        let mut lib = Library {
            dir,
            games,
            index: HashMap::new(),
        };
        lib.reindex();
        lib
    }

    fn reindex(&mut self) {
        self.index = self
            .games
            .iter()
            .enumerate()
            .map(|(i, g)| (g.id.clone(), i))
            .collect();
    }

    pub fn games(&self) -> &[Arc<Game>] {
        &self.games
    }

    pub fn get(&self, id: &str) -> Option<&Arc<Game>> {
        self.index.get(id).map(|&i| &self.games[i])
    }

    /// Adds new games; existing ones keep their review. Returns the
    /// number of new games.
    pub fn add(&mut self, games: Vec<Game>) -> Result<usize> {
        let mut added = 0;
        for g in games {
            if self.index.contains_key(&g.id) || !valid_id(&g.id) {
                continue;
            }
            save_json(&self.path(&g.id), &g)?;
            self.index.insert(g.id.clone(), self.games.len());
            self.games.push(Arc::new(g));
            added += 1;
        }
        self.games.sort_by(newest_first);
        self.reindex();
        Ok(added)
    }

    pub fn update(&mut self, game: Game) -> Result<()> {
        save_json(&self.path(&game.id), &game)?;
        match self.index.get(&game.id) {
            Some(&i) => self.games[i] = Arc::new(game),
            None => {
                self.add(vec![game])?;
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> Result<()> {
        if let Some(&i) = self.index.get(id) {
            fs::remove_file(self.path(id)).with_context(|| {
                tr!(
                    "Partie konnte nicht gelöscht werden",
                    "The game could not be deleted"
                )
            })?;
            self.games.remove(i);
            self.reindex();
        }
        Ok(())
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }
}

fn newest_first(a: &Arc<Game>, b: &Arc<Game>) -> std::cmp::Ordering {
    (&b.date, &b.time, &a.id).cmp(&(&a.date, &a.time, &b.id))
}

/// IDs become file names, hence hex digits only.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::parse_pgn;

    #[test]
    fn stores_deduplicates_and_reloads() {
        let dir = std::env::temp_dir().join(format!("flashchess-lib-{}", std::process::id()));
        let games = || parse_pgn("[White \"a\"]\n\n1. e4 *\n\n[White \"b\"]\n\n1. d4 *\n").games;
        let mut lib = Library::open(dir.clone());
        assert_eq!(lib.add(games()).unwrap(), 2);
        assert_eq!(lib.add(games()).unwrap(), 0);
        let id = lib.games()[0].id.clone();
        lib.remove(&id).unwrap();
        let again = Library::open(dir.clone());
        assert_eq!(again.games().len(), 1);
        assert!(again.get(&id).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ids_cannot_escape_the_directory() {
        assert!(!valid_id("../x"));
        assert!(valid_id("00ff"));
    }
}
