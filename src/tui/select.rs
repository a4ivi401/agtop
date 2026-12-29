//! Text selection, links and the clipboard.

use base64::Engine;
use ratatui::buffer::{Buffer, CellDiffOption};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use std::io::Write;
use std::num::NonZeroU16;
use std::process::{Command, Stdio};

const SCHEMES: [&str; 3] = ["https://", "http://", "mailto:"];
const MAX_URL: usize = 4096;
/// Agents leave a small margin on the right when they break a long line themselves.
const MARGIN: u16 = 5;

/// One line of a terminal or a document: symbols with their columns.
#[derive(Default, Clone)]
pub struct Row {
    pub cells: Vec<(u16, String)>,
    /// The terminal wrapped this line, the next one continues it.
    pub wrapped: bool,
    /// Columns to the left (line numbers) are not copied.
    pub from: u16,
    /// Width at which long words are broken.
    pub edge: Option<u16>,
}

/// Line (from the beginning of the history) and column.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Point {
    pub line: usize,
    pub col: u16,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Term(u32),
    Doc,
}

/// What the mouse extends the selection by.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit {
    Cell,
    Word,
    Line,
}

#[derive(Clone, Debug)]
pub struct Selection {
    pub target: Target,
    pub start: Point,
    pub end: Point,
    /// Copied text. While the button is held it is not known yet.
    pub text: Option<String>,
}

pub struct Link {
    pub url: String,
    /// Index of the row, first and last column.
    pub parts: Vec<(usize, u16, u16)>,
}

/// The part of the row covered by the selection, both columns included.
fn span(row: &Row, line: usize, a: Point, b: Point) -> Option<(u16, u16)> {
    if line < a.line || line > b.line {
        return None;
    }
    let from = if line == a.line { a.col } else { 0 }.max(row.from);
    let to = if line == b.line { b.col } else { u16::MAX };
    let last = row
        .cells
        .iter()
        .rfind(|(_, s)| row.wrapped || !s.trim().is_empty())?;
    (from <= to && from <= last.0).then_some((from, to.min(last.0)))
}

/// Selected text. `rows` begins with the line `a.line`.
pub fn text(rows: &[Row], a: Point, b: Point) -> String {
    let mut out = String::new();
    for (i, r) in rows.iter().enumerate() {
        if let Some((from, to)) = span(r, a.line + i, a, b) {
            for (c, s) in &r.cells {
                if (from..=to).contains(c) {
                    out.push_str(s);
                }
            }
        }
        if i + 1 < rows.len() && !r.wrapped {
            out.push('\n');
        }
    }
    out
}

/// Columns of the word or the whole line around the given column.
pub fn around(row: &Row, col: u16, unit: Unit) -> (u16, u16) {
    let at = row.cells.iter().rposition(|(c, _)| *c <= col);
    let (Some(at), true) = (at, unit != Unit::Cell) else {
        return (col, col);
    };
    if unit == Unit::Line {
        return (0, u16::MAX);
    }
    let class = |i: usize| {
        let c = row.cells[i].1.chars().next().unwrap_or(' ');
        // Paths and options are selected whole, as terminals do.
        match c {
            c if c.is_alphanumeric() || "_-./~+:@%#=?&".contains(c) => 0,
            c if c.is_whitespace() => 1,
            _ => 2,
        }
    };
    let k = class(at);
    let (mut a, mut b) = (at, at);
    while a > 0 && class(a - 1) == k && row.cells[a - 1].0 >= row.from {
        a -= 1;
    }
    while b + 1 < row.cells.len() && class(b + 1) == k {
        b += 1;
    }
    (row.cells[a].0, row.cells[b].0)
}

fn url_char(s: &str) -> bool {
    let mut it = s.chars();
    matches!((it.next(), it.next()), (Some(c), None)
        if c.is_ascii_alphanumeric()
            || "-._~:/?#[]@!$&'()*+,;=%".contains(c)
            // Letters of other alphabets, but not hieroglyphs: those follow links without a space.
            || (c.is_alphabetic() && !c.is_ascii() && (c as u32) < 0x1100))
}

/// Finds addresses, including ones broken over several lines.
pub fn links(rows: &[Row]) -> Vec<Link> {
    let mut out = vec![];
    for (i, row) in rows.iter().enumerate() {
        let c = &row.cells;
        let mut at = 0;
        while at < c.len() {
            let starts = |s: &str| {
                c.len() >= at + s.len()
                    && s.bytes()
                        .zip(&c[at..])
                        .all(|(b, (_, x))| x.len() == 1 && x.as_bytes()[0].eq_ignore_ascii_case(&b))
            };
            let inside = at > 0 && c[at - 1].1.chars().all(char::is_alphanumeric);
            let Some(scheme) = SCHEMES.iter().find(|s| !inside && starts(s)) else {
                at += 1;
                continue;
            };
            let (found, next) = follow(rows, i, at);
            at = next;
            let url: String = found.iter().map(|(_, _, s)| *s).collect();
            let rest = &url[scheme.len()..];
            if url.len() > MAX_URL || !rest.starts_with(|c: char| c.is_alphanumeric() || c == '[') {
                continue;
            }
            let mut parts: Vec<(usize, u16, u16)> = vec![];
            for (r, col, _) in &found {
                match parts.last_mut() {
                    Some(p) if p.0 == *r => p.2 = *col,
                    _ => parts.push((*r, *col, *col)),
                }
            }
            out.push(Link {
                url: escape(&url),
                parts,
            });
        }
    }
    out
}

/// Collects an address from the given place. Also returns where to continue in the first row.
fn follow(rows: &[Row], first: usize, at: usize) -> (Vec<(usize, u16, &str)>, usize) {
    let run = |row: &Row, from: usize| {
        let n = row.cells[from..]
            .iter()
            .take_while(|(_, s)| url_char(s))
            .count();
        from..from + n
    };
    let mut found = vec![];
    let (mut i, mut part) = (first, run(&rows[first], at));
    let next = part.end;
    loop {
        let row = &rows[i];
        let end = part.end;
        found.extend(row.cells[part].iter().map(|(c, s)| (i, *c, s.as_str())));
        let touches = |m: u16| {
            row.edge
                .zip(row.cells.get(end - 1))
                .is_some_and(|(e, (c, _))| c + 1 + m >= e)
        };
        let blank = row.cells[end..].iter().all(|(_, s)| s.trim().is_empty());
        let soft = row.wrapped && end == row.cells.len();
        if !(soft || blank && touches(MARGIN)) || found.len() > MAX_URL {
            break;
        }
        let Some(below) = rows.get(i + 1) else { break };
        let start = if soft {
            0
        } else {
            let p = below.cells.iter().position(|(_, s)| !s.trim().is_empty());
            p.unwrap_or(below.cells.len())
        };
        let more = run(below, start);
        if more.is_empty() {
            break;
        }
        if !soft {
            // The agent broke the line itself. The next line is a continuation only if it looks like one.
            let word: String = below.cells[more.clone()]
                .iter()
                .map(|(_, s)| s.as_str())
                .collect();
            let inner = word.trim_end_matches(['.', ',', ':', ';', '!', '?', ')']);
            let like = inner.contains(|c: char| c.is_ascii_digit() || "/-_=&?%#.+".contains(c));
            let list = inner.len() < 2 || inner.starts_with(['-', '*', '+']);
            if !like || list || SCHEMES.iter().any(|s| word.starts_with(s)) {
                break;
            }
        }
        (i, part) = (i + 1, more);
    }
    // Punctuation after an address belongs to the sentence.
    while let Some((_, _, s)) = found.last() {
        let count = |x: &str| found.iter().filter(|(_, _, s)| *s == x).count();
        let extra = match *s {
            "." | "," | ";" | ":" | "!" | "?" | "'" | "*" => true,
            ")" => count(")") > count("("),
            "]" => count("]") > count("["),
            _ => false,
        };
        if !extra {
            break;
        }
        found.pop();
    }
    (found, next)
}

fn escape(url: &str) -> String {
    let mut out = String::new();
    for b in url.bytes() {
        if b.is_ascii() {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// What part of the lines is on the screen.
pub struct Frame<'a> {
    pub area: Rect,
    /// Lines around the visible ones, so that links cut by the edge are found whole.
    pub rows: &'a [Row],
    /// Number of the first of them and of the first visible line.
    pub first: usize,
    pub top: usize,
    pub shift: u16,
}

impl Frame<'_> {
    fn place(&self, line: usize, from: u16, to: u16) -> Option<Rect> {
        let y = u16::try_from(line.checked_sub(self.top)?).ok()?;
        let x0 = from.saturating_sub(self.shift);
        let x1 = to.checked_sub(self.shift)?;
        Some(
            Rect::new(
                self.area.x.saturating_add(x0),
                self.area.y.saturating_add(y),
                (x1 - x0).saturating_add(1),
                1,
            )
            .intersection(self.area),
        )
        .filter(|r| !r.is_empty())
    }

    /// Makes addresses real terminal links, so the terminal itself opens them with Cmd+click.
    pub fn links(&self, buf: &mut Buffer, hover: Position, out: &mut Vec<(Rect, String)>) {
        for l in links(self.rows) {
            let places: Vec<Rect> = l
                .parts
                .iter()
                .filter_map(|(i, a, b)| self.place(self.first + i, *a, *b))
                .collect();
            let hot = places.iter().any(|r| r.contains(hover));
            for r in places {
                for p in r.positions() {
                    let Some(c) = buf.cell_mut(p) else { continue };
                    if hot {
                        c.modifier |= Modifier::UNDERLINED;
                    }
                    let s = format!("\x1b]8;;{}\x1b\\{}\x1b]8;;\x1b\\", l.url, c.symbol());
                    c.set_symbol(&s);
                    c.set_diff_option(CellDiffOption::ForcedWidth(NonZeroU16::MIN));
                }
                out.push((r, l.url.clone()));
            }
        }
    }

    pub fn highlight(&self, buf: &mut Buffer, a: Point, b: Point, style: Style) {
        for (i, r) in self.rows.iter().enumerate() {
            let line = self.first + i;
            if let Some(p) = span(r, line, a, b).and_then(|(x, y)| self.place(line, x, y)) {
                buf.set_style(p, style);
            }
        }
    }
}

// ---------- system ----------

fn remote() -> bool {
    std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_TTY").is_some()
}

/// Links open on this computer. Over SSH it is not the one the person is sitting at.
pub fn can_open() -> bool {
    !remote()
}

/// Is Cmd held? Terminals do not report it with the mouse, so macOS is asked.
#[cfg(target_os = "macos")]
pub fn cmd_held() -> bool {
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }
    // The terminal in VS Code opens the link and reports the click too.
    let own = std::env::var("TERM_PROGRAM").is_ok_and(|t| t == "vscode");
    // SAFETY: the function takes a plain number and has no other requirements.
    !own && !cfg!(test) && !remote() && unsafe { CGEventSourceFlagsState(0) } & 0x10_0000 != 0
}

#[cfg(not(target_os = "macos"))]
pub fn cmd_held() -> bool {
    false
}

pub fn open(url: &str) -> std::io::Result<()> {
    let app = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(app)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Copies through the system, or through the terminal if that is not possible.
pub fn copy(text: &str) -> std::io::Result<()> {
    if cfg!(target_os = "macos") && !remote() && pbcopy(text).is_ok() {
        return Ok(());
    }
    let b = base64::engine::general_purpose::STANDARD.encode(text);
    let mut out = std::io::stdout();
    write!(out, "\x1b]52;c;{b}\x1b\\")?;
    out.flush()
}

fn pbcopy(text: &str) -> std::io::Result<()> {
    let mut child = Command::new("pbcopy")
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut i) = child.stdin.take() {
        i.write_all(text.as_bytes())?;
    }
    match child.wait()?.success() {
        true => Ok(()),
        false => Err(std::io::Error::other("pbcopy")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(edge: u16, lines: &[&str]) -> Vec<Row> {
        lines
            .iter()
            .map(|l| Row {
                cells: l
                    .chars()
                    .enumerate()
                    .map(|(i, c)| (i as u16, c.to_string()))
                    .collect(),
                edge: Some(edge),
                ..Row::default()
            })
            .collect()
    }

    fn urls(edge: u16, lines: &[&str]) -> Vec<String> {
        links(&rows(edge, lines))
            .into_iter()
            .map(|l| l.url)
            .collect()
    }

    #[test]
    fn finds_links() {
        assert_eq!(
            urls(
                80,
                &["see (https://a.io/x_(y)), http://b.io. xhttp://no.io https:// mailto:a@b.c"]
            ),
            ["https://a.io/x_(y)", "http://b.io", "mailto:a@b.c"]
        );
        assert_eq!(urls(80, &["https://a.io/я文字"]), ["https://a.io/%D1%8F"]);
        assert!(urls(80, &["file:///etc/passwd javascript:alert(1)"]).is_empty());
    }

    #[test]
    fn joins_broken_links() {
        // The agent broke the address itself and added an indent.
        let l = rows(20, &["  https://a.io/12345", "  67/end.html next"]);
        let found = links(&l);
        assert_eq!(found[0].url, "https://a.io/1234567/end.html");
        assert_eq!(found[0].parts, [(0, 2, 19), (1, 2, 12)]);
        // An ordinary word or a list item is not a continuation.
        assert_eq!(
            urls(20, &["  https://a.io/12345", "  and more"]),
            ["https://a.io/12345"]
        );
        assert_eq!(
            urls(20, &["  https://a.io/12345", "- item/2"]),
            ["https://a.io/12345"]
        );
        assert_eq!(urls(40, &["https://a.io", "b/c"]), ["https://a.io"]);
        let mut soft = rows(12, &["https://a.io", "path and"]);
        soft[0].wrapped = true;
        assert_eq!(links(&soft)[0].url, "https://a.iopath");
    }

    #[test]
    fn selected_text() {
        let mut r = rows(9, &["one two  ", "", "  three  "]);
        let p = |line, col| Point { line, col };
        assert_eq!(text(&r, p(5, 4), p(7, 4)), "two\n\n  thr");
        assert_eq!(text(&r[..1], p(5, 0), p(5, 2)), "one");
        r[2].from = 2;
        assert_eq!(text(&r[2..], p(7, 0), p(7, 99)), "three");
        r[0].wrapped = true;
        assert_eq!(text(&r[..2], p(0, 4), p(1, 9)), "two  ");
        assert_eq!(around(&r[0], 5, Unit::Word), (4, 6));
        assert_eq!(around(&r[0], 3, Unit::Word), (3, 3));
    }
}
