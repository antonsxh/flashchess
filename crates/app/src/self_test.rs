//! `flashchess --self-test`: prüft ein fertiges Paket auf dem Zielsystem.
//!
//! Öffnet das echte Fenster, analysiert mit der gefundenen Engine eine kurze
//! Partie und beendet sich mit 0, wenn beides geklappt hat.

use std::{
    process::exit,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
    time::Duration,
};

use flashchess_core::game::parse_pgn;
use gpui::{App, Window};

use crate::store::{StoreEvent, st, store};

const PGN: &str = "[White \"Self\"]\n[Black \"Test\"]\n[Result \"0-1\"]\n\n1. f3 e5 2. g4 Qh4# 0-1";
const TIMEOUT: Duration = Duration::from_secs(120);
/// So viele gezeichnete Bilder gelten als Beweis, dass die Ausgabe läuft.
const FRAMES: usize = 3;

static OPENED: AtomicBool = AtomicBool::new(false);
static DRAWN: AtomicUsize = AtomicUsize::new(0);

/// Unabhängig von GPUI, damit auch ein hängendes Fenster auffällt.
pub fn watchdog() {
    thread::spawn(|| {
        thread::sleep(TIMEOUT);
        eprintln!(
            "Selbsttest: Zeitüberschreitung (Fenster geöffnet: {}, Bilder: {})",
            OPENED.load(Ordering::Relaxed),
            DRAWN.load(Ordering::Relaxed),
        );
        exit(1);
    });
}

fn count_frame(window: &Window) {
    window.on_next_frame(|window, _| {
        if DRAWN.fetch_add(1, Ordering::Relaxed) < FRAMES {
            window.refresh();
            count_frame(window);
        }
    });
}

pub fn start(window: &mut Window, cx: &mut App) {
    OPENED.store(true, Ordering::Relaxed);
    count_frame(window);
    let Some(engine) = st(cx).engine.clone() else {
        eprintln!("Selbsttest: keine Engine gefunden");
        exit(1);
    };
    println!("Engine: {}", engine.display());
    let game = parse_pgn(PGN).games.remove(0);
    let id = game.id.clone();
    store(cx).update(cx, |s, cx| {
        if let Err(e) = s.library.add(vec![game.clone()]) {
            eprintln!("Selbsttest: {e:#}");
            exit(1);
        }
        cx.emit(StoreEvent::OpenGame(game.into()));
        s.review([id.clone()], cx);
    });
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            cx.update(|cx| {
                let s = st(cx);
                if let Some((text, true)) = &s.toast {
                    eprintln!("Selbsttest: {text}");
                    exit(1);
                }
                let review = s.library.get(&id).and_then(|g| g.review.as_ref());
                let frames = DRAWN.load(Ordering::Relaxed);
                if let Some(r) = review
                    && frames >= FRAMES
                {
                    println!("Review: {} · {} Züge", r.engine, r.moves.len());
                    println!("Fenster: {frames} Bilder gezeichnet");
                    println!("Selbsttest bestanden");
                    exit(0);
                }
            });
        }
    })
    .detach();
}
