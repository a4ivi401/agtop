//! File content for viewing: code, Markdown, diff, conflict.

use super::select::Row;
use super::theme;
use crate::{highlight, markdown};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

#[derive(Clone, PartialEq, Debug)]
pub enum Body {
    Code(String),
    Markdown(String),
    Diff(String),
    Conflict(String),
    Note(String),
}

/// A document with scrolling. Lines are rebuilt only when the width or the content changes.
pub struct Doc {
    pub path: String,
    pub body: Body,
    pub scroll: usize,
    pub shift: usize,
    cache: Option<(u16, Vec<Line<'static>>)>,
}

impl Doc {
    pub fn new(path: &str, body: Body) -> Self {
        Self {
            path: path.into(),
            body,
            scroll: 0,
            shift: 0,
            cache: None,
        }
    }

    /// New content of the same file, the scroll position stays.
    pub fn update(&mut self, body: Body) {
        if self.body != body {
            self.body = body;
            self.cache = None;
        }
    }

    /// Rebuilds the lines on the next draw.
    pub fn refresh(&mut self) {
        self.cache = None;
    }

    pub fn lines(&mut self, width: u16) -> &[Line<'static>] {
        if self.cache.as_ref().is_none_or(|(w, _)| *w != width) {
            let l = match &self.body {
                Body::Code(t) => code(t, &self.path),
                Body::Markdown(t) => {
                    markdown::render(t, (width.saturating_sub(4) as usize).min(110))
                        .into_iter()
                        .map(|mut l| {
                            l.spans.insert(0, Span::raw("  "));
                            l
                        })
                        .collect()
                }
                Body::Diff(t) => diff(t, &self.path, width as usize),
                Body::Conflict(t) => conflict(t, &self.path),
                Body::Note(t) => vec![
                    Line::raw(""),
                    Line::styled(format!("  {t}"), Style::new().fg(theme::MUTED)),
                ],
            };
            self.cache = Some((width, l));
        }
        &self.cache.as_ref().unwrap().1
    }

    /// Drawn lines as text with columns, for selection and links.
    pub fn rows(&self, from: usize, to: usize) -> Vec<Row> {
        let Some((width, lines)) = &self.cache else {
            return vec![];
        };
        let to = to.min(lines.len());
        let row = |l: &Line| {
            let first = l.spans.first().map_or(0, |s| s.width() as u16);
            let from = match &self.body {
                Body::Code(_) => first,
                // Titles and notes consist of one part and have no line numbers.
                Body::Diff(_) if l.spans.len() > 1 => first,
                Body::Conflict(_) if l.spans.len() > 1 => first + l.spans[1].width() as u16,
                Body::Markdown(_) => 2,
                _ => 0,
            };
            let mut col = 0;
            let cells = l.styled_graphemes(Style::new()).map(|g| {
                let at = col;
                col += Span::raw(g.symbol).width() as u16;
                (at, g.symbol.to_string())
            });
            Row {
                cells: cells.collect(),
                wrapped: false,
                from,
                edge: matches!(self.body, Body::Markdown(_))
                    .then(|| width.saturating_sub(4).min(110) + 2),
            }
        };
        lines[from.min(to)..to].iter().map(row).collect()
    }

    pub fn scroll_by(&mut self, by: i64) {
        self.scroll = (self.scroll as i64 + by).max(0) as usize;
    }

    /// Moves to the next or the previous changed place.
    pub fn jump(&mut self, forward: bool) {
        let Some((_, lines)) = &self.cache else {
            return;
        };
        let hot = |i: usize| {
            lines[i]
                .spans
                .iter()
                .any(|s| matches!(s.style.bg, Some(theme::ADD_BG) | Some(theme::DEL_BG)))
        };
        let mut starts = (0..lines.len()).filter(|i| hot(*i) && (*i == 0 || !hot(*i - 1)));
        // Leave three lines above the found place.
        let here = self.scroll + 3;
        let to = if forward {
            starts.find(|i| *i > here)
        } else {
            starts.rfind(|i| *i < here)
        };
        if let Some(i) = to {
            self.scroll = i.saturating_sub(3);
        }
    }
}

fn spans(tokens: Vec<highlight::Token>, bg: Option<Color>) -> Vec<Span<'static>> {
    tokens
        .into_iter()
        .map(|t| {
            let mut st =
                Style::new().fg(t.color.map_or(theme::TEXT, |(r, g, b)| Color::Rgb(r, g, b)));
            if let Some(bg) = bg {
                st = st.bg(bg);
            }
            if t.bold {
                st = st.add_modifier(Modifier::BOLD);
            }
            if t.italic {
                st = st.add_modifier(Modifier::ITALIC);
            }
            Span::styled(t.text, st)
        })
        .collect()
}

fn code(text: &str, path: &str) -> Vec<Line<'static>> {
    highlight::lines(text.lines(), path)
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let mut l = vec![Span::styled(
                format!("{:>5} │ ", i + 1),
                Style::new().fg(theme::LINE),
            )];
            l.extend(spans(t, None));
            Line::from(l)
        })
        .collect()
}

fn hunk_start(h: &str) -> (usize, usize) {
    let mut it = h.split(' ').skip(1).map(|p| {
        p[1..]
            .split(',')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(1)
    });
    (it.next().unwrap_or(1), it.next().unwrap_or(1))
}

fn diff(text: &str, path: &str, width: usize) -> Vec<Line<'static>> {
    let mut rows: Vec<(char, &str)> = vec![];
    let mut inside = false;
    for l in text.lines() {
        if l.starts_with("@@ ") {
            inside = true;
            rows.push(('@', l));
        } else if inside {
            match l.chars().next() {
                Some(c @ ('+' | '-' | ' ' | '\\')) => rows.push((c, &l[1..])),
                _ => inside = false,
            }
        }
    }
    if rows.is_empty() {
        let note = if text.contains("Binary files") {
            t!("Binary file, no line comparison")
        } else {
            t!("No changes")
        };
        return vec![
            Line::raw(""),
            Line::styled(format!("  {note}"), Style::new().fg(theme::MUTED)),
        ];
    }
    let code = highlight::lines(
        rows.iter()
            .map(|(c, l)| if matches!(c, '@' | '\\') { "" } else { *l }),
        path,
    );
    let (mut old, mut new) = (1, 1);
    rows.iter()
        .zip(code)
        .map(|((c, l), tokens)| {
            let num = |n: Option<usize>| n.map_or("     ".into(), |n| format!("{n:>5}"));
            let (a, b, bg, fg) = match c {
                '@' => {
                    (old, new) = hunk_start(l);
                    let title = l.splitn(3, "@@").nth(2).unwrap_or("").trim().to_string();
                    let s = format!("  ⋯ {}  {title}", t!("line {n}", n = new));
                    let pad = " ".repeat(width.saturating_sub(s.chars().count()));
                    return Line::styled(s + &pad, Style::new().fg(theme::BLUE).bg(theme::CODE_BG));
                }
                '\\' => {
                    return Line::styled(
                        format!("            {}", t!("no newline at the end")),
                        Style::new().fg(theme::MUTED),
                    )
                }
                '+' => {
                    new += 1;
                    (None, Some(new - 1), Some(theme::ADD_BG), theme::GREEN)
                }
                '-' => {
                    old += 1;
                    (Some(old - 1), None, Some(theme::DEL_BG), theme::RED)
                }
                _ => {
                    old += 1;
                    new += 1;
                    (Some(old - 1), Some(new - 1), None, theme::LINE)
                }
            };
            let mut st = Style::new().fg(fg);
            if let Some(bg) = bg {
                st = st.bg(bg);
            }
            let mut out = vec![Span::styled(format!("{}{} {c} ", num(a), num(b)), st)];
            out.extend(spans(tokens, bg));
            let line = Line::from(out);
            let pad = width.saturating_sub(line.width());
            let mut line = line;
            if bg.is_some() {
                line.push_span(Span::styled(" ".repeat(pad), st));
            }
            line
        })
        .collect()
}

/// A file with conflict markers: the sides are coloured so they are visible at once.
fn conflict(text: &str, path: &str) -> Vec<Line<'static>> {
    let mut side = 0;
    highlight::lines(text.lines(), path)
        .into_iter()
        .zip(text.lines())
        .enumerate()
        .map(|(i, (tokens, raw))| {
            let mark = |s: String, c: Color| {
                Line::styled(s, Style::new().fg(c).add_modifier(Modifier::BOLD))
            };
            if let Some(n) = raw.strip_prefix("<<<<<<< ") {
                side = 1;
                return mark(format!("      ┏━ {n}"), theme::BLUE);
            }
            if side == 1 && raw.starts_with("=======") {
                side = 2;
                return mark(format!("      ┣━ {}", t!("versus")), theme::MUTED);
            }
            if let (true, Some(n)) = (side > 0, raw.strip_prefix(">>>>>>> ")) {
                side = 0;
                return mark(format!("      ┗━ {n}"), theme::ACCENT);
            }
            let (bar, c) = match side {
                1 => ("┃", theme::BLUE),
                2 => ("┃", theme::ACCENT),
                _ => ("│", theme::LINE),
            };
            let mut l = vec![
                Span::styled(format!("{:>5} ", i + 1), Style::new().fg(theme::LINE)),
                Span::styled(format!("{bar} "), Style::new().fg(c)),
            ];
            l.extend(spans(tokens, (side > 0).then_some(theme::CODE_BG)));
            Line::from(l)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(l: &Line) -> String {
        l.spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    #[test]
    fn diff_numbers() {
        let d = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -3,2 +3,2 @@ fn a\n один\n-два\n+три\n";
        let mut doc = Doc::new("x.txt", Body::Diff(d.into()));
        let l: Vec<String> = doc.lines(40).iter().map(text).collect();
        assert_eq!(
            l,
            [
                "  ⋯ line 3  fn a",
                "    3    3   один",
                "    4      - два",
                "         4 + три"
            ]
        );
        doc.lines(40);
        doc.jump(true);
        assert_eq!(doc.scroll, 0);
        assert_eq!(
            text(&Doc::new("x", Body::Diff("".into())).lines(20)[1]),
            "  No changes"
        );
    }

    #[test]
    fn conflict_sides() {
        let t = "a\n<<<<<<< main\n1\n=======\n2\n>>>>>>> dev\nb\n";
        let l: Vec<String> = Doc::new("x", Body::Conflict(t.into()))
            .lines(40)
            .iter()
            .map(text)
            .collect();
        assert!(
            l[1].ends_with("┏━ main") && l[5].ends_with("┗━ dev"),
            "{l:?}"
        );
        assert!(l[2].contains("┃ 1"));
    }
}
