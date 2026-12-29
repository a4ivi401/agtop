//! Interface colours.

use crate::proto::Status;
use ratatui::style::{Color, Style};

pub const TEXT: Color = Color::Rgb(0xd8, 0xde, 0xe9);
pub const MUTED: Color = Color::Rgb(0x7a, 0x84, 0x96);
pub const LINE: Color = Color::Rgb(0x39, 0x41, 0x50);
pub const BAR_BG: Color = Color::Rgb(0x1a, 0x1e, 0x27);
pub const SELECT_BG: Color = Color::Rgb(0x2b, 0x33, 0x42);
/// Text selected with the mouse.
pub const MARK_BG: Color = Color::Rgb(0x3b, 0x55, 0x82);
pub const CODE_BG: Color = Color::Rgb(0x1c, 0x21, 0x2b);
pub const ACCENT: Color = Color::Rgb(0xf0, 0xa8, 0x68);
pub const BLUE: Color = Color::Rgb(0x7a, 0xb0, 0xf5);
pub const GREEN: Color = Color::Rgb(0x8c, 0xcf, 0x8a);
pub const YELLOW: Color = Color::Rgb(0xf2, 0xcc, 0x60);
pub const RED: Color = Color::Rgb(0xf0, 0x71, 0x78);
pub const ADD_BG: Color = Color::Rgb(0x1b, 0x33, 0x26);
pub const DEL_BG: Color = Color::Rgb(0x3c, 0x1f, 0x26);

/// Graph lane colours.
pub const LANES: [Color; 7] = [
    BLUE,
    ACCENT,
    GREEN,
    Color::Rgb(0xc7, 0x92, 0xea),
    Color::Rgb(0x6f, 0xd6, 0xd0),
    RED,
    YELLOW,
];

pub fn code_inline() -> Style {
    Style::new().fg(ACCENT).bg(CODE_BG)
}

pub fn parse(hex: &str) -> (u8, u8, u8) {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x9aa5b1);
    ((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

pub fn brand(hex: &str) -> Color {
    let (r, g, b) = parse(hex);
    Color::Rgb(r, g, b)
}

/// Mixes a colour with white (`k > 0`) or with the background (`k < 0`).
pub fn shade((r, g, b): (u8, u8, u8), k: f32) -> Color {
    let (t, k) = if k >= 0.0 {
        ((255, 255, 255), k)
    } else {
        ((0x16, 0x1a, 0x22), -k)
    };
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k.min(1.0)) as u8;
    Color::Rgb(mix(r, t.0), mix(g, t.1), mix(b, t.2))
}

/// Limit usage colour: the closer to the end, the more alarming.
pub fn usage(used: f32) -> (u8, u8, u8) {
    match used {
        u if u >= 90.0 => (0xf0, 0x71, 0x78),
        u if u >= 75.0 => (0xf2, 0xcc, 0x60),
        _ => (0x8c, 0xcf, 0x8a),
    }
}

pub fn status(s: Status) -> (Color, &'static str) {
    match s {
        Status::Working => (BLUE, t!("working")),
        Status::Waiting => (YELLOW, t!("needs an answer")),
        Status::Idle => (GREEN, t!("idle")),
        Status::Exited => (MUTED, t!("exited")),
    }
}

/// Colour of a file change letter.
pub fn mark(m: &str) -> Color {
    match m {
        "A" | "?" => GREEN,
        "D" => RED,
        "U" => Color::Rgb(0xc7, 0x92, 0xea),
        _ => YELLOW,
    }
}
