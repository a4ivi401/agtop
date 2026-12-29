//! Background process: owns the agents, runs commands, broadcasts the state.

use crate::config::{self, AgentDef, Config, Saved, WebNetwork};
use crate::proto::*;
use crate::session::{Session, SpawnOpts};
use crate::{git, highlight, i18n, limits, markdown, web};
use anyhow::{bail, ensure, Context, Result};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State as AxumState;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, watch, Notify};
use tokio::task::{spawn_blocking, JoinHandle};

pub struct Daemon {
    cfg: Config,
    agents: Vec<AgentDef>,
    token: String,
    sessions: Mutex<BTreeMap<u32, Arc<Session>>>,
    saved: Mutex<Saved>,
    limits: Mutex<Vec<AgentLimits>>,
    web: Mutex<WebInfo>,
    briefs: Mutex<HashMap<PathBuf, git::Brief>>,
    next_sid: AtomicU32,
    state: watch::Sender<Arc<State>>,
    kick_git: Notify,
    kick_limits: Notify,
    kick_web: Notify,
    shutdown: Notify,
}

/// Who is connected: a local client over the socket or a phone over the network.
#[derive(Clone)]
pub struct Ctx {
    daemon: Arc<Daemon>,
    local: bool,
}

pub async fn run() -> Result<()> {
    let dir = config::ensure_home()?;
    let _lock = single_instance(&dir).await?;
    // Trial git objects from the previous run are no longer needed.
    let _ = std::fs::remove_dir_all(dir.join("objects"));
    let cfg = Config::load()?;
    let saved = Saved::load();
    i18n::init(saved.lang.as_deref());
    let d = Arc::new(Daemon {
        agents: cfg.all_agents()?,
        token: config::web_token()?,
        sessions: Default::default(),
        limits: Default::default(),
        web: Mutex::new(WebInfo {
            enabled: saved.web_enabled,
            ..Default::default()
        }),
        saved: Mutex::new(saved),
        briefs: Default::default(),
        next_sid: AtomicU32::new(1),
        state: watch::Sender::new(Arc::new(State::default())),
        kick_git: Notify::new(),
        kick_limits: Notify::new(),
        kick_web: Notify::new(),
        shutdown: Notify::new(),
        cfg,
    });

    let sock = config::socket_path();
    let _ = std::fs::remove_file(&sock);
    let listener = tokio::net::UnixListener::bind(&sock)
        .with_context(|| t!("could not open {path}", path = sock.display()))?;
    d.publish();
    tokio::spawn(state_loop(d.clone()));
    tokio::spawn(git_loop(d.clone()));
    tokio::spawn(limits_loop(d.clone()));
    tokio::spawn(web_loop(d.clone()));

    let app = web::router(Ctx {
        daemon: d.clone(),
        local: true,
    });
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        r = axum::serve(listener, app) => r?,
        _ = d.shutdown.notified() => {}
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    let all: Vec<_> = d.sessions.lock().unwrap().values().cloned().collect();
    all.iter().for_each(|s| s.kill());
    for _ in 0..40 {
        if all.iter().all(|s| s.exited()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let _ = std::fs::remove_file(&sock);
    Ok(())
}

/// The lock is held while the process lives, so a second instance cannot take over the socket.
fn try_lock(dir: &Path) -> Result<Option<std::fs::File>> {
    use std::os::fd::AsRawFd;
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("lock"))?;
    // SAFETY: the descriptor is open and outlives the call.
    let ok = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    Ok(ok.then_some(f))
}

/// The previous process may still be stopping its agents, so wait for it a little.
async fn single_instance(dir: &Path) -> Result<std::fs::File> {
    for _ in 0..60 {
        if let Some(f) = try_lock(dir)? {
            return Ok(f);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    bail!(t!("agtop is already running"))
}

/// Waits until the background process has fully finished.
pub async fn wait_stopped() -> Result<()> {
    single_instance(&config::home())
        .await
        .map(|_| ())
        .context(t!("the background process did not stop"))
}

// ---------- background tasks ----------

async fn state_loop(d: Arc<Daemon>) {
    let mut t = tokio::time::interval(Duration::from_millis(200));
    loop {
        t.tick().await;
        d.publish();
    }
}

async fn git_loop(d: Arc<Daemon>) {
    loop {
        let dirs = d.known_dirs();
        let fresh = spawn_blocking(move || {
            dirs.into_iter()
                .map(|p| {
                    let b = git::brief(&p);
                    (p, b)
                })
                .collect::<HashMap<_, _>>()
        })
        .await;
        if let Ok(m) = fresh {
            *d.briefs.lock().unwrap() = m;
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(4)) => {}
            _ = d.kick_git.notified() => {}
        }
    }
}

async fn limits_loop(d: Arc<Daemon>) {
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default();
    loop {
        let list: Vec<_> = d
            .agents
            .iter()
            .filter(|a| limits::available(a))
            .cloned()
            .collect();
        let jobs = list
            .iter()
            .map(|a| limits::collect(&http, a, d.cfg.limits_online));
        for new in futures_util::future::join_all(jobs).await {
            let mut all = d.limits.lock().unwrap();
            match all.iter_mut().find(|l| l.agent == new.agent) {
                // The server did not answer: show the previous numbers with their time and the reason.
                Some(old) if new.error.is_some() && !old.windows.is_empty() => {
                    old.error = new.error
                }
                Some(old) => *old = new,
                None => all.push(new),
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(d.cfg.limits_interval.max(60))) => {}
            // Frequent requests make the server refuse, so a manual refresh runs at most once in 15 seconds.
            _ = async { tokio::time::sleep(Duration::from_secs(15)).await; d.kick_limits.notified().await } => {}
        }
    }
}

async fn web_loop(d: Arc<Daemon>) {
    loop {
        if !d.web.lock().unwrap().enabled {
            d.kick_web.notified().await;
            continue;
        }
        match web_bind(&d).await {
            Ok((listener, addr, lan)) => {
                d.set_web(|w| {
                    w.url = Some(format!("http://{addr}/"));
                    w.error = None;
                });
                let app = web::router(Ctx {
                    daemon: d.clone(),
                    local: false,
                });
                let app = match lan {
                    Some(l) => web::only_from(app, l),
                    None => app,
                };
                let app = app.into_make_service_with_connect_info::<SocketAddr>();
                tokio::select! {
                    r = axum::serve(listener, app) => {
                        if let Err(e) = r { d.set_web(|w| w.error = Some(e.to_string())) }
                    }
                    _ = d.kick_web.notified() => {}
                    // The computer moved to another network: serve on the new address.
                    _ = lan_changed(lan) => {}
                }
                d.set_web(|w| w.url = None);
            }
            Err(e) => {
                d.set_web(|w| {
                    w.url = None;
                    w.error = Some(format!("{e:#}"));
                });
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(15)) => {}
                    _ = d.kick_web.notified() => {}
                }
            }
        }
    }
}

async fn lan_changed(lan: Option<web::Lan>) {
    let Some(old) = lan else {
        return std::future::pending().await;
    };
    while web::lan().is_ok_and(|now| now == old) {
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// The network is returned only when access must be limited to it.
async fn web_bind(d: &Daemon) -> Result<(tokio::net::TcpListener, SocketAddr, Option<web::Lan>)> {
    let (ip, lan) = match (&d.cfg.web.bind, d.cfg.web.network) {
        (Some(b), _) => {
            let ip = b.parse().context(later!(
                "web.bind in config.toml does not look like an address"
            ))?;
            (ip, None)
        }
        (None, WebNetwork::Wifi) => {
            let lan = web::lan()?;
            (lan.ip.into(), Some(lan))
        }
        (None, WebNetwork::Tailscale) => (web::tailscale_ip().await?, None),
    };
    let addr = SocketAddr::new(ip, d.cfg.web.port);
    let l = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| later!("address {addr} is busy or unavailable", addr = addr))?;
    let addr = l.local_addr()?;
    Ok((l, addr, lan))
}

// ---------- state ----------

impl Daemon {
    fn set_web(&self, f: impl FnOnce(&mut WebInfo)) {
        f(&mut self.web.lock().unwrap());
    }

    fn known_dirs(&self) -> HashSet<PathBuf> {
        let mut v: HashSet<_> = self
            .saved
            .lock()
            .unwrap()
            .projects
            .iter()
            .cloned()
            .collect();
        v.extend(
            self.sessions
                .lock()
                .unwrap()
                .values()
                .map(|s| s.cwd.clone()),
        );
        v
    }

    fn publish(&self) {
        let briefs = self.briefs.lock().unwrap().clone();
        let brief = |p: &Path| briefs.get(p).cloned().unwrap_or_default();
        let sessions = self
            .sessions
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect::<Vec<_>>();
        let sessions = sessions
            .iter()
            .map(|s| {
                let b = brief(&s.cwd);
                SessionInfo {
                    branch: b.branch,
                    changed: b.changed,
                    added: b.added,
                    removed: b.removed,
                    ..s.info()
                }
            })
            .collect();
        let projects = self
            .saved
            .lock()
            .unwrap()
            .projects
            .iter()
            .map(|p| {
                let b = brief(p);
                ProjectInfo {
                    path: p.to_string_lossy().into_owned(),
                    name: p
                        .file_name()
                        .unwrap_or(p.as_os_str())
                        .to_string_lossy()
                        .into_owned(),
                    is_git: b.is_git,
                    branch: b.branch,
                }
            })
            .collect();
        let mut limits = self.limits.lock().unwrap().clone();
        for l in &mut limits {
            let labels = l.windows.iter_mut().map(|w| &mut w.label);
            for text in labels.chain(&mut l.notes).chain(&mut l.error) {
                *text = i18n::ready(text);
            }
        }
        let mut web = self.web.lock().unwrap().clone();
        web.error = web.error.map(|e| i18n::ready(&e));
        let new = State {
            version: env!("CARGO_PKG_VERSION").into(),
            sessions,
            projects,
            agents: self.agents.clone(),
            limits,
            web,
            lang: i18n::code().into(),
        };
        self.state.send_if_modified(|old| {
            let changed = **old != new;
            if changed {
                *old = Arc::new(new);
            }
            changed
        });
    }

    fn session(&self, sid: u32) -> Result<Arc<Session>> {
        self.sessions
            .lock()
            .unwrap()
            .get(&sid)
            .cloned()
            .context(t!("this agent is gone"))
    }

    fn add_project(&self, path: &str) -> Result<PathBuf> {
        let path = match path.strip_prefix("~/") {
            Some(rest) => config::user_home().join(rest),
            None => PathBuf::from(path),
        };
        let p = path
            .canonicalize()
            .with_context(|| t!("folder {path} not found", path = path.display()))?;
        ensure!(p.is_dir(), t!("{path} is not a folder", path = p.display()));
        let p = git::toplevel(&p).unwrap_or(p);
        let mut s = self.saved.lock().unwrap();
        if !s.projects.contains(&p) {
            s.projects.push(p.clone());
            s.save()?;
        }
        self.kick_git.notify_one();
        Ok(p)
    }

    /// Commands work only in added projects and their copies.
    fn root(&self, root: &str) -> Result<PathBuf> {
        let p = PathBuf::from(root);
        if self.known_dirs().contains(&p) {
            return Ok(p);
        }
        let projects = self.saved.lock().unwrap().projects.clone();
        let known = projects
            .iter()
            .any(|r| git::worktrees(r).is_ok_and(|l| l.iter().any(|w| w.path == p)));
        ensure!(
            known,
            t!("project {path} is not added to agtop", path = root)
        );
        Ok(p)
    }

    fn project_of(&self, dir: &Path) -> PathBuf {
        let main = git::worktrees(dir)
            .ok()
            .and_then(|l| Some(l.into_iter().next()?.path));
        let projects = &self.saved.lock().unwrap().projects;
        main.filter(|m| projects.contains(m))
            .unwrap_or_else(|| dir.to_path_buf())
    }

    fn start(
        &self,
        agent: AgentDef,
        project: &Path,
        cwd: &Path,
        prompt: &str,
        resume: bool,
        size: (u16, u16),
    ) -> Result<u32> {
        let sid = self.next_sid.fetch_add(1, Ordering::Relaxed);
        let s = Session::spawn(SpawnOpts {
            sid,
            agent,
            project,
            cwd,
            isolated: project != cwd,
            prompt,
            resume,
            size,
        })?;
        self.sessions.lock().unwrap().insert(sid, s);
        self.kick_git.notify_one();
        self.publish();
        Ok(sid)
    }

    /// Runs a command. Blocking: git and files.
    fn execute(&self, cmd: Cmd, local: bool) -> Result<Value> {
        let ok = json!(true);
        let touched = matches!(
            cmd,
            Cmd::Commit { .. }
                | Cmd::Merge { .. }
                | Cmd::CreateBranch { .. }
                | Cmd::RemoveWorktree { .. }
        );
        let out = match cmd {
            Cmd::Spawn {
                agent,
                root,
                isolate,
                branch,
                prompt,
            } => {
                let def = self
                    .agents
                    .iter()
                    .find(|a| a.id == agent)
                    .cloned()
                    .context(t!("there is no such agent in the list"))?;
                ensure!(
                    config::which(&def.command).is_some(),
                    t!(
                        "command “{command}” not found. Install {agent}",
                        command = def.command,
                        agent = def.name
                    )
                );
                let root = self.root(&root)?;
                let project = self.project_of(&root);
                let cwd = if isolate {
                    let name = if branch.trim().is_empty() {
                        auto_branch(&agent)
                    } else {
                        branch.trim().to_string()
                    };
                    git::create_worktree(&project, &name, &self.cfg.copy_to_worktree)?
                } else {
                    root
                };
                json!({"sid": self.start(def, &project, &cwd, &prompt, false, (100, 30))?})
            }
            Cmd::Kill { sid } => {
                self.session(sid)?.kill();
                ok
            }
            Cmd::Remove { sid } => {
                ensure!(
                    self.session(sid)?.exited(),
                    t!("the agent is still running, stop it first")
                );
                self.sessions.lock().unwrap().remove(&sid);
                self.publish();
                ok
            }
            Cmd::Restart { sid } => {
                let s = self.session(sid)?;
                ensure!(s.exited(), t!("the agent is still running, stop it first"));
                ensure!(
                    s.cwd.is_dir(),
                    t!("folder {path} no longer exists", path = s.cwd.display())
                );
                let new = self.start(s.agent.clone(), &s.project, &s.cwd, "", true, s.size())?;
                self.sessions.lock().unwrap().remove(&sid);
                self.publish();
                json!({"sid": new})
            }
            Cmd::AddProject { .. }
            | Cmd::RemoveProject { .. }
            | Cmd::Web { .. }
            | Cmd::Shutdown
                if !local =>
            {
                bail!(t!("this action is available only on the computer"))
            }
            Cmd::AddProject { path } => {
                let p = self.add_project(&path)?;
                self.publish();
                json!({"path": p.to_string_lossy()})
            }
            Cmd::RemoveProject { path } => {
                let p = PathBuf::from(path);
                let busy = self
                    .sessions
                    .lock()
                    .unwrap()
                    .values()
                    .any(|s| s.project == p);
                ensure!(!busy, t!("the project has agents, remove them first"));
                let mut s = self.saved.lock().unwrap();
                s.projects.retain(|x| *x != p);
                s.save()?;
                ok
            }
            Cmd::Tree { root } => serde_json::to_value(git::tree(&self.root(&root)?)?)?,
            Cmd::File { root, path } => {
                serde_json::to_value(git::file(&self.root(&root)?, &path)?)?
            }
            Cmd::FileHtml { root, path } => {
                let f = git::file(&self.root(&root)?, &path)?;
                let html = if f.binary {
                    format!(
                        "<p class=\"empty\">{}</p>",
                        t!("Binary file, it cannot be shown")
                    )
                } else if markdown::is_markdown(&path) {
                    markdown::to_html(&f.text)
                } else {
                    highlight::html(&f.text, &path)
                };
                json!({"html": html, "truncated": f.truncated})
            }
            Cmd::Diff {
                root,
                path,
                base,
                full,
            } => {
                json!(git::diff(&self.root(&root)?, &path, base, full)?)
            }
            Cmd::Graph { root } => serde_json::to_value(git::graph(&self.root(&root)?)?)?,
            Cmd::Conflicts { root } => serde_json::to_value(git::conflicts(&self.root(&root)?)?)?,
            Cmd::ConflictFile { root, a, b, path } => {
                serde_json::to_value(git::conflict_file(&self.root(&root)?, &a, &b, &path)?)?
            }
            Cmd::Commit { root, message } => json!(git::commit(&self.root(&root)?, &message)?),
            Cmd::Merge { root, source } => json!(git::merge(&self.root(&root)?, &source)?),
            Cmd::CreateBranch { root, name } => {
                git::create_branch(&self.root(&root)?, &name)?;
                ok
            }
            Cmd::RemoveWorktree { root, path } => {
                let p = PathBuf::from(&path);
                let busy = self.sessions.lock().unwrap().values().any(|s| s.cwd == p);
                ensure!(!busy, t!("this copy has an agent, remove it first"));
                git::remove_worktree(&self.root(&root)?, &p)?;
                ok
            }
            Cmd::RefreshLimits => {
                self.kick_limits.notify_one();
                ok
            }
            Cmd::SetLang { code } => {
                ensure!(i18n::set(&code), t!("unknown language {code}", code = code));
                {
                    let mut s = self.saved.lock().unwrap();
                    s.lang = Some(i18n::code().into());
                    s.save()?;
                }
                self.publish();
                ok
            }
            Cmd::Web { on } => {
                {
                    let mut s = self.saved.lock().unwrap();
                    s.web_enabled = on;
                    s.save()?;
                }
                self.set_web(|w| {
                    *w = WebInfo {
                        enabled: on,
                        ..Default::default()
                    }
                });
                self.kick_web.notify_one();
                self.publish();
                ok
            }
            Cmd::Shutdown => {
                self.shutdown.notify_one();
                ok
            }
            Cmd::Attach { .. } | Cmd::Detach { .. } | Cmd::Input { .. } | Cmd::Resize { .. } => {
                unreachable!("handled in the connection")
            }
        };
        if touched {
            self.kick_git.notify_one();
        }
        Ok(out)
    }
}

fn auto_branch(agent: &str) -> String {
    let mut b = [0u8; 2];
    let _ = getrandom::fill(&mut b);
    let now = chrono::Local::now().format("%m%d-%H%M");
    format!("agtop/{agent}-{now}-{:02x}{:02x}", b[0], b[1])
}

// ---------- connection ----------

pub async fn ws_handler(ws: WebSocketUpgrade, AxumState(ctx): AxumState<Ctx>) -> Response {
    ws.max_message_size(1 << 20)
        .on_upgrade(move |sock| serve(sock, ctx))
}

fn same(a: &str, b: &str) -> bool {
    // The comparison time does not depend on where the first difference is.
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (p, q)| x | (p ^ q)) == 0
}

async fn authorized(sock: &mut WebSocket, token: &str) -> bool {
    let first = tokio::time::timeout(Duration::from_secs(5), sock.recv()).await;
    let Ok(Some(Ok(Message::Text(t)))) = first else {
        return false;
    };
    serde_json::from_str::<Value>(&t)
        .ok()
        .and_then(|v| v["token"].as_str().map(|s| same(s, token)))
        .unwrap_or(false)
}

fn state_message(s: &Arc<State>) -> Message {
    let m = ServerMsg::State {
        ev: StateTag::State,
        state: Box::new((**s).clone()),
    };
    Message::Text(serde_json::to_string(&m).unwrap_or_default().into())
}

async fn serve(mut sock: WebSocket, ctx: Ctx) {
    let d = ctx.daemon;
    if !ctx.local && !authorized(&mut sock, &d.token).await {
        let _ = sock.send(Message::Text(r#"{"ev":"denied"}"#.into())).await;
        return;
    }
    let (mut tx, mut rx) = sock.split();
    let (out, mut out_rx) = mpsc::channel::<Message>(256);
    let writer = tokio::spawn(async move {
        while let Some(m) = out_rx.recv().await {
            if tx.send(m).await.is_err() {
                break;
            }
        }
    });
    let mut state = d.state.subscribe();
    state.mark_changed();
    let mut attached: HashMap<u32, JoinHandle<()>> = HashMap::new();

    loop {
        let msg = tokio::select! {
            m = rx.next() => m,
            r = state.changed() => {
                if r.is_err() { break }
                let s = state.borrow_and_update().clone();
                // Phone access was turned off: drop the connections that are already open.
                if !ctx.local && !s.web.enabled { break }
                if out.send(state_message(&s)).await.is_err() { break }
                continue;
            }
        };
        let text = match msg {
            Some(Ok(Message::Text(t))) => t,
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
            _ => continue,
        };
        let req: Request = match serde_json::from_str(&text) {
            Ok(r) => r,
            Err(e) => {
                let id = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v["id"].as_u64())
                    .unwrap_or(0);
                reply(
                    &out,
                    id,
                    Err(anyhow::anyhow!(t!(
                        "could not parse the command: {error}",
                        error = e
                    ))),
                )
                .await;
                continue;
            }
        };
        let id = req.id;
        // Input and size run in order; everything else must not delay typing.
        match req.cmd {
            Cmd::Input { sid, data } => {
                if let Err(e) = d.session(sid).and_then(|s| s.write(data.into_bytes())) {
                    reply(&out, id, Err(e)).await;
                }
            }
            Cmd::Resize { sid, cols, rows } => {
                if let Err(e) = d.session(sid).and_then(|s| s.resize(cols, rows)) {
                    reply(&out, id, Err(e)).await;
                }
                d.publish();
            }
            Cmd::Attach { sid } => match d.session(sid) {
                Ok(s) => {
                    let task = tokio::spawn(forward(s, out.clone()));
                    if let Some(old) = attached.insert(sid, task) {
                        old.abort();
                    }
                }
                Err(e) => reply(&out, id, Err(e)).await,
            },
            Cmd::Detach { sid } => {
                if let Some(t) = attached.remove(&sid) {
                    t.abort();
                }
            }
            cmd => {
                let (d, out, local) = (d.clone(), out.clone(), ctx.local);
                tokio::spawn(async move {
                    let r = spawn_blocking(move || d.execute(cmd, local))
                        .await
                        .unwrap_or_else(|_| {
                            Err(anyhow::anyhow!(t!(
                                "internal error, the command was interrupted"
                            )))
                        });
                    reply(&out, id, r).await;
                });
            }
        }
    }
    attached.into_values().for_each(|t| t.abort());
    writer.abort();
}

async fn reply(out: &mpsc::Sender<Message>, id: u64, r: Result<Value>) {
    let m = match r {
        Ok(ok) => ServerMsg::Ok { id, ok },
        Err(e) => ServerMsg::Err {
            id,
            err: format!("{e:#}"),
        },
    };
    let _ = out
        .send(Message::Text(
            serde_json::to_string(&m).unwrap_or_default().into(),
        ))
        .await;
}

/// Forwards agent output. A client that falls behind gets a fresh snapshot instead of the lost pieces.
async fn forward(s: Arc<Session>, out: mpsc::Sender<Message>) {
    loop {
        let (size, snap, mut rx) = s.attach();
        for b in [size, snap] {
            if out.send(Message::Binary(b.into())).await.is_err() {
                return;
            }
        }
        loop {
            match rx.recv().await {
                Ok(b) => {
                    if out.send(Message::Binary(b.to_vec().into())).await.is_err() {
                        return;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => break,
                Err(broadcast::error::RecvError::Closed) => return,
            }
        }
    }
}
