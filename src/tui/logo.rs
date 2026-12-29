//! Agent logos in Braille dots and their animation.

use super::theme;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

pub const WIDTH: u16 = 12;
pub const HEIGHT: u16 = 6;

type Art = [&'static str; HEIGHT as usize];

const LOGOS: &[(&str, Art)] = &[
    (
        "claude",
        [
            "⠀⠀⠀⣿⡆⠀⢰⡆⠀⣀⡀⠀",
            "⠀⢶⣦⡈⢿⣄⣾⢁⣾⡟⠁⠀",
            "⣀⣀⣈⡛⢿⣿⣿⣿⣯⣤⣤⠦",
            "⠈⠉⢉⣩⡽⣿⣿⣿⡓⠶⠶⡦",
            "⠀⠰⠛⢡⡞⢱⡏⢻⣟⠢⡄⠀",
            "⠀⠀⠐⠋⠀⢼⠇⠀⠙⠂⠀⠀",
        ],
    ),
    (
        "codex",
        [
            "⠀⠀⢠⣶⣿⣿⣷⣤⣤⣤⡀⠀",
            "⢠⣶⣿⣿⣿⣿⣿⣿⣿⣿⣿⠀",
            "⣿⣿⣿⡌⢿⣿⣿⣿⣿⣿⣿⣄",
            "⠙⣿⣿⢃⣼⣿⠿⠿⠿⣿⣿⣿",
            "⠈⣿⣿⣿⣿⣿⣿⣿⣿⣿⠟⠃",
            "⠀⠈⠛⠛⠛⢿⣿⣿⠟⠁⠀⠀",
        ],
    ),
    (
        "agy",
        [
            "⠀⠀⠀⠀⣠⣶⣶⣄⠀⠀⠀⠀",
            "⠀⠀⠀⣸⣿⣿⣿⣿⣇⠀⠀⠀",
            "⠀⠀⢠⣿⣿⣿⣿⣿⣿⡄⠀⠀",
            "⠀⠀⣼⣿⠟⠉⠉⠻⣿⣧⠀⠀",
            "⠀⣰⡿⠃⠀⠀⠀⠀⠘⢿⣆⠀",
            "⠾⠛⠁⠀⠀⠀⠀⠀⠀⠈⠛⠷",
        ],
    ),
    (
        "opencode",
        [
            "⠀⠀⣤⣤⣤⣤⣤⣤⣤⣤⠀⠀",
            "⠀⠀⣿⣿⠛⠛⠛⠛⣿⣿⠀⠀",
            "⠀⠀⣿⣿⠀⠀⠀⠀⣿⣿⠀⠀",
            "⠀⠀⣿⣿⠀⠀⠀⠀⣿⣿⠀⠀",
            "⠀⠀⣿⣿⣤⣤⣤⣤⣿⣿⠀⠀",
            "⠀⠀⠛⠛⠛⠛⠛⠛⠛⠛⠀⠀",
        ],
    ),
    (
        "gemini",
        [
            "⠀⠀⠀⠀⠀⢰⡆⠀⠀⠀⠀⠀",
            "⠀⠀⠀⠀⣠⣿⣿⣄⠀⠀⠀⠀",
            "⢀⣀⣤⣾⣿⣿⣿⣿⣷⣤⣀⡀",
            "⠈⠉⠛⢿⣿⣿⣿⣿⡿⠛⠉⠁",
            "⠀⠀⠀⠀⠙⣿⣿⠋⠀⠀⠀⠀",
            "⠀⠀⠀⠀⠀⠸⠇⠀⠀⠀⠀⠀",
        ],
    ),
    (
        "qwen",
        [
            "⠀⠀⠀⢀⣾⣿⣧⣀⣀⣀⡀⠀",
            "⢀⣤⡀⢿⣿⣿⣿⣿⣿⣿⡿⠀",
            "⢿⣿⣿⣆⠉⠉⠉⠉⣩⣭⣄⠀",
            "⠀⢻⣿⣿⣆⠀⠀⣰⣿⣿⣿⣆",
            "⠀⣿⣿⣿⣿⠇⣼⣿⣿⠟⠛⠃",
            "⠀⠀⠉⠉⠁⠸⣿⣿⠏⠀⠀⠀",
        ],
    ),
    (
        "cursor",
        [
            "⠀⠀⠀⣠⣴⣾⣷⣦⣄⠀⠀⠀",
            "⢠⣖⠛⠛⠛⠛⠛⠛⠛⠛⢲⡄",
            "⢸⣿⣿⣶⣄⡀⠀⠀⠀⢠⣿⡇",
            "⢸⣿⣿⣿⣿⣿⠀⠀⣠⣿⣿⡇",
            "⠘⠿⣿⣿⣿⣿⠀⣰⣿⣿⠿⠃",
            "⠀⠀⠀⠙⠻⢿⡴⠟⠋⠀⠀⠀",
        ],
    ),
];

/// For agents without a logo of their own.
const GENERIC: Art = [
    "⠀⠀⣠⣤⣤⣤⣤⣤⣤⣄⠀⠀",
    "⠀⣼⠋⠀⠀⠀⠀⠀⠀⠙⣧⠀",
    "⠀⣿⠀⢻⣦⡀⠀⠀⠀⠀⣿⠀",
    "⠀⣿⠀⣠⡿⠃⣀⣀⡀⠀⣿⠀",
    "⠀⢿⣄⠉⠀⠀⠉⠉⠁⣠⡿⠀",
    "⠀⠀⠙⠛⠛⠛⠛⠛⠛⠋⠀⠀",
];

/// A logo in the brand colour with a moving sheen. The sheen is faster when the agent is busy.
pub fn lines(agent: &str, color: &str, tick: u64, busy: bool) -> Vec<Line<'static>> {
    let art = LOGOS
        .iter()
        .find(|(n, _)| *n == agent)
        .map(|(_, a)| a)
        .unwrap_or(&GENERIC);
    let rgb = theme::parse(color);
    let speed = if busy { 1.6 } else { 0.5 };
    // After a pass the sheen hides beyond the edge for a moment.
    let head = (tick as f32 * speed) % 44.0 - 6.0;
    art.iter()
        .enumerate()
        .map(|(y, row)| {
            Line::from_iter(row.chars().enumerate().map(|(x, c)| {
                let d = (x as f32 + y as f32 * 1.5 - head).abs();
                let glow = (1.0 - d / 4.0).max(0.0) * 0.65;
                // Some fonts draw the empty Braille sign as circles.
                let c = if c == '⠀' { ' ' } else { c };
                Span::styled(c.to_string(), Style::new().fg(theme::shade(rgb, glow)))
            }))
        })
        .collect()
}

/// The icon of a busy agent. Claude has its own recognisable rhythm.
pub fn spinner(agent: &str, tick: u64) -> &'static str {
    let (frames, div): (&[&str], u64) = match agent {
        "claude" => (&["·", "✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳", "✢"], 1),
        "agy" => (&["▲", "△", "▴", "△"], 2),
        "gemini" => (&["✦", "✧", "⋆", "✧"], 2),
        "opencode" => (&["▣", "▢", "▪", "▢"], 2),
        _ => (&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"], 1),
    };
    frames[(tick / div) as usize % frames.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logos_have_equal_size() {
        for (n, a) in LOGOS.iter().chain([&("generic", GENERIC)]) {
            for row in a {
                assert_eq!(row.chars().count(), WIDTH as usize, "{n}");
            }
        }
    }
}
