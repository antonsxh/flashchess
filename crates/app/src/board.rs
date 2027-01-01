//! The chess board: paints on a canvas and handles dragging, clicking,
//! promotion as well as the user's own arrows and marks.

use std::{
    cell::Cell,
    collections::HashMap,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use flashchess_core::{
    export::{cell, piece_svg, svg_rgba},
    game::uci_of,
    review::Class,
    settings::PieceSet,
    shakmaty::{self, Chess, Color, Piece, Position, Role, Square},
};
use gpui::{
    App, Bounds, Context, Corners, EventEmitter, Global, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, RenderImage, Window, canvas, div,
    fill, img, point, prelude::*, px, rgb, size,
};

use crate::{store::st, theme::pal, ui::badge};

#[derive(Clone, Copy, PartialEq)]
pub struct Arrow {
    pub from: Square,
    pub to: Square,
    pub color: Hsla,
    /// Fraction of the square width.
    pub width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    None,
    /// Only moves of this colour.
    Side(Color),
    Both,
    /// Board editor: place pieces freely.
    Edit,
}

pub enum BoardEvent {
    /// Legal move in UCI notation.
    Move(String),
    /// Editor: piece from `from` to `to`; without `to` it was dragged off the board.
    Drag { from: Square, to: Option<Square> },
    /// Editor: plain click.
    Click(Square),
}

struct Drag {
    from: Square,
    at: Point<Pixels>,
    moved: bool,
    /// If the square was already selected, a second click clears the selection.
    reselect: bool,
}

pub struct Board {
    pos: Chess,
    setup: shakmaty::Board,
    last: Option<(Square, Square)>,
    anim: Option<(Instant, Square, Square)>,
    pub side: f32,
    pub flipped: bool,
    pub input: Input,
    pub arrows: Vec<Arrow>,
    pub badge: Option<(Square, Class)>,
    selected: Option<Square>,
    drag: Option<Drag>,
    promotion: Option<(Square, Square)>,
    draw_from: Option<Square>,
    drawn: Vec<(Square, Square)>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl EventEmitter<BoardEvent> for Board {}

const ANIMATION: Duration = Duration::from_millis(140);

impl Board {
    pub fn new() -> Board {
        Board {
            setup: Chess::default().board().clone(),
            pos: Chess::default(),
            last: None,
            anim: None,
            side: 560.,
            flipped: false,
            input: Input::Both,
            arrows: vec![],
            badge: None,
            selected: None,
            drag: None,
            promotion: None,
            draw_from: None,
            drawn: vec![],
            bounds: Rc::default(),
        }
    }

    /// Shows a position. `slide` animates a piece from square to square.
    pub fn show(
        &mut self,
        pos: &Chess,
        last: Option<&str>,
        slide: Option<(Square, Square)>,
        cx: &mut Context<Self>,
    ) {
        let changed = self.pos != *pos;
        self.setup = pos.board().clone();
        self.pos = pos.clone();
        self.last = last.and_then(squares);
        if changed {
            self.anim = slide
                .filter(|_| !cx.reduce_motion())
                .map(|(a, b)| (Instant::now(), a, b));
            self.selected = None;
            self.promotion = None;
            self.drag = None;
            self.drawn.clear();
        }
        cx.notify();
    }

    pub fn show_setup(&mut self, setup: &shakmaty::Board, cx: &mut Context<Self>) {
        self.setup = setup.clone();
        self.last = None;
        self.anim = None;
        cx.notify();
    }

    fn square_at(&self, p: Point<Pixels>) -> Option<Square> {
        let b = self.bounds.get();
        if !b.contains(&p) || self.side <= 0. {
            return None;
        }
        let c = self.side / 8.;
        let x = (((p.x - b.origin.x).as_f32() / c) as u32).min(7);
        let y = (((p.y - b.origin.y).as_f32() / c) as u32).min(7);
        let (f, r) = if self.flipped { (7 - x, y) } else { (x, 7 - y) };
        Some(Square::from_coords(
            shakmaty::File::new(f),
            shakmaty::Rank::new(r),
        ))
    }

    fn may_move(&self, sq: Square) -> bool {
        let Some(piece) = self.setup.piece_at(sq) else {
            return false;
        };
        match self.input {
            Input::None => false,
            Input::Edit => true,
            Input::Both => piece.color == self.pos.turn(),
            Input::Side(c) => piece.color == c && self.pos.turn() == c,
        }
    }

    fn targets(&self, from: Square) -> Vec<Square> {
        self.pos
            .legal_moves()
            .iter()
            .filter(|m| m.from() == Some(from))
            // Castling is represented internally as "king takes rook".
            .filter_map(|m| uci_of(*m).get(2..4)?.parse().ok())
            .collect()
    }

    fn try_move(&mut self, from: Square, to: Square, cx: &mut Context<Self>) -> bool {
        let matches: Vec<String> = self
            .pos
            .legal_moves()
            .iter()
            .filter(|m| m.from() == Some(from))
            .filter(|m| {
                let king_on_rook = m.is_castle() && m.to() == to;
                king_on_rook || uci_of(**m).get(2..4) == Some(to.to_string().as_str())
            })
            .map(|m| uci_of(*m))
            .collect();
        match matches.len() {
            0 => false,
            1 => {
                self.selected = None;
                cx.emit(BoardEvent::Move(matches[0].clone()));
                true
            }
            _ => {
                self.selected = None;
                self.promotion = Some((from, to));
                true
            }
        }
    }

    fn down(&mut self, e: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.drawn.clear();
        cx.notify();
        if self.promotion.take().is_some() {
            return;
        }
        let Some(sq) = self.square_at(e.position) else {
            return;
        };
        if self.input != Input::Edit
            && let Some(from) = self.selected
            && from != sq
            && self.try_move(from, sq, cx)
        {
            return;
        }
        if self.may_move(sq) {
            self.drag = Some(Drag {
                from: sq,
                at: e.position,
                moved: false,
                reselect: self.selected == Some(sq),
            });
            self.selected = Some(sq);
        } else {
            self.selected = None;
            if self.input == Input::Edit {
                cx.emit(BoardEvent::Click(sq));
            }
        }
    }

    fn moved(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.drag {
            d.moved |= (e.position - d.at).magnitude() > 4.;
            if d.moved {
                d.at = e.position;
                cx.notify();
            }
        }
    }

    fn up(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.drag.take() else { return };
        cx.notify();
        let to = self.square_at(e.position);
        if self.input == Input::Edit {
            self.selected = None;
            if !d.moved {
                cx.emit(BoardEvent::Click(d.from));
            } else if to != Some(d.from) {
                cx.emit(BoardEvent::Drag { from: d.from, to });
            }
            return;
        }
        match to {
            Some(t) if t != d.from => {
                if !self.try_move(d.from, t, cx) {
                    self.selected = None;
                }
            }
            Some(_) if d.reselect && !d.moved => self.selected = None,
            _ => {}
        }
    }

    fn draw_start(&mut self, e: &MouseDownEvent, _: &mut Window, _: &mut Context<Self>) {
        self.draw_from = self.square_at(e.position);
        self.selected = None;
    }

    fn draw_end(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let (Some(a), Some(b)) = (self.draw_from.take(), self.square_at(e.position)) {
            match self.drawn.iter().position(|d| *d == (a, b)) {
                Some(i) => drop(self.drawn.remove(i)),
                None => self.drawn.push((a, b)),
            }
            cx.notify();
        }
    }

    fn promote(&mut self, role: Role, cx: &mut Context<Self>) {
        if let Some((from, to)) = self.promotion.take() {
            cx.emit(BoardEvent::Move(format!("{from}{to}{}", role.char())));
            cx.notify();
        }
    }
}

pub fn squares(uci: &str) -> Option<(Square, Square)> {
    Some((uci.get(..2)?.parse().ok()?, uci.get(2..4)?.parse().ok()?))
}

/// Rasterised pieces per set and pixel size.
#[derive(Default)]
struct PieceCache(HashMap<(&'static str, char, u32), Arc<RenderImage>>);

impl Global for PieceCache {}

pub fn piece_image(piece: Piece, px_size: f32, window: &Window, cx: &mut App) -> Arc<RenderImage> {
    piece_image_from(st(cx).settings.pieces, piece, px_size, window, cx)
}

pub fn piece_image_from(
    set: PieceSet,
    piece: Piece,
    px_size: f32,
    window: &Window,
    cx: &mut App,
) -> Arc<RenderImage> {
    // In steps of 8, so that resizing the window does not get out of hand.
    let px = ((px_size * window.scale_factor() / 8.).ceil() as u32 * 8).clamp(16, 512);
    let cache = &mut cx.default_global::<PieceCache>().0;
    cache
        .entry((set.id(), piece.char(), px))
        .or_insert_with(|| {
            let mut data = svg_rgba(piece_svg(set, piece.color, piece.role), px)
                .expect("the embedded pieces are valid");
            for p in data.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            let buffer =
                image::RgbaImage::from_raw(px, px, data).expect("the buffer has the right size");
            Arc::new(RenderImage::new([image::Frame::new(buffer)]))
        })
        .clone()
}

fn paint_arrow(window: &mut Window, origin: Point<Pixels>, c: f32, a: &Arrow, flipped: bool) {
    let center = |s: Square| {
        let (x, y) = cell(s, flipped);
        ((x as f32 + 0.5) * c, (y as f32 + 0.5) * c)
    };
    let ((x1, y1), (x2, y2)) = (center(a.from), center(a.to));
    let len = (x2 - x1).hypot(y2 - y1);
    if len < 1. {
        return;
    }
    let (ux, uy) = ((x2 - x1) / len, (y2 - y1) / len);
    let w = c * a.width / 2.;
    let (head, head_w) = (c * (0.2 + a.width * 0.9), w * 2.3);
    let (start, neck) = (c * 0.3, len - head - c * 0.05);
    let tip = len - c * 0.05;
    let at = |along: f32, side: f32| {
        origin
            + point(
                px(x1 + ux * along - uy * side),
                px(y1 + uy * along + ux * side),
            )
    };
    let mut b = PathBuilder::fill();
    b.add_polygon(
        &[
            at(start, -w),
            at(neck, -w),
            at(neck, -head_w),
            at(tip, 0.),
            at(neck, head_w),
            at(neck, w),
            at(start, w),
        ],
        true,
    );
    if let Ok(path) = b.build() {
        window.paint_path(path, a.color);
    }
}

fn paint_ring(window: &mut Window, center: Point<Pixels>, r: f32, width: f32, color: Hsla) {
    let b = Bounds::centered_at(center, size(px(2. * r), px(2. * r)));
    window.paint_quad(gpui::quad(
        b,
        px(r),
        gpui::transparent_black(),
        px(width),
        color,
        gpui::BorderStyle::Solid,
    ));
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = st(cx).settings.clone();
        let side = self.side;
        let c = side / 8.;
        let flipped = self.flipped;
        let (light, dark) = s.board.colors();
        let (light, dark): (Hsla, Hsla) = (rgb(light).into(), rgb(dark).into());
        let flash: Hsla = rgb(0xffc531).into();

        let slide = self.anim.and_then(|(t, a, b)| {
            let f = t.elapsed().as_secs_f32() / ANIMATION.as_secs_f32();
            (f < 1.).then(|| (1. - (1. - f).powi(3), a, b))
        });
        match slide {
            Some(_) => window.request_animation_frame(),
            None => self.anim = None,
        }

        let dragging = self
            .drag
            .as_ref()
            .filter(|d| d.moved)
            .map(|d| (d.from, d.at));
        let mut pieces = Vec::with_capacity(32);
        let mut floating = None;
        for (sq, piece) in self.setup.clone().iter() {
            let image = piece_image(piece, c, window, cx);
            let (x, y) = cell(sq, flipped);
            let mut at = (x as f32 * c, y as f32 * c);
            if let Some((f, a, b)) = slide
                && sq == b
            {
                let (ax, ay) = cell(a, flipped);
                let from = (ax as f32 * c, ay as f32 * c);
                at = (from.0 + (at.0 - from.0) * f, from.1 + (at.1 - from.1) * f);
            }
            match dragging {
                Some((from, mouse)) if from == sq => floating = Some((mouse, image)),
                _ => pieces.push((at, image)),
            }
        }

        let editing = self.input == Input::Edit;
        let selected = self.selected.filter(|_| !editing);
        let dots: Vec<(Square, bool)> = selected
            .filter(|_| s.legal_dots)
            .map(|f| self.targets(f))
            .unwrap_or_default()
            .into_iter()
            .map(|t| (t, self.setup.piece_at(t).is_some()))
            .collect();
        let check = (!editing && self.pos.is_check())
            .then(|| self.pos.board().king_of(self.pos.turn()))
            .flatten();
        let last = self.last;
        let mut arrows = self.arrows.clone();
        let mut rings = Vec::new();
        for &(a, b) in &self.drawn {
            if a == b {
                rings.push(a);
            } else {
                arrows.push(Arrow {
                    from: a,
                    to: b,
                    color: p.flash.opacity(0.85),
                    width: 0.2,
                });
            }
        }
        let hover = dragging.and_then(|(_, m)| self.square_at(m));
        let bounds = self.bounds.clone();

        let squares_layer = canvas(
            move |b, _, _| bounds.set(b),
            move |b, (), window, _| {
                let o = b.origin;
                let rect = |sq: Square| {
                    let (x, y) = cell(sq, flipped);
                    Bounds::new(
                        o + point(px(x as f32 * c), px(y as f32 * c)),
                        size(px(c), px(c)),
                    )
                };
                for i in 0..64 {
                    let sq = Square::new(i);
                    window.paint_quad(fill(rect(sq), if sq.is_light() { light } else { dark }));
                }
                for sq in last.into_iter().flat_map(|(a, b)| [a, b]) {
                    window.paint_quad(fill(rect(sq), flash.opacity(0.58)));
                }
                if let Some(sq) = selected {
                    window.paint_quad(fill(rect(sq), flash.opacity(0.6)));
                }
                if let Some(sq) = check {
                    window.paint_quad(fill(rect(sq), gpui::red().opacity(0.5)));
                }
                if let Some(sq) = hover {
                    window.paint_quad(fill(rect(sq), gpui::white().opacity(0.3)));
                }
                for &(sq, capture) in &dots {
                    let r = rect(sq);
                    if capture {
                        paint_ring(
                            window,
                            r.center(),
                            c * 0.47,
                            c * 0.08,
                            gpui::black().opacity(0.22),
                        );
                    } else {
                        let d = Bounds::centered_at(r.center(), size(px(c * 0.3), px(c * 0.3)));
                        window.paint_quad(fill(d, gpui::black().opacity(0.2)).corner_radii(px(c)));
                    }
                }
            },
        )
        .absolute()
        .size_full();
        // A separate layer keeps the coordinates below the pieces.
        let pieces_layer = canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                let o = b.origin;
                let center = |sq: Square| {
                    let (x, y) = cell(sq, flipped);
                    o + point(px((x as f32 + 0.5) * c), px((y as f32 + 0.5) * c))
                };
                for ((x, y), image) in &pieces {
                    let b = Bounds::new(o + point(px(*x), px(*y)), size(px(c), px(c)));
                    let _ = window.paint_image(b, b, Corners::default(), image.clone(), 0, false);
                }
                for a in &arrows {
                    paint_arrow(window, o, c, a, flipped);
                }
                for sq in &rings {
                    paint_ring(window, center(*sq), c * 0.46, c * 0.07, flash);
                }
                if let Some((m, image)) = &floating {
                    // The dragged piece is on top of everything and may overlap the edge.
                    let b = Bounds::centered_at(*m, size(px(c * 1.12), px(c * 1.12)));
                    let _ = window.paint_image(b, b, Corners::default(), image.clone(), 0, false);
                }
            },
        )
        .absolute()
        .size_full();

        let at = |sq: Square| {
            let (x, y) = cell(sq, flipped);
            (x as f32 * c, y as f32 * c)
        };
        let coordinates = s.coordinates.then(|| {
            (0..8_u32).flat_map(move |i| {
                let text = |t: char, on_light: bool| {
                    div()
                        .absolute()
                        .text_size(px((c * 0.17).clamp(9., 14.)))
                        .line_height(px(c * 0.2))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(if on_light { dark } else { light })
                        .child(t.to_string())
                };
                let (rank, file) = if flipped { (i + 1, 7 - i) } else { (8 - i, i) };
                [
                    text(char::from(b'0' + rank as u8), i % 2 == 0)
                        .left(px(3.))
                        .top(px(i as f32 * c + 2.)),
                    text(char::from(b'a' + file as u8), i % 2 == 1)
                        .left(px((i + 1) as f32 * c - c * 0.15 - 2.))
                        .top(px(side - c * 0.2 - 3.)),
                ]
            })
        });

        let mark = self
            .badge
            .filter(|_| dragging.is_none())
            .map(|(sq, class)| {
                let (x, y) = at(sq);
                let d = (c * 0.42).max(18.);
                div()
                    .absolute()
                    .left(px((x + c - d * 0.62).min(side - d)))
                    .top(px((y - d * 0.38).max(0.)))
                    .child(badge(class, d).shadow_md())
            });

        let chooser = self.promotion.map(|(_, to)| {
            let (x, y) = at(to);
            let color = self.pos.turn();
            let down = y < side / 2.;
            let roles = [Role::Queen, Role::Knight, Role::Rook, Role::Bishop];
            div()
                .absolute()
                .left(px(x))
                .top(px(if down { 0. } else { side - 4. * c }))
                .w(px(c))
                .flex()
                .flex_col()
                .when(!down, |d| d.flex_col_reverse())
                .bg(gpui::white())
                .rounded(px(8.))
                .shadow_lg()
                .children(roles.map(|role| {
                    div()
                        .id(role.name())
                        .size(px(c))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(flash.opacity(0.5)))
                        .child(img(piece_image(Piece { color, role }, c, window, cx)).size(px(c)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| this.promote(role, cx)))
                }))
        });

        div()
            .id("board")
            .relative()
            .flex_none()
            .size(px(side))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::draw_start))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::draw_end))
            .child(squares_layer)
            .children(coordinates.into_iter().flatten())
            .child(pieces_layer)
            .children(mark)
            .children(chooser)
    }
}
