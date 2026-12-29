//! Drawing. Changes only the line cache and the mouse areas.

use super::app::*;
use super::select::{self, Target};
use super::{logo, theme};
use crate::i18n;
use crate::proto::*;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};
use ratatui::Frame;
use unicode_width::UnicodeWidthStr;

fn fg(c: Color) -> Style {
    Style::new().fg(c)
}
fn bold(c: Color) -> Style {
    fg(c).add_modifier(Modifier::BOLD)
}

fn cut(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_string();
    }
    let mut out = String::new();
    for c in s.chars() {
        if out.width() + 2 > max {
            break;
        }
        out.push(c);
    }
    out + "…"
}

/// For paths the end matters more.
fn cut_left(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_string();
    }
    let n = s.chars().count();
    let tail: String = s.chars().skip(n + 1 - max.clamp(1, n)).collect();
    format!("…{tail}")
}

fn tilde(path: &str) -> String {
    let home = crate::config::user_home().to_string_lossy().into_owned();
    match path.strip_prefix(&home) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
        _ => path.to_string(),
    }
}

fn panel(title: impl Into<Line<'static>>, active: bool) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(fg(if active { theme::ACCENT } else { theme::LINE }))
        .title(title)
}

pub fn draw(app: &mut App, f: &mut Frame) {
    let area = f.area();
    app.areas = Areas::default();
    if area.width < 30 || area.height < 8 {
        f.render_widget(t!("The window is too small"), area);
        return;
    }
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(area);
    header(app, f, head);
    let side = if area.width >= 90 && !(app.view == View::Agents && app.zoom) {
        30
    } else {
        0
    };
    let [left, main] =
        Layout::horizontal([Constraint::Length(side), Constraint::Min(1)]).areas(body);
    if side > 0 {
        sidebar(app, f, left);
    }
    match app.view {
        View::Agents => agents(app, f, main),
        View::Files => files(app, f, main),
        View::Git => git(app, f, main),
        View::Limits => limits(app, f, main),
    }
    footer(app, f, foot);
    modal(app, f, area);
}

// ---------- header and footer ----------

fn header(app: &mut App, f: &mut Frame, area: Rect) {
    f.render_widget(Block::new().style(Style::new().bg(theme::BAR_BG)), area);
    let mut x = area.x;
    let mut put = |f: &mut Frame, s: Span<'static>| -> Rect {
        let w = (s.content.width() as u16).min(area.right().saturating_sub(x));
        let r = Rect::new(x, area.y, w, 1);
        f.render_widget(Line::from(s), r);
        x += w;
        r
    };
    if area.width >= 70 {
        put(
            f,
            Span::styled(" ◆ agtop ", bold(theme::ACCENT).bg(theme::BAR_BG)),
        );
    }
    let waiting = app
        .state
        .sessions
        .iter()
        .filter(|s| s.status == Status::Waiting)
        .count();
    for (i, v) in VIEWS.iter().enumerate() {
        let name = v.title();
        let on = app.view == *v;
        let st = if on {
            bold(theme::TEXT).bg(theme::SELECT_BG)
        } else {
            fg(theme::MUTED).bg(theme::BAR_BG)
        };
        let r = put(f, Span::styled(format!(" {} {name} ", i + 1), st));
        app.areas.tabs.push((r, *v));
        if *v == View::Agents && waiting > 0 {
            put(
                f,
                Span::styled(
                    format!("◆{waiting} "),
                    bold(theme::YELLOW).bg(theme::BAR_BG),
                ),
            );
        }
    }

    // Short form on the right: the fullest window of each agent.
    let mut right: Vec<Span> = vec![];
    for l in &app.state.limits {
        let Some(w) = l.windows.iter().max_by(|a, b| a.used.total_cmp(&b.used)) else {
            continue;
        };
        let Some(a) = app.state.agents.iter().find(|a| a.id == l.agent) else {
            continue;
        };
        right.push(Span::styled(
            format!(" {} ", a.icon),
            fg(theme::brand(&a.color)),
        ));
        let full = (w.used / 100.0 * 5.0).round().clamp(0.0, 5.0) as usize;
        let (r, g, b) = theme::usage(w.used);
        right.push(Span::styled("━".repeat(full), fg(Color::Rgb(r, g, b))));
        right.push(Span::styled("━".repeat(5 - full), fg(theme::LINE)));
        right.push(Span::styled(format!(" {:.0}% ", w.used), fg(theme::TEXT)));
    }
    if app.state.web.url.is_some() {
        right.push(Span::styled(
            format!(" ▯ {} ", t!("phone")),
            fg(theme::GREEN),
        ));
    }
    let tag = format!(" {} ", i18n::code().to_uppercase());
    let tag_w = tag.len() as u16;
    if x + tag_w < area.right() {
        app.areas.lang = Rect::new(area.right() - tag_w, area.y, tag_w, 1);
        f.render_widget(Line::styled(tag, fg(theme::MUTED)), app.areas.lang);
    }
    let line = Line::from(right);
    let w = line.width() as u16;
    let end = area.right().saturating_sub(tag_w);
    if w + 2 <= end.saturating_sub(x) {
        f.render_widget(line, Rect::new(end - w, area.y, w, 1));
    }
}

fn footer(app: &App, f: &mut Frame, area: Rect) {
    let bar = Style::new().bg(theme::BAR_BG);
    f.render_widget(Block::new().style(bar), area);
    if let Some(t) = &app.toast {
        let (icon, c) = if t.bad {
            ("✖", theme::RED)
        } else {
            ("●", theme::GREEN)
        };
        let text = t.text.replace('\n', " ");
        let l = Line::from(vec![
            Span::styled(format!(" {icon} "), bold(c)),
            Span::styled(
                cut(&text, area.width.saturating_sub(4) as usize),
                fg(theme::TEXT),
            ),
        ]);
        f.render_widget(l, area);
        return;
    }
    let leave = format!("Ctrl+{}", app.leave_key.to_ascii_uppercase());
    let exited = app.current().is_some_and(|s| s.status == Status::Exited);
    let hints: Vec<(&str, &str)> = match app.view {
        View::Agents if app.typing => {
            vec![
                (leave.as_str(), t!("leave input")),
                ("Shift+PgUp", t!("history")),
            ]
        }
        View::Agents if exited => {
            vec![
                ("r", t!("continue")),
                ("x", t!("remove")),
                ("n", t!("new")),
                ("?", t!("help")),
                ("q", t!("quit")),
            ]
        }
        View::Agents if app.state.sessions.is_empty() => {
            vec![
                ("n", t!("new agent")),
                ("p", t!("project")),
                ("w", t!("phone")),
                ("?", t!("help")),
                ("q", t!("quit")),
            ]
        }
        View::Agents => vec![
            ("Enter", t!("type")),
            ("n", t!("new")),
            ("z", t!("zoom")),
            ("g", t!("who waits")),
            ("f", t!("files")),
            ("c", t!("commit")),
            ("x", t!("stop")),
            ("w", t!("phone")),
            ("?", t!("help")),
            ("q", t!("quit")),
        ],
        View::Files if app.files.reading => vec![
            ("d", t!("file/diff")),
            ("u", t!("whole file")),
            ("b", t!("vs base branch")),
            (", .", t!("next/prev change")),
            ("m", t!("markup")),
            ("Tab", t!("to the tree")),
        ],
        View::Files => vec![
            ("Enter", t!("open")),
            ("c", t!("changed only")),
            ("/", t!("find")),
            ("d", t!("file/diff")),
            ("[ ]", t!("folder")),
            ("Tab", t!("to the file")),
        ],
        View::Git => vec![
            ("Tab", t!("panel")),
            ("Enter", t!("open")),
            ("m", t!("merge")),
            ("c", t!("commit")),
            ("b", t!("branch")),
            ("x", t!("remove copy")),
            ("[ ]", t!("project")),
        ],
        View::Limits => vec![("r", t!("refresh")), ("?", t!("help")), ("q", t!("quit"))],
    };
    let mut l = Line::default();
    for (k, t) in hints {
        l.push_span(Span::styled(format!(" {k} "), bold(theme::ACCENT)));
        l.push_span(Span::styled(format!("{t} "), fg(theme::MUTED)));
    }
    f.render_widget(l, area);
}

// ---------- agent list ----------

fn status_icon(
    s: &SessionInfo,
    agent: Option<&crate::config::AgentDef>,
    tick: u64,
) -> Span<'static> {
    let brand = agent.map_or(theme::MUTED, |a| theme::brand(&a.color));
    match s.status {
        Status::Working => Span::styled(logo::spinner(&s.agent, tick), bold(brand)),
        Status::Waiting => {
            let on = tick % 10 < 6;
            Span::styled("◆", bold(if on { theme::YELLOW } else { theme::LINE }))
        }
        Status::Idle => Span::styled(agent.map_or("●".to_string(), |a| a.icon.clone()), fg(brand)),
        Status::Exited if s.exit_code.unwrap_or(0) != 0 => Span::styled("✖", fg(theme::RED)),
        Status::Exited => Span::styled("○", fg(theme::MUTED)),
    }
}

fn sidebar(app: &mut App, f: &mut Frame, area: Rect) {
    let block = panel(
        Line::styled(format!(" {} ", t!("Projects")), fg(theme::MUTED)),
        false,
    );
    let inner = block.inner(area);
    f.render_widget(block, area);
    let w = inner.width as usize;
    let mut lines: Vec<(Line, Option<u32>)> = vec![];
    let order = app.ordered();
    for p in &app.state.projects {
        lines.push((
            Line::from(vec![
                Span::styled(
                    format!(" {}", cut(&p.name, w.saturating_sub(4))),
                    bold(theme::TEXT),
                ),
                Span::styled(
                    if p.is_git {
                        format!("  {}", cut(&p.branch, w.saturating_sub(p.name.width() + 4)))
                    } else {
                        format!("  {}", t!("no git"))
                    },
                    fg(theme::MUTED),
                ),
            ]),
            None,
        ));
        let mine = order
            .iter()
            .filter_map(|s| app.session(*s))
            .filter(|s| s.project == p.path);
        let mut any = false;
        for s in mine {
            any = true;
            let agent = app.state.agents.iter().find(|a| a.id == s.agent);
            let (c, word) = theme::status(s.status);
            let on = app.selected == Some(s.sid);
            let bg = if on {
                Style::new().bg(theme::SELECT_BG)
            } else {
                Style::new()
            };
            let name = app.agent_name(&s.agent);
            lines.push((
                Line::from(vec![
                    Span::raw(if on { " ▍" } else { "  " }).style(fg(theme::ACCENT)),
                    status_icon(s, agent, app.tick),
                    Span::styled(format!(" {name}"), fg(theme::TEXT)),
                    Span::styled(format!("  {word}"), fg(c)),
                ])
                .style(bg),
                Some(s.sid),
            ));
            let mut second = vec![Span::raw("    ")];
            let what = if s.isolated {
                s.branch.clone()
            } else {
                s.title.clone()
            };
            let stat = if s.changed > 0 {
                format!(" +{} −{}", s.added, s.removed)
            } else {
                String::new()
            };
            let room = w.saturating_sub(5 + stat.width());
            second.push(Span::styled(cut(&what, room), fg(theme::MUTED)));
            if s.changed > 0 {
                second.push(Span::styled(format!(" +{}", s.added), fg(theme::GREEN)));
                second.push(Span::styled(format!(" −{}", s.removed), fg(theme::RED)));
            }
            lines.push((Line::from(second).style(bg), Some(s.sid)));
        }
        if !any {
            lines.push((
                Line::styled(format!("    {}", t!("no agents")), fg(theme::LINE)),
                None,
            ));
        }
        lines.push((Line::raw(""), None));
    }
    if lines.is_empty() {
        lines.push((
            Line::styled(format!(" p  {}", t!("add a project")), fg(theme::MUTED)),
            None,
        ));
    }
    // The selected agent is always visible.
    let sel = lines
        .iter()
        .rposition(|(_, s)| s.is_some() && *s == app.selected)
        .unwrap_or(0);
    let skip = (sel + 1).saturating_sub(inner.height as usize);
    for (i, (l, sid)) in lines
        .into_iter()
        .skip(skip)
        .take(inner.height as usize)
        .enumerate()
    {
        let r = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
        f.render_widget(Paragraph::new(l.clone()).style(l.style), r);
        if let Some(s) = sid {
            app.areas.side.push((r, s));
        }
    }
}

// ---------- terminal grid ----------

/// How many columns to give the tiles so that terminals keep familiar proportions.
fn grid(n: usize, area: Rect) -> (usize, usize) {
    let max_cols = (area.width as usize / 44).max(1);
    let max_rows = (area.height as usize / 9).max(1);
    let mut best = (1, 1);
    let mut score = f32::MIN;
    for cols in 1..=max_cols {
        for rows in 1..=max_rows {
            let fits = (cols * rows).min(n);
            let empty = (cols * rows).saturating_sub(n);
            let (w, h) = (
                area.width as f32 / cols as f32,
                area.height as f32 / rows as f32,
            );
            // A terminal is comfortable from 80 columns wide.
            let s = fits as f32 * 100.0
                - empty as f32 * 3.0
                - (80.0 - w).max(0.0) * 0.6
                - (20.0 - h).max(0.0) * 2.0;
            if s > score {
                score = s;
                best = (cols, rows);
            }
        }
    }
    best
}

fn agents(app: &mut App, f: &mut Frame, area: Rect) {
    let order = app.ordered();
    if order.is_empty() {
        return welcome(app, f, area);
    }
    let shown: Vec<u32>;
    let (cols, rows);
    if app.zoom {
        shown = app.selected.into_iter().collect();
        (cols, rows) = (1, 1);
    } else {
        (cols, rows) = grid(order.len(), area);
        let per = cols * rows;
        let at = order
            .iter()
            .position(|s| Some(*s) == app.selected)
            .unwrap_or(0);
        shown = order
            .iter()
            .skip(at / per * per)
            .take(per)
            .copied()
            .collect();
    }
    let used = shown.len().div_ceil(cols).min(rows).max(1);
    let lines = Layout::vertical(vec![Constraint::Fill(1); used]).split(area);
    for (r, chunk) in shown.chunks(cols).enumerate() {
        let cells = Layout::horizontal(vec![Constraint::Fill(1); chunk.len()]).split(lines[r]);
        for (c, sid) in chunk.iter().enumerate() {
            tile(app, f, cells[c], *sid);
        }
    }
}

fn tile(app: &mut App, f: &mut Frame, area: Rect, sid: u32) {
    let Some(s) = app.session(sid).cloned() else {
        return;
    };
    let agent = app.state.agents.iter().find(|a| a.id == s.agent);
    let on = app.selected == Some(sid);
    let brand = agent.map_or(theme::MUTED, |a| theme::brand(&a.color));
    let (sc, word) = theme::status(s.status);
    let border = match (on, s.status) {
        (true, _) => brand,
        (false, Status::Waiting) => theme::YELLOW,
        _ => theme::LINE,
    };
    let scrolled = app.terms.get(&sid).map_or(0, |t| t.scrolled());
    let mut title = vec![
        Span::raw(" "),
        status_icon(&s, agent, app.tick),
        Span::styled(format!(" {} ", app.agent_name(&s.agent)), bold(brand)),
        Span::styled(format!("{word} "), fg(sc)),
    ];
    let left = Line::from(title.clone()).width();
    let room = (area.width as usize).saturating_sub(left + 6);
    let name = s.project.rsplit('/').next().unwrap_or("").to_string();
    let place = if s.branch.is_empty() {
        name
    } else {
        format!("{name}  {}", s.branch)
    };
    if room > 6 {
        title.push(Span::styled(
            format!("{} ", cut(&place, room)),
            fg(theme::MUTED),
        ));
    }
    let kind = if on && app.typing {
        BorderType::Thick
    } else {
        BorderType::Rounded
    };
    let mut block = Block::bordered()
        .border_type(kind)
        .border_style(fg(border))
        .title(Line::from(title));
    if scrolled > 0 {
        block = block.title_bottom(Line::styled(
            format!(" {} ↑{scrolled} ", t!("history")),
            fg(theme::YELLOW),
        ));
    }
    if s.changed > 0 {
        block = block.title_bottom(
            Line::from(vec![
                Span::styled(
                    format!(" {} ", plural!("{n} file|{n} files", s.changed)),
                    fg(theme::MUTED),
                ),
                Span::styled(format!("+{} ", s.added), fg(theme::GREEN)),
                Span::styled(format!("−{} ", s.removed), fg(theme::RED)),
            ])
            .alignment(Alignment::Right),
        );
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    app.areas.tiles.push((inner, sid));
    let Some(t) = app.terms.get(&sid) else { return };
    let cursor = t.draw(inner, f.buffer_mut());
    let top = t.top(inner.height);
    text_marks(app, f, Target::Term(sid), inner, top, 0);
    if s.status == Status::Exited {
        let code = s.exit_code.unwrap_or(0);
        let text = if code == 0 {
            t!("Exited.").to_string()
        } else {
            t!("Exited with code {code}.", code = code)
        };
        let text = format!(" {text}  r {}   x {} ", t!("continue"), t!("remove"));
        let r = Rect::new(inner.x, inner.bottom().saturating_sub(1), inner.width, 1);
        f.render_widget(Clear, r);
        f.render_widget(
            Line::styled(text, bold(theme::TEXT).bg(theme::SELECT_BG)),
            r,
        );
    } else if let (true, true, None, Some(p)) = (on, app.typing, app.modal.as_ref(), cursor) {
        f.set_cursor_position(p);
    }
}

fn welcome(app: &App, f: &mut Frame, area: Rect) {
    let have: Vec<_> = app.state.agents.iter().filter(|a| a.installed).collect();
    let fit = ((area.width / (logo::WIDTH + 4)) as usize).clamp(1, have.len().max(1));
    let h = logo::HEIGHT + 8;
    let [_, mid, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(h.min(area.height)),
        Constraint::Fill(1),
    ])
    .areas(area);
    let [logos, text] =
        Layout::vertical([Constraint::Length(logo::HEIGHT + 2), Constraint::Min(1)]).areas(mid);
    let total = fit as u16 * (logo::WIDTH + 4);
    let x0 = logos.x + logos.width.saturating_sub(total) / 2;
    for (i, a) in have.iter().take(fit).enumerate() {
        let x = x0 + i as u16 * (logo::WIDTH + 4);
        let mut l = logo::lines(&a.id, &a.color, app.tick + i as u64 * 9, false);
        l.push(Line::styled(a.name.clone(), fg(theme::MUTED)).centered());
        let r = Rect::new(x + 2, logos.y, logo::WIDTH, logo::HEIGHT + 1).intersection(area);
        f.render_widget(Paragraph::new(l), r);
    }
    let key = |k: &'static str, t: String| {
        Line::from(vec![
            Span::styled(k, bold(theme::ACCENT)),
            Span::styled(t, fg(theme::TEXT)),
        ])
        .centered()
    };
    let mut l = vec![];
    if app.state.projects.is_empty() {
        l.push(key("p", format!("  {}", t!("add a project"))));
    } else {
        l.push(key("n", format!("  {}", t!("start an agent"))));
    }
    if have.is_empty() {
        l.push(Line::styled(t!("No agents found on this computer"), fg(theme::YELLOW)).centered());
    }
    l.push(key("?", format!("  {}", t!("all keys"))));
    f.render_widget(Paragraph::new(l), text);
}

// ---------- files ----------

fn root_title(app: &App, root: &str) -> Line<'static> {
    let who = app
        .state
        .sessions
        .iter()
        .find(|s| s.cwd == root && s.isolated);
    let name = root.rsplit('/').next().unwrap_or(root).to_string();
    match who {
        Some(s) => Line::from(vec![
            Span::styled(
                format!(" {} ", app.agent_name(&s.agent)),
                bold(theme::ACCENT),
            ),
            Span::styled(format!("{} ", s.branch), fg(theme::MUTED)),
        ]),
        None => Line::styled(format!(" {name} "), bold(theme::TEXT)),
    }
}

fn files(app: &mut App, f: &mut Frame, area: Rect) {
    let narrow = area.width < 80;
    let tree_w = if narrow {
        area.width
    } else {
        (area.width / 3).clamp(26, 44)
    };
    let [ta, da] = if narrow && app.files.reading {
        [Rect::default(), area]
    } else {
        Layout::horizontal([Constraint::Length(tree_w), Constraint::Min(0)]).areas(area)
    };
    if ta.width > 4 {
        let n = app
            .files
            .entries
            .iter()
            .filter(|e| !e.mark.is_empty())
            .count();
        let mut block =
            panel(root_title(app, &app.files.root), !app.files.reading).title_bottom(Line::styled(
                format!(
                    " {} ",
                    if app.files.only_changed {
                        t!("changed: {n}, the rest hidden", n = n)
                    } else {
                        t!("changed: {n}", n = n)
                    }
                ),
                fg(theme::MUTED),
            ));
        if !app.files.filter.is_empty() {
            block = block.title(
                Line::styled(format!(" /{} ", app.files.filter), fg(theme::YELLOW)).right_aligned(),
            );
        }
        let inner = block.inner(ta);
        f.render_widget(block, ta);
        let h = inner.height as usize;
        let fl = &app.files;
        let top = fl
            .cursor
            .saturating_sub(h / 2)
            .min(fl.rows.len().saturating_sub(h));
        app.areas.tree = inner;
        app.areas.tree_top = top;
        for (i, r) in app.files.rows.iter().enumerate().skip(top).take(h) {
            let on = i == app.files.cursor;
            let open = app.files.open.contains(&r.path)
                || app.files.only_changed
                || !app.files.filter.is_empty();
            let icon = match (r.dir, open) {
                (true, true) => "▾ ",
                (true, false) => "▸ ",
                _ => "  ",
            };
            let color = if r.mark.is_empty() {
                if r.dir {
                    theme::BLUE
                } else {
                    theme::TEXT
                }
            } else {
                theme::mark(&r.mark)
            };
            let pad = r.depth * 2;
            let room = (inner.width as usize).saturating_sub(pad + 5);
            let name = cut(&r.name, room);
            let fill = room.saturating_sub(name.width());
            let mark = if r.mark == "?" {
                "A".to_string()
            } else {
                r.mark.clone()
            };
            let l = Line::from(vec![
                Span::raw(" ".repeat(pad + 1)),
                Span::styled(icon, fg(theme::MUTED)),
                Span::styled(name, fg(color)),
                Span::raw(" ".repeat(fill)),
                Span::styled(mark, bold(color)),
            ]);
            let st = if on {
                Style::new().bg(theme::SELECT_BG)
            } else {
                Style::new()
            };
            let rect = Rect::new(inner.x, inner.y + (i - top) as u16, inner.width, 1);
            f.render_widget(Paragraph::new(l).style(st), rect);
        }
        if app.files.rows.is_empty() {
            let t = match () {
                _ if !app.files.filter.is_empty() => t!("Nothing found. Esc clears the search"),
                _ if app.files.only_changed => t!("No changes. c shows all files"),
                _ => t!("No files"),
            };
            f.render_widget(
                Paragraph::new(format!(" {t}"))
                    .style(fg(theme::MUTED))
                    .wrap(Wrap { trim: false }),
                inner,
            );
        }
    }
    if da.width > 4 {
        let mode = match app.files.mode {
            Some(FileMode::Text) => t!("file"),
            Some(FileMode::Source) => t!("source text"),
            Some(FileMode::Diff {
                base: false,
                full: false,
            }) => t!("changes since the last commit"),
            Some(FileMode::Diff {
                base: true,
                full: false,
            }) => t!("changes against the base branch"),
            Some(FileMode::Diff {
                base: false,
                full: true,
            }) => t!("whole file with changes"),
            Some(FileMode::Diff {
                base: true,
                full: true,
            }) => t!("whole file, against the base branch"),
            None => "",
        };
        let reading = app.files.reading;
        match &mut app.files.doc {
            Some(d) => app.areas.doc = document(d, mode, reading, f, da),
            None => {
                let b = panel("", reading);
                let inner = b.inner(da);
                f.render_widget(b, da);
                let l = Line::styled(t!("Choose a file on the left"), fg(theme::MUTED)).centered();
                f.render_widget(
                    l,
                    Rect::new(inner.x, inner.y + inner.height / 2, inner.width, 1),
                );
            }
        }
        doc_marks(app, f);
    }
}

fn document(
    d: &mut super::viewer::Doc,
    mode: &str,
    active: bool,
    f: &mut Frame,
    area: Rect,
) -> Rect {
    let w = area.width.saturating_sub(2);
    let h = area.height.saturating_sub(2) as usize;
    let total = d.lines(w).len();
    d.scroll = d.scroll.min(total.saturating_sub(h));
    let (top, shift) = (d.scroll, d.shift);
    let room = (area.width as usize).saturating_sub(mode.width() + 8);
    let mut block = panel(
        Line::styled(format!(" {} ", cut_left(&d.path, room)), bold(theme::TEXT)),
        active,
    );
    if !mode.is_empty() {
        block = block.title(Line::styled(format!(" {mode} "), fg(theme::BLUE)).right_aligned());
    }
    if total > h {
        let pct = (top + h) * 100 / total;
        block =
            block.title_bottom(Line::styled(format!(" {pct}% "), fg(theme::MUTED)).right_aligned());
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    let view: Vec<Line> = d.lines(w).iter().skip(top).take(h).cloned().collect();
    f.render_widget(
        Paragraph::new(view).scroll((0, shift.min(5000) as u16)),
        inner,
    );
    inner
}

fn doc_marks(app: &mut App, f: &mut Frame) {
    let d = match &app.modal {
        Some(Modal::Doc(d)) => Some(&**d),
        _ => app.files.doc.as_ref(),
    };
    let Some((top, shift)) = d.map(|d| (d.scroll, d.shift.min(5000) as u16)) else {
        return;
    };
    text_marks(app, f, Target::Doc, app.areas.doc, top, shift);
}

/// Links and the selected text over a drawn terminal or document.
fn text_marks(app: &mut App, f: &mut Frame, t: Target, area: Rect, top: usize, shift: u16) {
    let first = top.saturating_sub(5);
    let rows = app.rows_of(t, first, top + area.height as usize + 5);
    let view = select::Frame {
        area,
        rows: &rows,
        first,
        top,
        shift,
    };
    view.links(f.buffer_mut(), app.hover, &mut app.areas.links);
    let Some(s) = app.sel.clone().filter(|s| s.target == t) else {
        return;
    };
    // The agent has redrawn this place, the mark would be over other text.
    if s.text
        .is_some_and(|was| app.selected_text(t, s.start, s.end) != was)
    {
        app.sel = None;
        return;
    }
    let style = Style::new()
        .bg(theme::MARK_BG)
        .remove_modifier(Modifier::REVERSED);
    view.highlight(f.buffer_mut(), s.start, s.end, style);
}

// ---------- branches ----------

fn git(app: &mut App, f: &mut Frame, area: Rect) {
    let narrow = area.width < 100;
    let split = if narrow {
        Layout::vertical([Constraint::Percentage(60), Constraint::Percentage(40)])
    } else {
        Layout::horizontal([Constraint::Percentage(48), Constraint::Percentage(52)])
    };
    let [left, right] = split.areas(area);
    let n = app.git.report.as_ref().map_or(0, |r| r.branches.len()) as u16;
    let [top, info, low] = Layout::vertical([
        Constraint::Length((n + 2).clamp(5, (left.height / 2).max(5))),
        Constraint::Length(6),
        Constraint::Min(4),
    ])
    .areas(left);
    branches(app, f, top);
    branch_info(app, f, info);
    pairs(app, f, low);
    graph(app, f, right);
}

fn agent_on<'a>(app: &'a App, b: &BranchInfo) -> Option<&'a SessionInfo> {
    let p = b.path.as_ref()?;
    app.state
        .sessions
        .iter()
        .find(|s| s.cwd == *p && s.status != Status::Exited)
}

fn branches(app: &mut App, f: &mut Frame, area: Rect) {
    let name = app.git.root.rsplit('/').next().unwrap_or("").to_string();
    let mut block = panel(
        Line::from(vec![
            Span::styled(format!(" {} ", t!("Branches")), bold(theme::TEXT)),
            Span::styled(format!("{name} "), fg(theme::MUTED)),
        ]),
        app.git.focus == GitFocus::Branches,
    );
    if app.git.busy {
        block = block.title(
            Line::styled(format!(" {} ", t!("checking…")), fg(theme::MUTED)).right_aligned(),
        );
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    app.areas.branches = inner;
    let Some(r) = &app.git.report else { return };
    if r.branches.is_empty() {
        f.render_widget(
            Line::styled(format!(" {}", t!("No commits yet")), fg(theme::MUTED)),
            inner,
        );
        return;
    }
    let h = inner.height as usize;
    let top = (app.git.branch + 1).saturating_sub(h);
    for (i, b) in r.branches.iter().enumerate().skip(top).take(h) {
        let clash = r
            .pairs
            .iter()
            .any(|p| !p.conflicts.is_empty() && (p.a == b.name || p.b == b.name));
        let who = agent_on(app, b);
        let icon = match who {
            Some(s) => status_icon(
                s,
                app.state.agents.iter().find(|a| a.id == s.agent),
                app.tick,
            ),
            None if b.is_base => Span::styled("★", fg(theme::YELLOW)),
            None => Span::styled("○", fg(theme::MUTED)),
        };
        let mut tail = vec![];
        if b.ahead > 0 {
            tail.push(Span::styled(format!(" ↑{}", b.ahead), fg(theme::GREEN)));
        }
        if b.behind > 0 {
            tail.push(Span::styled(format!(" ↓{}", b.behind), fg(theme::ACCENT)));
        }
        if b.dirty > 0 {
            tail.push(Span::styled(format!(" ✎{}", b.dirty), fg(theme::YELLOW)));
        }
        tail.push(if clash {
            Span::styled(format!(" ✖ {} ", t!("conflict")), bold(theme::RED))
        } else {
            Span::styled(" ✔ ", fg(theme::GREEN))
        });
        let tw: usize = tail.iter().map(|s| s.content.width()).sum();
        let room = (inner.width as usize).saturating_sub(tw + 4);
        let name = cut(&b.name, room);
        let fill = room.saturating_sub(name.width());
        let mut l = vec![
            Span::raw(" "),
            icon,
            Span::raw(" "),
            Span::styled(name, fg(theme::TEXT)),
            Span::raw(" ".repeat(fill)),
        ];
        l.extend(tail);
        let st = if i == app.git.branch {
            Style::new().bg(theme::SELECT_BG)
        } else {
            Style::new()
        };
        f.render_widget(
            Paragraph::new(Line::from(l)).style(st),
            Rect::new(inner.x, inner.y + (i - top) as u16, inner.width, 1),
        );
    }
}

/// In words: what is going on with the selected branch.
fn branch_info(app: &App, f: &mut Frame, area: Rect) {
    let Some(r) = &app.git.report else { return };
    let Some(b) = r.branches.get(app.git.branch) else {
        return;
    };
    let mut t: Vec<String> = vec![];
    if b.is_base {
        t.push(t!("The base branch, the others are compared with it.").into());
    } else if b.ahead == 0 && b.dirty == 0 {
        t.push(t!(
            "No changes of its own, everything is already in {branch}.",
            branch = r.base
        ));
    } else {
        t.push(t!(
            "Ahead: {commits}, changed: {files}.",
            commits = plural!("{n} commit|{n} commits", b.ahead),
            files = plural!("{n} file|{n} files", b.files.len())
        ));
    }
    if b.behind > 0 {
        t.push(t!(
            "Behind {branch}: {commits}.",
            branch = r.base,
            commits = plural!("{n} commit|{n} commits", b.behind)
        ));
    }
    if b.dirty > 0 {
        t.push(t!(
            "Uncommitted: {files}.",
            files = plural!("{n} file|{n} files", b.dirty)
        ));
    }
    if let Some(s) = agent_on(app, b) {
        t.push(t!(
            "{agent} is here: {status}.",
            agent = app.agent_name(&s.agent),
            status = theme::status(s.status).1
        ));
    }
    let here = app
        .state
        .sessions
        .iter()
        .filter(|s| Some(&s.cwd) == b.path.as_ref() && s.status != Status::Exited)
        .count();
    let foes: Vec<&str> = r
        .pairs
        .iter()
        .filter(|p| !p.conflicts.is_empty())
        .filter_map(|p| match () {
            _ if p.a == b.name => Some(p.b.as_str()),
            _ if p.b == b.name => Some(p.a.as_str()),
            _ => None,
        })
        .collect();
    let mut l = vec![Line::styled(t.join(" "), fg(theme::TEXT))];
    if !foes.is_empty() {
        l.push(Line::styled(
            t!("Conflicts with {branches}.", branches = foes.join(", ")),
            fg(theme::RED),
        ));
    }
    if here > 1 {
        l.push(Line::styled(
            t!(
                "In one folder: {agents}. They may overwrite each other's changes.",
                agents = plural!("{n} agent|{n} agents", here)
            ),
            fg(theme::YELLOW),
        ));
    }
    let block = panel("", false);
    let inner = block.inner(area);
    f.render_widget(block, area);
    f.render_widget(Paragraph::new(l).wrap(Wrap { trim: true }), inner);
}

fn pairs(app: &mut App, f: &mut Frame, area: Rect) {
    let block = panel(
        Line::styled(
            format!(" {} ", t!("What overlaps with what")),
            bold(theme::TEXT),
        ),
        app.git.focus == GitFocus::Pairs,
    );
    let inner = block.inner(area);
    f.render_widget(block, area);
    app.areas.pairs = inner;
    let Some(r) = &app.git.report else { return };
    let mut l: Vec<Line> = vec![];
    let mut at = 0;
    for (i, p) in r.pairs.iter().enumerate() {
        let on = i == app.git.pair && app.git.focus == GitFocus::Pairs;
        if on {
            at = l.len();
        }
        let st = if on {
            Style::new().bg(theme::SELECT_BG)
        } else {
            Style::new()
        };
        let (icon, c) = if p.conflicts.is_empty() {
            ("≈", theme::YELLOW)
        } else {
            ("✖", theme::RED)
        };
        l.push(
            Line::from(vec![
                Span::styled(format!(" {icon} "), bold(c)),
                Span::styled(p.a.clone(), fg(theme::BLUE)),
                Span::styled(" ↔ ", fg(theme::MUTED)),
                Span::styled(p.b.clone(), fg(theme::ACCENT)),
            ])
            .style(st),
        );
        let list = |files: &[String], c: Color, note: &str, l: &mut Vec<Line>| {
            for x in files.iter().take(6) {
                l.push(Line::from(vec![
                    Span::styled(format!("     {x}"), fg(c)),
                    Span::styled(format!("  {note}"), fg(theme::MUTED)),
                ]));
            }
            if files.len() > 6 {
                l.push(Line::styled(
                    format!("     {}", t!("and {n} more", n = files.len() - 6)),
                    fg(theme::MUTED),
                ));
            }
        };
        list(&p.conflicts, theme::RED, t!("conflict"), &mut l);
        list(&p.shared, theme::TEXT, t!("merges by itself"), &mut l);
    }
    if r.pairs.is_empty() {
        l.push(Line::styled(
            format!(" ✔ {}", t!("The branches do not get in each other's way")),
            fg(theme::GREEN),
        ));
    }
    if r.skipped > 0 {
        l.push(Line::styled(
            format!(" {}", t!("Old branches not checked: {n}", n = r.skipped)),
            fg(theme::MUTED),
        ));
    }
    let top = (at + 4).saturating_sub(inner.height as usize);
    let view: Vec<Line> = l.into_iter().skip(top).collect();
    f.render_widget(Paragraph::new(view), inner);
}

fn ago(t: i64) -> String {
    let s = (chrono::Utc::now().timestamp() - t).max(0);
    match s {
        0..=59 => t!("now").into(),
        60..=3599 => t!("{n} min", n = s / 60),
        3600..=86399 => t!("{n} h", n = s / 3600),
        _ => t!("{n} d", n = s / 86400),
    }
}

fn graph(app: &mut App, f: &mut Frame, area: Rect) {
    let block = panel(
        Line::styled(format!(" {} ", t!("History")), bold(theme::TEXT)),
        app.git.focus == GitFocus::Graph,
    );
    let inner = block.inner(area);
    f.render_widget(block, area);
    app.areas.graph = inner;
    let h = inner.height as usize;
    let top = app.git.scroll.min(app.git.graph.len().saturating_sub(h));
    app.git.scroll = top;
    let w = inner.width as usize;
    let lines: Vec<Line> = app
        .git
        .graph
        .iter()
        .skip(top)
        .take(h)
        .map(|r| {
            let mut l: Vec<Span> = vec![Span::raw(" ")];
            for (c, lane) in r.cells.iter().take(w / 2) {
                l.push(Span::styled(
                    c.to_string(),
                    fg(theme::LANES[*lane as usize % theme::LANES.len()]),
                ));
            }
            if let Some(c) = &r.commit {
                l.push(Span::raw(" "));
                // Labels must not push the commit subject out.
                let mut free = (w / 2).saturating_sub(l.len());
                for (i, name) in c.refs.iter().enumerate() {
                    let (t, color) = match name.strip_prefix("HEAD -> ") {
                        Some(b) => (b.to_string(), theme::GREEN),
                        None if name.starts_with("tag: ") => (name[5..].to_string(), theme::YELLOW),
                        None if name.starts_with("origin/") => (name.clone(), theme::MUTED),
                        None => (name.clone(), theme::BLUE),
                    };
                    let t = cut(&t, 24);
                    if t.width() + 3 > free && i > 0 {
                        let more = format!("+{} ", c.refs.len() - i);
                        l.push(Span::styled(more, fg(theme::MUTED)));
                        break;
                    }
                    free = free.saturating_sub(t.width() + 3);
                    l.push(Span::styled(
                        format!(" {t} "),
                        bold(color).bg(theme::SELECT_BG),
                    ));
                    l.push(Span::raw(" "));
                }
                let used: usize = l.iter().map(|s| s.content.width()).sum();
                let tail = format!("  {} · {}", cut(&c.author, 14), ago(c.time));
                let room = w.saturating_sub(used + tail.width() + 1);
                if room >= 12 {
                    let s = cut(&c.subject, room);
                    let fill = room - s.width();
                    l.push(Span::styled(s, fg(theme::TEXT)));
                    l.push(Span::raw(" ".repeat(fill)));
                    l.push(Span::styled(tail, fg(theme::MUTED)));
                } else {
                    l.push(Span::styled(
                        cut(&c.subject, w.saturating_sub(used + 1)),
                        fg(theme::TEXT),
                    ));
                }
            }
            Line::from(l)
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

// ---------- limits ----------

fn until(t: i64) -> String {
    let s = t - chrono::Utc::now().timestamp();
    match s {
        i64::MIN..=0 => t!("resets any moment").into(),
        1..=3599 => t!("resets in {m} min", m = s / 60 + 1),
        3600..=86399 => t!("resets in {h} h {m} min", h = s / 3600, m = s % 3600 / 60),
        _ => t!("resets in {d} d {h} h", d = s / 86400, h = s % 86400 / 3600),
    }
}

fn gauge(used: f32, width: usize, tick: u64) -> Vec<Span<'static>> {
    let fill = used.clamp(0.0, 100.0) / 100.0 * width as f32;
    let rgb = theme::usage(used);
    let head = (tick as f32 * 0.8) % (width as f32 + 20.0) - 5.0;
    (0..width)
        .map(|i| {
            let part = fill - i as f32;
            if part <= 0.0 {
                return Span::styled("▁", fg(theme::LINE));
            }
            let glow = (1.0 - (i as f32 - head).abs() / 4.0).max(0.0) * 0.55;
            // The bar starts darker and gains colour towards the end.
            let depth = -0.35 * (1.0 - i as f32 / width as f32);
            let c = theme::shade(rgb, if glow > 0.0 { glow } else { depth });
            let ch = if part >= 0.5 { "█" } else { "▌" };
            Span::styled(ch, fg(c))
        })
        .collect()
}

fn limits(app: &App, f: &mut Frame, area: Rect) {
    // Agents with known limits first, then the open ones without data.
    let mut cards: Vec<AgentLimits> = app.state.limits.clone();
    for s in &app.state.sessions {
        if !cards.iter().any(|c| c.agent == s.agent) {
            let error = if crate::limits::supported(&s.agent) {
                None
            } else {
                Some(t!("this agent does not report limits").into())
            };
            cards.push(AgentLimits {
                agent: s.agent.clone(),
                error,
                ..Default::default()
            });
        }
    }
    if cards.is_empty() {
        let l = Line::styled(t!("Asking the agents…"), fg(theme::MUTED)).centered();
        f.render_widget(
            l,
            Rect::new(area.x, area.y + area.height / 2, area.width, 1),
        );
        return;
    }
    let mut y = area.y;
    for c in &cards {
        let rows = (c.windows.len() + c.notes.len() + c.error.is_some() as usize + 1) as u16;
        let h = rows.max(logo::HEIGHT) + 2;
        if y + h > area.bottom() {
            let left = cards.len() - cards.iter().position(|x| x.agent == c.agent).unwrap_or(0);
            if y < area.bottom() {
                let l = Line::styled(
                    format!(" {}", t!("{n} more, enlarge the window", n = left)),
                    fg(theme::MUTED),
                );
                f.render_widget(l, Rect::new(area.x, y, area.width, 1));
            }
            break;
        }
        card(app, c, f, Rect::new(area.x, y, area.width, h));
        y += h;
    }
}

fn card(app: &App, l: &AgentLimits, f: &mut Frame, area: Rect) {
    let Some(a) = app.state.agents.iter().find(|a| a.id == l.agent) else {
        return;
    };
    let mine: Vec<_> = app
        .state
        .sessions
        .iter()
        .filter(|s| s.agent == a.id && s.status != Status::Exited)
        .collect();
    let busy = mine.iter().any(|s| s.status == Status::Working);
    let brand = theme::brand(&a.color);
    let mut title = vec![Span::styled(
        format!(" {} {} ", a.icon, a.name),
        bold(brand),
    )];
    if !l.plan.is_empty() {
        title.push(Span::styled(format!("{} ", l.plan), fg(theme::MUTED)));
    }
    if !mine.is_empty() {
        title.push(Span::styled(
            format!("{} ", t!("open: {n}", n = mine.len())),
            fg(theme::GREEN),
        ));
    }
    let mut block = panel(Line::from(title), false);
    if !mine.is_empty() {
        block = block.border_style(fg(brand));
    }
    if l.updated_at > 0 {
        let t = if chrono::Utc::now().timestamp() - l.updated_at < 60 {
            t!("just now").to_string()
        } else {
            t!("{time} ago", time = ago(l.updated_at))
        };
        block = block.title(Line::styled(format!(" {t} "), fg(theme::MUTED)).right_aligned());
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [pic, _, body] = Layout::horizontal([
        Constraint::Length(if inner.width > 60 { logo::WIDTH + 2 } else { 0 }),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);
    if pic.width > 0 {
        let r = Rect::new(pic.x + 1, pic.y, logo::WIDTH, pic.height);
        f.render_widget(
            Paragraph::new(logo::lines(&a.id, &a.color, app.tick, busy)),
            r,
        );
    }
    let label_w = l.windows.iter().map(|w| w.label.width()).max().unwrap_or(0);
    let wide = body.width as usize > label_w + 60;
    let bar = (body.width as usize)
        .saturating_sub(label_w + if wide { 40 } else { 10 })
        .clamp(5, 60);
    let mut out: Vec<Line> = vec![];
    for w in &l.windows {
        let fill = label_w - w.label.width();
        let mut s = vec![Span::styled(
            format!("{}{}  ", w.label, " ".repeat(fill)),
            fg(theme::TEXT),
        )];
        s.extend(gauge(w.used, bar, app.tick));
        let (r, g, b) = theme::usage(w.used);
        s.push(Span::styled(
            format!(" {:>3.0}%", w.used),
            bold(Color::Rgb(r, g, b)),
        ));
        if let (true, Some(t)) = (wide, w.resets_at) {
            s.push(Span::styled(format!("  {}", until(t)), fg(theme::MUTED)));
        }
        out.push(Line::from(s));
    }
    out.extend(
        l.notes
            .iter()
            .map(|n| Line::styled(n.clone(), fg(theme::MUTED))),
    );
    if let Some(e) = &l.error {
        let text = if l.windows.is_empty() {
            e.clone()
        } else {
            t!("The numbers may be out of date: {error}", error = e)
        };
        out.push(Line::styled(text, fg(theme::YELLOW)));
    }
    if out.is_empty() {
        out.push(Line::styled(t!("Asking…"), fg(theme::MUTED)));
    }
    f.render_widget(Paragraph::new(out), body);
}

// ---------- windows on top ----------

fn popup(f: &mut Frame, area: Rect, w: u16, h: u16, title: &str) -> Rect {
    let (w, h) = (w.min(area.width), h.min(area.height));
    let r = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    f.render_widget(Clear, r);
    let b = panel(
        Line::styled(format!(" {title} "), bold(theme::ACCENT)),
        true,
    )
    .style(Style::new().bg(theme::BAR_BG));
    let inner = b.inner(r);
    f.render_widget(b, r);
    inner
}

fn widest(l: &[Line]) -> u16 {
    l.iter().map(Line::width).max().unwrap_or(0) as u16
}

fn languages(sel: usize, f: &mut Frame, area: Rect) {
    let r = popup(
        f,
        area,
        34,
        i18n::LANGS.len() as u16 + 2,
        t!("Interface language"),
    );
    let top = (sel + 1).saturating_sub(r.height as usize);
    let l: Vec<Line> = i18n::LANGS
        .iter()
        .enumerate()
        .skip(top)
        .map(|(i, l)| {
            let on = i == i18n::current();
            let text = format!(" {} {:<6} {}", if on { "●" } else { " " }, l.code, l.name);
            let line = Line::styled(text, fg(if on { theme::ACCENT } else { theme::TEXT }));
            if i == sel {
                line.style(bold(theme::TEXT).bg(theme::SELECT_BG))
            } else {
                line
            }
        })
        .collect();
    f.render_widget(Paragraph::new(l), r);
}

fn input_line(text: &str, width: usize, on: bool) -> Line<'static> {
    let last = text.rsplit('\n').next().unwrap_or("");
    let shown = cut_left(last, width.saturating_sub(3));
    let mut l = vec![Span::styled(shown, fg(theme::TEXT))];
    if on {
        l.push(Span::styled("▏", bold(theme::ACCENT)));
    }
    Line::from(l)
}

fn modal(app: &mut App, f: &mut Frame, area: Rect) {
    let Some(mut m) = app.modal.take() else {
        return;
    };
    app.areas.links.clear();
    match &mut m {
        Modal::Help => help(app, f, area),
        Modal::Phone => phone(app, f, area),
        Modal::Lang(i) => languages(*i, f, area),
        Modal::Confirm { text, .. } => {
            let w = (text.width() as u16 + 6).clamp(36, 80);
            let r = popup(f, area, w, 6, t!("Confirm"));
            let l = vec![
                Line::styled(text.clone(), fg(theme::TEXT)),
                Line::raw(""),
                Line::from(vec![
                    Span::styled("Enter", bold(theme::ACCENT)),
                    Span::styled(format!(" {}    ", t!("yes")), fg(theme::MUTED)),
                    Span::styled("Esc", bold(theme::ACCENT)),
                    Span::styled(format!(" {}", t!("no")), fg(theme::MUTED)),
                ]),
            ];
            f.render_widget(Paragraph::new(l).centered().wrap(Wrap { trim: true }), r);
        }
        Modal::Input { title, text, .. } => {
            let r = popup(f, area, 74, 3, title);
            f.render_widget(input_line(text, r.width as usize, true), r);
        }
        Modal::Doc(d) => {
            let r = Rect::new(
                area.x + 2,
                area.y + 1,
                area.width.saturating_sub(4),
                area.height.saturating_sub(2),
            );
            f.render_widget(Clear, r);
            app.areas.doc = document(d, t!("this is how the merge looks, Esc closes"), true, f, r);
        }
        Modal::New(n) => new_agent(app, n, f, area),
    }
    app.modal = Some(m);
    if matches!(app.modal, Some(Modal::Doc(_))) {
        doc_marks(app, f);
    }
}

fn new_agent(app: &App, n: &NewAgent, f: &mut Frame, area: Rect) {
    let r = popup(f, area, 78, 11, t!("New agent"));
    let w = r.width as usize;
    let Some(a) = app.state.agents.get(n.agent) else {
        return;
    };
    let root = app.roots().get(n.root).cloned().unwrap_or_default();
    let names = [
        t!("Agent"),
        t!("Project"),
        t!("Where to work"),
        t!("Branch name"),
        t!("Task"),
    ];
    let label_w = names.iter().map(|n| n.width()).max().unwrap_or(0) + 1;
    let label = |i: usize, t: &str| {
        let on = n.field == i;
        let mark = if on { "▍" } else { " " };
        Span::styled(
            format!("{mark}{}", i18n::pad(t, label_w)),
            if on {
                bold(theme::ACCENT)
            } else {
                fg(theme::MUTED)
            },
        )
    };
    let pick = |i: usize, s: String, c: Color| {
        let arrows = if n.field == i {
            ("‹ ", " ›")
        } else {
            ("  ", "")
        };
        vec![
            Span::styled(arrows.0, fg(theme::ACCENT)),
            Span::styled(s, bold(c)),
            Span::styled(arrows.1, fg(theme::ACCENT)),
        ]
    };
    let row = |i: usize, t: &str, rest: Vec<Span<'static>>| {
        let mut l = vec![label(i, t)];
        l.extend(rest);
        Line::from(l)
    };
    let mut name = format!("{} {}", a.icon, a.name);
    if !a.installed {
        name.push_str(&format!(" ({})", t!("not installed")));
    }
    let field = |i: usize, text: &str, hint: &str| {
        let mut v = vec![Span::raw("  ")];
        if text.is_empty() && n.field != i {
            v.push(Span::styled(hint.to_string(), fg(theme::LINE)));
        } else {
            v.extend(input_line(text, w.saturating_sub(label_w + 4), n.field == i).spans);
        }
        v
    };
    let place = if n.isolate {
        t!("separate branch and project copy")
    } else {
        t!("shared folder")
    };
    let mut l = vec![
        row(0, names[0], pick(0, name, theme::brand(&a.color))),
        row(
            1,
            names[1],
            pick(
                1,
                cut_left(&tilde(&root), w.saturating_sub(label_w + 8)),
                theme::TEXT,
            ),
        ),
        row(
            2,
            names[2],
            pick(
                2,
                place.into(),
                if n.isolate {
                    theme::GREEN
                } else {
                    theme::YELLOW
                },
            ),
        ),
        row(
            3,
            names[3],
            if n.isolate {
                field(3, &n.branch, t!("chosen automatically"))
            } else {
                vec![Span::styled(
                    format!("  {}", t!("not needed")),
                    fg(theme::LINE),
                )]
            },
        ),
        row(4, names[4], field(4, &n.prompt, t!("may be left empty"))),
        Line::raw(""),
    ];
    let busy = app
        .state
        .sessions
        .iter()
        .any(|s| s.cwd == root && s.status != Status::Exited);
    if busy && !n.isolate {
        l.push(Line::styled(
            format!(
                " {}",
                t!("An agent already works here, changes may overlap")
            ),
            fg(theme::YELLOW),
        ));
    } else {
        l.push(Line::raw(""));
    }
    l.push(Line::raw(""));
    l.push(Line::from(vec![
        Span::styled(" Enter", bold(theme::ACCENT)),
        Span::styled(format!(" {}   ", t!("start")), fg(theme::MUTED)),
        Span::styled("↑↓", bold(theme::ACCENT)),
        Span::styled(format!(" {}   ", t!("field")), fg(theme::MUTED)),
        Span::styled("←→", bold(theme::ACCENT)),
        Span::styled(format!(" {}   ", t!("choice")), fg(theme::MUTED)),
        Span::styled("Esc", bold(theme::ACCENT)),
        Span::styled(format!(" {}", t!("cancel")), fg(theme::MUTED)),
    ]));
    f.render_widget(Paragraph::new(l), r);
}

/// QR in half blocks: dark dots on a white field, otherwise a camera cannot read it.
pub fn qr(text: &str) -> Vec<String> {
    let Ok(code) = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::L) else {
        return vec![];
    };
    let n = code.width() as i32;
    let dark = |x: i32, y: i32| {
        (0..n).contains(&x)
            && (0..n).contains(&y)
            && code[(x as usize, y as usize)] == qrcode::Color::Dark
    };
    (-2..n + 2)
        .step_by(2)
        .map(|y| {
            (-2..n + 2)
                .map(|x| match (dark(x, y), dark(x, y + 1)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    _ => ' ',
                })
                .collect()
        })
        .collect()
}

fn phone(app: &App, f: &mut Frame, area: Rect) {
    let web = &app.state.web;
    let mut l: Vec<Line> = vec![];
    let toggle = |t: &str| {
        Line::from(vec![
            Span::styled("Enter", bold(theme::ACCENT)),
            Span::styled(format!(" {t}"), fg(theme::MUTED)),
        ])
        .centered()
    };
    match (&web.url, crate::config::web_token()) {
        (Some(url), Ok(token)) => {
            let ink = Style::new().fg(Color::Black).bg(Color::White);
            l.extend(
                qr(&format!("{url}#{token}"))
                    .into_iter()
                    .map(|r| Line::from(Span::styled(r, ink)).centered()),
            );
            l.push(Line::raw(""));
            l.push(Line::styled(url.clone(), fg(theme::BLUE)).centered());
            l.push(
                Line::styled(
                    t!("The phone must be in your Tailscale network"),
                    fg(theme::MUTED),
                )
                .centered(),
            );
            l.push(
                Line::styled(
                    t!("The code gives full access to the agents, do not show it"),
                    fg(theme::YELLOW),
                )
                .centered(),
            );
            l.push(toggle(t!("turn access off")));
        }
        _ if web.enabled => {
            l.push(Line::raw(""));
            let t = web
                .error
                .clone()
                .unwrap_or_else(|| t!("Turning on…").into());
            l.push(Line::styled(t, fg(theme::YELLOW)).centered());
            l.push(Line::raw(""));
            l.push(toggle(t!("turn access off")));
        }
        _ => {
            l.push(Line::raw(""));
            l.push(
                Line::styled(
                    t!("You can control the agents from a phone over Tailscale."),
                    fg(theme::TEXT),
                )
                .centered(),
            );
            l.push(
                Line::styled(
                    t!("The page is visible only inside your network."),
                    fg(theme::MUTED),
                )
                .centered(),
            );
            l.push(Line::raw(""));
            l.push(toggle(t!("turn access on")));
        }
    }
    let w = widest(&l).max(62) + 4;
    let r = popup(f, area, w, l.len() as u16 + 2, t!("Phone"));
    f.render_widget(Paragraph::new(l), r);
}

fn help(app: &App, f: &mut Frame, area: Rect) {
    let leave = format!("Ctrl+{}", app.leave_key.to_ascii_uppercase());
    let click = if cfg!(target_os = "macos") {
        t!("Cmd+click")
    } else {
        t!("Ctrl+click")
    };
    let groups: [(&str, Vec<(&str, &str)>); 4] = [
        (
            t!("Everywhere"),
            vec![
                ("1 2 3 4", t!("agents, files, branches, limits")),
                ("n", t!("new agent")),
                ("p", t!("add a project")),
                ("w", t!("phone access")),
                ("L", t!("language")),
                (t!("drag"), t!("select text and copy it")),
                (click, t!("open the link")),
                ("q", t!("quit, the agents keep working")),
            ],
        ),
        (
            t!("Agents"),
            vec![
                ("Enter", t!("type to the agent")),
                (leave.as_str(), t!("return from input")),
                ("← →", t!("choose an agent")),
                ("z", t!("zoom in and back")),
                ("g", t!("go to the one waiting")),
                ("f  c", t!("its files, commit its changes")),
                ("x  r", t!("stop or remove, continue")),
            ],
        ),
        (
            t!("Files"),
            vec![
                ("d", t!("file or changes")),
                ("u", t!("changes within the whole file")),
                ("b", t!("compare with the base branch")),
                (",  .", t!("previous and next change")),
                ("m", t!("formatted Markdown or source")),
                ("c  /", t!("changed only, search")),
            ],
        ),
        (
            t!("Branches"),
            vec![
                ("Tab", t!("branches, overlaps, history")),
                ("Enter", t!("branch files or the conflicting place")),
                ("m", t!("merge the branch into the project")),
                ("b  x", t!("new branch, remove copy")),
            ],
        ),
    ];
    let keys = groups.iter().flat_map(|g| &g.1);
    let col = keys.map(|(k, _)| k.width()).max().unwrap_or(0) + 2;
    let mut l = vec![];
    for (t, keys) in groups {
        l.push(Line::styled(format!(" {t}"), bold(theme::BLUE)));
        for (k, d) in keys {
            l.push(Line::from(vec![
                Span::styled(format!("   {}", i18n::pad(k, col)), bold(theme::ACCENT)),
                Span::styled(d.to_string(), fg(theme::TEXT)),
            ]));
        }
    }
    let w = widest(&l).max(56) + 4;
    let r = popup(f, area, w, l.len() as u16 + 2, t!("Keys"));
    f.render_widget(Paragraph::new(l), r);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::viewer::{Body, Doc};
    use crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn sample() -> App {
        let mut a = App::new(None, 'q');
        let agents = crate::config::Config::default().all_agents().unwrap();
        let s = |sid, agent: &str, status, branch: &str| SessionInfo {
            sid,
            agent: agent.into(),
            title: "fixing tests".into(),
            project: "/p/shop".into(),
            cwd: format!("/w/{branch}"),
            branch: branch.into(),
            isolated: true,
            status,
            exit_code: None,
            cols: 80,
            rows: 24,
            started_at: 0,
            changed: 2,
            added: 10,
            removed: 3,
        };
        a.message(ServerMsg::State {
            ev: StateTag::State,
            state: Box::new(State {
                version: env!("CARGO_PKG_VERSION").into(),
                sessions: vec![
                    s(1, "claude", Status::Working, "agtop/корзина"),
                    s(2, "agy", Status::Waiting, "agtop/оплата"),
                    s(3, "qwen", Status::Exited, "main"),
                ],
                projects: vec![ProjectInfo {
                    path: "/p/shop".into(),
                    name: "shop".into(),
                    is_git: true,
                    branch: "main".into(),
                }],
                agents,
                limits: vec![AgentLimits {
                    agent: "claude".into(),
                    windows: vec![LimitWindow {
                        label: "5 h".into(),
                        used: 82.0,
                        resets_at: Some(i64::MAX / 2),
                    }],
                    ..Default::default()
                }],
                web: WebInfo::default(),
                lang: String::new(),
            }),
        });
        a.git.root = "/p/shop".into();
        a.git.report = Some(ConflictReport {
            base: "main".into(),
            branches: ["main", "agtop/корзина"]
                .iter()
                .enumerate()
                .map(|(i, n)| BranchInfo {
                    name: n.to_string(),
                    path: Some(format!("/w/{n}")),
                    is_base: i == 0,
                    ahead: i,
                    behind: 0,
                    dirty: i,
                    files: vec![],
                })
                .collect(),
            pairs: vec![BranchPair {
                a: "main".into(),
                b: "agtop/корзина".into(),
                conflicts: vec!["src/cart.ts".into()],
                shared: vec![],
            }],
            skipped: 0,
        });
        a
    }

    fn shot(a: &mut App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(a, f)).unwrap();
        let b = t.backend().buffer().clone();
        (0..h)
            .map(|y| (0..w).map(|x| b[(x, y)].symbol()).collect::<String>() + "\n")
            .collect()
    }

    /// Any window at any size draws without a panic.
    #[test]
    fn draws_everything_at_any_size() {
        let mut a = sample();
        a.files.doc = Some(Doc::new(
            "очень/длинный/путь/к/файлу.md",
            Body::Markdown("# Привет\n\n|a|b|\n|-|-|\n|1|2|".into()),
        ));
        a.files.mode = Some(FileMode::Text);
        let sizes = [(1, 1), (30, 8), (45, 20), (80, 24), (140, 45), (260, 80)];
        // Every language once, then English at the remaining sizes.
        let langs = i18n::LANGS.iter().map(|l| (l.code, (80, 24)));
        for (lang, (w, h)) in langs.chain(sizes.map(|s| ("en", s))) {
            i18n::set(lang);
            for v in VIEWS {
                for zoom in [false, true] {
                    a.view = v;
                    a.zoom = zoom;
                    a.files.reading = zoom;
                    for m in 0..6 {
                        a.modal = match m {
                            1 => Some(Modal::Help),
                            2 => Some(Modal::Phone),
                            3 => Some(Modal::New(NewAgent {
                                agent: 0,
                                root: 0,
                                isolate: zoom,
                                branch: "x".into(),
                                prompt: "a long task ".repeat(20),
                                field: 4,
                            })),
                            5 => Some(Modal::Lang(3)),
                            4 => Some(Modal::Confirm {
                                text: "Sure?".into(),
                                cmd: Cmd::RefreshLimits,
                                then: None,
                            }),
                            _ => None,
                        };
                        shot(&mut a, w, h);
                        a.modal = None;
                    }
                }
            }
        }
    }

    #[test]
    fn shows_what_matters() {
        let mut a = sample();
        let s = shot(&mut a, 160, 45);
        for t in ["Claude", "Antigravity", "needs an answer", "82%", "shop"] {
            assert!(s.contains(t), "{t}\n{s}");
        }
        a.view = View::Git;
        let s = shot(&mut a, 160, 45);
        assert!(
            s.contains("src/cart.ts") && s.contains("Conflicts with") || s.contains("✖ conflict"),
            "{s}"
        );
        a.view = View::Limits;
        let s = shot(&mut a, 160, 60);
        assert!(s.contains("does not report limits"), "{s}");
    }

    #[test]
    fn follows_the_language() {
        let mut a = sample();
        let state = State {
            lang: "de".into(),
            ..a.state.clone()
        };
        a.message(ServerMsg::State {
            ev: StateTag::State,
            state: Box::new(state),
        });
        let s = shot(&mut a, 160, 45);
        assert!(s.contains("Dateien") && s.contains(" DE "), "{s}");
        a.modal = Some(Modal::Lang(0));
        assert!(shot(&mut a, 80, 24).contains("Sprache der Oberfläche"));
    }

    #[test]
    fn words() {
        assert_eq!(cut("привет", 4), "при…");
        assert_eq!(cut_left("привет", 4), "…вет");
        assert!(qr("http://100.64.0.1:7717/#abc").len() > 10);
    }

    fn mouse(a: &mut App, kind: MouseEventKind, x: u16, y: u16) {
        a.event(Event::Mouse(MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        }));
    }

    #[test]
    fn select_text_and_open_links() {
        const LEFT: MouseButton = MouseButton::Left;
        let mut a = sample();
        a.view = View::Agents;
        let sid = a.state.sessions[0].sid;
        a.selected = Some(sid);
        a.typing = false;
        let mut term = crate::tui::term::Term::new();
        term.feed(0, b"first line\r\nsee https://a.io/x now\r\n");
        a.terms.insert(sid, term);
        let mut t = Terminal::new(TestBackend::new(120, 40)).unwrap();
        t.draw(|f| draw(&mut a, f)).unwrap();
        let r = a.areas.tiles.iter().find(|t| t.1 == sid).unwrap().0;
        assert_eq!(a.areas.links[0].1, "https://a.io/x");
        assert_eq!(a.areas.links[0].0, Rect::new(r.x + 4, r.y + 1, 14, 1));

        // Output that arrives during the selection waits for its end.
        mouse(&mut a, MouseEventKind::Down(LEFT), r.x + 6, r.y);
        let mut frame = sid.to_le_bytes().to_vec();
        frame.extend(b"\0late");
        a.frame(&frame);
        mouse(&mut a, MouseEventKind::Drag(LEFT), r.x + 2, r.y + 1);
        assert!(!a.terms[&sid].screen().contents().contains("late"));
        mouse(&mut a, MouseEventKind::Up(LEFT), r.x + 2, r.y + 1);
        assert!(a.terms[&sid].screen().contents().contains("late"));
        assert_eq!(a.copy.take().as_deref(), Some("line\nsee"));
        assert!(!a.typing, "selecting is not a click");
        t.draw(|f| draw(&mut a, f)).unwrap();
        assert_eq!(t.backend().buffer()[(r.x + 7, r.y)].bg, theme::MARK_BG);

        // The mark disappears when the text under it changes.
        frame.truncate(4);
        frame.extend(b"\0\x1b[H\x1b[2Jother");
        a.frame(&frame);
        t.draw(|f| draw(&mut a, f)).unwrap();
        assert!(a.sel.is_none() && a.areas.links.is_empty());

        // A plain click still starts input.
        mouse(&mut a, MouseEventKind::Down(LEFT), r.x + 1, r.y);
        mouse(&mut a, MouseEventKind::Up(LEFT), r.x + 1, r.y);
        assert!(a.typing && a.copy.is_none());
    }

    #[test]
    fn select_in_a_document() {
        let mut a = sample();
        a.view = View::Files;
        let code = "let a = 1;\nlet b = 2; // https://b.io\n";
        a.files.doc = Some(Doc::new("x.rs", Body::Code(code.into())));
        let mut t = Terminal::new(TestBackend::new(140, 40)).unwrap();
        t.draw(|f| draw(&mut a, f)).unwrap();
        let r = a.areas.doc;
        assert_eq!(a.areas.links[0].1, "https://b.io");
        // Line numbers are not copied.
        mouse(&mut a, MouseEventKind::Down(MouseButton::Left), r.x, r.y);
        mouse(
            &mut a,
            MouseEventKind::Drag(MouseButton::Left),
            r.x + 17,
            r.y + 1,
        );
        mouse(
            &mut a,
            MouseEventKind::Up(MouseButton::Left),
            r.x + 17,
            r.y + 1,
        );
        assert_eq!(a.copy.as_deref(), Some("let a = 1;\nlet b = 2;"));
    }
}
