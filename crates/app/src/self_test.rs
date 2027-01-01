//! `flashchess --self-test`: checks a finished package on the target system.
//!
//! Opens the real window, analyses a short game with the engine it found and
//! exits with 0 if both worked.

use std::{
    process::exit,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
    time::Duration,
};

use flashchess_core::game::parse_pgn;
use gpui::{App, Window};

use crate::store::{StoreEvent, Toast, st, store};

const PGN: &str = "[White \"Self\"]\n[Black \"Test\"]\n[Result \"0-1\"]\n\n1. f3 e5 2. g4 Qh4# 0-1";
const TIMEOUT: Duration = Duration::from_secs(120);
/// This many drawn frames count as proof that output works.
const FRAMES: usize = 3;

static OPENED: AtomicBool = AtomicBool::new(false);
static DRAWN: AtomicUsize = AtomicUsize::new(0);

/// Independent of GPUI, so that a hanging window is noticed too.
pub fn watchdog() {
    thread::spawn(|| {
        thread::sleep(TIMEOUT);
        eprintln!(
            "Self-test: timed out (window opened: {}, frames: {})",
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
        eprintln!("Self-test: no engine found");
        exit(1);
    };
    println!("Engine: {}", engine.display());
    let game = parse_pgn(PGN).games.remove(0);
    let id = game.id.clone();
    store(cx).update(cx, |s, cx| {
        if let Err(e) = s.library.add(vec![game.clone()]) {
            eprintln!("Self-test: {e:#}");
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
                if let Some(Toast {
                    text, error: true, ..
                }) = &s.toast
                {
                    eprintln!("Self-test: {text}");
                    exit(1);
                }
                let review = s.library.get(&id).and_then(|g| g.review.as_ref());
                let frames = DRAWN.load(Ordering::Relaxed);
                if let Some(r) = review
                    && frames >= FRAMES
                {
                    println!("Review: {} · {} moves", r.engine, r.moves.len());
                    println!("Window: {frames} frames drawn");
                    println!("Self-test passed");
                    exit(0);
                }
            });
        }
    })
    .detach();
}
