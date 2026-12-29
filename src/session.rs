//! One agent: a process in a pseudo-terminal, its screen and status.

use crate::config::{AgentDef, COMMON_WAITING};
use crate::proto::{encode_frame, size_frame, SessionInfo, Status, FRAME_DATA, FRAME_SNAPSHOT};
use anyhow::{Context, Result};
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

const SCROLLBACK: usize = 3000;
/// Output right after a key press or a resize does not count as work.
const ECHO_WINDOW: Duration = Duration::from_millis(700);
const WORKING_WINDOW: Duration = Duration::from_millis(1600);

pub fn nz(v: u16) -> std::num::NonZeroU16 {
    std::num::NonZeroU16::new(v).unwrap_or(std::num::NonZeroU16::MIN)
}

/// Replies to terminal queries. Only the background process answers them.
#[derive(Default)]
struct Replies {
    out: Vec<u8>,
    title: Option<String>,
}

impl vt100::Callbacks for Replies {
    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        self.title = Some(String::from_utf8_lossy(title).into_owned());
    }
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        i1: Option<u8>,
        i2: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        let p0 = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        match (i1, i2, c) {
            (None, None, 'n') if p0 == 5 => self.out.extend(b"\x1b[0n"),
            (None, None, 'n') if p0 == 6 => {
                let (r, col) = screen.cursor_position();
                self.out
                    .extend(format!("\x1b[{};{}R", r + 1, col + 1).bytes());
            }
            (None, None, 'c') if p0 == 0 => self.out.extend(b"\x1b[?62;22c"),
            (Some(b'>'), None, 'c') => self.out.extend(b"\x1b[>0;10;1c"),
            (Some(b'>'), None, 'q') => self.out.extend(b"\x1bP>|agtop\x1b\\"),
            (Some(b'?'), Some(b'$'), 'p') => self.out.extend(format!("\x1b[?{p0};0$y").bytes()),
            _ => {}
        }
    }
    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        match params {
            [b"10", b"?"] => self.out.extend(b"\x1b]10;rgb:e6e6/e6e6/e6e6\x1b\\"),
            [b"11", b"?"] => self.out.extend(b"\x1b]11;rgb:1212/1414/1a1a\x1b\\"),
            _ => {}
        }
    }
}

struct Inner {
    parser: vt100::Parser<Replies>,
    cols: u16,
    rows: u16,
    last_output: Option<Instant>,
    last_poke: Instant,
    exit: Option<u32>,
}

pub struct Session {
    pub sid: u32,
    pub agent: AgentDef,
    pub project: PathBuf,
    pub cwd: PathBuf,
    pub isolated: bool,
    pub started_at: i64,
    pid: Option<u32>,
    inner: Arc<Mutex<Inner>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    /// Writing goes through a separate thread: an agent that does not read input must not stall the program.
    input: std_mpsc::SyncSender<Vec<u8>>,
    pub output: broadcast::Sender<Arc<Vec<u8>>>,
}

/// Variables that would make a nested agent think it runs inside another one.
fn is_foreign_env(key: &str) -> bool {
    key == "CLAUDECODE"
        || key == "TERM_PROGRAM"
        || key == "TERM_PROGRAM_VERSION"
        || key == "TMUX"
        || key == "TMUX_PANE"
        || key == "NO_COLOR"
        || key.starts_with("CLAUDE_CODE_")
        || key.starts_with("REX_")
}

pub struct SpawnOpts<'a> {
    pub sid: u32,
    pub agent: AgentDef,
    pub project: &'a Path,
    pub cwd: &'a Path,
    pub isolated: bool,
    pub prompt: &'a str,
    pub resume: bool,
    pub size: (u16, u16),
}

impl Session {
    pub fn spawn(o: SpawnOpts) -> Result<Arc<Self>> {
        let (cols, rows) = o.size;
        let pair = native_pty_system().openpty(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        let exe = crate::config::which(&o.agent.command).with_context(|| {
            t!(
                "command “{command}” not found. Install {agent} or fix command in config.toml",
                command = o.agent.command,
                agent = o.agent.name
            )
        })?;
        let mut cmd = CommandBuilder::new(exe);
        cmd.args(&o.agent.args);
        if o.resume {
            cmd.args(&o.agent.resume_args);
        } else if !o.prompt.trim().is_empty() {
            // A leading space keeps the task text from being taken for a command option.
            let text = if o.prompt.starts_with('-') {
                format!(" {}", o.prompt)
            } else {
                o.prompt.to_string()
            };
            cmd.args(o.agent.prompt_args.iter().map(|a| a.replace("{}", &text)));
        }
        cmd.cwd(o.cwd);
        for (k, _) in std::env::vars_os() {
            if is_foreign_env(&k.to_string_lossy()) {
                cmd.env_remove(k);
            }
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");

        let mut child = pair
            .slave
            .spawn_command(cmd)
            .with_context(|| t!("could not start {name}", name = o.agent.name))?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;

        let inner = Arc::new(Mutex::new(Inner {
            parser: vt100::Parser::new_with_callbacks(
                nz(rows),
                nz(cols),
                SCROLLBACK,
                Replies::default(),
            ),
            cols,
            rows,
            last_output: None,
            last_poke: Instant::now(),
            exit: None,
        }));
        let (output, _) = broadcast::channel(1024);
        let (input, input_rx) = std_mpsc::sync_channel::<Vec<u8>>(256);

        std::thread::spawn(move || {
            for chunk in input_rx {
                if writer
                    .write_all(&chunk)
                    .and_then(|_| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });

        let s = Arc::new(Session {
            sid: o.sid,
            agent: o.agent,
            project: o.project.to_path_buf(),
            cwd: o.cwd.to_path_buf(),
            isolated: o.isolated,
            started_at: chrono::Utc::now().timestamp(),
            pid: child.process_id(),
            inner: inner.clone(),
            master: Mutex::new(pair.master),
            input: input.clone(),
            output: output.clone(),
        });

        let sid = o.sid;
        std::thread::spawn(move || {
            let mut buf = [0u8; 16384];
            loop {
                let n = match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                // Broadcast under the same lock as parsing, so the snapshot and the stream never diverge.
                let mut g = inner.lock().unwrap();
                g.parser.process(&buf[..n]);
                let now = Instant::now();
                if now.duration_since(g.last_poke) > ECHO_WINDOW {
                    g.last_output = Some(now);
                }
                let reply = std::mem::take(&mut g.parser.callbacks_mut().out);
                let _ = output.send(Arc::new(encode_frame(sid, FRAME_DATA, &buf[..n])));
                drop(g);
                if !reply.is_empty() {
                    let _ = input.try_send(reply);
                }
            }
            let code = child.wait().map(|s| s.exit_code()).unwrap_or(1);
            inner.lock().unwrap().exit = Some(code);
        });
        Ok(s)
    }

    /// Screen snapshot with history and a subscription to what follows, with no gap in between.
    #[allow(clippy::type_complexity)]
    pub fn attach(&self) -> (Vec<u8>, Vec<u8>, broadcast::Receiver<Arc<Vec<u8>>>) {
        let mut g = self.inner.lock().unwrap();
        let rx = self.output.subscribe();
        let (rows, cols) = (g.rows as usize, g.cols);
        let screen = g.parser.screen_mut();
        let mut out = String::from("\x1bc");
        if !screen.alternate_screen() {
            let total = screen.scrollback_len();
            let mut left = total;
            while left > 0 {
                screen.set_scrollback(left);
                let take = left.min(rows);
                for line in screen.rows_formatted(0, cols).take(take) {
                    out.push_str(&line);
                    out.push_str("\x1b[m\r\n");
                }
                left -= take;
            }
            screen.set_scrollback(0);
            if total > 0 {
                out.push_str(&"\r\n".repeat(rows.saturating_sub(1)));
            }
        } else {
            out.push_str("\x1b[?1049h");
        }
        out.push_str(&screen.state_formatted());
        (
            size_frame(self.sid, cols, rows as u16),
            encode_frame(self.sid, FRAME_SNAPSHOT, out.as_bytes()),
            rx,
        )
    }

    pub fn write(&self, data: Vec<u8>) -> Result<()> {
        {
            let mut g = self.inner.lock().unwrap();
            if g.exit.is_some() {
                anyhow::bail!(t!("the agent has already exited, restart it"));
            }
            g.last_poke = Instant::now();
        }
        self.input
            .try_send(data)
            .map_err(|_| anyhow::anyhow!(t!("the agent does not accept input, try later")))
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        let (cols, rows) = (cols.clamp(20, 500), rows.clamp(5, 300));
        {
            let mut g = self.inner.lock().unwrap();
            if (g.cols, g.rows) == (cols, rows) {
                return Ok(());
            }
            g.cols = cols;
            g.rows = rows;
            g.last_poke = Instant::now();
            g.parser.set_size(nz(rows), nz(cols));
            let _ = self.output.send(Arc::new(size_frame(self.sid, cols, rows)));
        }
        self.master.lock().unwrap().resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        Ok(())
    }

    pub fn size(&self) -> (u16, u16) {
        let g = self.inner.lock().unwrap();
        (g.cols, g.rows)
    }

    pub fn exited(&self) -> bool {
        self.inner.lock().unwrap().exit.is_some()
    }

    /// Asks the agent's process group to finish and kills it after three seconds.
    pub fn kill(self: &Arc<Self>) {
        let Some(pid) = self.pid.map(|p| p as i32) else {
            return;
        };
        if self.exited() {
            return;
        }
        // SAFETY: a plain kill(2); we created the group through setsid at start.
        unsafe { libc::kill(-pid, libc::SIGHUP) };
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            if !me.exited() {
                unsafe { libc::kill(-pid, libc::SIGKILL) };
            }
        });
    }

    pub fn info(&self) -> SessionInfo {
        let mut g = self.inner.lock().unwrap();
        let status = if g.exit.is_some() {
            Status::Exited
        } else {
            let busy = g.last_output.is_some_and(|t| t.elapsed() < WORKING_WINDOW);
            classify(&g.parser.screen().contents(), busy, &self.agent.waiting)
        };
        let title = g.parser.callbacks_mut().title.clone().unwrap_or_default();
        SessionInfo {
            sid: self.sid,
            agent: self.agent.id.clone(),
            title: clean_title(&title),
            project: self.project.to_string_lossy().into_owned(),
            cwd: self.cwd.to_string_lossy().into_owned(),
            branch: String::new(),
            isolated: self.isolated,
            status,
            exit_code: g.exit,
            cols: g.cols,
            rows: g.rows,
            started_at: self.started_at,
            changed: 0,
            added: 0,
            removed: 0,
        }
    }
}

/// Agents spin a loading icon in the title. It would change the state on every frame.
fn clean_title(t: &str) -> String {
    t.trim_start_matches(|c: char| !c.is_alphanumeric())
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect()
}

/// Decides what the agent is doing. A question is searched only at the bottom of the screen, to skip old text.
fn classify(screen: &str, busy: bool, extra: &[String]) -> Status {
    let lines: Vec<&str> = screen.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(16)..]
        .join("\n")
        .to_lowercase();
    let asks = COMMON_WAITING.iter().any(|p| tail.contains(p))
        || extra.iter().any(|p| tail.contains(&p.to_lowercase()))
        || tail.lines().any(|l| {
            let l = l.trim_start_matches([' ', '│', '┃', '|']);
            l.starts_with("❯ 1.") || l.starts_with("› 1.")
        });
    match (asks, busy) {
        (true, _) => Status::Waiting,
        (false, true) => Status::Working,
        (false, false) => Status::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> AgentDef {
        let mut a = crate::config::Config::default()
            .all_agents()
            .unwrap()
            .remove(0);
        a.command = "sh".into();
        a.args = vec!["-c".into(), script.into()];
        a
    }

    fn start(script: &str) -> Arc<Session> {
        Session::spawn(SpawnOpts {
            sid: 1,
            agent: sh(script),
            project: Path::new("/tmp"),
            cwd: Path::new("/tmp"),
            isolated: false,
            prompt: "",
            resume: false,
            size: (40, 6),
        })
        .unwrap()
    }

    fn wait_exit(s: &Session) {
        for _ in 0..200 {
            if s.exited() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the process did not exit");
    }

    #[test]
    fn status_from_screen() {
        assert_eq!(
            classify("Do you want to proceed?\n❯ 1. Yes", false, &[]),
            Status::Waiting
        );
        assert_eq!(classify("думаю", true, &[]), Status::Working);
        assert_eq!(classify("> ", false, &[]), Status::Idle);
        assert_eq!(
            classify("Жду вас", false, &["жду вас".into()]),
            Status::Waiting
        );
        let old = format!("Do you want to\n{}", "строка\n".repeat(30));
        assert_eq!(classify(&old, false, &[]), Status::Idle);
    }

    #[test]
    fn snapshot_keeps_scrollback() {
        let s = start("for i in $(seq 1 30); do echo line$i; done");
        wait_exit(&s);
        let (_, snap, _rx) = s.attach();
        let mut p = vt100::Parser::new(nz(6), nz(40), 1000);
        p.process(&snap[5..]);
        assert_eq!(
            p.screen().contents(),
            s.inner.lock().unwrap().parser.screen().contents()
        );
        p.screen_mut().set_scrollback(usize::MAX);
        assert!(p.screen().contents().starts_with("line1\nline2"));
    }

    #[test]
    fn answers_cursor_query_and_exit_code() {
        let s = start("stty raw -echo; printf 'ab\\033[6n'; dd bs=1 count=6 2>/dev/null | od -c | head -1; exit 3");
        wait_exit(&s);
        let text = s.inner.lock().unwrap().parser.screen().contents();
        assert!(text.contains("1   ;   3   R"), "{text}");
        assert_eq!(s.info().exit_code, Some(3));
        assert!(s.write(b"x".to_vec()).is_err());
    }
}
