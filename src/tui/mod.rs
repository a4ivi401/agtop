//! Console interface.

mod app;
mod keys;
mod logo;
mod select;
mod term;
pub mod theme;
mod view;
pub use view::qr;
mod viewer;

use crate::client::{Client, Incoming};
use crate::proto::Cmd;
use anyhow::Result;
use app::App;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    EventStream, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use crossterm::execute;
use futures_util::StreamExt;
use std::io::{stdout, Write};
use std::path::PathBuf;
use std::time::Duration;

/// Restores the terminal on any exit, panics included.
struct Guard {
    enhanced: bool,
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.enhanced {
            let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
        }
        let _ = execute!(stdout(), DisableMouseCapture, DisableBracketedPaste);
        ratatui::restore();
    }
}

pub async fn run(project: Option<PathBuf>, leave_key: char) -> Result<()> {
    let mut client = Client::connect_or_start().await?;
    let mut first = None;
    if let Some(p) = project {
        let v = client
            .call(Cmd::AddProject {
                path: p.to_string_lossy().into_owned(),
            })
            .await?;
        first = v["path"].as_str().map(String::from);
        // The state may have come before the reply; a new connection receives it again.
        client = Client::connect().await?;
    }

    let mut terminal = ratatui::init();
    let enhanced = crossterm::terminal::supports_keyboard_enhancement().unwrap_or(false);
    let _guard = Guard { enhanced };
    execute!(stdout(), EnableMouseCapture, EnableBracketedPaste)?;
    if enhanced {
        execute!(
            stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
    }

    let mut app = App::new(first, leave_key);
    let mut events = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_draw = std::time::Instant::now() - Duration::from_secs(1);
    loop {
        if app.dirty && last_draw.elapsed() >= Duration::from_millis(16) {
            terminal.draw(|f| view::draw(&mut app, f))?;
            app.dirty = false;
            last_draw = std::time::Instant::now();
            app.after_draw();
        }
        if std::mem::take(&mut app.bell) {
            stdout().write_all(b"\x07")?;
            stdout().flush()?;
        }
        if let Some(t) = app.copy.take() {
            select::copy(&t)?;
        }
        if let Some(u) = app.open.take() {
            if let Err(e) = select::open(&u) {
                app.say(t!("could not open the link: {error}", error = e), true);
                app.dirty = true;
            }
        }
        for (cmd, pending) in std::mem::take(&mut app.outbox) {
            let id = client.send(cmd).await?;
            app.pending.insert(id, pending);
        }
        if app.quit {
            return Ok(());
        }
        let wait = Duration::from_millis(16);
        tokio::select! {
            e = events.next() => match e {
                Some(e) => app.event(e?),
                None => return Ok(()),
            },
            m = client.recv() => match m? {
                Incoming::Msg(m) => app.message(m),
                Incoming::Frame(b) => app.frame(&b),
            },
            _ = tick.tick() => app.tick(),
            _ = tokio::time::sleep(wait), if app.dirty => {}
        }
    }
}
