//! The board as PNG and whole games as animated GIF.

use std::{fmt::Write as _, io::Cursor};

use anyhow::{Context, Result};
use image::{
    Delay, Frame, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
};
use resvg::{tiny_skia, usvg};
use shakmaty::{Chess, Color, Position, Role, Square};

use crate::{
    game::{Game, parse_uci},
    settings::{BoardTheme, PieceSet},
    tr,
};

macro_rules! piece_set {
    ($dir:literal, $role:expr, $color:expr) => {
        match ($color, $role) {
            (Color::White, Role::King) => {
                include_str!(concat!("../assets/pieces/", $dir, "/wK.svg"))
            }
            (Color::White, Role::Queen) => {
                include_str!(concat!("../assets/pieces/", $dir, "/wQ.svg"))
            }
            (Color::White, Role::Rook) => {
                include_str!(concat!("../assets/pieces/", $dir, "/wR.svg"))
            }
            (Color::White, Role::Bishop) => {
                include_str!(concat!("../assets/pieces/", $dir, "/wB.svg"))
            }
            (Color::White, Role::Knight) => {
                include_str!(concat!("../assets/pieces/", $dir, "/wN.svg"))
            }
            (Color::White, Role::Pawn) => {
                include_str!(concat!("../assets/pieces/", $dir, "/wP.svg"))
            }
            (Color::Black, Role::King) => {
                include_str!(concat!("../assets/pieces/", $dir, "/bK.svg"))
            }
            (Color::Black, Role::Queen) => {
                include_str!(concat!("../assets/pieces/", $dir, "/bQ.svg"))
            }
            (Color::Black, Role::Rook) => {
                include_str!(concat!("../assets/pieces/", $dir, "/bR.svg"))
            }
            (Color::Black, Role::Bishop) => {
                include_str!(concat!("../assets/pieces/", $dir, "/bB.svg"))
            }
            (Color::Black, Role::Knight) => {
                include_str!(concat!("../assets/pieces/", $dir, "/bN.svg"))
            }
            (Color::Black, Role::Pawn) => {
                include_str!(concat!("../assets/pieces/", $dir, "/bP.svg"))
            }
        }
    };
}

/// SVG source of a piece.
pub fn piece_svg(set: PieceSet, color: Color, role: Role) -> &'static str {
    match set {
        PieceSet::Cburnett => piece_set!("cburnett", role, color),
        PieceSet::Merida => piece_set!("merida", role, color),
        PieceSet::Chessnut => piece_set!("chessnut", role, color),
    }
}

pub const FONT_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
pub const FONT_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
pub const FONT_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
pub const FONT_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");

#[derive(Clone, Copy)]
pub struct Look {
    pub theme: BoardTheme,
    pub pieces: PieceSet,
    pub flipped: bool,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Square in image coordinates (column, row); the UI uses this too.
pub fn cell(sq: Square, flipped: bool) -> (u32, u32) {
    let (f, r) = (sq.file().to_u32(), sq.rank().to_u32());
    if flipped { (7 - f, r) } else { (f, 7 - r) }
}

const CELL: u32 = 60;

fn board_svg(pos: &Chess, last: Option<&str>, look: Look, caption: Option<(&str, &str)>) -> String {
    let (light, dark) = look.theme.colors();
    let side = CELL * 8;
    let bar = if caption.is_some() { 30 } else { 0 };
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{side}\" height=\"{}\">",
        side + 2 * bar
    );
    if let Some((top, bottom)) = caption {
        let _ = write!(
            s,
            "<rect width=\"100%\" height=\"100%\" fill=\"#141415\"/>\
             <g font-family=\"Inter\" font-weight=\"600\" font-size=\"14\" fill=\"#ededee\">\
             <text x=\"10\" y=\"20\">{}</text><text x=\"10\" y=\"{}\">{}</text></g>",
            escape(top),
            side + bar + 20,
            escape(bottom)
        );
    }
    let marked: Vec<Square> = last
        .filter(|u| u.len() >= 4)
        .map(|u| {
            [&u[..2], &u[2..4]]
                .iter()
                .filter_map(|t| t.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    for i in 0..64 {
        let sq = Square::new(i);
        let (x, y) = cell(sq, look.flipped);
        let (x, y) = (x * CELL, y * CELL + bar);
        let fill = if sq.is_light() { light } else { dark };
        let _ = write!(
            s,
            "<rect x=\"{x}\" y=\"{y}\" width=\"{CELL}\" height=\"{CELL}\" fill=\"#{fill:06x}\"/>"
        );
        if marked.contains(&sq) {
            let _ = write!(
                s,
                "<rect x=\"{x}\" y=\"{y}\" width=\"{CELL}\" height=\"{CELL}\" fill=\"#ffc531\" fill-opacity=\".5\"/>"
            );
        }
    }
    for (sq, p) in pos.board().iter() {
        let (x, y) = cell(sq, look.flipped);
        let svg = piece_svg(look.pieces, p.color, p.role);
        let _ = write!(
            s,
            "<image x=\"{}\" y=\"{}\" width=\"{CELL}\" height=\"{CELL}\" href=\"data:image/svg+xml;base64,{}\"/>",
            x * CELL,
            y * CELL + bar,
            base64(svg.as_bytes())
        );
    }
    s.push_str("</svg>");
    s
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The exports only use one font, so there is nothing to choose from.
struct Inter;

impl usvg::FontResolver for Inter {
    fn select_font(&self, _: &usvg::Font) -> Option<usvg::FontKey> {
        Some(usvg::FontKey(0))
    }

    fn select_fallback(
        &self,
        _: char,
        _: &usvg::Font,
        _: &[usvg::FontKey],
    ) -> Option<usvg::FontKey> {
        None
    }

    fn load(&self, _: usvg::FontKey) -> Option<usvg::FontData> {
        Some(usvg::FontData::new(FONT_SEMIBOLD, 0))
    }
}

fn parse(svg: &str) -> Result<usvg::Tree> {
    let resolvers = usvg::Resolvers {
        font: &Inter,
        ..Default::default()
    };
    Ok(usvg::Tree::from_str(
        svg,
        &usvg::Options::default(),
        &resolvers,
    )?)
}

fn render(tree: &usvg::Tree, scale: f32) -> Result<tiny_skia::Pixmap> {
    let size = tree.size();
    let (w, h) = (
        (size.width() * scale) as u32,
        (size.height() * scale) as u32,
    );
    let mut map = tiny_skia::Pixmap::new(w, h)
        .with_context(|| tr!("Bildgröße ungültig", "Invalid image size"))?;
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut map.as_mut(),
    );
    Ok(map)
}

/// Renders any SVG to PNG; used for the app icon.
pub fn svg_to_png(svg: &str, width: u32) -> Result<Vec<u8>> {
    let tree = parse(svg)?;
    Ok(render(&tree, width as f32 / tree.size().width())?.encode_png()?)
}

/// SVG as RGBA without premultiplied alpha, `px`×`px` in size.
pub fn svg_rgba(svg: &str, px: u32) -> Result<Vec<u8>> {
    let tree = parse(svg)?;
    let size = tree.size();
    let mut map = tiny_skia::Pixmap::new(px, px)
        .with_context(|| tr!("Bildgröße ungültig", "Invalid image size"))?;
    let scale =
        tiny_skia::Transform::from_scale(px as f32 / size.width(), px as f32 / size.height());
    resvg::render(&tree, scale, &mut map.as_mut());
    Ok(map
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect())
}

pub fn board_png(pos: &Chess, last: Option<&str>, look: Look) -> Result<Vec<u8>> {
    Ok(render(&parse(&board_svg(pos, last, look, None))?, 2.0)?.encode_png()?)
}

pub fn game_gif(game: &Game, look: Look) -> Result<Vec<u8>> {
    let name = |c: Color| match (game.player(c), game.elo(c)) {
        ("", _) => "?".to_owned(),
        (n, Some(e)) => format!("{n} ({e})"),
        (n, None) => n.to_owned(),
    };
    let (mut top, mut bottom) = (name(Color::Black), name(Color::White));
    if look.flipped {
        std::mem::swap(&mut top, &mut bottom);
    }
    let mut out = Cursor::new(Vec::new());
    {
        let mut enc = GifEncoder::new_with_speed(&mut out, 20);
        enc.set_repeat(Repeat::Infinite)?;
        let mut pos = game.start();
        let mut push = |pos: &Chess, last: Option<&str>, ms: u32| -> Result<()> {
            let svg = board_svg(pos, last, look, Some((&top, &bottom)));
            let map = render(&parse(&svg)?, 1.0)?;
            let img = RgbaImage::from_raw(map.width(), map.height(), map.data().to_vec())
                .with_context(|| tr!("Bildpuffer ungültig", "Invalid image buffer"))?;
            enc.encode_frame(Frame::from_parts(
                img,
                0,
                0,
                Delay::from_numer_denom_ms(ms, 1),
            ))?;
            Ok(())
        };
        push(&pos, None, 900)?;
        for (i, ply) in game.plies.iter().enumerate() {
            pos.play_unchecked(parse_uci(&pos, &ply.uci)?);
            let last = i + 1 == game.plies.len();
            push(&pos, Some(&ply.uci), if last { 3500 } else { 650 })?;
        }
    }
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::parse_pgn;

    const LOOK: Look = Look {
        theme: BoardTheme::Walnut,
        pieces: PieceSet::Cburnett,
        flipped: false,
    };

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"Man"), "TWFu");
    }

    #[test]
    fn png_contains_pieces() {
        let png = board_png(&Chess::default(), Some("e2e4"), LOOK).unwrap();
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (960, 960));
        // a8: black rook on a light square, so the centre has to be dark.
        let center = img.get_pixel(60, 66).0;
        assert!(center[0] < 120, "{center:?}");
    }

    #[test]
    fn gif_has_one_frame_per_position() {
        use image::AnimationDecoder;
        let g = parse_pgn("[White \"A & B\"]\n\n1. e4 e5 2. Nf3 *")
            .games
            .remove(0);
        let gif = game_gif(&g, LOOK).unwrap();
        let dec = image::codecs::gif::GifDecoder::new(Cursor::new(gif)).unwrap();
        assert_eq!(dec.into_frames().count(), 4);
    }
}
