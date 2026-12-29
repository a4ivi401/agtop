//! Everything about git. Every function blocks: call them from `spawn_blocking`.

use crate::config::home;
use crate::proto::*;
use anyhow::{bail, ensure, Context, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_TREE: usize = 20_000;
const MAX_BRANCHES: usize = 14;

fn command(root: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("--literal-pathspecs")
        .arg("-C")
        .arg(root)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        c.env_remove(k);
    }
    c
}

fn exec(mut c: Command, ok_codes: &[i32]) -> Result<(i32, Vec<u8>)> {
    let out = c.output().context(t!("could not run git"))?;
    let code = out.status.code().unwrap_or(-1);
    if !ok_codes.contains(&code) {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = err.trim();
        let text = if err.is_empty() {
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        } else {
            err.to_string()
        };
        bail!("git: {text}");
    }
    Ok((code, out.stdout))
}

fn bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut c = command(root);
    c.env("GIT_OPTIONAL_LOCKS", "0").args(args);
    Ok(exec(c, &[0])?.1)
}

fn text(root: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&bytes(root, args)?)
        .trim_end()
        .to_string())
}

/// A command that changes the repository.
fn write(root: &Path, args: &[&str]) -> Result<()> {
    let mut c = command(root);
    c.args(args);
    exec(c, &[0]).map(|_| ())
}

fn nul_list(b: &[u8]) -> Vec<String> {
    b.split(|c| *c == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}

pub fn toplevel(path: &Path) -> Option<PathBuf> {
    text(path, &["rev-parse", "--show-toplevel"])
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub fn is_git(path: &Path) -> bool {
    toplevel(path).is_some()
}

fn has_commits(root: &Path) -> bool {
    text(root, &["rev-parse", "--verify", "-q", "HEAD^{commit}"]).is_ok()
}

pub fn current_branch(root: &Path) -> String {
    match text(root, &["symbolic-ref", "--short", "-q", "HEAD"]) {
        Ok(b) if !b.is_empty() => b,
        _ => text(root, &["rev-parse", "--short", "HEAD"])
            .map(|h| format!("({h})"))
            .unwrap_or_default(),
    }
}

fn local_branches(root: &Path) -> Result<Vec<String>> {
    Ok(text(
        root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
        ],
    )?
    .lines()
    .map(String::from)
    .collect())
}

/// Base branch: the server's default one, else main or master, else the one open in the project.
pub fn base_branch(root: &Path) -> String {
    let all = local_branches(root).unwrap_or_default();
    let remote = text(
        root,
        &["symbolic-ref", "--short", "-q", "refs/remotes/origin/HEAD"],
    )
    .ok()
    .and_then(|r| r.strip_prefix("origin/").map(String::from));
    remote
        .into_iter()
        .chain(["main".to_string(), "master".to_string()])
        .find(|b| all.contains(b))
        .or_else(|| worktrees(root).ok()?.into_iter().next()?.branch)
        .unwrap_or_else(|| current_branch(root))
}

// ---------- files ----------

/// Working copy changes: path and letter.
pub fn status(root: &Path) -> Result<BTreeMap<String, String>> {
    let out = bytes(
        root,
        &["status", "--porcelain=v1", "-z", "-uall", "--no-renames"],
    )?;
    Ok(nul_list(&out)
        .into_iter()
        .filter_map(|l| {
            let (code, path) = (l.get(..2)?, l.get(3..)?);
            let mark = match code {
                "??" => "?",
                "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU" => "U",
                c if c.contains('D') => "D",
                c if c.contains('A') => "A",
                _ => "M",
            };
            Some((path.to_string(), mark.to_string()))
        })
        .collect())
}

#[derive(Default, Clone, PartialEq)]
pub struct Brief {
    pub is_git: bool,
    pub branch: String,
    pub changed: usize,
    pub added: usize,
    pub removed: usize,
}

/// Short summary for the agent list.
pub fn brief(root: &Path) -> Brief {
    if !is_git(root) {
        return Brief::default();
    }
    let rev = if has_commits(root) {
        "HEAD"
    } else {
        EMPTY_TREE
    };
    let (mut added, mut removed) = (0, 0);
    let stat = text(
        root,
        &["diff", "--no-ext-diff", "--no-textconv", "--numstat", rev],
    );
    for l in stat.unwrap_or_default().lines() {
        let mut it = l.split('\t');
        added += it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        removed += it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    }
    Brief {
        is_git: true,
        branch: current_branch(root),
        changed: status(root).map(|s| s.len()).unwrap_or(0),
        added,
        removed,
    }
}

pub fn tree(root: &Path) -> Result<Vec<TreeEntry>> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    if is_git(root) {
        let out = bytes(root, &["ls-files", "-z", "-co", "--exclude-standard"])?;
        for p in nul_list(&out).into_iter().take(MAX_TREE) {
            map.insert(p, String::new());
        }
        map.extend(status(root)?);
    } else {
        walk(root, root, &mut map, 0);
    }
    Ok(map
        .into_iter()
        .map(|(path, mark)| TreeEntry { path, mark })
        .collect())
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>, depth: usize) {
    const SKIP: &[&str] = &[
        "node_modules",
        "target",
        ".git",
        "dist",
        ".venv",
        "__pycache__",
    ];
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if out.len() >= MAX_TREE {
            return;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        // file_type does not follow links, so there are no cycles.
        match e.file_type() {
            Ok(t) if t.is_dir() && depth < 12 && !SKIP.contains(&name.as_str()) => {
                walk(root, &e.path(), out, depth + 1)
            }
            Ok(t) if t.is_file() => {
                if let Ok(rel) = e.path().strip_prefix(root) {
                    out.insert(rel.to_string_lossy().into_owned(), String::new());
                }
            }
            _ => {}
        }
    }
}

fn relative(path: &str) -> Result<&Path> {
    let p = Path::new(path);
    ensure!(
        !path.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_))),
        t!("invalid path: {path}", path = path)
    );
    Ok(p)
}

/// Path inside the project. Checked after links are resolved, so it cannot lead outside.
fn safe_path(root: &Path, path: &str) -> Result<PathBuf> {
    let full = root
        .join(relative(path)?)
        .canonicalize()
        .with_context(|| t!("file {path} not found", path = path))?;
    ensure!(
        full.starts_with(root.canonicalize()?),
        t!("{path} leads outside the project", path = path)
    );
    ensure!(full.is_file(), t!("{path} is not a file", path = path));
    Ok(full)
}

fn to_text(raw: Vec<u8>, truncated: bool) -> FileText {
    let binary = raw.iter().take(8000).any(|b| *b == 0);
    FileText {
        text: if binary {
            String::new()
        } else {
            String::from_utf8_lossy(&raw).into_owned()
        },
        binary,
        truncated,
    }
}

pub fn file(root: &Path, path: &str) -> Result<FileText> {
    use std::io::Read;
    let f = fs::File::open(safe_path(root, path)?)?;
    let truncated = f.metadata()?.len() > MAX_FILE;
    let mut raw = Vec::new();
    f.take(MAX_FILE).read_to_end(&mut raw)?;
    Ok(to_text(raw, truncated))
}

/// Diff of one file. `base` compares with the point where the branch left the base one.
pub fn diff(root: &Path, path: &str, base: bool, full: bool) -> Result<String> {
    relative(path)?;
    ensure!(
        is_git(root),
        t!("the folder is not under git, nothing to compare with")
    );
    let ctx = if full { "-U1000000" } else { "-U3" };
    let rev = if !has_commits(root) {
        EMPTY_TREE.to_string()
    } else if base {
        text(root, &["merge-base", &base_branch(root), "HEAD"])?
    } else {
        "HEAD".into()
    };
    let flags = ["diff", "--no-ext-diff", "--no-textconv", "--no-color", ctx];
    let mut c = command(root);
    c.env("GIT_OPTIONAL_LOCKS", "0").args(flags);
    let known = text(root, &["ls-files", "--", path]).is_ok_and(|s| !s.is_empty());
    if known || safe_path(root, path).is_err() {
        c.args([&rev, "--", path]);
    } else {
        // Git does not know a new file yet, so compare it with nothing.
        c.args(["--no-index", "--", "/dev/null", path]);
    }
    let (_, out) = exec(c, &[0, 1])?;
    let cut = out.len().min(MAX_FILE as usize);
    Ok(String::from_utf8_lossy(&out[..cut]).into_owned())
}

// ---------- graph ----------

pub fn graph(root: &Path) -> Result<Vec<GraphRow>> {
    if !has_commits(root) {
        return Ok(vec![]);
    }
    let out = bytes(
        root,
        &[
            "log",
            "--branches",
            "--remotes",
            "--tags",
            "HEAD",
            "--topo-order",
            "-n",
            "400",
            "--decorate=short",
            "--format=%h%x1f%H%x1f%P%x1f%D%x1f%an%x1f%at%x1f%s%x1e",
        ],
    )?;
    let raw = String::from_utf8_lossy(&out);
    let commits = raw.split('\u{1e}').filter_map(|rec| {
        let f: Vec<&str> = rec.trim_start_matches('\n').split('\u{1f}').collect();
        (f.len() == 7).then(|| {
            (
                f[1].to_string(),
                f[2].split_whitespace()
                    .map(String::from)
                    .collect::<Vec<_>>(),
                Commit {
                    hash: f[0].into(),
                    refs: f[3]
                        .split(", ")
                        .filter(|r| !r.is_empty())
                        .map(String::from)
                        .collect(),
                    author: f[4].into(),
                    time: f[5].parse().unwrap_or(0),
                    subject: f[6].into(),
                },
            )
        })
    });
    Ok(layout(commits))
}

/// Lays commits out on lanes. Each lane remembers which commit it expects next.
fn layout(commits: impl Iterator<Item = (String, Vec<String>, Commit)>) -> Vec<GraphRow> {
    let mut lanes: Vec<Option<String>> = vec![];
    let mut rows = vec![];
    for (oid, parents, commit) in commits {
        let mine: Vec<usize> = (0..lanes.len())
            .filter(|i| lanes[*i].as_deref() == Some(&oid))
            .collect();
        let at = mine
            .first()
            .copied()
            .unwrap_or_else(|| free_lane(&mut lanes));
        lanes[at] = Some(oid.clone());
        if mine.len() > 1 {
            // Several branches grew from this commit: join their lanes.
            rows.push(connector(&lanes, at, &mine[1..], '╯', '╰'));
            for i in &mine[1..] {
                lanes[*i] = None;
            }
        }
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        let cells = lanes
            .iter()
            .enumerate()
            .flat_map(|(i, l)| {
                let ch = match l {
                    _ if i == at => '●',
                    Some(_) => '│',
                    None => ' ',
                };
                [(ch, i as u8), (' ', i as u8)]
            })
            .collect();
        rows.push(GraphRow {
            cells,
            commit: Some(commit),
        });

        let mut targets = vec![];
        lanes[at] = parents.first().cloned();
        for p in parents.iter().skip(1) {
            match lanes.iter().position(|l| l.as_ref() == Some(p)) {
                Some(i) if i != at => targets.push(i),
                Some(_) => {}
                None => {
                    let i = free_lane(&mut lanes);
                    lanes[i] = Some(p.clone());
                    targets.push(i);
                }
            }
        }
        if !targets.is_empty() {
            rows.push(connector(&lanes, at, &targets, '╮', '╭'));
        }
    }
    rows
}

fn free_lane(lanes: &mut Vec<Option<String>>) -> usize {
    match lanes.iter().position(Option::is_none) {
        Some(i) => i,
        None => {
            lanes.push(None);
            lanes.len() - 1
        }
    }
}

/// The row between commits: a horizontal line from lane `at` to lanes `targets`.
fn connector(
    lanes: &[Option<String>],
    at: usize,
    targets: &[usize],
    right: char,
    left: char,
) -> GraphRow {
    let lo = targets.iter().copied().min().unwrap_or(at).min(at);
    let hi = targets.iter().copied().max().unwrap_or(at).max(at);
    let mut cells = vec![];
    for i in 0..lanes.len().max(hi + 1) {
        let live = lanes.get(i).is_some_and(Option::is_some);
        let color = if targets.contains(&i) || !(lo..=hi).contains(&i) {
            i
        } else {
            hi
        };
        let ch = if i == at {
            match (lo < at, hi > at) {
                (true, true) => '┼',
                (true, false) => '┤',
                _ => '├',
            }
        } else if targets.contains(&i) {
            if i == hi {
                right
            } else if i == lo {
                left
            } else {
                '┴'
            }
        } else if (lo..=hi).contains(&i) {
            if live {
                '┼'
            } else {
                '─'
            }
        } else if live {
            '│'
        } else {
            ' '
        };
        cells.push((ch, if i == at { at as u8 } else { color as u8 }));
        let line = (lo..hi).contains(&i);
        cells.push((if line { '─' } else { ' ' }, hi as u8));
    }
    GraphRow {
        cells,
        commit: None,
    }
}

// ---------- working copies ----------

pub struct Worktree {
    pub path: PathBuf,
    pub branch: Option<String>,
}

pub fn worktrees(root: &Path) -> Result<Vec<Worktree>> {
    let out = bytes(root, &["worktree", "list", "--porcelain", "-z"])?;
    let mut list: Vec<Worktree> = vec![];
    for l in nul_list(&out) {
        if let Some(p) = l.strip_prefix("worktree ") {
            list.push(Worktree {
                path: p.into(),
                branch: None,
            });
        } else if let (Some(b), Some(w)) = (l.strip_prefix("branch refs/heads/"), list.last_mut()) {
            w.branch = Some(b.into());
        }
    }
    Ok(list)
}

fn short_hash(s: &str) -> String {
    let h = s.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    });
    format!("{:08x}", h as u32)
}

fn check_branch_name(root: &Path, name: &str) -> Result<()> {
    ensure!(
        !name.starts_with('-') && text(root, &["check-ref-format", "--branch", name]).is_ok(),
        t!("“{name}” is not a valid branch name", name = name)
    );
    ensure!(
        !local_branches(root)?.iter().any(|b| b == name),
        t!("branch {name} already exists", name = name)
    );
    Ok(())
}

pub fn create_branch(root: &Path, name: &str) -> Result<()> {
    ensure!(
        has_commits(root),
        t!("the project has no commits yet, make the first one")
    );
    check_branch_name(root, name)?;
    write(root, &["branch", "--", name])
}

/// A separate call: check-ignore does not accept the global --literal-pathspecs option.
fn is_ignored(root: &Path, path: &str) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["check-ignore", "-q", "--", path])
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Creates a separate project copy with a new branch from the current commit.
pub fn create_worktree(root: &Path, branch: &str, copy: &[String]) -> Result<PathBuf> {
    ensure!(
        is_git(root),
        t!("a separate branch is possible only in a project under git")
    );
    ensure!(
        has_commits(root),
        t!("a separate branch needs at least one commit. Make the first one or start in the shared folder")
    );
    check_branch_name(root, branch)?;
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let dir = home()
        .join("worktrees")
        .join(format!("{name}-{}", short_hash(&root.to_string_lossy())))
        .join(branch.replace('/', "-"));
    ensure!(
        !dir.exists(),
        t!("folder {path} is already taken", path = dir.display())
    );
    fs::create_dir_all(dir.parent().unwrap())?;
    let dir_s = dir.to_string_lossy().into_owned();
    write(root, &["worktree", "add", "-q", "-b", branch, "--", &dir_s])?;
    for f in copy {
        // Copy only what git ignores: otherwise secrets would end up in the agent's commit.
        let ignored = is_ignored(root, f);
        if let (true, Ok(src)) = (ignored, safe_path(root, f)) {
            let dst = dir.join(f);
            if let Some(p) = dst.parent() {
                fs::create_dir_all(p)?;
            }
            fs::copy(src, dst)?;
        }
    }
    Ok(dir)
}

/// Removes a copy made by the program. Git refuses if there are uncommitted edits; the branch stays.
pub fn remove_worktree(root: &Path, path: &Path) -> Result<()> {
    ensure!(
        path.starts_with(home().join("worktrees")),
        t!("only copies created by agtop can be removed")
    );
    if !status(path)?.is_empty() {
        bail!(t!(
            "the copy has uncommitted changes. Commit them, then remove it"
        ));
    }
    write(root, &["worktree", "remove", "--", &path.to_string_lossy()])
}

pub fn commit(root: &Path, message: &str) -> Result<String> {
    ensure!(
        !message.trim().is_empty(),
        t!("a commit message is required")
    );
    ensure!(
        !status(root)?.is_empty(),
        t!("no changes, nothing to commit")
    );
    write(root, &["add", "-A"])?;
    write(root, &["commit", "-q", "-m", message])?;
    text(root, &["rev-parse", "--short", "HEAD"])
}

/// Merges a branch into the one open in the project. A trial run in memory comes first.
pub fn merge(root: &Path, source: &str) -> Result<String> {
    ensure!(
        local_branches(root)?.iter().any(|b| b == source),
        t!("branch {name} not found", name = source)
    );
    let target = current_branch(root);
    ensure!(
        target != source,
        t!("{name} is already open in the project", name = source)
    );
    let dirty = |p: &Path| -> Result<bool> { Ok(status(p)?.values().any(|m| m != "?")) };
    ensure!(
        !dirty(root)?,
        t!(
            "{name} has uncommitted changes. Commit them before merging",
            name = target
        )
    );
    for w in worktrees(root)? {
        if w.branch.as_deref() == Some(source) && !status(&w.path)?.is_empty() {
            bail!(t!("{name} has uncommitted changes that would be left out of the merge. Commit them first", name = source));
        }
    }
    let files = try_merge(root, None, "HEAD", source)?.1;
    ensure!(
        files.is_empty(),
        t!(
            "merge stopped, conflict in files: {files}",
            files = files.join(", ")
        )
    );
    if let Err(e) = write(root, &["merge", "--no-ff", "--no-edit", "-q", source]) {
        // The copy was clean, so aborting restores exactly the previous state.
        let _ = write(root, &["merge", "--abort"]);
        return Err(e);
    }
    Ok(format!("{source} → {target}"))
}

// ---------- conflicts ----------

/// Separate object store: trial commits never get into the user's repository.
struct Scratch {
    objects: PathBuf,
    alternates: PathBuf,
}

impl Scratch {
    fn new(root: &Path) -> Result<Self> {
        let common = PathBuf::from(text(
            root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?);
        let objects = home()
            .join("objects")
            .join(short_hash(&common.to_string_lossy()));
        fs::create_dir_all(&objects)?;
        Ok(Self {
            objects,
            alternates: common.join("objects"),
        })
    }
    fn command(&self, root: &Path) -> Command {
        let mut c = command(root);
        c.env("GIT_OBJECT_DIRECTORY", &self.objects)
            .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", &self.alternates)
            .env("GIT_OPTIONAL_LOCKS", "0");
        c
    }
    fn text(&self, root: &Path, args: &[&str]) -> Result<String> {
        let mut c = self.command(root);
        c.args(args);
        Ok(String::from_utf8_lossy(&exec(c, &[0])?.1)
            .trim_end()
            .to_string())
    }

    /// A commit with the current content of the copy, uncommitted edits included. The user's index is not changed.
    fn snapshot(&self, wt: &Path) -> Result<String> {
        let index = PathBuf::from(text(
            wt,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )?);
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = self
            .objects
            .join(format!("index-{}-{n}", std::process::id()));
        if index.exists() {
            fs::copy(&index, &tmp)?;
        }
        let result = (|| {
            let run = |args: &[&str]| -> Result<String> {
                let mut c = self.command(wt);
                c.env("GIT_INDEX_FILE", &tmp);
                // A fixed author and date give the same hash for the same content.
                for who in ["AUTHOR", "COMMITTER"] {
                    c.env(format!("GIT_{who}_NAME"), "agtop")
                        .env(format!("GIT_{who}_EMAIL"), "agtop@localhost")
                        .env(format!("GIT_{who}_DATE"), "1000000000 +0000");
                }
                c.args(["-c", "core.fsmonitor=false", "-c", "commit.gpgSign=false"]);
                c.args(args);
                Ok(String::from_utf8_lossy(&exec(c, &[0])?.1)
                    .trim()
                    .to_string())
            };
            run(&["add", "-A"])?;
            let tree = run(&["write-tree"])?;
            run(&["commit-tree", &tree, "-p", "HEAD", "-m", "snapshot"])
        })();
        let _ = fs::remove_file(&tmp);
        result
    }
}

/// Trial merge. Returns the resulting tree and the files in conflict.
fn try_merge(root: &Path, s: Option<&Scratch>, a: &str, b: &str) -> Result<(String, Vec<String>)> {
    let own;
    let s = match s {
        Some(s) => s,
        None => {
            own = Scratch::new(root)?;
            &own
        }
    };
    let mut c = s.command(root);
    c.args([
        "merge-tree",
        "--write-tree",
        "--name-only",
        "-z",
        "--no-messages",
        a,
        b,
    ]);
    let (code, out) = exec(c, &[0, 1])?;
    let mut it = nul_list(&out).into_iter();
    let tree = it.next().unwrap_or_default();
    let files: BTreeSet<String> = if code == 1 {
        it.collect()
    } else {
        BTreeSet::new()
    };
    Ok((tree, files.into_iter().collect()))
}

struct Tip {
    info: BranchInfo,
    oid: String,
}

fn tips(root: &Path, s: &Scratch) -> Result<(String, Vec<Tip>, usize)> {
    let base = base_branch(root);
    let wts = worktrees(root)?;
    let mut names = local_branches(root)?;
    // The base branch first, then those open in copies, then the rest by recency.
    names.sort_by_key(|n| {
        if *n == base {
            0
        } else if wts.iter().any(|w| w.branch.as_ref() == Some(n)) {
            1
        } else {
            2
        }
    });
    let skipped = names.len().saturating_sub(MAX_BRANCHES);
    names.truncate(MAX_BRANCHES);
    let base_ref = format!("refs/heads/{base}");
    let mut list = vec![];
    for name in names {
        let head = format!("refs/heads/{name}");
        let wt = wts
            .iter()
            .find(|w| w.branch.as_deref() == Some(&name) && w.path.is_dir());
        let dirty = match wt {
            Some(w) => status(&w.path)?.len(),
            None => 0,
        };
        let oid = match wt {
            Some(w) if dirty > 0 => s.snapshot(&w.path)?,
            _ => text(root, &["rev-parse", &head])?,
        };
        let counts = text(
            root,
            &[
                "rev-list",
                "--left-right",
                "--count",
                &format!("{base_ref}...{head}"),
            ],
        )?;
        let mut n = counts.split_whitespace().map(|x| x.parse().unwrap_or(0));
        let (behind, ahead) = (n.next().unwrap_or(0), n.next().unwrap_or(0));
        // Without a common ancestor, compare with an empty tree.
        let from = s
            .text(root, &["merge-base", &base_ref, &oid])
            .unwrap_or_else(|_| EMPTY_TREE.into());
        let mut c = s.command(root);
        c.args([
            "diff",
            "--no-ext-diff",
            "--name-only",
            "--no-renames",
            "-z",
            &from,
            &oid,
        ]);
        let files = nul_list(&exec(c, &[0])?.1);
        list.push(Tip {
            info: BranchInfo {
                is_base: name == base,
                path: wt.map(|w| w.path.to_string_lossy().into_owned()),
                name,
                ahead,
                behind,
                dirty,
                files,
            },
            oid,
        });
    }
    Ok((base, list, skipped))
}

type PairCache = Mutex<HashMap<(String, String), Vec<String>>>;

/// Compares every branch with every other and finds what will not merge.
pub fn conflicts(root: &Path) -> Result<ConflictReport> {
    static CACHE: OnceLock<PairCache> = OnceLock::new();
    ensure!(is_git(root), t!("the folder is not under git"));
    if !has_commits(root) {
        return Ok(ConflictReport {
            base: current_branch(root),
            branches: vec![],
            pairs: vec![],
            skipped: 0,
        });
    }
    let s = Scratch::new(root)?;
    let (base, tips, skipped) = tips(root, &s)?;
    let cache = CACHE.get_or_init(Default::default);
    let mut pairs = vec![];
    for (i, a) in tips.iter().enumerate() {
        for b in &tips[i + 1..] {
            // Neither side has its own changes, so there is nothing to conflict.
            let idle = |t: &Tip| t.info.ahead == 0 && t.info.dirty == 0;
            if idle(b) || (idle(a) && !a.info.is_base) {
                continue;
            }
            let key = (a.oid.clone(), b.oid.clone());
            let hit = cache.lock().unwrap().get(&key).cloned();
            let files = match hit {
                Some(f) => f,
                None => {
                    // Git refuses to merge branches without shared history, so such a pair cannot be compared.
                    let Ok((_, f)) = try_merge(root, Some(&s), &a.oid, &b.oid) else {
                        continue;
                    };
                    let mut c = cache.lock().unwrap();
                    if c.len() > 5000 {
                        c.clear();
                    }
                    c.insert(key, f.clone());
                    f
                }
            };
            let shared: Vec<String> = a
                .info
                .files
                .iter()
                .filter(|f| b.info.files.contains(f) && !files.contains(f))
                .cloned()
                .collect();
            if !files.is_empty() || !shared.is_empty() {
                pairs.push(BranchPair {
                    a: a.info.name.clone(),
                    b: b.info.name.clone(),
                    conflicts: files,
                    shared,
                });
            }
        }
    }
    pairs.sort_by_key(|p| std::cmp::Reverse(p.conflicts.len()));
    Ok(ConflictReport {
        base,
        branches: tips.into_iter().map(|t| t.info).collect(),
        pairs,
        skipped,
    })
}

/// The file as it would look after the merge, with conflict markers.
pub fn conflict_file(root: &Path, a: &str, b: &str, path: &str) -> Result<FileText> {
    relative(path)?;
    let s = Scratch::new(root)?;
    let (_, tips, _) = tips(root, &s)?;
    let oid = |n: &str| -> Result<String> {
        tips.iter()
            .find(|t| t.info.name == n)
            .map(|t| t.oid.clone())
            .with_context(|| t!("branch {name} not found", name = n))
    };
    let (oa, ob) = (oid(a)?, oid(b)?);
    let (tree, _) = try_merge(root, Some(&s), &oa, &ob)?;
    let mut c = s.command(root);
    c.args(["show", "--no-textconv", &format!("{tree}:{path}")]);
    let (_, mut raw) = exec(c, &[0]).context(t!("the file is deleted in one of the branches"))?;
    let truncated = raw.len() > MAX_FILE as usize;
    raw.truncate(MAX_FILE as usize);
    let mut f = to_text(raw, truncated);
    // Show branch names instead of hashes in the conflict markers.
    f.text = f.text.replace(&oa, a).replace(&ob, b);
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Repo(PathBuf);
    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// One program folder for all tests, so the real one is not touched.
    fn test_home() {
        static H: OnceLock<()> = OnceLock::new();
        H.get_or_init(|| {
            let d = std::env::temp_dir().join(format!("agtop-home-{}", std::process::id()));
            fs::create_dir_all(&d).unwrap();
            std::env::set_var("AGTOP_HOME", d.canonicalize().unwrap());
        });
    }

    fn repo(name: &str) -> Repo {
        test_home();
        let d = std::env::temp_dir().join(format!("agtop-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let d = d.canonicalize().unwrap();
        write(&d, &["init", "-q", "-b", "main"]).unwrap();
        for (k, v) in [
            ("user.name", "t"),
            ("user.email", "t@t"),
            ("commit.gpgsign", "false"),
        ] {
            write(&d, &["config", k, v]).unwrap();
        }
        Repo(d)
    }

    fn put(dir: &Path, f: &str, text: &str) {
        fs::write(dir.join(f), text).unwrap();
    }

    #[test]
    fn finds_conflict_in_uncommitted_work_without_touching_repo() {
        let r = repo("conf");
        put(&r.0, "a.txt", "1\n2\n3\n");
        put(&r.0, "b.txt", "x\n");
        commit(&r.0, "first").unwrap();
        let one = create_worktree(&r.0, "agtop/one", &[]).unwrap();
        let two = create_worktree(&r.0, "agtop/two", &[]).unwrap();
        put(&one, "a.txt", "1\nODIN\n3\n");
        put(&two, "a.txt", "1\nDVA\n3\n");
        put(&two, "новый.txt", "n\n");

        let objects = || text(&r.0, &["count-objects", "-v"]).unwrap();
        let before = (objects(), status(&one).unwrap(), status(&two).unwrap());
        let rep = conflicts(&r.0).unwrap();
        assert_eq!(
            before,
            (objects(), status(&one).unwrap(), status(&two).unwrap())
        );

        assert_eq!(rep.base, "main");
        assert_eq!(rep.pairs.len(), 1, "{:?}", rep.pairs);
        assert_eq!(rep.pairs[0].conflicts, ["a.txt"]);
        let t = rep.branches.iter().find(|b| b.name == "agtop/two").unwrap();
        assert!(t.files.contains(&"новый.txt".to_string()));
        assert_eq!(t.dirty, 2);

        let f = conflict_file(&r.0, "agtop/one", "agtop/two", "a.txt").unwrap();
        assert!(f.text.contains("ODIN") && f.text.contains("DVA"));
        assert!(f.text.contains("<<<<<<< agtop/one"), "{}", f.text);

        // With edits present, removing and merging are forbidden.
        assert!(remove_worktree(&r.0, &one).is_err());
        assert!(merge(&r.0, "agtop/one").is_err());
        commit(&one, "one").unwrap();
        commit(&two, "two").unwrap();
        merge(&r.0, "agtop/one").unwrap();
        let head = text(&r.0, &["rev-parse", "HEAD"]).unwrap();
        let err = merge(&r.0, "agtop/two").unwrap_err().to_string();
        assert!(err.contains("a.txt"), "{err}");
        assert_eq!(head, text(&r.0, &["rev-parse", "HEAD"]).unwrap());
        assert!(status(&r.0).unwrap().is_empty());
        remove_worktree(&r.0, &one).unwrap();
        assert!(!one.exists());
        assert!(remove_worktree(&r.0, &r.0).is_err());
    }

    #[test]
    fn copies_only_ignored_secrets() {
        let r = repo("env");
        put(&r.0, ".gitignore", ".env\n");
        put(&r.0, ".env", "S=1\n");
        put(&r.0, "open.env", "S=2\n");
        assert!(create_worktree(&r.0, "x", &[]).is_err());
        write(&r.0, &["add", ".gitignore"]).unwrap();
        write(&r.0, &["commit", "-qm", "i"]).unwrap();
        let w = create_worktree(&r.0, "x", &[".env".into(), "open.env".into()]).unwrap();
        assert!(w.join(".env").exists());
        assert!(!w.join("open.env").exists());
        assert!(create_branch(&r.0, "-D").is_err());
        assert!(create_branch(&r.0, "a b").is_err());
    }

    #[test]
    fn files_and_diffs() {
        let r = repo("files");
        put(&r.0, "a.txt", "one\n");
        assert!(diff(&r.0, "a.txt", false, false).unwrap().contains("+one"));
        commit(&r.0, "i").unwrap();
        put(&r.0, "a.txt", "two\n");
        put(&r.0, "new.txt", "n\n");
        let d = diff(&r.0, "a.txt", false, false).unwrap();
        assert!(d.contains("-one") && d.contains("+two"));
        assert!(diff(&r.0, "new.txt", false, true).unwrap().contains("+n"));
        let t = tree(&r.0).unwrap();
        assert_eq!(
            t.iter().map(|e| e.mark.as_str()).collect::<Vec<_>>(),
            ["M", "?"]
        );

        for bad in ["../x", "/etc/passwd", "", "a/../../x"] {
            assert!(file(&r.0, bad).is_err(), "{bad}");
        }
        std::os::unix::fs::symlink("/etc/hosts", r.0.join("link")).unwrap();
        assert!(file(&r.0, "link").is_err());
        fs::remove_file(r.0.join("a.txt")).unwrap();
        assert!(diff(&r.0, "a.txt", false, false).unwrap().contains("-one"));
    }

    #[test]
    fn graph_shape() {
        let c = |id: &str, ps: &[&str]| {
            (
                id.to_string(),
                ps.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                Commit {
                    hash: id.into(),
                    refs: vec![],
                    author: "".into(),
                    time: 0,
                    subject: "".into(),
                },
            )
        };
        let rows = layout(
            vec![
                c("m", &["a", "b"]),
                c("b", &["r"]),
                c("a", &["r"]),
                c("r", &[]),
            ]
            .into_iter(),
        );
        let draw: Vec<String> = rows
            .iter()
            .map(|r| {
                r.cells
                    .iter()
                    .map(|c| c.0)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect();
        assert_eq!(draw, ["●", "├─╮", "│ ●", "● │", "├─╯", "●"]);
    }
}
