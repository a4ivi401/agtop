//! agtop: run and monitor AI agents on one screen.

#[macro_use]
mod i18n;
mod client;
mod config;
mod daemon;
mod git;
mod highlight;
mod limits;
mod markdown;
mod proto;
mod session;
mod tui;
mod web;

use anyhow::{Context, Result};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use client::Client;
use proto::*;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "agtop", version)]
#[command(args_conflicts_with_subcommands = true, disable_help_subcommand = true)]
struct Cli {
    /// Project folder. Defaults to the current one if it is under git
    project: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// List running agents
    Ls,
    /// Limits of the installed agents
    Limits,
    /// Phone access over Tailscale: address and QR code
    Web {
        /// Turn access off
        #[arg(long)]
        off: bool,
    },
    /// Interface language: show the list or choose one
    Lang { code: Option<String> },
    /// Stop the background process and all agents
    Stop {
        /// Do not ask for confirmation
        #[arg(short, long)]
        yes: bool,
    },
    /// Background process (starts by itself)
    #[command(hide = true)]
    Daemon,
}

#[tokio::main]
async fn main() {
    i18n::init(config::Saved::load().lang.as_deref());
    let cli = Cli::from_arg_matches(&cli().get_matches()).unwrap_or_else(|e| e.exit());
    if let Err(e) = run(cli).await {
        eprintln!("agtop: {e:#}");
        std::process::exit(1);
    }
}

/// The command line with help in the current language.
fn cli() -> clap::Command {
    Cli::command()
        .about(t!("AI agents on one screen"))
        .mut_arg("project", |a| {
            a.help(t!(
                "Project folder. Defaults to the current one if it is under git"
            ))
        })
        .mut_subcommand("ls", |c| c.about(t!("List running agents")))
        .mut_subcommand("limits", |c| c.about(t!("Limits of the installed agents")))
        .mut_subcommand("web", |c| {
            c.about(t!("Phone access over Tailscale: address and QR code"))
                .mut_arg("off", |a| a.help(t!("Turn access off")))
        })
        .mut_subcommand("lang", |c| {
            c.about(t!("Interface language: show the list or choose one"))
        })
        .mut_subcommand("stop", |c| {
            c.about(t!("Stop the background process and all agents"))
                .mut_arg("yes", |a| a.help(t!("Do not ask for confirmation")))
        })
}

async fn run(cli: Cli) -> Result<()> {
    match cli.command {
        None => {
            anyhow::ensure!(
                std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
                t!("the interface needs a terminal. For scripts use agtop ls and agtop limits")
            );
            let cfg = config::Config::load()?;
            let project = match cli.project {
                Some(p) => Some(
                    p.canonicalize()
                        .with_context(|| t!("folder {path} not found", path = p.display()))?,
                ),
                None => std::env::current_dir().ok().and_then(|d| git::toplevel(&d)),
            };
            tui::run(project, cfg.leave_key).await
        }
        Some(Command::Daemon) => daemon::run().await,
        Some(Command::Ls) => ls().await,
        Some(Command::Limits) => show_limits().await,
        Some(Command::Web { off }) => phone(!off).await,
        Some(Command::Lang { code }) => lang(code).await,
        Some(Command::Stop { yes }) => stop(yes).await,
    }
}

async fn ls() -> Result<()> {
    let Ok(mut c) = Client::connect().await else {
        println!("{}", t!("agtop is not running"));
        return Ok(());
    };
    let s = c.wait_state(Duration::from_secs(3), |_| true).await?;
    if s.sessions.is_empty() {
        println!("{}", t!("No agents"));
    }
    for x in &s.sessions {
        let name = s
            .agents
            .iter()
            .find(|a| a.id == x.agent)
            .map_or(&x.agent, |a| &a.name);
        println!(
            "{:>3}  {:<12} {} {:<28} {}",
            x.sid,
            name,
            i18n::pad(tui::theme::status(x.status).1, 14),
            x.branch,
            x.cwd
        );
    }
    Ok(())
}

async fn show_limits() -> Result<()> {
    let mut c = Client::connect_or_start().await?;
    let want = |s: &State| {
        let need = s.agents.iter().filter(|a| limits::available(a)).count();
        s.limits.len() >= need
    };
    let s = c.wait_state(Duration::from_secs(60), want).await?;
    for l in &s.limits {
        let name = s
            .agents
            .iter()
            .find(|a| a.id == l.agent)
            .map_or(&l.agent, |a| &a.name);
        println!("{name} {}", l.plan);
        for w in &l.windows {
            let full = (w.used / 5.0).round().clamp(0.0, 20.0) as usize;
            let reset = w
                .resets_at
                .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                .map(|at| {
                    let at = at.with_timezone(&chrono::Local);
                    let at = at.format("%Y-%m-%d %H:%M");
                    format!("  {}", t!("resets {when}", when = at))
                })
                .unwrap_or_default();
            println!(
                "  {} {}{} {:>3.0}%{reset}",
                i18n::pad(&w.label, 24),
                "█".repeat(full),
                "░".repeat(20 - full),
                w.used
            );
        }
        for n in &l.notes {
            println!("  {n}");
        }
        if let Some(e) = &l.error {
            println!("  ! {e}");
        }
    }
    Ok(())
}

async fn phone(on: bool) -> Result<()> {
    let mut c = Client::connect_or_start().await?;
    c.call(Cmd::Web { on }).await?;
    if !on {
        println!("{}", t!("Phone access is off"));
        return Ok(());
    }
    let s = c
        .wait_state(Duration::from_secs(15), |s| {
            s.web.url.is_some() || s.web.error.is_some()
        })
        .await?;
    let Some(url) = s.web.url else {
        anyhow::bail!(
            "{}",
            s.web
                .error
                .unwrap_or_else(|| t!("no address received").into())
        );
    };
    let link = format!("{url}#{}", config::web_token()?);
    for row in tui::qr(&link) {
        println!("\x1b[30;107m{row}\x1b[m");
    }
    println!(
        "\n{link}\n\n{}",
        t!("The link gives full access to the agents, do not forward it.")
    );
    Ok(())
}

async fn lang(code: Option<String>) -> Result<()> {
    let Some(code) = code else {
        for l in i18n::LANGS {
            let mark = if l.code == i18n::code() { "●" } else { " " };
            println!("{mark} {:<6} {}", l.code, l.name);
        }
        return Ok(());
    };
    anyhow::ensure!(i18n::set(&code), t!("unknown language {code}", code = code));
    let code = i18n::code().to_string();
    match Client::connect().await {
        Ok(mut c) => {
            c.call(Cmd::SetLang { code }).await?;
        }
        Err(_) => {
            config::ensure_home()?;
            let mut s = config::Saved::load();
            s.lang = Some(code);
            s.save()?;
        }
    }
    println!("{}", i18n::LANGS[i18n::current()].name);
    Ok(())
}

async fn stop(yes: bool) -> Result<()> {
    let Ok(mut c) = Client::connect().await else {
        println!("{}", t!("agtop is not running"));
        return Ok(());
    };
    let s = c.wait_state(Duration::from_secs(3), |_| true).await?;
    let live = s
        .sessions
        .iter()
        .filter(|x| x.status != Status::Exited)
        .count();
    if live > 0 && !yes {
        anyhow::ensure!(
            std::io::stdin().is_terminal(),
            t!(
                "agents running: {n}. To stop without a question, add --yes",
                n = live
            )
        );
        println!("{} [y/N]", t!("Agents running: {n}. Stop them?", n = live));
        let mut a = String::new();
        std::io::stdin().read_line(&mut a)?;
        if !matches!(a.trim().to_lowercase().as_str(), "y" | "yes" | "д" | "да") {
            return Ok(());
        }
    }
    c.call(Cmd::Shutdown).await?;
    daemon::wait_stopped().await?;
    println!("{}", t!("Stopped"));
    Ok(())
}
