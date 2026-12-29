//! Connects to the background process and starts it when it is not running.

use crate::config::{ensure_home, socket_path};
use crate::proto::*;
use anyhow::{bail, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;
use tokio::net::UnixStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

pub enum Incoming {
    Msg(ServerMsg),
    Frame(Vec<u8>),
}

pub struct Client {
    ws: WebSocketStream<UnixStream>,
    next: u64,
}

impl Client {
    /// Connects to a process that is already running.
    pub async fn connect() -> Result<Self> {
        let s = UnixStream::connect(socket_path()).await?;
        let (ws, _) = tokio_tungstenite::client_async("ws://localhost/ws", s).await?;
        Ok(Self { ws, next: 1 })
    }

    pub async fn connect_or_start() -> Result<Self> {
        if let Ok(c) = Self::connect().await {
            return Ok(c);
        }
        start_daemon()?;
        for _ in 0..200 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if let Ok(c) = Self::connect().await {
                return Ok(c);
            }
        }
        let log = crate::config::home().join("daemon.log");
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        bail!(t!(
            "the background process did not start. {log}",
            log = text.lines().last().unwrap_or(t!("The log is empty"))
        ))
    }

    pub async fn send(&mut self, cmd: Cmd) -> Result<u64> {
        let id = self.next;
        self.next += 1;
        let text = serde_json::to_string(&Request { id, cmd })?;
        self.ws.send(Message::Text(text.into())).await?;
        Ok(id)
    }

    /// The next message. Safe to cancel inside `select!`.
    pub async fn recv(&mut self) -> Result<Incoming> {
        loop {
            match self
                .ws
                .next()
                .await
                .context(t!("the background process has stopped"))??
            {
                Message::Text(t) => {
                    if let Ok(m) = serde_json::from_str(&t) {
                        return Ok(Incoming::Msg(m));
                    }
                }
                Message::Binary(b) => return Ok(Incoming::Frame(b.to_vec())),
                Message::Close(_) => bail!(t!("the background process has stopped")),
                _ => {}
            }
        }
    }

    /// Sends a command and waits for the reply to that very command.
    pub async fn call(&mut self, cmd: Cmd) -> Result<Value> {
        let want = self.send(cmd).await?;
        loop {
            match self.recv().await? {
                Incoming::Msg(ServerMsg::Ok { id, ok }) if id == want => return Ok(ok),
                Incoming::Msg(ServerMsg::Err { id, err }) if id == want => bail!(err),
                _ => {}
            }
        }
    }

    /// Waits for a state that satisfies the condition.
    pub async fn wait_state(
        &mut self,
        limit: Duration,
        f: impl Fn(&State) -> bool,
    ) -> Result<State> {
        let mut last = None;
        let _ = tokio::time::timeout(limit, async {
            loop {
                match self.recv().await {
                    Ok(Incoming::Msg(ServerMsg::State { state, .. })) => {
                        let done = f(&state);
                        last = Some(*state);
                        if done {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        })
        .await;
        last.context(t!("the background process sent no state"))
    }
}

fn start_daemon() -> Result<()> {
    let dir = ensure_home()?;
    let log = std::fs::File::create(dir.join("daemon.log"))?;
    let mut c = Command::new(std::env::current_exe()?);
    c.arg("daemon")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // SAFETY: setsid is safe between fork and exec; it detaches the process from the terminal.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    c.spawn()
        .context(t!("could not start the background process"))?;
    Ok(())
}
