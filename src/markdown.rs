//! Markdown: console formatting and safe HTML for the phone.

use crate::highlight;
use crate::tui::theme;
use pulldown_cmark::{
    html, Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd,
};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}

pub fn is_markdown(path: &str) -> bool {
    let p = path.to_lowercase();
    [".md", ".markdown", ".mdx"].iter().any(|e| p.ends_with(e))
}

fn safe_url(u: &str) -> bool {
    let u = u.trim().to_lowercase();
    u.starts_with("https://")
        || u.starts_with("http://")
        || u.starts_with("mailto:")
        || u.starts_with('#')
}

/// HTML for the phone: embedded HTML is shown as text, dangerous links and external images are removed.
pub fn to_html(text: &str) -> String {
    let events = Parser::new_ext(text, options()).map(|e| match e {
        Event::Html(s) | Event::InlineHtml(s) => Event::Text(s),
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => {
            let dest_url = if safe_url(&dest_url) {
                dest_url
            } else {
                "#".into()
            };
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            })
        }
        Event::Start(Tag::Image { .. }) => Event::Start(Tag::Emphasis),
        Event::End(TagEnd::Image) => Event::End(TagEnd::Emphasis),
        e => e,
    });
    let mut out = String::from("<article class=\"md\">");
    html::push_html(&mut out, events);
    out.push_str("</article>");
    out
}

type Piece = (String, Style);

fn width(p: &[Piece]) -> usize {
    p.iter().map(|(s, _)| s.width()).sum()
}

/// Wraps text by words. Words longer than the line are cut.
fn wrap(pieces: &[Piece], max: usize) -> Vec<Vec<Piece>> {
    let max = max.max(4);
    let mut rows: Vec<Vec<Piece>> = vec![vec![]];
    let mut col = 0;
    // A word may consist of pieces with different styles, so collect it whole first.
    let mut word: Vec<(char, Style)> = vec![];
    let push = |rows: &mut Vec<Vec<Piece>>, c: char, st: Style| {
        let row = rows.last_mut().unwrap();
        match row.last_mut() {
            Some((s, ls)) if *ls == st => s.push(c),
            _ => row.push((c.to_string(), st)),
        }
    };
    let flush = |rows: &mut Vec<Vec<Piece>>, col: &mut usize, word: &mut Vec<(char, Style)>| {
        let w: usize = word.iter().map(|(c, _)| c.width().unwrap_or(0)).sum();
        if *col > 0 && *col + w > max {
            rows.push(vec![]);
            *col = 0;
        }
        for (c, st) in word.drain(..) {
            let cw = c.width().unwrap_or(0);
            if *col + cw > max {
                rows.push(vec![]);
                *col = 0;
            }
            push(rows, c, st);
            *col += cw;
        }
    };
    for (s, st) in pieces {
        for c in s.chars() {
            if c == '\n' {
                flush(&mut rows, &mut col, &mut word);
                rows.push(vec![]);
                col = 0;
            } else if c == ' ' {
                flush(&mut rows, &mut col, &mut word);
                if col > 0 && col < max {
                    push(&mut rows, ' ', *st);
                    col += 1;
                }
            } else {
                word.push((c, *st));
            }
        }
    }
    flush(&mut rows, &mut col, &mut word);
    rows
}

#[derive(Default)]
struct Table {
    aligns: Vec<Alignment>,
    rows: Vec<Vec<Vec<Piece>>>,
}

struct Renderer {
    out: Vec<Line<'static>>,
    width: usize,
    inline: Vec<Piece>,
    styles: Vec<Style>,
    /// Indents of nested blocks: for the first line and for the rest.
    prefix: Vec<(Option<Piece>, Piece)>,
    lists: Vec<Option<u64>>,
    code: Option<(String, String)>,
    table: Option<Table>,
    link: Option<String>,
    heading: Option<HeadingLevel>,
}

pub fn render(text: &str, width: usize) -> Vec<Line<'static>> {
    let mut r = Renderer {
        out: vec![],
        width: width.max(10),
        inline: vec![],
        styles: vec![Style::new().fg(theme::TEXT)],
        prefix: vec![],
        lists: vec![],
        code: None,
        table: None,
        link: None,
        heading: None,
    };
    for e in Parser::new_ext(text, options()) {
        r.event(e);
    }
    r.flush();
    while r.out.last().is_some_and(|l| l.width() == 0) {
        r.out.pop();
    }
    r.out
}

impl Renderer {
    fn style(&self) -> Style {
        *self.styles.last().unwrap()
    }
    fn push_style(&mut self, f: impl Fn(Style) -> Style) {
        self.styles.push(f(self.style()));
    }
    fn text(&mut self, s: &str, st: Style) {
        self.inline.push((s.to_string(), st));
    }

    /// A line with the indents of all outer blocks.
    fn line(&mut self, body: Vec<Piece>) {
        let mut spans = vec![];
        for (first, rest) in &mut self.prefix {
            let (s, st) = first.take().unwrap_or_else(|| rest.clone());
            spans.push(Span::styled(s, st));
        }
        spans.extend(body.into_iter().map(|(s, st)| Span::styled(s, st)));
        self.out.push(Line::from(spans));
    }
    fn room(&self) -> usize {
        let used: usize = self.prefix.iter().map(|(_, (s, _))| s.width()).sum();
        self.width.saturating_sub(used).max(8)
    }
    fn flush(&mut self) {
        if self.inline.is_empty() {
            return;
        }
        let inline = std::mem::take(&mut self.inline);
        for row in wrap(&inline, self.room()) {
            self.line(row);
        }
    }
    fn gap(&mut self) {
        if self.out.last().is_some_and(|l| {
            l.spans
                .iter()
                .any(|s| !s.content.trim_matches([' ', '▎']).is_empty())
        }) {
            // The list marker must not be spent on an empty line.
            let marks: Vec<_> = self.prefix.iter().map(|(_, r)| r.clone()).collect();
            let spans: Vec<_> = marks
                .into_iter()
                .map(|(s, st)| Span::styled(s, st))
                .collect();
            self.out.push(Line::from(spans));
        }
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::Start(t) => self.start(t),
            Event::End(t) => self.end(t),
            Event::Text(s) => match &mut self.code {
                Some((_, body)) => body.push_str(&s),
                None => self.text(&s, self.style()),
            },
            Event::Code(s) => self.text(
                &format!(" {s} ").replace(' ', "\u{a0}"),
                theme::code_inline(),
            ),
            Event::Html(s) | Event::InlineHtml(s) => {
                // Comments and tags only get in the way in the console.
                if s.trim_start().to_lowercase().starts_with("<br") {
                    self.text("\n", self.style());
                }
            }
            Event::SoftBreak => self.text(" ", self.style()),
            Event::HardBreak => self.text("\n", self.style()),
            Event::Rule => {
                self.gap();
                let w = self.room();
                self.line(vec![("─".repeat(w), Style::new().fg(theme::LINE))]);
                self.gap();
            }
            Event::TaskListMarker(done) => {
                let (m, c) = if done {
                    ("✔ ", theme::GREEN)
                } else {
                    ("☐ ", theme::MUTED)
                };
                self.text(m, Style::new().fg(c));
            }
            _ => {}
        }
    }

    fn start(&mut self, t: Tag) {
        match t {
            Tag::Paragraph => {}
            Tag::Heading { level, .. } => {
                self.gap();
                self.heading = Some(level);
                let color = match level {
                    HeadingLevel::H1 => theme::ACCENT,
                    HeadingLevel::H2 => theme::BLUE,
                    HeadingLevel::H3 => theme::GREEN,
                    _ => theme::TEXT,
                };
                self.push_style(|_| Style::new().fg(color).add_modifier(Modifier::BOLD));
            }
            Tag::BlockQuote(_) => {
                self.flush();
                let bar = ("▎ ".to_string(), Style::new().fg(theme::ACCENT));
                self.prefix.push((None, bar));
                self.push_style(|s| s.fg(theme::MUTED).add_modifier(Modifier::ITALIC));
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => {
                        l.split([' ', ',', '{']).next().unwrap_or("").to_string()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
            }
            Tag::MetadataBlock(_) => self.code = Some(("yaml".into(), String::new())),
            Tag::List(n) => {
                self.flush();
                if self.lists.is_empty() {
                    self.gap();
                }
                self.lists.push(n);
            }
            Tag::Item => {
                self.flush();
                let depth = self.lists.len();
                let mark = match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{}. ", *n - 1)
                    }
                    _ => ["• ", "◦ ", "▪ "][(depth.max(1) - 1) % 3].to_string(),
                };
                let pad = " ".repeat(mark.width());
                self.prefix.push((
                    Some((mark, Style::new().fg(theme::ACCENT))),
                    (pad, Style::new()),
                ));
            }
            Tag::Table(aligns) => {
                self.flush();
                self.gap();
                self.table = Some(Table {
                    aligns,
                    rows: vec![],
                });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(t) = &mut self.table {
                    t.rows.push(vec![]);
                }
            }
            Tag::Emphasis => self.push_style(|s| s.add_modifier(Modifier::ITALIC)),
            Tag::Strong => self.push_style(|s| s.add_modifier(Modifier::BOLD)),
            Tag::Strikethrough => self.push_style(|s| s.add_modifier(Modifier::CROSSED_OUT)),
            Tag::Link { dest_url, .. } => {
                self.link = Some(dest_url.to_string());
                self.push_style(|s| s.fg(theme::BLUE).add_modifier(Modifier::UNDERLINED));
            }
            Tag::Image { .. } => {
                self.text("▧ ", Style::new().fg(theme::MUTED));
                self.push_style(|s| s.fg(theme::MUTED));
            }
            _ => {}
        }
    }

    fn end(&mut self, t: TagEnd) {
        match t {
            TagEnd::Paragraph => {
                self.flush();
                self.gap();
            }
            TagEnd::Heading(level) => {
                self.styles.pop();
                self.heading = None;
                let w = width(&self.inline).min(self.room());
                self.flush();
                let rule = match level {
                    HeadingLevel::H1 => "━",
                    HeadingLevel::H2 => "─",
                    _ => {
                        return self.gap();
                    }
                };
                self.line(vec![(rule.repeat(w), Style::new().fg(theme::LINE))]);
                self.gap();
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.styles.pop();
                self.prefix.pop();
                while self
                    .out
                    .last()
                    .is_some_and(|l| l.spans.iter().all(|s| s.content == "▎ "))
                {
                    self.out.pop();
                }
                self.gap();
            }
            TagEnd::CodeBlock | TagEnd::MetadataBlock(_) => self.code_block(),
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
                if self.lists.is_empty() {
                    self.gap();
                }
            }
            TagEnd::Item => {
                self.flush();
                self.prefix.pop();
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.inline);
                if let Some(r) = self.table.as_mut().and_then(|t| t.rows.last_mut()) {
                    r.push(cell);
                }
            }
            TagEnd::Table => {
                if let Some(t) = self.table.take() {
                    self.table_block(t);
                }
                self.gap();
            }
            TagEnd::Link => {
                self.styles.pop();
                // Show the address if it is not clear from the link text.
                if let Some(url) = self.link.take() {
                    let shown = self
                        .inline
                        .last()
                        .is_some_and(|(s, _)| url.contains(s.as_str()));
                    if safe_url(&url) && !url.starts_with('#') && !shown && self.table.is_none() {
                        self.text(&format!(" ({url})"), Style::new().fg(theme::MUTED));
                    }
                }
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Image => {
                self.styles.pop();
            }
            _ => {}
        }
    }

    fn code_block(&mut self) {
        let Some((lang, body)) = self.code.take() else {
            return;
        };
        self.gap();
        let w = self.room();
        let bg = Style::new().bg(theme::CODE_BG);
        let label = if lang.is_empty() {
            String::new()
        } else {
            format!(" {lang} ")
        };
        let head = " ".repeat(w.saturating_sub(label.width()));
        self.line(vec![(head, bg), (label, bg.fg(theme::MUTED))]);
        for tokens in highlight::lines(body.lines(), if lang.is_empty() { "txt" } else { &lang }) {
            // Code lines are cut by width, not by words: indentation matters more.
            let mut rows: Vec<Vec<Piece>> = vec![vec![("  ".into(), bg)]];
            let mut col = 2;
            for t in tokens {
                let mut st = bg.fg(t.color.map_or(theme::TEXT, |(r, g, b)| Color::Rgb(r, g, b)));
                if t.bold {
                    st = st.add_modifier(Modifier::BOLD);
                }
                for c in t.text.chars() {
                    let cw = c.width().unwrap_or(0);
                    if col + cw > w.saturating_sub(1) {
                        rows.last_mut()
                            .unwrap()
                            .push((" ".repeat(w.saturating_sub(col)), bg));
                        rows.push(vec![("  ".into(), bg)]);
                        col = 2;
                    }
                    rows.last_mut().unwrap().push((c.to_string(), st));
                    col += cw;
                }
            }
            rows.last_mut()
                .unwrap()
                .push((" ".repeat(w.saturating_sub(col)), bg));
            for r in rows {
                self.line(merge(r));
            }
        }
        self.line(vec![(" ".repeat(w), bg)]);
        self.gap();
    }

    fn table_block(&mut self, t: Table) {
        let cols = t.rows.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return;
        }
        let mut w: Vec<usize> = (0..cols)
            .map(|c| {
                t.rows
                    .iter()
                    .filter_map(|r| r.get(c))
                    .map(|x| width(x))
                    .max()
                    .unwrap_or(0)
                    .max(3)
            })
            .collect();
        // It does not fit: narrow the widest columns little by little.
        let room = self.room().saturating_sub(cols * 3 + 1);
        while w.iter().sum::<usize>() > room {
            let i = (0..cols).max_by_key(|i| w[*i]).unwrap();
            if w[i] <= 5 {
                break;
            }
            w[i] -= 1;
        }
        let line = Style::new().fg(theme::LINE);
        let border = |l: &str, m: &str, r: &str| -> Vec<Piece> {
            let mid: Vec<String> = w.iter().map(|n| "─".repeat(n + 2)).collect();
            vec![(format!("{l}{}{r}", mid.join(m)), line)]
        };
        self.line(border("╭", "┬", "╮"));
        for (i, row) in t.rows.iter().enumerate() {
            let cells: Vec<Vec<Vec<Piece>>> = (0..cols)
                .map(|c| {
                    row.get(c)
                        .map(|p| wrap(p, w[c]))
                        .unwrap_or_else(|| vec![vec![]])
                })
                .collect();
            for k in 0..cells.iter().map(Vec::len).max().unwrap_or(1) {
                let mut out: Vec<Piece> = vec![("│".into(), line)];
                for (c, cell) in cells.iter().enumerate() {
                    let body = cell.get(k).cloned().unwrap_or_default();
                    let free = w[c].saturating_sub(width(&body));
                    let left = match t.aligns.get(c) {
                        Some(Alignment::Right) => free,
                        Some(Alignment::Center) => free / 2,
                        _ => 0,
                    };
                    out.push((" ".repeat(left + 1), Style::new()));
                    out.extend(body.into_iter().map(|(s, st)| {
                        (
                            s,
                            if i == 0 {
                                st.add_modifier(Modifier::BOLD)
                            } else {
                                st
                            },
                        )
                    }));
                    out.push((" ".repeat(free - left + 1), Style::new()));
                    out.push(("│".into(), line));
                }
                self.line(out);
            }
            if i == 0 && t.rows.len() > 1 {
                self.line(border("├", "┼", "┤"));
            }
        }
        self.line(border("╰", "┴", "╯"));
    }
}

fn merge(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = vec![];
    for (s, st) in pieces {
        match out.last_mut() {
            Some((l, ls)) if *ls == st => l.push_str(&s),
            _ => out.push((s, st)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(md: &str, w: usize) -> Vec<String> {
        render(md, w)
            .iter()
            .map(|l| {
                let s: String = l.spans.iter().map(|s| s.content.as_ref()).collect();
                assert!(s.width() <= w, "line wider than {w}: {s:?}");
                s.replace('\u{a0}', " ").trim_end().to_string()
            })
            .collect()
    }

    #[test]
    fn structure() {
        let md = "# Заг\n\nтекст **жирный** и `код`\n\n- один\n- два\n  1. вложен\n- [x] готово\n\n> цитата\n\nконец";
        assert_eq!(
            plain(md, 40),
            [
                "Заг",
                "━━━",
                "",
                "текст жирный и  код",
                "",
                "• один",
                "• два",
                "  1. вложен",
                "• ✔ готово",
                "",
                "▎ цитата",
                "",
                "конец"
            ]
        );
    }

    #[test]
    fn narrow_table_and_code_fit() {
        let md = "| Имя | Описание |\n|---|--:|\n| a | очень длинное описание которое не влезет |\n\n```rust\nfn main() { println!(\"длинная строка кода тут\"); }\n```\n";
        let out = plain(md, 28);
        assert!(out[0].starts_with('╭'));
        assert!(out.iter().any(|l| l.contains("fn main")));
        plain("оченьдлинноесловобезпробеловсовсем и 漢字漢字漢字漢字", 10);
    }

    #[test]
    fn html_is_safe() {
        let h = to_html("<img src=x onerror=alert(1)>\n\n[a](javascript:alert(1)) ![p](http://e/x.png) <b>b</b>");
        assert!(
            !h.contains("<img") && !h.contains("href=\"javascript") && !h.contains("<b>"),
            "{h}"
        );
    }
}
