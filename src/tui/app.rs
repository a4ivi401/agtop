//! Interface state and reaction to events.

use super::keys;
use super::select::{self, Point, Selection, Target, Unit};
use super::term::Term;
use super::viewer::{Body, Doc};
use crate::i18n;
use crate::markdown::is_markdown;
use crate::proto::*;
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Agents,
    Files,
    Git,
    Limits,
}

pub const VIEWS: [View; 4] = [View::Agents, View::Files, View::Git, View::Limits];

impl View {
    pub fn title(self) -> &'static str {
        match self {
            View::Agents => t!("Agents"),
            View::Files => t!("Files"),
            View::Git => t!("Branches"),
            View::Limits => t!("Limits"),
        }
    }
}

/// What to do with the reply to a command.
pub enum Pending {
    Nothing,
    Say(&'static str),
    Spawned,
    Project,
    Tree(String),
    /// Root, path and mode the content was requested for.
    Body(String, String, FileMode),
    Graph(String),
    Report(String),
    ConflictFile(String),
    Merged,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum FileMode {
    Text,
    Source,
    Diff { base: bool, full: bool },
}

/// A file tree row.
pub struct TreeRow {
    pub path: String,
    pub name: String,
    pub depth: usize,
    pub dir: bool,
    pub mark: String,
}

#[derive(Default)]
pub struct Files {
    pub root: String,
    pub entries: Vec<TreeEntry>,
    pub open: BTreeSet<String>,
    pub rows: Vec<TreeRow>,
    pub cursor: usize,
    pub only_changed: bool,
    pub filter: String,
    pub doc: Option<Doc>,
    pub mode: Option<FileMode>,
    pub reading: bool,
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum GitFocus {
    #[default]
    Branches,
    Pairs,
    Graph,
}

#[derive(Default)]
pub struct Git {
    pub root: String,
    pub graph: Vec<GraphRow>,
    pub report: Option<ConflictReport>,
    pub focus: GitFocus,
    pub branch: usize,
    pub pair: usize,
    pub scroll: usize,
    pub busy: bool,
    pub asked: Option<Instant>,
}

pub struct NewAgent {
    pub agent: usize,
    pub root: usize,
    pub isolate: bool,
    pub branch: String,
    pub prompt: String,
    pub field: usize,
}

pub enum InputFor {
    Project,
    Commit(String),
    Branch(String),
    Filter,
}

pub enum Modal {
    New(NewAgent),
    Input {
        title: String,
        text: String,
        action: InputFor,
    },
    Confirm {
        text: String,
        cmd: Cmd,
        then: Option<Pending>,
    },
    Phone,
    Help,
    /// Language choice: position in the list.
    Lang(usize),
    Doc(Box<Doc>),
}

pub struct Toast {
    pub text: String,
    pub bad: bool,
    pub at: Instant,
}

/// Screen areas for the mouse. Filled in while drawing.
#[derive(Default)]
pub struct Areas {
    pub tabs: Vec<(Rect, View)>,
    pub tiles: Vec<(Rect, u32)>,
    pub links: Vec<(Rect, String)>,
    pub side: Vec<(Rect, u32)>,
    pub tree: Rect,
    pub tree_top: usize,
    pub doc: Rect,
    pub branches: Rect,
    pub pairs: Rect,
    pub graph: Rect,
    pub lang: Rect,
}

/// The left button is held over a terminal or a document.
struct Press {
    target: Target,
    at: Position,
    /// Text under the button when it was pressed.
    word: (Point, Point),
    unit: Unit,
    dragged: bool,
    /// The agent was already selected.
    same: bool,
    link: Option<String>,
}

/// Output kept back while text is being selected, at most this much.
const MAX_HELD: usize = 4 << 20;

pub struct App {
    pub state: State,
    pub view: View,
    pub selected: Option<u32>,
    pub typing: bool,
    pub zoom: bool,
    pub terms: HashMap<u32, Term>,
    pub files: Files,
    pub git: Git,
    pub modal: Option<Modal>,
    pub toast: Option<Toast>,
    pub areas: Areas,
    pub tick: u64,
    pub dirty: bool,
    pub bell: bool,
    pub quit: bool,
    pub sel: Option<Selection>,
    pub hover: Position,
    /// Text for the clipboard and a link to open.
    pub copy: Option<String>,
    pub open: Option<String>,
    press: Option<Press>,
    last_click: Option<(Instant, Position, u8)>,
    held: Vec<(u32, u8, Vec<u8>)>,
    pub leave_key: char,
    pub outbox: Vec<(Cmd, Pending)>,
    pub pending: HashMap<u64, Pending>,
    /// The project the program was started with.
    project: Option<String>,
    sizes: HashMap<u32, (u16, u16)>,
    ready: bool,
}

impl App {
    pub fn new(project: Option<String>, leave_key: char) -> Self {
        Self {
            state: State::default(),
            view: View::Agents,
            selected: None,
            typing: false,
            zoom: false,
            terms: HashMap::new(),
            files: Files::default(),
            git: Git::default(),
            modal: None,
            toast: None,
            areas: Areas::default(),
            tick: 0,
            dirty: true,
            bell: false,
            quit: false,
            sel: None,
            hover: Position::default(),
            copy: None,
            open: None,
            press: None,
            last_click: None,
            held: vec![],
            leave_key: keys::latin(leave_key).to_ascii_lowercase(),
            outbox: vec![],
            pending: HashMap::new(),
            project,
            sizes: HashMap::new(),
            ready: false,
        }
    }

    fn ask(&mut self, cmd: Cmd, p: Pending) {
        self.outbox.push((cmd, p));
    }

    pub fn say(&mut self, text: impl Into<String>, bad: bool) {
        self.toast = Some(Toast {
            text: text.into(),
            bad,
            at: Instant::now(),
        });
    }

    pub fn session(&self, sid: u32) -> Option<&SessionInfo> {
        self.state.sessions.iter().find(|s| s.sid == sid)
    }
    pub fn current(&self) -> Option<&SessionInfo> {
        self.session(self.selected?)
    }

    /// Folders to switch between: projects and agents' copies.
    pub fn roots(&self) -> Vec<String> {
        let mut v: Vec<String> = self.state.projects.iter().map(|p| p.path.clone()).collect();
        for s in &self.state.sessions {
            if !v.contains(&s.cwd) {
                v.push(s.cwd.clone());
            }
        }
        v
    }

    fn default_root(&self) -> Option<String> {
        self.current()
            .map(|s| s.cwd.clone())
            .or_else(|| self.project.clone())
            .or_else(|| self.state.projects.first().map(|p| p.path.clone()))
    }

    // ---------- background process messages ----------

    pub fn frame(&mut self, b: &[u8]) {
        if let Some((sid, kind, data)) = decode_frame(b) {
            // The text must not run away from under the mouse.
            if self
                .press
                .as_ref()
                .is_some_and(|p| p.target == Target::Term(sid))
            {
                self.held.push((sid, kind, data.to_vec()));
                if self.held.iter().map(|h| h.2.len()).sum::<usize>() > MAX_HELD {
                    self.end_press();
                }
                return;
            }
            if let Some(t) = self.terms.get_mut(&sid) {
                t.feed(kind, data);
                self.dirty |= self.view == View::Agents;
            }
        }
    }

    pub fn message(&mut self, m: ServerMsg) {
        self.dirty = true;
        match m {
            ServerMsg::State { state, .. } => self.set_state(*state),
            ServerMsg::Err { id, err } => {
                if matches!(self.pending.remove(&id), Some(Pending::Report(_))) {
                    self.git.busy = false;
                }
                self.say(err, true);
            }
            ServerMsg::Ok { id, ok } => {
                if let Some(p) = self.pending.remove(&id) {
                    self.answer(p, ok);
                }
            }
        }
    }

    fn set_state(&mut self, new: State) {
        let old = std::mem::replace(&mut self.state, new);
        if !self.state.lang.is_empty() && self.state.lang != i18n::code() {
            i18n::set(&self.state.lang);
            // Notes inside open documents were made in the previous language.
            for d in [&mut self.files.doc].into_iter().flatten() {
                d.refresh();
            }
        }
        for s in &self.state.sessions {
            if let std::collections::hash_map::Entry::Vacant(e) = self.terms.entry(s.sid) {
                e.insert(Term::new());
                self.outbox
                    .push((Cmd::Attach { sid: s.sid }, Pending::Nothing));
            }
        }
        let live: Vec<u32> = self.state.sessions.iter().map(|s| s.sid).collect();
        self.terms.retain(|k, _| live.contains(k));
        self.sizes.retain(|k, _| live.contains(k));
        if self.selected.is_none_or(|s| !live.contains(&s)) {
            self.selected = live.first().copied();
            self.typing = false;
        }

        let mut news = None;
        for s in &self.state.sessions {
            let was = old
                .sessions
                .iter()
                .find(|o| o.sid == s.sid)
                .map(|o| o.status);
            let watching = self.typing && self.selected == Some(s.sid);
            if was.is_some() && was != Some(s.status) && !watching {
                let name = self.agent_name(&s.agent);
                match s.status {
                    Status::Waiting => {
                        self.bell = true;
                        news = Some((t!("{agent} needs an answer", agent = name), false));
                    }
                    Status::Exited if s.exit_code.unwrap_or(0) != 0 => {
                        news = Some((t!("{agent} exited with an error", agent = name), true))
                    }
                    _ => {}
                }
            }
        }
        if let Some((t, bad)) = news {
            self.say(t, bad);
        }
        if !self.ready {
            self.ready = true;
            if self.state.version != env!("CARGO_PKG_VERSION") {
                self.say(
                    t!("The background process is an old version. Run agtop stop and open again"),
                    true,
                );
            }
        }
        // Files in the open folder changed: refresh what is on the screen.
        let sum = |s: &State, root: &str| {
            s.sessions
                .iter()
                .find(|x| x.cwd == root)
                .map(|x| (x.changed, x.added, x.removed, x.branch.clone()))
        };
        if self.view == View::Files
            && sum(&old, &self.files.root) != sum(&self.state, &self.files.root)
        {
            self.load_tree();
        }
        let all = |s: &State| {
            s.sessions
                .iter()
                .map(|x| (x.changed, x.added, x.removed, x.branch.clone()))
                .collect::<Vec<_>>()
        };
        if self.view == View::Git && all(&old) != all(&self.state) {
            self.load_git();
        }
    }

    pub fn agent_name(&self, id: &str) -> String {
        self.state
            .agents
            .iter()
            .find(|a| a.id == id)
            .map_or_else(|| id.to_string(), |a| a.name.clone())
    }

    fn answer(&mut self, p: Pending, v: Value) {
        fn read<T: DeserializeOwned>(v: Value) -> Option<T> {
            serde_json::from_value(v).ok()
        }
        match p {
            Pending::Nothing => {}
            Pending::Say(t) => {
                self.say(t, false);
                self.refresh();
            }
            Pending::Merged => {
                self.say(
                    t!("Merged: {commit}", commit = v.as_str().unwrap_or("")),
                    false,
                );
                self.refresh();
            }
            Pending::Spawned => {
                if let Some(sid) = v["sid"].as_u64() {
                    self.selected = Some(sid as u32);
                    self.typing = true;
                    self.view = View::Agents;
                }
            }
            Pending::Project => {
                self.project = v["path"].as_str().map(String::from);
                self.say(t!("Project added"), false);
            }
            Pending::Tree(root) if root == self.files.root => {
                self.files.entries = read(v).unwrap_or_default();
                self.build_tree();
                self.load_doc();
            }
            Pending::Body(root, path, mode)
                if root == self.files.root && self.files.mode == Some(mode) =>
            {
                let body = match mode {
                    FileMode::Diff { .. } => Body::Diff(v.as_str().unwrap_or("").into()),
                    _ => match read::<FileText>(v) {
                        Some(f) if f.binary => {
                            Body::Note(t!("Binary file, it cannot be shown").into())
                        }
                        Some(f) if mode == FileMode::Text && is_markdown(&path) => {
                            Body::Markdown(f.text)
                        }
                        Some(f) => Body::Code(f.text),
                        None => return,
                    },
                };
                match &mut self.files.doc {
                    Some(d) if d.path == path => d.update(body),
                    _ => self.files.doc = Some(Doc::new(&path, body)),
                }
            }
            Pending::Graph(root) if root == self.git.root => {
                self.git.graph = read(v).unwrap_or_default();
            }
            Pending::Report(root) if root == self.git.root => {
                self.git.busy = false;
                self.git.report = read(v);
                let (b, p) = self
                    .git
                    .report
                    .as_ref()
                    .map_or((0, 0), |r| (r.branches.len(), r.pairs.len()));
                self.git.branch = self.git.branch.min(b.saturating_sub(1));
                self.git.pair = self.git.pair.min(p.saturating_sub(1));
            }
            Pending::ConflictFile(path) => {
                if let Some(f) = read::<FileText>(v) {
                    let body = if f.binary {
                        Body::Note(t!("Binary file: git cannot merge it by itself").into())
                    } else {
                        Body::Conflict(f.text.clone())
                    };
                    let mut d = Doc::new(&path, body);
                    // Show the first conflicting place right away.
                    d.scroll = f
                        .text
                        .lines()
                        .position(|l| l.starts_with("<<<<<<< "))
                        .unwrap_or(0)
                        .saturating_sub(3);
                    self.modal = Some(Modal::Doc(Box::new(d)));
                }
            }
            _ => {}
        }
    }

    // ---------- loading data ----------

    fn refresh(&mut self) {
        match self.view {
            View::Files => self.load_tree(),
            View::Git => self.load_git(),
            _ => {}
        }
    }

    fn load_tree(&mut self) {
        let root = self.files.root.clone();
        if !root.is_empty() {
            self.ask(Cmd::Tree { root: root.clone() }, Pending::Tree(root));
        }
    }

    fn load_doc(&mut self) {
        let (Some(d), Some(mode)) = (&self.files.doc, self.files.mode) else {
            return;
        };
        let (root, path) = (self.files.root.clone(), d.path.clone());
        let cmd = match mode {
            FileMode::Diff { base, full } => Cmd::Diff {
                root: root.clone(),
                path: path.clone(),
                base,
                full,
            },
            _ => Cmd::File {
                root: root.clone(),
                path: path.clone(),
            },
        };
        self.ask(cmd, Pending::Body(root, path, mode));
    }

    fn load_git(&mut self) {
        let root = self.git.root.clone();
        if root.is_empty() || self.git.busy {
            return;
        }
        self.git.asked = Some(Instant::now());
        self.git.busy = true;
        self.ask(
            Cmd::Graph { root: root.clone() },
            Pending::Graph(root.clone()),
        );
        self.ask(Cmd::Conflicts { root: root.clone() }, Pending::Report(root));
    }

    fn set_view(&mut self, v: View) {
        self.view = v;
        self.typing = false;
        let root = self.default_root().unwrap_or_default();
        match v {
            View::Files => {
                if self.files.root.is_empty() || !self.roots().contains(&self.files.root) {
                    self.set_files_root(root);
                } else {
                    self.load_tree();
                }
            }
            View::Git => {
                if self.git.root.is_empty() || !self.roots().contains(&self.git.root) {
                    self.set_git_root(root);
                } else {
                    self.load_git();
                }
            }
            _ => {}
        }
    }

    fn set_files_root(&mut self, root: String) {
        self.files = Files {
            root,
            only_changed: self.files.only_changed,
            ..Default::default()
        };
        self.load_tree();
    }

    fn set_git_root(&mut self, root: String) {
        // Branches are shared by all copies, so open the project itself.
        let root = self
            .state
            .sessions
            .iter()
            .find(|s| s.cwd == root)
            .map_or(root, |s| s.project.clone());
        self.git = Git {
            root,
            ..Default::default()
        };
        self.load_git();
    }

    fn cycle_root(&mut self, step: isize) {
        let git = self.view == View::Git;
        let list: Vec<String> = if git {
            self.state.projects.iter().map(|p| p.path.clone()).collect()
        } else {
            self.roots()
        };
        if list.is_empty() {
            return;
        }
        let cur = if git {
            &self.git.root
        } else {
            &self.files.root
        };
        let i = list.iter().position(|r| r == cur).unwrap_or(0) as isize;
        let next = list[(i + step).rem_euclid(list.len() as isize) as usize].clone();
        if git {
            self.set_git_root(next);
        } else {
            self.set_files_root(next);
        }
    }

    pub fn build_tree(&mut self) {
        let f = &mut self.files;
        let keep = f.rows.get(f.cursor).map(|r| r.path.clone());
        let filter = f.filter.to_lowercase();
        // Expand everything when searching or showing changes: the list is short anyway.
        let flat = f.only_changed || !filter.is_empty();
        let shown: Vec<&TreeEntry> = f
            .entries
            .iter()
            .filter(|e| !f.only_changed || !e.mark.is_empty())
            .filter(|e| filter.is_empty() || e.path.to_lowercase().contains(&filter))
            .collect();
        let mut dirty_dirs: BTreeSet<&str> = BTreeSet::new();
        for e in &shown {
            if !e.mark.is_empty() {
                dirty_dirs.extend(e.path.match_indices('/').map(|(i, _)| &e.path[..i]));
            }
        }
        // Folders above files on every level.
        let mut sorted: Vec<(Vec<(u8, &str)>, &TreeEntry)> = shown
            .iter()
            .map(|e| {
                let parts: Vec<&str> = e.path.split('/').collect();
                let n = parts.len();
                let key = parts
                    .into_iter()
                    .enumerate()
                    .map(|(i, p)| ((i + 1 == n) as u8, p))
                    .collect();
                (key, *e)
            })
            .collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));

        let mut rows: Vec<TreeRow> = vec![];
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for (_, e) in sorted {
            let mut hidden = false;
            for (depth, (i, _)) in e.path.match_indices('/').enumerate() {
                let dir = &e.path[..i];
                if hidden {
                    break;
                }
                if seen.insert(dir) {
                    rows.push(TreeRow {
                        path: dir.into(),
                        name: dir.rsplit('/').next().unwrap_or(dir).into(),
                        depth,
                        dir: true,
                        mark: if dirty_dirs.contains(dir) {
                            "•".into()
                        } else {
                            String::new()
                        },
                    });
                }
                hidden = !flat && !f.open.contains(dir);
            }
            if !hidden {
                rows.push(TreeRow {
                    path: e.path.clone(),
                    name: e.path.rsplit('/').next().unwrap_or(&e.path).into(),
                    depth: e.path.matches('/').count(),
                    dir: false,
                    mark: e.mark.clone(),
                });
            }
        }
        f.rows = rows;
        f.cursor = keep
            .and_then(|k| f.rows.iter().position(|r| r.path == k))
            .unwrap_or(f.cursor)
            .min(f.rows.len().saturating_sub(1));
    }

    fn open_row(&mut self, focus: bool) {
        let f = &mut self.files;
        let Some(r) = f.rows.get(f.cursor) else {
            return;
        };
        if r.dir {
            let p = r.path.clone();
            if !f.open.remove(&p) {
                f.open.insert(p);
            }
            self.build_tree();
            return;
        }
        // For a changed file the edits matter most, for the rest the content does.
        let mode = if r.mark.is_empty() {
            FileMode::Text
        } else {
            FileMode::Diff {
                base: false,
                full: false,
            }
        };
        f.reading = focus;
        if f.doc.as_ref().is_none_or(|d| d.path != r.path) {
            f.doc = Some(Doc::new(&r.path, Body::Note(t!("Loading…").into())));
            f.mode = Some(mode);
            self.load_doc();
        }
    }

    // ---------- time ----------

    pub fn tick(&mut self) {
        self.tick += 1;
        self.drag_past_edge();
        let busy = self
            .state
            .sessions
            .iter()
            .any(|s| matches!(s.status, Status::Working | Status::Waiting));
        if busy || self.view == View::Limits || (self.view == View::Agents && self.terms.is_empty())
        {
            self.dirty = true;
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|t| t.at.elapsed() > Duration::from_secs(6))
        {
            self.toast = None;
            self.dirty = true;
        }
        // Something outside could have changed the branches.
        if self.view == View::Git
            && self
                .git
                .asked
                .is_some_and(|t| t.elapsed() > Duration::from_secs(15))
        {
            self.load_git();
        }
    }

    /// After drawing, tile sizes are known and terminals are fitted to them.
    pub fn after_draw(&mut self) {
        for (r, sid) in &self.areas.tiles {
            let want = (r.width.max(20), r.height.max(5));
            if self.sizes.get(sid) != Some(&want) {
                self.sizes.insert(*sid, want);
                self.outbox.push((
                    Cmd::Resize {
                        sid: *sid,
                        cols: want.0,
                        rows: want.1,
                    },
                    Pending::Nothing,
                ));
            }
        }
    }

    // ---------- input ----------

    pub fn event(&mut self, e: Event) {
        self.dirty = true;
        match e {
            Event::Key(k) if k.kind != KeyEventKind::Release => self.key(k),
            Event::Paste(t) => self.paste(t),
            Event::Mouse(m) => self.mouse(m),
            _ => {}
        }
    }

    fn send_input(&mut self, sid: u32, data: String) {
        // The phone may have changed the size. Whoever is typing takes it back.
        if let (Some(want), Some(t)) = (self.sizes.get(&sid), self.terms.get(&sid)) {
            if (t.cols, t.rows) != *want {
                self.ask(
                    Cmd::Resize {
                        sid,
                        cols: want.0,
                        rows: want.1,
                    },
                    Pending::Nothing,
                );
            }
        }
        if let Some(t) = self.terms.get_mut(&sid) {
            t.scroll_to_bottom();
        }
        self.ask(Cmd::Input { sid, data }, Pending::Nothing);
    }

    fn paste(&mut self, t: String) {
        let clean = t.replace(['\r', '\n'], " ");
        match &mut self.modal {
            Some(Modal::Input { text, .. }) => text.push_str(&clean),
            Some(Modal::New(n)) => match n.field {
                3 => n.branch.push_str(clean.trim()),
                4 => n.prompt.push_str(&t),
                _ => {}
            },
            Some(_) => {}
            None => {
                if let (true, Some(sid)) = (self.typing, self.selected) {
                    let wrap = self
                        .terms
                        .get(&sid)
                        .is_some_and(|x| x.screen().bracketed_paste());
                    // A paste terminator inside the text would let it pose as key presses.
                    let body = t.replace("\x1b[201~", "").replace('\n', "\r");
                    let data = if wrap {
                        format!("\x1b[200~{body}\x1b[201~")
                    } else {
                        body
                    };
                    self.send_input(sid, data);
                }
            }
        }
    }

    fn key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        // Some terminals pass Cmd+C on when they have nothing selected themselves.
        if k.modifiers.contains(KeyModifiers::SUPER)
            && matches!(k.code, KeyCode::Char(c) if keys::latin(c) == 'c')
        {
            self.copy = self.sel.as_ref().and_then(|s| s.text.clone());
            if self.copy.is_some() {
                self.say(t!("Copied"), false);
            }
            return;
        }
        self.end_press();
        self.sel = None;
        if self.modal.is_some() {
            return self.modal_key(k);
        }
        if self.typing {
            let leave = matches!(k.code, KeyCode::Char(c)
                if ctrl && keys::latin(c).to_ascii_lowercase() == self.leave_key);
            if leave {
                self.typing = false;
            } else if let Some(sid) = self.selected {
                if self
                    .session(sid)
                    .is_some_and(|s| s.status == Status::Exited)
                {
                    self.typing = false;
                    return self.command(k);
                }
                let app = self
                    .terms
                    .get(&sid)
                    .is_some_and(|t| t.screen().application_cursor());
                if k.modifiers.contains(KeyModifiers::SHIFT) {
                    let page = self.terms.get(&sid).map_or(10, |t| t.rows as i32 - 2);
                    match k.code {
                        KeyCode::PageUp => return self.page_term(sid, KeyCode::PageUp, page),
                        KeyCode::PageDown => return self.page_term(sid, KeyCode::PageDown, -page),
                        _ => {}
                    }
                }
                let b = keys::encode(&k, app);
                if !b.is_empty() {
                    self.send_input(sid, String::from_utf8_lossy(&b).into_owned());
                }
            }
            return;
        }
        self.command(k)
    }

    fn scroll_term(&mut self, sid: u32, by: i32) {
        if let Some(t) = self.terms.get_mut(&sid) {
            t.scroll(by);
        }
    }

    /// Page keys. A full-screen agent has no history here, so the page key goes to the agent,
    /// which scrolls its own view. On the normal screen the history is scrolled.
    fn page_term(&mut self, sid: u32, code: KeyCode, by: i32) {
        let full = self
            .terms
            .get(&sid)
            .is_some_and(|t| t.screen().alternate_screen());
        if full {
            let k = KeyEvent::new(code, KeyModifiers::NONE);
            let data = String::from_utf8_lossy(&keys::encode(&k, false)).into_owned();
            self.ask(Cmd::Input { sid, data }, Pending::Nothing);
        } else {
            self.scroll_term(sid, by);
        }
    }

    /// Keys outside an agent terminal.
    fn command(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let c = match k.code {
            KeyCode::Char(c) => keys::latin(c),
            _ => '\0',
        };
        if ctrl {
            if c == 'c' {
                self.quit = true;
            }
            return;
        }
        match c {
            '1'..='4' => return self.set_view(VIEWS[c as usize - '1' as usize]),
            'q' => {
                self.quit = true;
                return;
            }
            '?' => {
                self.modal = Some(Modal::Help);
                return;
            }
            'n' => return self.open_new(None),
            'p' => {
                self.modal = Some(Modal::Input {
                    title: t!("Add a project: folder path").into(),
                    text: "~/".into(),
                    action: InputFor::Project,
                });
                return;
            }
            'w' => {
                self.modal = Some(Modal::Phone);
                return;
            }
            'L' => {
                self.modal = Some(Modal::Lang(i18n::current()));
                return;
            }
            _ => {}
        }
        match self.view {
            View::Agents => self.agents_key(k.code, c),
            View::Files => self.files_key(k.code, c),
            View::Git => self.git_key(k.code, c),
            View::Limits => {
                if c == 'r' {
                    self.ask(Cmd::RefreshLimits, Pending::Say(t!("Refreshing limits")));
                }
            }
        }
    }

    fn open_new(&mut self, root: Option<String>) {
        if self.state.projects.is_empty() {
            self.say(t!("Add a project with the p key first"), true);
            return;
        }
        // A new agent goes to the project itself by default, not to a neighbour's copy.
        let root = root
            .or_else(|| self.current().map(|s| s.project.clone()))
            .or_else(|| self.default_root());
        let idx = root
            .and_then(|r| self.roots().iter().position(|x| *x == r))
            .unwrap_or(0);
        let agent = self
            .state
            .agents
            .iter()
            .position(|a| a.installed)
            .unwrap_or(0);
        let mut n = NewAgent {
            agent,
            root: idx,
            isolate: false,
            branch: String::new(),
            prompt: String::new(),
            field: 0,
        };
        n.isolate = self.should_isolate(idx);
        self.modal = Some(Modal::New(n));
    }

    /// A separate branch by default if someone already works in this folder.
    fn should_isolate(&self, root: usize) -> bool {
        let roots = self.roots();
        let Some(r) = roots.get(root) else {
            return false;
        };
        let git = self.state.projects.iter().any(|p| p.path == *r && p.is_git);
        git && self
            .state
            .sessions
            .iter()
            .any(|s| s.cwd == *r && s.status != Status::Exited)
    }

    fn step(&mut self, by: isize) {
        let list: Vec<u32> = self.ordered();
        if list.is_empty() {
            return;
        }
        let i = list
            .iter()
            .position(|s| Some(*s) == self.selected)
            .unwrap_or(0) as isize;
        self.selected = Some(list[(i + by).rem_euclid(list.len() as isize) as usize]);
    }

    /// Agents in the same order as in the side list: by project.
    pub fn ordered(&self) -> Vec<u32> {
        let mut v: Vec<u32> = vec![];
        for p in &self.state.projects {
            v.extend(
                self.state
                    .sessions
                    .iter()
                    .filter(|s| s.project == p.path)
                    .map(|s| s.sid),
            );
        }
        let rest = self
            .state
            .sessions
            .iter()
            .map(|s| s.sid)
            .filter(|s| !v.contains(s));
        let rest: Vec<u32> = rest.collect();
        v.extend(rest);
        v
    }

    fn agents_key(&mut self, code: KeyCode, c: char) {
        match (code, c) {
            (KeyCode::Down | KeyCode::Right | KeyCode::Tab, _) | (_, 'j' | 'l') => self.step(1),
            (KeyCode::Up | KeyCode::Left | KeyCode::BackTab, _) | (_, 'k' | 'h') => self.step(-1),
            (KeyCode::Enter, _) | (_, 'i') => {
                self.typing = self.current().is_some_and(|s| s.status != Status::Exited);
            }
            (KeyCode::Esc, _) => self.zoom = false,
            (_, 'z') => self.zoom = !self.zoom,
            (KeyCode::PageUp, _) => {
                if let Some(s) = self.selected {
                    self.page_term(s, KeyCode::PageUp, 15)
                }
            }
            (KeyCode::PageDown, _) => {
                if let Some(s) = self.selected {
                    self.page_term(s, KeyCode::PageDown, -15)
                }
            }
            // The next one waiting for an answer.
            (_, 'g') => {
                let list = self.ordered();
                let at = list
                    .iter()
                    .position(|s| Some(*s) == self.selected)
                    .unwrap_or(0);
                let next = (1..=list.len())
                    .map(|i| list[(at + i) % list.len()])
                    .find(|s| {
                        self.session(*s)
                            .is_some_and(|s| s.status == Status::Waiting)
                    });
                match next {
                    Some(s) => self.selected = Some(s),
                    None => self.say(t!("Nobody needs an answer"), false),
                }
            }
            (_, 'f') => {
                if let Some(cwd) = self.current().map(|s| s.cwd.clone()) {
                    self.set_view(View::Files);
                    self.set_files_root(cwd);
                }
            }
            (_, 'c') => {
                if let Some(s) = self.current().cloned() {
                    self.ask_commit(s.cwd, s.changed);
                }
            }
            (_, 'x') => {
                let Some(s) = self.current().cloned() else {
                    return;
                };
                if s.status == Status::Exited {
                    self.ask(Cmd::Remove { sid: s.sid }, Pending::Nothing);
                } else {
                    self.modal = Some(Modal::Confirm {
                        text: t!("Stop {agent}?", agent = self.agent_name(&s.agent)),
                        cmd: Cmd::Kill { sid: s.sid },
                        then: None,
                    });
                }
            }
            (_, 'r') => {
                let Some(s) = self.current() else { return };
                if s.status == Status::Exited {
                    let sid = s.sid;
                    self.ask(Cmd::Restart { sid }, Pending::Spawned);
                } else {
                    self.say(
                        t!("The agent is still running. Stop it with the x key"),
                        true,
                    );
                }
            }
            _ => {}
        }
    }

    fn files_key(&mut self, code: KeyCode, c: char) {
        match c {
            '[' => return self.cycle_root(-1),
            ']' => return self.cycle_root(1),
            'c' => {
                self.files.only_changed = !self.files.only_changed;
                self.files.cursor = 0;
                return self.build_tree();
            }
            '/' => {
                self.modal = Some(Modal::Input {
                    title: t!("Find a file").into(),
                    text: self.files.filter.clone(),
                    action: InputFor::Filter,
                });
                return;
            }
            'd' | 'b' | 'u' | 'm' => return self.switch_mode(c),
            _ => {}
        }
        if code == KeyCode::Tab {
            self.files.reading = !self.files.reading && self.files.doc.is_some();
            return;
        }
        let page = self.areas.doc.height.saturating_sub(2) as i64;
        if self.files.reading {
            let Some(d) = &mut self.files.doc else { return };
            match (code, c) {
                (KeyCode::Down, _) | (_, 'j') => d.scroll_by(1),
                (KeyCode::Up, _) | (_, 'k') => d.scroll_by(-1),
                (KeyCode::PageDown, _) | (_, ' ') => d.scroll_by(page),
                (KeyCode::PageUp, _) => d.scroll_by(-page),
                (KeyCode::Home, _) | (_, 'g') => d.scroll = 0,
                (KeyCode::End, _) | (_, 'G') => d.scroll = usize::MAX / 2,
                (KeyCode::Right, _) | (_, 'l') => d.shift += 8,
                (KeyCode::Left, _) | (_, 'h') => d.shift = d.shift.saturating_sub(8),
                (_, '.') => d.jump(true),
                (_, ',') => d.jump(false),
                (KeyCode::Esc, _) => self.files.reading = false,
                _ => {}
            }
            return;
        }
        let last = self.files.rows.len().saturating_sub(1);
        let tree_page = self.areas.tree.height.max(2) as usize - 1;
        match (code, c) {
            (KeyCode::Down, _) | (_, 'j') => self.files.cursor = (self.files.cursor + 1).min(last),
            (KeyCode::Up, _) | (_, 'k') => self.files.cursor = self.files.cursor.saturating_sub(1),
            (KeyCode::PageDown, _) => self.files.cursor = (self.files.cursor + tree_page).min(last),
            (KeyCode::PageUp, _) => self.files.cursor = self.files.cursor.saturating_sub(tree_page),
            (KeyCode::Home, _) => self.files.cursor = 0,
            (KeyCode::End, _) => self.files.cursor = last,
            (KeyCode::Enter, _) => return self.open_row(true),
            (KeyCode::Right, _) | (_, 'l') => {
                let closed = self
                    .files
                    .rows
                    .get(self.files.cursor)
                    .is_some_and(|r| !r.dir || !self.files.open.contains(&r.path));
                if closed {
                    self.open_row(true);
                }
                return;
            }
            (KeyCode::Left, _) | (_, 'h') => {
                // Close the folder or go up to its parent.
                let Some(r) = self.files.rows.get(self.files.cursor) else {
                    return;
                };
                if r.dir && self.files.open.contains(&r.path) {
                    self.open_row(false);
                } else if let Some((up, _)) = r.path.rsplit_once('/') {
                    let up = up.to_string();
                    if let Some(i) = self.files.rows.iter().position(|x| x.path == up) {
                        self.files.cursor = i;
                    }
                }
                return;
            }
            (KeyCode::Esc, _) if !self.files.filter.is_empty() => {
                self.files.filter.clear();
                return self.build_tree();
            }
            _ => return,
        }
        // The file under the cursor is shown right away, folders are not expanded.
        if self
            .files
            .rows
            .get(self.files.cursor)
            .is_some_and(|r| !r.dir)
        {
            self.open_row(false);
        }
    }

    fn switch_mode(&mut self, c: char) {
        let Some(cur) = self.files.mode else { return };
        let next = match (c, cur) {
            ('d', FileMode::Diff { .. }) => FileMode::Text,
            ('d', _) => FileMode::Diff {
                base: false,
                full: false,
            },
            ('b', FileMode::Diff { base, full }) => FileMode::Diff { base: !base, full },
            ('b', _) => FileMode::Diff {
                base: true,
                full: false,
            },
            ('u', FileMode::Diff { base, full }) => FileMode::Diff { base, full: !full },
            ('u', _) => FileMode::Diff {
                base: false,
                full: true,
            },
            ('m', FileMode::Text) => FileMode::Source,
            _ => FileMode::Text,
        };
        self.files.mode = Some(next);
        if let Some(d) = &mut self.files.doc {
            d.scroll = 0;
            d.shift = 0;
        }
        self.load_doc();
    }

    fn ask_commit(&mut self, root: String, files: usize) {
        if files == 0 {
            return self.say(t!("No changes, nothing to commit"), false);
        }
        self.modal = Some(Modal::Input {
            title: t!("Commit all changes (files: {n}). Message", n = files),
            text: String::new(),
            action: InputFor::Commit(root),
        });
    }

    fn git_key(&mut self, code: KeyCode, c: char) {
        match c {
            '[' => return self.cycle_root(-1),
            ']' => return self.cycle_root(1),
            'r' => return self.load_git(),
            'b' => {
                self.modal = Some(Modal::Input {
                    title: t!("New branch: name").into(),
                    text: String::new(),
                    action: InputFor::Branch(self.git.root.clone()),
                });
                return;
            }
            _ => {}
        }
        let (nb, np) = self
            .git
            .report
            .as_ref()
            .map_or((0, 0), |r| (r.branches.len(), r.pairs.len()));
        let mv = match (code, c) {
            (KeyCode::Down, _) | (_, 'j') => 1,
            (KeyCode::Up, _) | (_, 'k') => -1,
            (KeyCode::PageDown, _) => 15,
            (KeyCode::PageUp, _) => -15,
            _ => 0,
        };
        let shift =
            |v: usize, n: usize| (v as i64 + mv).clamp(0, n.saturating_sub(1) as i64) as usize;
        match self.git.focus {
            GitFocus::Branches => self.git.branch = shift(self.git.branch, nb),
            GitFocus::Pairs => self.git.pair = shift(self.git.pair, np),
            GitFocus::Graph => self.git.scroll = shift(self.git.scroll, self.git.graph.len()),
        }
        if mv != 0 {
            return;
        }
        match code {
            KeyCode::Tab => {
                self.git.focus = match self.git.focus {
                    GitFocus::Branches => GitFocus::Pairs,
                    GitFocus::Pairs => GitFocus::Graph,
                    GitFocus::Graph => GitFocus::Branches,
                };
                return;
            }
            KeyCode::Enter if self.git.focus == GitFocus::Pairs => return self.open_conflict(),
            _ => {}
        }
        let Some(b) = self
            .git
            .report
            .as_ref()
            .and_then(|r| r.branches.get(self.git.branch))
            .cloned()
        else {
            return;
        };
        let project = self.state.projects.iter().find(|p| p.path == self.git.root);
        let into = project.map(|p| p.branch.clone()).unwrap_or_default();
        match (code, c) {
            (KeyCode::Enter, _) => match b.path {
                Some(p) if self.roots().contains(&p) => {
                    self.set_view(View::Files);
                    self.files.only_changed = b.dirty > 0;
                    self.set_files_root(p);
                }
                _ => self.say(t!("The branch is not open anywhere now"), false),
            },
            (_, 'c') => match b.path {
                Some(p) => self.ask_commit(p, b.dirty),
                None => self.say(
                    t!("The branch is not open anywhere, nothing to commit"),
                    false,
                ),
            },
            (_, 'm') if b.name == into => self.say(
                t!("This is the project's own branch. Choose the one you want to merge"),
                false,
            ),
            (_, 'm') => {
                self.modal = Some(Modal::Confirm {
                    text: t!("Merge {branch} into {into}?", branch = b.name, into = into),
                    cmd: Cmd::Merge {
                        root: self.git.root.clone(),
                        source: b.name,
                    },
                    then: Some(Pending::Merged),
                })
            }
            (_, 'x') => match b.path {
                Some(p) if p != self.git.root => {
                    self.modal = Some(Modal::Confirm {
                        text: t!(
                            "Remove the copy of branch {branch}? The branch itself stays",
                            branch = b.name
                        ),
                        cmd: Cmd::RemoveWorktree {
                            root: self.git.root.clone(),
                            path: p,
                        },
                        then: Some(Pending::Say(t!("Copy removed, the branch stays"))),
                    })
                }
                _ => self.say(t!("The branch has no separate copy"), false),
            },
            _ => {}
        }
    }

    fn open_conflict(&mut self) {
        let Some(p) = self
            .git
            .report
            .as_ref()
            .and_then(|r| r.pairs.get(self.git.pair))
            .cloned()
        else {
            return;
        };
        match p.conflicts.first() {
            Some(f) => self.ask(
                Cmd::ConflictFile {
                    root: self.git.root.clone(),
                    a: p.a,
                    b: p.b,
                    path: f.clone(),
                },
                Pending::ConflictFile(f.clone()),
            ),
            None => self.say(t!("These branches merge without a conflict"), false),
        }
    }

    fn modal_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let raw = match k.code {
            KeyCode::Char(c) => c,
            _ => '\0',
        };
        let c = keys::latin(raw);
        if k.code == KeyCode::Esc || (ctrl && c == 'c') {
            self.modal = None;
            return;
        }
        let Some(mut modal) = self.modal.take() else {
            return;
        };
        match &mut modal {
            Modal::Help => {
                if raw != '\0' || k.code == KeyCode::Enter {
                    return;
                }
            }
            Modal::Phone => match (k.code, c) {
                (KeyCode::Enter, _) => {
                    let on = !self.state.web.enabled;
                    self.ask(Cmd::Web { on }, Pending::Nothing);
                }
                (_, 'q' | 'w') => return,
                _ => {}
            },
            Modal::Lang(i) => match (k.code, c) {
                (KeyCode::Down, _) | (_, 'j') => *i = (*i + 1) % i18n::LANGS.len(),
                (KeyCode::Up, _) | (_, 'k') => {
                    *i = (*i + i18n::LANGS.len() - 1) % i18n::LANGS.len()
                }
                (KeyCode::Enter, _) => {
                    let code = i18n::LANGS[*i].code.into();
                    self.ask(Cmd::SetLang { code }, Pending::Nothing);
                    return;
                }
                (_, 'q' | 'L') => return,
                _ => {}
            },
            Modal::Confirm { cmd, then, .. } => match (k.code, c) {
                (KeyCode::Enter, _) | (_, 'y') => {
                    let p = then.take().unwrap_or(Pending::Nothing);
                    self.ask(cmd.clone(), p);
                    return;
                }
                (_, 'n' | 'q') => return,
                _ => {}
            },
            Modal::Doc(d) => match (k.code, c) {
                (KeyCode::Down, _) | (_, 'j') => d.scroll_by(1),
                (KeyCode::Up, _) | (_, 'k') => d.scroll_by(-1),
                (KeyCode::PageDown, _) | (_, ' ') => d.scroll_by(20),
                (KeyCode::PageUp, _) => d.scroll_by(-20),
                (_, 'q') => return,
                _ => {}
            },
            Modal::Input { text, action, .. } => match k.code {
                KeyCode::Enter => {
                    let text = std::mem::take(text);
                    match action {
                        InputFor::Project => self.ask(
                            Cmd::AddProject {
                                path: text.trim().into(),
                            },
                            Pending::Project,
                        ),
                        InputFor::Commit(root) => self.ask(
                            Cmd::Commit {
                                root: root.clone(),
                                message: text,
                            },
                            Pending::Say(t!("Committed")),
                        ),
                        InputFor::Branch(root) => self.ask(
                            Cmd::CreateBranch {
                                root: root.clone(),
                                name: text.trim().into(),
                            },
                            Pending::Say(t!("Branch created")),
                        ),
                        InputFor::Filter => {
                            self.files.filter = text;
                            self.files.cursor = 0;
                            self.build_tree();
                        }
                    }
                    return;
                }
                _ => edit(text, &k),
            },
            Modal::New(n) => {
                let agents = self.state.agents.len().max(1);
                let roots = self.roots().len().max(1);
                let dir = match k.code {
                    KeyCode::Left => -1,
                    KeyCode::Right => 1,
                    KeyCode::Char(' ') if n.field < 3 => 1,
                    _ => 0isize,
                };
                match k.code {
                    KeyCode::Tab | KeyCode::Down => n.field = (n.field + 1) % 5,
                    KeyCode::BackTab | KeyCode::Up => n.field = (n.field + 4) % 5,
                    KeyCode::Enter if k.modifiers.is_empty() => {
                        let root = self.roots().get(n.root).cloned().unwrap_or_default();
                        let agent = self.state.agents[n.agent].id.clone();
                        self.ask(
                            Cmd::Spawn {
                                agent,
                                root,
                                isolate: n.isolate,
                                branch: n.branch.trim().into(),
                                prompt: n.prompt.trim().into(),
                            },
                            Pending::Spawned,
                        );
                        return;
                    }
                    KeyCode::Enter if n.field == 4 => n.prompt.push('\n'),
                    _ if n.field == 3 => edit(&mut n.branch, &k),
                    _ if n.field == 4 => edit(&mut n.prompt, &k),
                    _ if dir != 0 => match n.field {
                        0 => {
                            // Skip agents that are not on this computer.
                            let list = &self.state.agents;
                            for _ in 0..agents {
                                n.agent =
                                    (n.agent as isize + dir).rem_euclid(agents as isize) as usize;
                                if list[n.agent].installed {
                                    break;
                                }
                            }
                        }
                        1 => {
                            n.root = (n.root as isize + dir).rem_euclid(roots as isize) as usize;
                            n.isolate = self.should_isolate(n.root);
                        }
                        _ => n.isolate = !n.isolate,
                    },
                    _ => {}
                }
            }
        }
        self.modal = Some(modal);
    }

    fn doc(&mut self) -> Option<&mut Doc> {
        match &mut self.modal {
            Some(Modal::Doc(d)) => Some(d),
            Some(_) => None,
            None => self.files.doc.as_mut(),
        }
    }

    fn area_of(&self, t: Target) -> Option<Rect> {
        match t {
            Target::Term(sid) => self.areas.tiles.iter().find(|a| a.1 == sid).map(|a| a.0),
            Target::Doc => Some(self.areas.doc).filter(|r| !r.is_empty()),
        }
    }

    pub fn rows_of(&mut self, t: Target, from: usize, to: usize) -> Vec<select::Row> {
        match t {
            Target::Term(sid) => self
                .terms
                .get_mut(&sid)
                .map(|t| t.lines(from, to))
                .unwrap_or_default(),
            Target::Doc => self.doc().map(|d| d.rows(from, to)).unwrap_or_default(),
        }
    }

    pub fn selected_text(&mut self, t: Target, a: Point, b: Point) -> String {
        let rows = self.rows_of(t, a.line, b.line.saturating_add(1));
        select::text(&rows, a, b)
    }

    fn target_at(&self, at: Position) -> Option<Target> {
        if self.modal.is_none() && self.view == View::Agents {
            let t = self.areas.tiles.iter().find(|(r, _)| r.contains(at));
            return t.map(|t| Target::Term(t.1));
        }
        self.areas.doc.contains(at).then_some(Target::Doc)
    }

    /// Place in the text under the mouse. Outside the area the nearest one is taken.
    fn point_at(&mut self, t: Target, at: Position) -> Option<Point> {
        let r = self.area_of(t).filter(|r| !r.is_empty())?;
        let x = at.x.clamp(r.x, r.right() - 1) - r.x;
        let y = at.y.clamp(r.y, r.bottom() - 1) - r.y;
        let (top, shift) = match t {
            Target::Term(sid) => (self.terms.get(&sid)?.top(r.height), 0),
            Target::Doc => self.doc().map(|d| (d.scroll, d.shift.min(5000)))?,
        };
        Some(Point {
            line: top + y as usize,
            col: x + shift as u16,
        })
    }

    fn unit_at(&mut self, t: Target, p: Point, unit: Unit) -> (Point, Point) {
        let rows = self.rows_of(t, p.line, p.line + 1);
        let (a, b) = rows
            .first()
            .map_or((p.col, p.col), |r| select::around(r, p.col, unit));
        (Point { col: a, ..p }, Point { col: b, ..p })
    }

    fn link_at(&self, at: Position) -> Option<String> {
        let l = self.areas.links.iter().find(|(r, _)| r.contains(at));
        l.map(|l| l.1.clone())
    }

    fn open_link(&mut self, url: String) {
        if select::can_open() {
            self.say(t!("Opening {url}", url = url), false);
            self.open = Some(url);
        } else {
            self.say(t!("Link copied"), false);
            self.copy = Some(url);
        }
    }

    fn press(&mut self, target: Target, at: Position) {
        let n = match self.last_click {
            Some((t, p, n)) if p == at && t.elapsed() < Duration::from_millis(400) => n % 3 + 1,
            _ => 1,
        };
        self.last_click = Some((Instant::now(), at, n));
        let unit = [Unit::Cell, Unit::Word, Unit::Line][n as usize - 1];
        let Some(p) = self.point_at(target, at) else {
            return;
        };
        let word = self.unit_at(target, p, unit);
        if unit != Unit::Cell {
            self.sel = Some(Selection {
                target,
                start: word.0,
                end: word.1,
                text: None,
            });
        }
        self.press = Some(Press {
            target,
            at,
            word,
            unit,
            dragged: false,
            same: target == self.selected.map_or(Target::Doc, Target::Term),
            link: self.link_at(at).filter(|_| select::cmd_held()),
        });
        if let Target::Term(sid) = target {
            if self.selected != Some(sid) {
                self.selected = Some(sid);
                self.typing = false;
            }
        }
    }

    fn drag(&mut self, at: Position) {
        let Some((target, unit, (a, b))) = self.press.as_mut().and_then(|p| {
            p.dragged |= p.at != at;
            p.at = at;
            p.dragged.then_some((p.target, p.unit, p.word))
        }) else {
            return;
        };
        let Some(p) = self.point_at(target, at) else {
            return;
        };
        let (c, d) = self.unit_at(target, p, unit);
        self.sel = Some(Selection {
            target,
            start: a.min(c),
            end: b.max(d),
            text: None,
        });
        self.dirty = true;
    }

    /// Scrolls while the mouse is held at the edge of the text.
    fn drag_past_edge(&mut self) {
        let Some((target, at)) = self
            .press
            .as_ref()
            .filter(|p| p.dragged)
            .map(|p| (p.target, p.at))
        else {
            return;
        };
        let Some(r) = self.area_of(target) else {
            return;
        };
        let up = match at.y {
            y if y < r.y => 1,
            y if y >= r.bottom() => -1,
            _ => return,
        };
        match target {
            Target::Term(sid) => self.scroll_term(sid, up),
            Target::Doc => {
                if let Some(d) = self.doc() {
                    d.scroll_by(-up as i64);
                }
            }
        }
        self.drag(at);
    }

    /// Finishes the selection and lets the kept output through.
    fn end_press(&mut self) -> Option<Press> {
        if let Some(mut s) = self.sel.take() {
            let text = match s.text.take() {
                Some(t) => t,
                None => {
                    let t = self.selected_text(s.target, s.start, s.end);
                    if !t.trim().is_empty() {
                        self.copy = Some(t.clone());
                        self.say(t!("Copied"), false);
                    }
                    t
                }
            };
            if !text.trim().is_empty() {
                s.text = Some(text);
                self.sel = Some(s);
            }
        }
        let p = self.press.take();
        for (sid, kind, data) in std::mem::take(&mut self.held) {
            if let Some(t) = self.terms.get_mut(&sid) {
                t.feed(kind, &data);
            }
        }
        p
    }

    fn release(&mut self, at: Position) {
        let Some(p) = self.end_press().filter(|p| !p.dragged) else {
            return;
        };
        if let Some(url) = p.link {
            return self.open_link(url);
        }
        let (Target::Term(sid), true) = (p.target, p.same) else {
            return;
        };
        let alive = self
            .session(sid)
            .is_some_and(|s| s.status != Status::Exited);
        // The first click selects, the second starts input, after that the agent gets the mouse.
        if let (true, Some(r)) = (self.typing, self.area_of(p.target)) {
            self.forward_mouse(sid, r, at, 0, true);
        }
        self.typing = alive;
    }

    fn mouse(&mut self, m: MouseEvent) {
        let at = Position::new(m.column, m.row);
        self.hover = at;
        let wheel = match m.kind {
            MouseEventKind::ScrollUp => 3,
            MouseEventKind::ScrollDown => -3,
            _ => 0,
        };
        match m.kind {
            MouseEventKind::Drag(MouseButton::Left) => return self.drag(at),
            MouseEventKind::Up(MouseButton::Left) => return self.release(at),
            // The release went to the terminal, for example it opened a link itself.
            MouseEventKind::Moved => {
                self.end_press();
                return;
            }
            MouseEventKind::Down(_) => {
                self.end_press();
                self.sel = None;
                // Ctrl+click arrives as the right button on macOS.
                if m.modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                {
                    if let Some(url) = self.link_at(at) {
                        self.open_link(url);
                    }
                    return;
                }
            }
            _ => {}
        }
        let click = matches!(m.kind, MouseEventKind::Down(MouseButton::Left));
        if click {
            if let Some(t) = self.target_at(at) {
                self.press(t, at);
                self.files.reading |= self.modal.is_none() && t == Target::Doc;
                return;
            }
        }
        if let Some(modal) = &mut self.modal {
            if let (Modal::Doc(d), true) = (modal, wheel != 0) {
                d.scroll_by(-wheel as i64);
            }
            return;
        }
        if click {
            if self.areas.lang.contains(at) {
                self.modal = Some(Modal::Lang(i18n::current()));
                return;
            }
            if let Some((_, v)) = self.areas.tabs.iter().find(|(r, _)| r.contains(at)) {
                return self.set_view(*v);
            }
            if let Some((_, s)) = self.areas.side.iter().find(|(r, _)| r.contains(at)) {
                self.selected = Some(*s);
                self.typing = false;
                self.view = View::Agents;
                return;
            }
        }
        match self.view {
            View::Agents => {
                let Some((r, sid)) = self
                    .areas
                    .tiles
                    .iter()
                    .find(|(r, _)| r.contains(at))
                    .copied()
                else {
                    return;
                };
                if wheel != 0 {
                    self.wheel_term(sid, r, at, wheel);
                }
            }
            View::Files => {
                if self.areas.tree.contains(at) {
                    let last = self.files.rows.len().saturating_sub(1);
                    if wheel != 0 {
                        self.files.cursor = (self.files.cursor as i64 - wheel as i64)
                            .clamp(0, last as i64)
                            as usize;
                    } else if click {
                        let i = self.areas.tree_top + (at.y - self.areas.tree.y) as usize;
                        if i <= last {
                            self.files.cursor = i;
                            self.open_row(false);
                        }
                    }
                } else if self.areas.doc.contains(at) {
                    if let Some(d) = &mut self.files.doc {
                        d.scroll_by(-wheel as i64);
                    }
                }
            }
            View::Git => {
                for (r, f) in [
                    (self.areas.branches, GitFocus::Branches),
                    (self.areas.pairs, GitFocus::Pairs),
                    (self.areas.graph, GitFocus::Graph),
                ] {
                    if r.contains(at) {
                        if click {
                            self.git.focus = f;
                        } else if wheel != 0 && f == GitFocus::Graph {
                            let last = self.git.graph.len().saturating_sub(1) as i64;
                            self.git.scroll =
                                (self.git.scroll as i64 - wheel as i64).clamp(0, last) as usize;
                        }
                    }
                }
            }
            View::Limits => {}
        }
    }

    fn wheel_term(&mut self, sid: u32, area: Rect, at: Position, wheel: i32) {
        let Some(t) = self.terms.get(&sid) else {
            return;
        };
        let s = t.screen();
        if s.mouse_protocol_mode() != vt100::MouseProtocolMode::None {
            self.forward_mouse(sid, area, at, if wheel > 0 { 64 } else { 65 }, false);
        } else if s.alternate_screen() {
            let key = if wheel > 0 { "\x1b[A" } else { "\x1b[B" };
            self.ask(
                Cmd::Input {
                    sid,
                    data: key.repeat(3),
                },
                Pending::Nothing,
            );
        } else {
            self.scroll_term(sid, wheel);
        }
    }

    fn forward_mouse(&mut self, sid: u32, area: Rect, at: Position, button: u8, release: bool) {
        let Some(t) = self.terms.get(&sid) else {
            return;
        };
        let s = t.screen();
        if s.mouse_protocol_mode() == vt100::MouseProtocolMode::None
            || s.mouse_protocol_encoding() != vt100::MouseProtocolEncoding::Sgr
        {
            return;
        }
        let (x, y) = (at.x - area.x + 1, at.y - area.y + 1);
        let mut data = format!("\x1b[<{button};{x};{y}M");
        if release {
            data.push_str(&format!("\x1b[<{button};{x};{y}m"));
        }
        self.ask(Cmd::Input { sid, data }, Pending::Nothing);
    }
}

/// Editing a line in an input field.
fn edit(text: &mut String, k: &KeyEvent) {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    match k.code {
        KeyCode::Backspace if k.modifiers.contains(KeyModifiers::ALT) => cut_word(text),
        KeyCode::Backspace => {
            text.pop();
        }
        KeyCode::Char(c) if ctrl => match keys::latin(c) {
            'u' => text.clear(),
            'w' => cut_word(text),
            _ => {}
        },
        KeyCode::Char(c) => text.push(c),
        _ => {}
    }
}

fn cut_word(t: &mut String) {
    let cut = t.trim_end().rfind([' ', '/']).map_or(0, |i| i + 1);
    t.truncate(cut);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(p: &str, m: &str) -> TreeEntry {
        TreeEntry {
            path: p.into(),
            mark: m.into(),
        }
    }

    fn app() -> App {
        let mut a = App::new(None, 'q');
        a.files.entries = vec![
            entry("README.md", ""),
            entry("src/a.rs", "M"),
            entry("src/deep/b.rs", ""),
            entry("zdir/c", ""),
        ];
        a.build_tree();
        a
    }

    fn names(a: &App) -> Vec<&str> {
        a.files.rows.iter().map(|r| r.path.as_str()).collect()
    }

    #[test]
    fn tree_folds_and_filters() {
        let mut a = app();
        assert_eq!(names(&a), ["src", "zdir", "README.md"]);
        assert_eq!(a.files.rows[0].mark, "•");
        a.open_row(false);
        assert_eq!(
            names(&a),
            ["src", "src/deep", "src/a.rs", "zdir", "README.md"]
        );
        a.files.only_changed = true;
        a.build_tree();
        assert_eq!(names(&a), ["src", "src/a.rs"]);
        a.files.only_changed = false;
        a.files.filter = "B.RS".into();
        a.build_tree();
        assert_eq!(names(&a), ["src", "src/deep", "src/deep/b.rs"]);
    }

    #[test]
    fn mode_switching() {
        let mut a = app();
        a.files.doc = Some(Doc::new("x", Body::Note("".into())));
        a.files.mode = Some(FileMode::Text);
        a.switch_mode('d');
        a.switch_mode('u');
        a.switch_mode('b');
        assert_eq!(
            a.files.mode,
            Some(FileMode::Diff {
                base: true,
                full: true
            })
        );
        a.switch_mode('d');
        a.switch_mode('m');
        assert_eq!(a.files.mode, Some(FileMode::Source));
    }

    #[test]
    fn typing_goes_to_agent_until_leave_key() {
        let mut a = app();
        a.selected = Some(1);
        a.typing = true;
        a.key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(!a.quit);
        assert!(matches!(&a.outbox[0].0, Cmd::Input { sid: 1, data } if data == "q"));
        a.key(KeyEvent::new(KeyCode::Char('й'), KeyModifiers::CONTROL));
        assert!(!a.typing);
        a.key(KeyEvent::new(KeyCode::Char('й'), KeyModifiers::NONE));
        assert!(a.quit);
    }

    #[test]
    fn edit_words() {
        let mut t = "~/dev/проект".to_string();
        cut_word(&mut t);
        assert_eq!(t, "~/dev/");
    }
}
