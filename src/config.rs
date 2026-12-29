//! Program folder, user settings and the list of known agents.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Folder with all the state: `~/.agtop` or `AGTOP_HOME`.
pub fn home() -> PathBuf {
    match std::env::var_os("AGTOP_HOME") {
        Some(p) => PathBuf::from(p),
        None => user_home().join(".agtop"),
    }
}

pub fn user_home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn socket_path() -> PathBuf {
    home().join("agtop.sock")
}

/// Creates the program folder, closed to other users.
pub fn ensure_home() -> Result<PathBuf> {
    let dir = home();
    fs::create_dir_all(&dir)
        .with_context(|| t!("could not create {path}", path = dir.display()))?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

/// Writes a file with mode 0600 through a rename, so a partial file is never left behind.
pub fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Agent description: how to start it and how to tell that it is waiting for an answer.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AgentDef {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Arguments that continue the previous conversation.
    #[serde(default)]
    pub resume_args: Vec<String>,
    /// How to pass the initial task, `{}` is replaced with the text.
    #[serde(default = "default_prompt_args")]
    pub prompt_args: Vec<String>,
    #[serde(default = "default_icon")]
    pub icon: String,
    /// Brand colour, `#rrggbb`.
    #[serde(default = "default_color")]
    pub color: String,
    /// On-screen phrases that show the agent is waiting for a decision.
    #[serde(default)]
    pub waiting: Vec<String>,
    #[serde(default)]
    pub installed: bool,
}

fn default_prompt_args() -> Vec<String> {
    vec!["{}".into()]
}
fn default_icon() -> String {
    "●".into()
}
fn default_color() -> String {
    "#9aa5b1".into()
}

/// Phrases shared by most agents.
pub const COMMON_WAITING: &[&str] = &[
    "do you want to",
    "would you like to",
    "do you trust",
    "waiting for your",
    "allow once",
    "permission required",
    "requires approval",
    "press enter to continue",
    "enter to confirm",
    "enter to select",
    "(y/n)",
    "[y/n]",
];

fn builtin_agents() -> Vec<AgentDef> {
    let def = |id: &str, name: &str, icon: &str, color: &str, resume: &[&str], prompt: &[&str]| {
        AgentDef {
            id: id.into(),
            name: name.into(),
            command: id.into(),
            args: vec![],
            resume_args: resume.iter().map(|s| s.to_string()).collect(),
            prompt_args: prompt.iter().map(|s| s.to_string()).collect(),
            icon: icon.into(),
            color: color.into(),
            waiting: vec![],
            installed: false,
        }
    };
    let mut cursor = def("cursor", "Cursor", "◧", "#c8c8c8", &["resume"], &["{}"]);
    cursor.command = "cursor-agent".into();
    vec![
        def("claude", "Claude", "✻", "#d97757", &["--continue"], &["{}"]),
        def(
            "agy",
            "Antigravity",
            "▲",
            "#4c8df6",
            &["--continue"],
            &["-i", "{}"],
        ),
        def(
            "codex",
            "Codex",
            "❂",
            "#8b8bff",
            &["resume", "--last"],
            &["{}"],
        ),
        def(
            "opencode",
            "OpenCode",
            "▣",
            "#e8e4e0",
            &["--continue"],
            &["--prompt", "{}"],
        ),
        def(
            "gemini",
            "Gemini",
            "✦",
            "#8e75f0",
            &["--resume"],
            &["-i", "{}"],
        ),
        def(
            "qwen",
            "Qwen",
            "◈",
            "#7a6cf5",
            &["--continue"],
            &["-i", "{}"],
        ),
        cursor,
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebNetwork {
    /// The local network of this computer, usually the home Wi-Fi.
    Wifi,
    Tailscale,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WebConfig {
    /// Which network the phone comes from.
    pub network: WebNetwork,
    /// Address to use instead of the detected one. Needed for debugging.
    pub bind: Option<String>,
    pub port: u16,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            network: WebNetwork::Wifi,
            bind: None,
            port: 7717,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Key that leaves the agent terminal and returns to agtop.
    pub leave_key: char,
    /// Files copied into a separate project copy even though git does not have them.
    pub copy_to_worktree: Vec<String>,
    /// Seconds between limit requests.
    pub limits_interval: u64,
    /// Ask the providers' servers for limits.
    pub limits_online: bool,
    pub web: WebConfig,
    /// Custom agents. An entry with a built-in id changes only the given fields.
    pub agents: Vec<toml::Table>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            leave_key: 'q',
            copy_to_worktree: vec![".env".into(), ".env.local".into()],
            limits_interval: 300,
            limits_online: true,
            web: WebConfig::default(),
            agents: vec![],
        }
    }
}

impl Config {
    pub fn load() -> Result<Self> {
        let path = home().join("config.toml");
        match fs::read_to_string(&path) {
            Ok(text) => {
                toml::from_str(&text).with_context(|| t!("error in {path}", path = path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| t!("could not read {path}", path = path.display())),
        }
    }

    /// Built-in agents plus the ones described by the user.
    pub fn all_agents(&self) -> Result<Vec<AgentDef>> {
        let mut list = builtin_agents();
        for t in &self.agents {
            let id = t
                .get("id")
                .and_then(|v| v.as_str())
                .context(t!("an agent in config.toml has no id"))?;
            let at = list.iter().position(|b| b.id == id);
            let mut full = match at {
                Some(i) => toml::Table::try_from(&list[i])?,
                None => toml::Table::new(),
            };
            full.extend(t.clone());
            let def = full.try_into::<AgentDef>().with_context(|| {
                t!(
                    "error in the description of agent {id} in config.toml",
                    id = id
                )
            })?;
            match at {
                Some(i) => list[i] = def,
                None => list.push(def),
            }
        }
        for a in &mut list {
            a.installed = which(&a.command).is_some();
        }
        Ok(list)
    }
}

/// Looks for an executable in PATH.
pub fn which(cmd: &str) -> Option<PathBuf> {
    let runnable = |p: &Path| {
        fs::metadata(p)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    };
    if cmd.contains('/') {
        let p = PathBuf::from(cmd);
        return runnable(&p).then_some(p);
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(cmd))
        .find(|p| runnable(p))
}

/// Access key for the phone. Created once.
pub fn web_token() -> Result<String> {
    let path = home().join("token");
    if let Ok(t) = fs::read_to_string(&path) {
        if t.trim().len() >= 32 {
            return Ok(t.trim().to_string());
        }
    }
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw)
        .map_err(|e| anyhow::anyhow!(t!("no random numbers: {error}", error = e)))?;
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    write_private(&path, token.as_bytes())?;
    Ok(token)
}

/// What survives a restart of the background process.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub projects: Vec<PathBuf>,
    pub web_enabled: bool,
    /// Interface language code. Without it the system language is used.
    pub lang: Option<String>,
}

impl Saved {
    pub fn load() -> Self {
        fs::read(home().join("state.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> Result<()> {
        write_private(
            &home().join("state.json"),
            &serde_json::to_vec_pretty(self)?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_agent_extends_builtin() {
        let cfg: Config = toml::from_str(
            "[[agents]]\nid='claude'\ncommand='sh'\n[[agents]]\nid='x'\nname='X'\ncommand='no-such'\n",
        )
        .unwrap();
        let all = cfg.all_agents().unwrap();
        assert_eq!(all.iter().filter(|a| a.id == "claude").count(), 1);
        let c = all.iter().find(|a| a.id == "claude").unwrap();
        assert_eq!((c.name.as_str(), c.resume_args.len()), ("Claude", 1));
        assert!(c.installed);
        assert!(!all.iter().find(|a| a.id == "x").unwrap().installed);
        let bad: Config = toml::from_str("[[agents]]\nid='y'\n").unwrap();
        assert!(bad.all_agents().is_err());
    }
}
