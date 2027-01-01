//! Läuft gegen ein echtes Stockfish: `FLASHCHESS_STOCKFISH=… cargo test`.
//! Ohne Engine werden diese Tests sichtbar übersprungen.

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

use flashchess_core::{
    engine::{Engine, LiveEngine, LiveRequest, LiveUpdate, Score},
    game::{fen_of, parse_fen, parse_pgn, parse_uci},
    play::choose_move,
    review::{Class, ReviewConfig, review_game},
    shakmaty::{Chess, Position},
};

fn engine() -> Option<PathBuf> {
    let path = std::env::var_os("FLASHCHESS_STOCKFISH").map(PathBuf::from);
    if path.is_none() {
        eprintln!("übersprungen: FLASHCHESS_STOCKFISH ist nicht gesetzt");
    }
    path
}

const OPERA: &str = "[White \"Morphy\"]\n[Black \"Duke\"]\n[Result \"1-0\"]\n\n\
1. e4 e5 2. Nf3 d6 3. d4 Bg4 4. dxe5 Bxf3 5. Qxf3 dxe5 6. Bc4 Nf6 7. Qb3 Qe7 8. Nc3 c6 \
9. Bg5 b5 10. Nxb5 cxb5 11. Bxb5+ Nbd7 12. O-O-O Rd8 13. Rxd7 Rxd7 14. Rd1 Qe6 15. Bxd7+ \
Nxd7 16. Qb8+ Nxb8 17. Rd8# 1-0";

#[test]
fn reviews_the_opera_game() {
    let Some(engine) = engine() else { return };
    let game = parse_pgn(OPERA).games.remove(0);
    let cfg = ReviewConfig {
        engine,
        depth: 14,
        workers: 4,
        hash_mb: 16,
    };
    let seen = AtomicUsize::new(0);
    let r = review_game(&game, &cfg, &AtomicBool::new(false), &|_, total| {
        assert_eq!(total, 34);
        seen.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();
    for (p, m) in game.plies.iter().zip(&r.moves) {
        println!(
            "{:8} {:?} {} -{:.1}",
            p.san,
            m.class,
            m.eval.label(),
            m.loss
        );
    }
    println!("{:?}\n{:?}", r.white, r.black);
    assert_eq!(seen.into_inner(), 34);
    assert!(r.engine.starts_with("Stockfish"));
    assert_eq!(r.moves.last().unwrap().eval, Score::Mated(true));
    assert!(r.opening.as_deref().unwrap().starts_with("Philidor"));
    assert!(r.white.accuracy > r.black.accuracy);
    // 16. Db8+!! ist das berühmte Damenopfer.
    assert_eq!(r.moves[30].class, Class::Brilliant);
}

#[test]
fn cancelling_stops_quickly() {
    let Some(engine) = engine() else { return };
    let game = parse_pgn(OPERA).games.remove(0);
    let cfg = ReviewConfig {
        engine,
        depth: 40,
        workers: 2,
        hash_mb: 16,
    };
    let cancel = AtomicBool::new(false);
    let start = std::time::Instant::now();
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(700));
            cancel.store(true, Ordering::Relaxed);
        });
        assert!(review_game(&game, &cfg, &cancel, &|_, _| {}).is_err());
    });
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn live_engine_switches_positions() {
    let Some(engine) = engine() else { return };
    let (tx, rx) = mpsc::channel();
    let live = LiveEngine::start(engine, move |u| drop(tx.send(u)));
    let req = |tag, fen: &str, depth| LiveRequest {
        tag,
        fen: fen.into(),
        multipv: 3,
        depth,
        threads: 1,
        hash_mb: 16,
    };
    let start = fen_of(&Chess::default());
    assert!(live.search(req(1, &start, 60)));
    std::thread::sleep(Duration::from_millis(400));
    // Matt in 1 für Schwarz; die alte Suche muss dafür weichen.
    let mate = "rnbqkbnr/pppp1ppp/8/4p3/6P1/5P2/PPPPP2P/RNBQKBNR b KQkq - 0 2";
    assert!(live.search(req(2, mate, 10)));
    loop {
        match rx
            .recv_timeout(Duration::from_secs(10))
            .expect("Antwort der Engine")
        {
            LiveUpdate::Done { tag, analysis } => {
                assert_eq!(tag, 2);
                assert_eq!(analysis.lines[0].score, Score::Mate(-1));
                assert_eq!(analysis.lines[0].pv[0], "d8h4");
                break;
            }
            LiveUpdate::Failed(e) => panic!("{e}"),
            LiveUpdate::Info { .. } => {}
        }
    }
}

#[test]
fn bots_of_every_strength_play_legal_moves() {
    let Some(path) = engine() else { return };
    let mut e = Engine::spawn(&path, 1, 16).unwrap();
    let cancel = AtomicBool::new(false);
    for elo in [400, 1000, 1350, 2600, 3600] {
        for fen in [
            fen_of(&Chess::default()),
            "8/P6k/8/8/8/8/8/K7 w - - 0 1".to_owned(),
        ] {
            let pos = parse_fen(&fen).unwrap();
            let m = choose_move(&mut e, &pos, elo, &cancel).unwrap();
            assert!(pos.is_legal(parse_uci(&pos, &m).unwrap()), "{elo}: {m}");
        }
    }
}
