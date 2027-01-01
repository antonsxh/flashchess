//! Training: puzzles, daily puzzle, own mistakes, Woodpecker, openings.

use std::time::{Duration, Instant};

use flashchess_core::{
    coach,
    game::{line_to_san, numbered_line, parse_fen, parse_uci, san_of},
    lang::Lang,
    openings::book,
    play::random_unit,
    puzzles::{self, Puzzle, Theme, Woodpecker, today},
    shakmaty::{Chess, Color, Position},
    stats::my_color,
};
use gpui::{
    Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyBinding, Window, actions, div,
    prelude::*, px,
};

use crate::{
    board::{Arrow, Board, BoardEvent, Input, squares},
    input::{InputEvent, TextInput},
    sound::Sound,
    store::{lang, move_sound, play_sound, st, store},
    theme::{class_color, pal},
    ui::{Kind, button, card, col, h2, icon, muted, progress, row, stat},
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Puzzles,
    Daily,
    Mistakes,
    Woodpecker,
    Openings,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Playing,
    Wrong,
    /// The user asked for the solution; an arrow points it out.
    Shown,
    Solved,
}

/// A given sequence of moves; the user plays every other one.
struct Session {
    puzzle: Puzzle,
    pos: Chess,
    step: usize,
    /// Plies with `i % 2 == parity` belong to the user.
    parity: usize,
    state: State,
    failed: bool,
    recorded: bool,
    hint: bool,
    started: Instant,
    /// Openings only: key and name.
    line: Option<(String, String)>,
}

pub struct TrainingView {
    board: Entity<Board>,
    tab: Tab,
    theme: Option<Theme>,
    session: Option<Session>,
    mistakes: Vec<Puzzle>,
    mistake_index: usize,
    search: Entity<TextInput>,
    side: Color,
    serial: u64,
    focus: FocusHandle,
}

actions!(training, [NextPuzzle]);

pub fn bind_keys(cx: &mut gpui::App) {
    cx.bind_keys([KeyBinding::new("enter", NextPuzzle, Some("Training"))]);
}

impl Focusable for TrainingView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TrainingView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let board = cx.new(|_| {
            let mut b = Board::new();
            b.input = Input::None;
            b
        });
        cx.subscribe(&board, |this, _, e, cx| {
            if let BoardEvent::Move(uci) = e {
                this.answer(uci, cx);
            }
        })
        .detach();
        let search = cx.new(|cx| {
            TextInput::new(
                (
                    "Eröffnung suchen, z. B. Sicilian",
                    "Search openings, e.g. Sicilian",
                ),
                "",
                cx,
            )
        });
        cx.subscribe(&search, |_, _, e, cx| {
            if matches!(e, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&store(cx), |_, _, cx| cx.notify()).detach();
        // The first puzzle only starts once the page is opened.
        TrainingView {
            board,
            tab: Tab::Puzzles,
            theme: None,
            session: None,
            mistakes: vec![],
            mistake_index: 0,
            search,
            side: Color::White,
            serial: 0,
            focus: cx.focus_handle(),
        }
    }

    /// On entering the page: there may be new mistakes to practise.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.tab == Tab::Mistakes && self.session.is_none() {
            self.collect_mistakes(cx);
        }
        if self.session.is_none() {
            self.next(cx);
        }
    }

    /// Moves on once the current puzzle is solved.
    fn next_puzzle(&mut self, cx: &mut Context<Self>) {
        let solved = self
            .session
            .as_ref()
            .is_some_and(|s| s.state == State::Solved);
        if !solved || matches!(self.tab, Tab::Openings | Tab::Daily) {
            return;
        }
        if self.tab == Tab::Mistakes {
            self.mistake_index += 1;
        }
        self.next(cx);
    }

    fn collect_mistakes(&mut self, cx: &mut Context<Self>) {
        let s = st(cx);
        self.mistakes = s
            .library
            .games()
            .iter()
            .filter(|g| g.review.is_some())
            .flat_map(|g| match my_color(g, &s.settings) {
                Some(c) => puzzles::from_game(g, Some(c)),
                None => vec![],
            })
            .filter(|p| !s.training.solved.contains(&p.id))
            .collect();
        self.mistake_index = 0;
    }

    fn select(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.session = None;
        if tab == Tab::Mistakes {
            self.collect_mistakes(cx);
        }
        self.next(cx);
        if self.session.is_none() {
            self.serial += 1;
            self.board.update(cx, |b, cx| {
                b.input = Input::None;
                b.arrows.clear();
                b.show(&Chess::default(), None, None, cx);
            });
        }
        cx.notify();
    }

    /// Next puzzle of the current section.
    fn next(&mut self, cx: &mut Context<Self>) {
        let puzzle = match self.tab {
            Tab::Puzzles => Some(st(cx).training.next(self.theme, random_unit()).clone()),
            Tab::Daily => Some(puzzles::daily(today()).clone()),
            Tab::Mistakes => self.mistakes.get(self.mistake_index).cloned(),
            Tab::Woodpecker => st(cx)
                .training
                .woodpecker
                .as_ref()
                .and_then(Woodpecker::puzzle)
                .cloned(),
            Tab::Openings => None,
        };
        match puzzle {
            Some(p) => self.begin(p, None, cx),
            None => self.session = None,
        }
        cx.notify();
    }

    fn begin(
        &mut self,
        puzzle: Puzzle,
        line: Option<(String, String, Color)>,
        cx: &mut Context<Self>,
    ) {
        let Ok(pos) = parse_fen(&puzzle.fen) else {
            return;
        };
        let parity = match &line {
            Some((_, _, side)) => usize::from(side.is_black()),
            None => usize::from(puzzle.prelude),
        };
        let me = if parity == 0 {
            pos.turn()
        } else {
            pos.turn().other()
        };
        self.board.update(cx, |b, cx| {
            b.flipped = me.is_black();
            b.input = Input::None;
            b.arrows.clear();
            b.show(&pos, None, None, cx);
        });
        self.session = Some(Session {
            puzzle,
            pos,
            step: 0,
            parity,
            state: State::Playing,
            failed: false,
            recorded: false,
            hint: false,
            started: Instant::now(),
            line: line.map(|(k, n, _)| (k, n)),
        });
        self.serial += 1;
        self.advance(Duration::from_millis(600), cx);
    }

    /// Plays the opponent's moves or hands the board to the user.
    fn advance(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let Some(s) = &self.session else { return };
        if s.step >= s.puzzle.moves.len() {
            return self.complete(cx);
        }
        if s.step % 2 == s.parity {
            let turn = s.pos.turn();
            self.board.update(cx, |b, cx| {
                b.input = Input::Side(turn);
                cx.notify();
            });
            return;
        }
        let serial = self.serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |t, cx| {
                if t.serial != serial {
                    return;
                }
                let Some(uci) = t
                    .session
                    .as_ref()
                    .and_then(|s| s.puzzle.moves.get(s.step).cloned())
                else {
                    return;
                };
                t.push(&uci, true, cx);
                t.advance(Duration::from_millis(400), cx);
            });
        })
        .detach();
    }

    fn push(&mut self, uci: &str, slide: bool, cx: &mut Context<Self>) {
        let Some(s) = &mut self.session else { return };
        let Ok(m) = parse_uci(&s.pos, uci) else {
            return;
        };
        move_sound(&san_of(&s.pos, m), cx);
        s.pos.play_unchecked(m);
        s.step += 1;
        s.hint = false;
        let pos = s.pos.clone();
        let slide = slide.then(|| squares(uci)).flatten();
        self.board.update(cx, |b, cx| {
            b.input = Input::None;
            b.arrows.clear();
            b.show(&pos, Some(uci), slide, cx);
        });
        cx.notify();
    }

    fn answer(&mut self, uci: &str, cx: &mut Context<Self>) {
        let Some(s) = &mut self.session else { return };
        let Some(expected) = s.puzzle.moves.get(s.step).cloned() else {
            return;
        };
        // In mate puzzles every mate counts, not just the one in the solution.
        let mates = s.line.is_none()
            && parse_uci(&s.pos, uci).is_ok_and(|m| {
                let mut after = s.pos.clone();
                after.play_unchecked(m);
                after.is_checkmate()
            });
        if uci == expected || mates {
            s.state = State::Playing;
            if mates {
                s.puzzle.moves.truncate(s.step);
                s.puzzle.moves.push(uci.to_owned());
            }
            self.push(uci, false, cx);
            return self.advance(Duration::from_millis(400), cx);
        }
        s.failed = true;
        s.state = State::Wrong;
        play_sound(Sound::Fail, cx);
        self.record(false, cx);
        cx.notify();
    }

    fn complete(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &mut self.session else { return };
        s.state = State::Solved;
        let ok = !s.failed;
        if ok {
            play_sound(Sound::Success, cx);
        }
        self.record(ok, cx);
        cx.notify();
    }

    /// Only the first outcome is rated: a mistake or a flawless solution.
    fn record(&mut self, ok: bool, cx: &mut Context<Self>) {
        let tab = self.tab;
        let Some(s) = &mut self.session else { return };
        let day = today();
        if let Some((key, _)) = &s.line {
            if s.state == State::Solved {
                let key = key.clone();
                store(cx).update(cx, |st, cx| st.train(cx, |t| t.record_line(&key, ok, day)));
            }
            return;
        }
        if s.recorded {
            return;
        }
        s.recorded = true;
        let puzzle = s.puzzle.clone();
        let seconds = s.started.elapsed().as_secs().min(600) as u32;
        store(cx).update(cx, |st, cx| {
            st.train(cx, |t| {
                t.record(&puzzle, ok, matches!(tab, Tab::Puzzles | Tab::Daily), day);
                if tab == Tab::Daily && ok {
                    t.daily_done = day;
                }
                if tab == Tab::Woodpecker
                    && let Some(w) = &mut t.woodpecker
                {
                    w.record(ok, seconds);
                }
            });
        });
    }

    fn show_solution(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &mut self.session else { return };
        s.failed = true;
        s.state = State::Shown;
        let arrow = s.puzzle.moves.get(s.step).and_then(|u| squares(u));
        self.record(false, cx);
        self.board.update(cx, |b, cx| {
            let color = class_color(flashchess_core::review::Class::Best);
            b.arrows = arrow
                .map(|(from, to)| Arrow {
                    from,
                    to,
                    color,
                    width: 0.2,
                })
                .into_iter()
                .collect();
            cx.notify();
        });
        cx.notify();
    }

    fn start_line(&mut self, index: usize, cx: &mut Context<Self>) {
        let o = &book().openings[index];
        let side = self.side;
        let key = format!("{}:{}", side.char(), o.ucis.join(" "));
        let puzzle = Puzzle {
            id: key.clone(),
            fen: flashchess_core::game::fen_of(&Chess::default()),
            moves: o.ucis.clone(),
            prelude: false,
            rating: 0,
            themes: vec![],
        };
        self.begin(
            puzzle,
            Some((key, format!("{} · {}", o.eco, o.name), side)),
            cx,
        );
        cx.notify();
    }

    fn session_card(&self, s: &Session, cx: &Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        let waiting = s.step % 2 == s.parity;
        let turn = s.pos.turn();
        let (title, color, image) = match s.state {
            State::Solved if s.failed => (
                l.t(
                    "Geschafft – beim nächsten Mal fehlerfrei",
                    "Done – flawless next time",
                ),
                p.flash,
                "check.svg",
            ),
            State::Solved => (l.t("Richtig gelöst!", "Solved!"), p.good, "check.svg"),
            State::Wrong => (
                l.t("Nicht ganz – versuch es weiter", "Not quite – keep trying"),
                p.bad,
                "x.svg",
            ),
            State::Shown => (
                l.t(
                    "Das ist die Idee – spiel sie auf dem Brett",
                    "This is the idea – play it on the board",
                ),
                p.flash,
                "lightbulb.svg",
            ),
            State::Playing if waiting => (
                turn.fold_wb(
                    l.t("Weiß am Zug", "White to move"),
                    l.t("Schwarz am Zug", "Black to move"),
                ),
                p.muted,
                "target.svg",
            ),
            State::Playing => ("…", p.muted, "clock.svg"),
        };
        let solved = s.state == State::Solved;
        let hint = s
            .hint
            .then(|| {
                s.puzzle
                    .moves
                    .get(s.step)
                    .map(|u| coach::hint(l, &s.pos, u))
            })
            .flatten();
        let solution = solved.then(|| {
            let start = parse_fen(&s.puzzle.fen).unwrap_or_default();
            l.san(&numbered_line(
                &start,
                &line_to_san(&start, &s.puzzle.moves, 40),
            ))
        });
        let themes: Vec<_> = s.puzzle.themes.iter().map(|t| t.name(l)).collect();
        card(cx)
            .flex_none()
            .border_color(color)
            .child(row().child(icon(image, 20., color)).child(h2(title)))
            .when_some(s.line.as_ref(), |d, (_, name)| {
                d.child(
                    div()
                        .text_size(px(14.))
                        .text_color(p.flash)
                        .child(name.clone()),
                )
            })
            .when_some(hint, |d, h| d.child(div().text_size(px(14.)).child(h)))
            .when_some(solution, |d, t| d.child(muted(t, cx)))
            .when(solved && !themes.is_empty(), |d| {
                d.child(muted(
                    format!("{} · {}", s.puzzle.rating, themes.join(", ")),
                    cx,
                ))
            })
            .child(
                row()
                    .when(!solved, |d| {
                        d.child(
                            button("hint", l.t("Tipp", "Hint"))
                                .icon("lightbulb.svg")
                                .disabled(!waiting)
                                .on_click(cx.listener(|t, _, _, cx| {
                                    if let Some(s) = &mut t.session {
                                        s.hint = true;
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            button("solution", l.t("Lösung", "Solution"))
                                .icon("eye.svg")
                                .disabled(!waiting)
                                .on_click(cx.listener(|t, _, _, cx| t.show_solution(cx))),
                        )
                    })
                    .when(
                        solved && !matches!(self.tab, Tab::Openings | Tab::Daily),
                        |d| {
                            d.child(
                                button("next", l.t("Nächste Aufgabe", "Next puzzle"))
                                    .primary()
                                    .icon("arrow-right.svg")
                                    .tip(l.t("Eingabetaste", "Press Enter"))
                                    .on_click(cx.listener(|t, _, _, cx| t.next_puzzle(cx))),
                            )
                        },
                    )
                    .when(solved && self.tab == Tab::Openings, |d| {
                        d.child(
                            button("repeat", l.t("Noch einmal", "Once more"))
                                .primary()
                                .icon("rotate-ccw.svg")
                                .on_click(cx.listener(|t, _, _, cx| {
                                    let Some(s) = t.session.take() else { return };
                                    let side = if s.parity == 0 {
                                        Color::White
                                    } else {
                                        Color::Black
                                    };
                                    let line = s.line.map(|(k, n)| (k, n, side));
                                    t.begin(s.puzzle, line, cx);
                                })),
                        )
                    }),
            )
    }

    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        let t = &st(cx).training;
        match self.tab {
            Tab::Puzzles => {
                let rate = if t.attempts > 0 {
                    f64::from(t.correct) / f64::from(t.attempts) * 100.
                } else {
                    0.
                };
                let theme = |id: usize, label: &str, v: Option<Theme>| {
                    button(("theme", id), label.to_owned())
                        .kind(Kind::Ghost)
                        .selected(self.theme == v)
                        .on_click(cx.listener(move |t, _, _, cx| {
                            t.theme = v;
                            t.next(cx);
                        }))
                };
                col()
                    .child(
                        card(cx).flex_none().child(
                            div()
                                .flex()
                                .justify_between()
                                .child(stat(
                                    format!("{:.0}", t.rating),
                                    l.t("Wertung", "Rating"),
                                    cx,
                                ))
                                .child(stat(t.correct.to_string(), l.t("Gelöst", "Solved"), cx))
                                .child(stat(format!("{rate:.0} %"), l.t("Quote", "Success"), cx))
                                .child(stat(
                                    t.current_streak(today()).to_string(),
                                    l.t("Tage", "Days"),
                                    cx,
                                )),
                        ),
                    )
                    .child(
                        card(cx).child(muted(l.t("Motiv", "Theme"), cx)).child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(3.))
                                .child(theme(99, l.t("Gemischt", "Mixed"), None))
                                .children(
                                    Theme::ALL
                                        .iter()
                                        .enumerate()
                                        .map(|(i, t)| theme(i, t.name(l), Some(*t))),
                                ),
                        ),
                    )
            }
            Tab::Daily => {
                let done = t.daily_done == today();
                col().child(
                    card(cx)
                        .child(
                            row()
                                .child(icon("flame.svg", 26., if done { p.flash } else { p.muted }))
                                .child(stat(
                                    t.current_streak(today()).to_string(),
                                    l.t("Tage in Folge", "Day streak"),
                                    cx,
                                )),
                        )
                        .child(muted(
                            if done {
                                l.t(
                                    "Für heute erledigt. Morgen wartet eine neue Aufgabe.",
                                    "Done for today. A new puzzle awaits tomorrow.",
                                )
                            } else {
                                l.t(
                                    "Jeden Tag eine neue Aufgabe, für alle dieselbe.",
                                    "One new puzzle a day, the same for everyone.",
                                )
                            },
                            cx,
                        )),
                )
            }
            Tab::Mistakes => {
                let n = self.mistakes.len();
                let text = if n == 0 {
                    l.t(
                        "Hier erscheinen Stellungen, in denen du selbst einen klaren Gewinnzug übersehen hast. Analysiere dafür eigene Partien.",
                        "Positions where you missed a clear best move show up here. Review some of your own games first.",
                    )
                    .to_owned()
                } else {
                    let at = (self.mistake_index + 1).min(n);
                    format!(
                        "{at} / {n} {}",
                        l.t("aus deinen Partien", "from your games")
                    )
                };
                col().child(
                    card(cx)
                        .child(h2(l.t("Deine eigenen Fehler", "Your own mistakes")))
                        .child(muted(text, cx)),
                )
            }
            Tab::Woodpecker => self.woodpecker(t.woodpecker.as_ref(), cx),
            Tab::Openings => self.openings(cx),
        }
    }

    fn woodpecker(&self, w: Option<&Woodpecker>, cx: &Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        let rating = st(cx).training.rating as u32;
        let create = |id: usize, label: &str, theme: Option<Theme>| {
            button(("wp", id), label.to_owned())
                .kind(Kind::Ghost)
                .on_click(cx.listener(move |t, _, _, cx| {
                    store(cx).update(cx, |s, cx| {
                        s.train(cx, |t| {
                            t.woodpecker = Some(Woodpecker::new(theme, rating, 40))
                        });
                    });
                    t.next(cx);
                }))
        };
        let intro = card(cx)
            .child(h2(l.t("Woodpecker-Methode", "Woodpecker method")))
            .child(muted(
                l.t(
                    "Löse denselben Satz aus 40 Aufgaben mehrmals hintereinander – jedes Mal schneller. So werden Motive zum Reflex.",
                    "Solve the same set of 40 puzzles over and over, faster each time, until the patterns become reflexes.",
                ),
                cx,
            ));
        match w {
            None => col().child(intro).child(
                card(cx)
                    .child(muted(l.t("Neuer Satz", "New set"), cx))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(3.))
                            .child(create(99, l.t("Gemischt", "Mixed"), None))
                            .children(
                                Theme::ALL
                                    .iter()
                                    .enumerate()
                                    .map(|(i, t)| create(i, t.name(l), Some(*t))),
                            ),
                    ),
            ),
            Some(w) => {
                let name = w.theme.map_or(l.t("Gemischt", "Mixed"), |t| t.name(l));
                let n = w.ids.len().max(1);
                col().child(
                    card(cx)
                        .child(h2(format!(
                            "{name} · {} {}",
                            l.t("Durchgang", "Cycle"),
                            w.history.len() + 1
                        )))
                        .child(progress(w.index as f32 / n as f32, p.accent, cx))
                        .child(muted(
                            format!(
                                "{} / {n} · {} {}",
                                w.index,
                                w.current.correct,
                                l.t("richtig", "correct")
                            ),
                            cx,
                        ))
                        .children(w.history.iter().enumerate().rev().take(6).map(|(i, c)| {
                            row()
                                .child(muted(
                                    format!("{} {}", l.t("Durchgang", "Cycle"), i + 1),
                                    cx,
                                ))
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .child(format!("{} / {}", c.correct, c.total)),
                                )
                                .child(div().text_size(px(13.)).child(format!(
                                    "{}:{:02} min",
                                    c.seconds / 60,
                                    c.seconds % 60
                                )))
                        }))
                        .child(
                            row().child(
                                button("drop", l.t("Satz verwerfen", "Discard set"))
                                    .icon("trash-2.svg")
                                    .on_click(cx.listener(|t, _, _, cx| {
                                        store(cx).update(cx, |s, cx| {
                                            s.train(cx, |t| t.woodpecker = None)
                                        });
                                        t.select(Tab::Woodpecker, cx);
                                    })),
                            ),
                        ),
                )
            }
        }
    }

    fn openings(&self, cx: &Context<Self>) -> Div {
        let l = lang(cx);
        let p = pal(cx);
        let day = today();
        let query = self.search.read(cx).text();
        let side = self.side;
        let key = |i: usize| format!("{}:{}", side.char(), book().openings[i].ucis.join(" "));
        let lines = &st(cx).training.lines;
        // Without a search, due repetitions are at the top.
        let mut hits = book().search(&query, 5);
        if query.trim().is_empty() {
            hits = book().popular(5);
        }
        hits.sort_by_key(|&i| match lines.get(&key(i)) {
            Some(x) if x.due_day <= day => 0,
            Some(_) => 2,
            None => 1,
        });
        hits.truncate(60);
        let due = lines.values().filter(|x| x.due_day <= day).count();
        let side_button = |id: &'static str, label: &str, c: Color| {
            button(id, label.to_owned())
                .kind(Kind::Ghost)
                .selected(side == c)
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.side = c;
                    cx.notify();
                }))
        };
        col()
            .flex_1()
            .min_h_0()
            .child(self.search.clone())
            .child(
                row()
                    .flex_none()
                    .gap(px(4.))
                    .child(side_button("ow", l.t("Weiß", "White"), Color::White))
                    .child(side_button("ob", l.t("Schwarz", "Black"), Color::Black))
                    .child(div().flex_1())
                    .child(muted(format!("{due} {}", l.t("fällig", "due")), cx)),
            )
            .child(
                div()
                    .id("lines")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(4.))
                    .overflow_y_scroll()
                    .children(hits.into_iter().map(|i| {
                        let o = &book().openings[i];
                        let level = lines.get(&key(i)).copied();
                        let is_due = level.is_some_and(|x| x.due_day <= day);
                        div()
                            .id(("line", i))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(9.))
                            .px(px(10.))
                            .h(px(42.))
                            .rounded(px(8.))
                            .bg(p.panel)
                            .border_1()
                            .border_color(if is_due { p.flash } else { p.border })
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.raised))
                            .child(
                                div()
                                    .w(px(32.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.flash)
                                    .child(o.eco),
                            )
                            .child(div().flex_1().truncate().text_size(px(13.)).child(o.name))
                            .child(row().gap(px(2.)).children((0..5).map(|k| {
                                let on = level.is_some_and(|x| x.level > k);
                                div().size(px(6.)).rounded_full().bg(if on {
                                    p.good
                                } else {
                                    p.hover
                                })
                            })))
                            .on_click(cx.listener(move |t, _, _, cx| t.start_line(i, cx)))
                    })),
            )
    }
}

impl Render for TrainingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l: Lang = lang(cx);
        let view = window.viewport_size();
        let side = (view.height.as_f32() - 108.)
            .min(view.width.as_f32() - crate::sidebar_width(window) - 480.)
            .clamp(280., 1100.);
        let side = (side / 8.).floor() * 8.;
        self.board.update(cx, |b, _| b.side = side);
        let tab = |id: &'static str, label: &str, t: Tab| {
            button(id, label.to_owned())
                .kind(Kind::Ghost)
                .selected(self.tab == t)
                .on_click(cx.listener(move |this, _, _, cx| this.select(t, cx)))
        };
        div()
            .key_context("Training")
            .track_focus(&self.focus)
            .on_action(cx.listener(|t, _: &NextPuzzle, _, cx| t.next_puzzle(cx)))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(20.))
            .child(
                row()
                    .gap(px(4.))
                    .flex_none()
                    .justify_center()
                    .child(tab("t1", l.t("Aufgaben", "Puzzles"), Tab::Puzzles))
                    .child(tab("t2", l.t("Tagesaufgabe", "Daily puzzle"), Tab::Daily))
                    .child(tab(
                        "t3",
                        l.t("Eigene Fehler", "My mistakes"),
                        Tab::Mistakes,
                    ))
                    .child(tab("t4", "Woodpecker", Tab::Woodpecker))
                    .child(tab("t5", l.t("Eröffnungen", "Openings"), Tab::Openings)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .justify_center()
                    .gap(px(22.))
                    .child(self.board.clone())
                    .child(
                        col()
                            .id("training-side")
                            .w(px(400.))
                            .flex_none()
                            .h_full()
                            .overflow_y_scroll()
                            .children(self.session.as_ref().map(|s| self.session_card(s, cx)))
                            .child(self.sidebar(cx)),
                    ),
            )
    }
}
