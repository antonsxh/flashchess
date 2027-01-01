//! Shared state: settings, games, training, engine, jobs.

use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use flashchess_core::{
    engine_install,
    game::{Game, Source, parse_pgn},
    import,
    lang::Lang,
    library::Library,
    openings::book,
    puzzles::Training,
    review::{Review, ReviewConfig, review_game},
    settings::{Settings, WindowSize, data_dir, load_json, save_json},
};
use futures::{StreamExt, channel::mpsc};
use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Global, SharedString};

use crate::{
    sound::{Sound, Sounds},
    theme::Palette,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Library,
    Board,
    Play,
    Training,
    Insights,
    Tools,
    Settings,
}

pub enum StoreEvent {
    Navigate(Page),
    OpenGame(Arc<Game>),
    /// Open a position without a game on the analysis board.
    OpenFen(String),
    ShowOnboarding,
    ToggleShortcuts,
    CloseShortcuts,
}

pub struct Job {
    pub id: String,
    pub done: usize,
    pub total: usize,
    cancel: Arc<AtomicBool>,
}

pub enum Install {
    Idle,
    Running(f32),
    Failed(SharedString),
}

/// Where a click on a toast leads.
#[derive(Clone)]
pub enum Link {
    Game(String),
    Page(Page),
}

#[derive(Clone)]
pub struct Toast {
    pub text: SharedString,
    pub error: bool,
    pub link: Option<Link>,
}

pub struct Store {
    pub settings: Settings,
    pub library: Library,
    pub training: Training,
    pub engine: Option<PathBuf>,
    pub install: Install,
    pub job: Option<Job>,
    pub queue: VecDeque<String>,
    pub toast: Option<Toast>,
    toast_serial: u64,
    window_serial: u64,
    pub importing: bool,
    /// Game on the board right now, if that page is open.
    pub viewing: Option<String>,
    /// Reviews finished since the queue was last empty.
    finished: usize,
    /// Game whose deletion still has to be confirmed.
    pub confirm_delete: Option<String>,
    /// Opening names by game, reviewed or not; empty if it has none.
    openings: HashMap<String, &'static str>,
    dir: PathBuf,
    sounds: Sounds,
}

impl EventEmitter<StoreEvent> for Store {}

struct Shared(Entity<Store>);
impl Global for Shared {}

pub fn init(cx: &mut App) {
    let dir = data_dir();
    let mut settings: Settings = load_json(&dir.join("settings.json"));
    let library = Library::open(dir.join("games"));
    settings.onboarded |= !library.games().is_empty();
    cx.set_global(Palette::new(settings.dark));
    flashchess_core::lang::set_current(settings.lang);
    let store = cx.new(|_| Store {
        engine: engine_install::locate(settings.engine_path.as_deref(), &dir),
        library,
        training: load_json(&dir.join("training.json")),
        settings,
        install: Install::Idle,
        job: None,
        queue: VecDeque::new(),
        toast: None,
        toast_serial: 0,
        window_serial: 0,
        importing: false,
        viewing: None,
        finished: 0,
        confirm_delete: None,
        openings: HashMap::new(),
        dir,
        sounds: Sounds::new(),
    });
    store.update(cx, |s, cx| s.name_openings(cx));
    cx.set_global(Shared(store));
}

pub fn store(cx: &App) -> Entity<Store> {
    cx.global::<Shared>().0.clone()
}

/// Read access.
pub fn st(cx: &App) -> &Store {
    cx.global::<Shared>().0.read(cx)
}

pub fn lang(cx: &App) -> Lang {
    st(cx).settings.lang
}

pub fn go(page: Page, cx: &mut App) {
    store(cx).update(cx, |_, cx| cx.emit(StoreEvent::Navigate(page)));
}

pub fn play_sound(s: Sound, cx: &App) {
    let store = st(cx);
    if store.settings.sound {
        store.sounds.play(s);
    }
}

/// Sound that fits a move in SAN.
pub fn move_sound(san: &str, cx: &App) {
    let s = if san.ends_with('#') {
        Sound::End
    } else if san.ends_with('+') {
        Sound::Check
    } else if san.contains('x') {
        Sound::Capture
    } else {
        Sound::Move
    };
    play_sound(s, cx);
}

enum Progress {
    Step(usize, usize),
    Done(Box<anyhow::Result<Review>>),
}

impl Store {
    pub fn notify_user(
        &mut self,
        text: impl Into<SharedString>,
        error: bool,
        cx: &mut Context<Self>,
    ) {
        self.show_toast(text, error, None, cx);
    }

    pub fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        let Some(toast) = self.toast.take() else {
            return;
        };
        match toast.link {
            Some(Link::Game(id)) => {
                if let Some(g) = self.library.get(&id).cloned() {
                    cx.emit(StoreEvent::OpenGame(g));
                }
            }
            Some(Link::Page(page)) => cx.emit(StoreEvent::Navigate(page)),
            None => {}
        }
        cx.notify();
    }

    fn show_toast(
        &mut self,
        text: impl Into<SharedString>,
        error: bool,
        link: Option<Link>,
        cx: &mut Context<Self>,
    ) {
        let wait = if error || link.is_some() { 8 } else { 4 };
        self.toast = Some(Toast {
            text: text.into(),
            error,
            link,
        });
        self.toast_serial += 1;
        let serial = self.toast_serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(wait))
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.toast_serial == serial {
                    s.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn report<T>(&mut self, r: anyhow::Result<T>, cx: &mut Context<Self>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                self.notify_user(format!("{e:#}"), true, cx);
                None
            }
        }
    }

    pub fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        flashchess_core::lang::set_current(self.settings.lang);
        cx.set_global(Palette::new(self.settings.dark));
        let r = save_json(&self.dir.join("settings.json"), &self.settings);
        self.report(r, cx);
        cx.refresh_windows();
        cx.notify();
    }

    /// Saved once the window has kept its size for a moment.
    pub fn remember_window(&mut self, size: WindowSize, cx: &mut Context<Self>) {
        if self.settings.window == Some(size) {
            return;
        }
        self.settings.window = Some(size);
        self.window_serial += 1;
        let serial = self.window_serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            let _ = this.update(cx, |s, cx| {
                if s.window_serial == serial {
                    let r = save_json(&s.dir.join("settings.json"), &s.settings);
                    s.report(r, cx);
                }
            });
        })
        .detach();
    }

    pub fn train(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Training)) {
        f(&mut self.training);
        let r = save_json(&self.dir.join("training.json"), &self.training);
        self.report(r, cx);
        cx.notify();
    }

    pub fn opening(&self, game: &Game) -> Option<&'static str> {
        self.openings
            .get(&game.id)
            .copied()
            .filter(|name| !name.is_empty())
    }

    /// Looks up the opening of every game that is new since the last call.
    /// Replaying them takes a moment, so it happens in the background.
    fn name_openings(&mut self, cx: &mut Context<Self>) {
        let games: Vec<Arc<Game>> = self
            .library
            .games()
            .iter()
            .filter(|g| !self.openings.contains_key(&g.id))
            .cloned()
            .collect();
        if games.is_empty() {
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let name = |g: &Game| book().name_game(&g.positions()).map_or("", |o| o.name);
            games
                .iter()
                .map(|g| (g.id.clone(), name(g)))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let names = task.await;
            let _ = this.update(cx, |s, cx| {
                s.openings.extend(names);
                cx.notify();
            });
        })
        .detach();
    }

    /// Accounts whose games can be refreshed with one click.
    pub fn accounts(&self) -> Vec<(Source, String)> {
        [
            (Source::ChessCom, &self.settings.chesscom_user),
            (Source::Lichess, &self.settings.lichess_user),
        ]
        .into_iter()
        .filter(|(_, user)| !user.trim().is_empty())
        .map(|(source, user)| (source, user.clone()))
        .collect()
    }

    /// Opens a game and reviews it if that has not happened yet.
    pub fn open_and_review(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(g) = self.library.get(id).cloned() else {
            return;
        };
        cx.emit(StoreEvent::OpenGame(g.clone()));
        if g.review.is_none() {
            self.review([g.id.clone()], cx);
        }
    }

    pub fn save_game(&mut self, game: Game, cx: &mut Context<Self>) {
        let r = self.library.update(game);
        self.report(r, cx);
        self.name_openings(cx);
        cx.notify();
    }

    /// The first call asks, the second one deletes.
    pub fn delete_game(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.confirm_delete.as_deref() != Some(id) {
            self.confirm_delete = Some(id.to_owned());
            return cx.notify();
        }
        self.confirm_delete = None;
        self.queue.retain(|q| q != id);
        let r = self.library.remove(id);
        self.report(r, cx);
        cx.notify();
    }

    pub fn set_engine_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.change(cx, |s| s.engine_path = path);
        self.engine = engine_install::locate(self.settings.engine_path.as_deref(), &self.dir);
        cx.notify();
    }

    /// Leaves the introduction, either into the review of a game or to the home page.
    pub fn finish_onboarding(&mut self, game: Option<&str>, cx: &mut Context<Self>) {
        self.change(cx, |s| s.onboarded = true);
        match game {
            Some(id) => self.open_and_review(id, cx),
            None => cx.emit(StoreEvent::Navigate(Page::Home)),
        }
    }

    // ------------------------------------------------------------- Import

    /// Takes PGN text. A single game is opened right away.
    pub fn import_pgn(&mut self, text: &str, cx: &mut Context<Self>) {
        let parsed = parse_pgn(text);
        let l = self.settings.lang;
        if parsed.games.is_empty() {
            let msg = match parsed.errors.first() {
                Some(e) => format!("{} {e}", l.t("PGN nicht lesbar –", "Cannot read PGN –")),
                None => l.t("Kein PGN gefunden", "No PGN found").to_owned(),
            };
            self.notify_user(msg, true, cx);
            return;
        }
        let skipped = parsed.errors.len();
        self.take_games(parsed.games, skipped, cx);
    }

    fn take_games(&mut self, games: Vec<Game>, skipped: usize, cx: &mut Context<Self>) {
        let l = self.settings.lang;
        let total = games.len();
        let single = (total == 1).then(|| games[0].id.clone());
        let r = self.library.add(games);
        let Some(added) = self.report(r, cx) else {
            return;
        };
        self.name_openings(cx);
        if added == 0 && skipped == 0 && self.settings.onboarded && single.is_none() {
            let t = l.t(
                "Keine neuen Partien – alles aktuell",
                "No new games – all up to date",
            );
            return self.notify_user(t, false, cx);
        }
        if let Some(g) = single.and_then(|id| self.library.get(&id).cloned()) {
            cx.emit(StoreEvent::OpenGame(g));
            return;
        }
        let mut msg = match l {
            Lang::De => format!("{added} neue Partien ({total} geladen)"),
            Lang::En => format!("{added} new games ({total} loaded)"),
        };
        if skipped > 0 {
            msg += &match l {
                Lang::De => format!(", {skipped} unlesbar"),
                Lang::En => format!(", {skipped} unreadable"),
            };
        }
        self.notify_user(msg, false, cx);
        cx.emit(StoreEvent::Navigate(Page::Library));
    }

    pub fn import_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let mut text = String::new();
        for p in paths {
            match std::fs::read(&p) {
                // Older PGN files are often Latin-1; the moves stay readable.
                Ok(b) => {
                    text.push_str(&String::from_utf8_lossy(&b));
                    text.push_str("\n\n");
                }
                Err(e) => return self.notify_user(format!("{}: {e}", p.display()), true, cx),
            }
        }
        self.import_pgn(&text, cx);
    }

    pub fn import_online(
        &mut self,
        source: Source,
        user: String,
        max: usize,
        cx: &mut Context<Self>,
    ) {
        self.fetch(cx, move || match source {
            Source::ChessCom => import::chesscom(&user, max),
            _ => import::lichess(&user, max),
        });
    }

    pub fn import_link(&mut self, link: String, cx: &mut Context<Self>) {
        self.fetch(cx, move || import::from_link(&link));
    }

    fn fetch(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce() -> anyhow::Result<Vec<Game>> + Send + 'static,
    ) {
        if self.importing {
            return;
        }
        self.importing = true;
        cx.notify();
        let task = cx.background_executor().spawn(async move { f() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.importing = false;
                match s.report(result, cx) {
                    Some(g) if g.is_empty() => {
                        let t = s
                            .settings
                            .lang
                            .t("Keine Partien gefunden", "No games found");
                        s.notify_user(t, true, cx);
                    }
                    Some(g) => s.take_games(g, 0, cx),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------------- Review

    pub fn review(&mut self, ids: impl IntoIterator<Item = String>, cx: &mut Context<Self>) {
        for id in ids {
            let running = self.job.as_ref().is_some_and(|j| j.id == id);
            if !running && !self.queue.contains(&id) {
                self.queue.push_back(id);
            }
        }
        self.next_job(cx);
        cx.notify();
    }

    pub fn cancel_reviews(&mut self, cx: &mut Context<Self>) {
        self.queue.clear();
        self.finished = 0;
        if let Some(j) = &self.job {
            j.cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    fn next_job(&mut self, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            self.queue.clear();
            let t = self.settings.lang.t(
                "Dafür wird Stockfish gebraucht – siehe Einstellungen",
                "This needs Stockfish – see settings",
            );
            return self.notify_user(t, true, cx);
        };
        let Some(game) = std::iter::from_fn(|| self.queue.pop_front())
            .find_map(|id| self.library.get(&id).cloned())
        else {
            return;
        };
        let cfg = ReviewConfig {
            engine,
            depth: self.settings.review_depth,
            workers: self.settings.review_workers,
            hash_mb: self.settings.hash_mb,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            id: game.id.clone(),
            done: 0,
            total: game.plies.len() + 1,
            cancel: cancel.clone(),
        });
        let (tx, mut rx) = mpsc::unbounded();
        let id = game.id.clone();
        thread::spawn(move || {
            let step = tx.clone();
            let r = review_game(&game, &cfg, &cancel, &|a, b| {
                let _ = step.unbounded_send(Progress::Step(a, b));
            });
            let _ = tx.unbounded_send(Progress::Done(Box::new(r)));
        });
        cx.spawn(async move |this, cx| {
            while let Some(p) = rx.next().await {
                let done = matches!(p, Progress::Done(_));
                let r = this.update(cx, |s, cx| s.job_progress(&id, p, cx));
                if done || r.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn job_progress(&mut self, id: &str, p: Progress, cx: &mut Context<Self>) {
        match p {
            Progress::Step(done, total) => {
                if let Some(j) = &mut self.job {
                    (j.done, j.total) = (j.done.max(done), total);
                }
            }
            Progress::Done(result) => {
                let cancelled = self
                    .job
                    .take()
                    .is_some_and(|j| j.cancel.load(Ordering::Relaxed));
                match *result {
                    Ok(review) => {
                        if let Some(g) = self.library.get(id) {
                            let mut g = Game::clone(g);
                            g.review = Some(review);
                            let players = format!("{} – {}", g.white, g.black);
                            self.save_game(g, cx);
                            self.finished += 1;
                            if self.queue.is_empty() {
                                self.announce_reviews(id, &players, cx);
                            }
                        }
                    }
                    Err(_) if cancelled => {}
                    Err(e) => self.notify_user(format!("{e:#}"), true, cx),
                }
                self.next_job(cx);
            }
        }
        cx.notify();
    }

    /// The last review of a batch is done. Whoever is looking at that game sees
    /// the report appear; everyone else gets a way there.
    fn announce_reviews(&mut self, id: &str, players: &str, cx: &mut Context<Self>) {
        if self.settings.sound {
            self.sounds.play(Sound::Success);
        }
        let n = std::mem::take(&mut self.finished);
        let l = self.settings.lang;
        if n > 1 {
            let text = match l {
                Lang::De => format!("{n} Analysen sind fertig"),
                Lang::En => format!("{n} reviews are ready"),
            };
            self.show_toast(text, false, Some(Link::Page(Page::Library)), cx);
        } else if self.viewing.as_deref() != Some(id) {
            let text = format!("{}: {players}", l.t("Analyse fertig", "Review ready"));
            self.show_toast(text, false, Some(Link::Game(id.to_owned())), cx);
        }
    }

    // ------------------------------------------------------------- Engine

    pub fn install_engine(&mut self, cx: &mut Context<Self>) {
        if matches!(self.install, Install::Running(_)) {
            return;
        }
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        let Some(pkg) = engine_install::package_for(os, arch) else {
            let t = self.settings.lang.t(
                "Für dieses System gibt es kein fertiges Paket – bitte eine eigene Engine wählen",
                "No ready-made package for this system – please choose your own engine",
            );
            self.install = Install::Failed(t.into());
            cx.notify();
            return;
        };
        self.install = Install::Running(0.);
        cx.notify();
        let dir = self.dir.join("engine");
        let (tx, mut rx) = mpsc::unbounded();
        thread::spawn(move || {
            let step = tx.clone();
            let mut shown = 0;
            let r = engine_install::install(pkg, os, &dir, |a, b| {
                let pct = a * 100 / b;
                if pct > shown {
                    shown = pct;
                    let _ = step.unbounded_send(Ok(pct as f32 / 100.));
                }
            });
            let _ = tx.unbounded_send(Err(r));
        });
        cx.spawn(async move |this, cx| {
            while let Some(m) = rx.next().await {
                let r = this.update(cx, |s, cx| {
                    match m {
                        Ok(f) => s.install = Install::Running(f),
                        Err(Ok(path)) => {
                            s.install = Install::Idle;
                            s.engine = Some(path);
                            let t = s.settings.lang.t(
                                "Stockfish ist bereit – ab jetzt läuft alles offline",
                                "Stockfish is ready – everything runs offline from now on",
                            );
                            s.notify_user(t, false, cx);
                        }
                        Err(Err(e)) => s.install = Install::Failed(format!("{e:#}").into()),
                    }
                    cx.notify();
                });
                if r.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}
