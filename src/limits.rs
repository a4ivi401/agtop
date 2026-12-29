//! Agent limits. Tokens are read right before a request, go only to their own provider and are never stored.

use crate::config::{user_home, which, AgentDef};
use crate::proto::{AgentLimits, LimitWindow};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;

/// Which agents have a data source.
pub fn supported(agent: &str) -> bool {
    matches!(agent, "claude" | "agy" | "codex" | "opencode")
}

pub async fn collect(http: &reqwest::Client, agent: &AgentDef, online: bool) -> AgentLimits {
    let res = match agent.id.as_str() {
        "claude" if online => claude(http).await,
        "claude" => Err(anyhow!(later!(
            "{agent} needs a server request, it is turned off in config.toml",
            agent = "Claude"
        ))),
        "agy" if online => agy(&agent.command).await,
        "agy" => Err(anyhow!(later!(
            "{agent} needs a server request, it is turned off in config.toml",
            agent = "Antigravity"
        ))),
        "codex" => codex(http, online).await,
        "opencode" => opencode(http, online).await,
        _ => Err(anyhow!(later!("the source of limits is unknown"))),
    };
    let mut l = res.unwrap_or_else(|e| AgentLimits {
        error: Some(format!("{e:#}")),
        ..Default::default()
    });
    l.agent = agent.id.clone();
    l.updated_at = chrono::Utc::now().timestamp();
    l
}

/// The server rejected the login or the key.
#[derive(Debug)]
struct Denied;
impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&later!(
            "the login has expired. Open the agent, it will renew it by itself"
        ))
    }
}
impl std::error::Error for Denied {}

fn window_label(seconds: i64) -> String {
    match seconds {
        604_800 => later!("Week"),
        s if s >= 86_400 => later!("{n} d", n = s / 86_400),
        s if s >= 3600 => later!("{n} h", n = s / 3600),
        s => later!("{n} min", n = s / 60),
    }
}

fn iso(v: &Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(v.as_str()?)
        .ok()
        .map(|d| d.timestamp())
}

async fn get_json(req: reqwest::RequestBuilder) -> Result<Value> {
    // without_url: the error must not carry extra request details.
    let r = req
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| {
            anyhow!(later!(
                "no answer from the server: {error}",
                error = e.without_url()
            ))
        })?;
    match r.status().as_u16() {
        200 => Ok(r.json().await.map_err(|e| {
            anyhow!(later!(
                "could not parse the reply: {error}",
                error = e.without_url()
            ))
        })?),
        401 | 403 => Err(Denied.into()),
        429 => bail!(later!("the server asks to wait, will retry later")),
        c => bail!(later!("the server answered with code {code}", code = c)),
    }
}

async fn run(cmd: &str, args: &[&str]) -> Result<Vec<u8>> {
    let out = tokio::time::timeout(
        Duration::from_secs(45),
        tokio::process::Command::new(cmd)
            .args(args)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| anyhow!(later!("{command} did not answer in time", command = cmd)))??;
    if !out.status.success() {
        bail!(later!("{command} failed", command = cmd));
    }
    Ok(out.stdout)
}

// ---------- Claude ----------

async fn claude(http: &reqwest::Client) -> Result<AgentLimits> {
    let file = user_home().join(".claude/.credentials.json");
    let raw = match std::fs::read(&file) {
        Ok(b) => b,
        Err(_) if cfg!(target_os = "macos") => run(
            "/usr/bin/security",
            &[
                "find-generic-password",
                "-s",
                "Claude Code-credentials",
                "-w",
            ],
        )
        .await
        .context(later!("login not found. Sign in to Claude"))?,
        Err(_) => bail!(later!("login not found. Sign in to Claude")),
    };
    let creds: Value = serde_json::from_slice(&raw).context(later!("could not read the login"))?;
    let o = &creds["claudeAiOauth"];
    let token = o["accessToken"]
        .as_str()
        .context(later!("subscription login not found"))?;
    let v = get_json(
        http.get("https://api.anthropic.com/api/oauth/usage")
            .bearer_auth(token)
            .header("anthropic-beta", "oauth-2025-04-20"),
    )
    .await?;
    parse_claude(&v, o["subscriptionType"].as_str().unwrap_or(""))
}

fn parse_claude(v: &Value, plan: &str) -> Result<AgentLimits> {
    let windows: Vec<LimitWindow> = [
        ("five_hour", window_label(5 * 3600)),
        ("seven_day", later!("Week")),
        ("seven_day_opus", format!("{}, Opus", later!("Week"))),
        ("seven_day_sonnet", format!("{}, Sonnet", later!("Week"))),
    ]
    .iter()
    .filter_map(|(key, label)| {
        let w = &v[*key];
        let used = w["utilization_precise"]
            .as_f64()
            .or(w["utilization"].as_f64())?;
        Some(LimitWindow {
            label: label.to_string(),
            used: used as f32,
            resets_at: iso(&w["resets_at"]),
        })
    })
    .collect();
    if windows.is_empty() {
        bail!(later!("the server sent limits in an unfamiliar format"));
    }
    Ok(AgentLimits {
        plan: plan.into(),
        windows,
        ..Default::default()
    })
}

// ---------- Antigravity ----------

async fn agy(cmd: &str) -> Result<AgentLimits> {
    let out = run(cmd, &["usage", "--json"]).await?;
    parse_agy(
        &serde_json::from_slice(&out)
            .context(later!("could not parse the reply: {error}", error = "agy"))?,
    )
}

fn parse_agy(v: &Value) -> Result<AgentLimits> {
    let groups = v["command"]["data"]["groups"].as_array().context(later!(
        "agy sent no limits. Check that you are signed in to Antigravity"
    ))?;
    let mut windows = vec![];
    for g in groups {
        let name = g["name"].as_str().unwrap_or("");
        let short = if name.starts_with("Gemini") {
            "Gemini"
        } else {
            "Claude + GPT"
        };
        for b in g["buckets"].as_array().into_iter().flatten() {
            let Some(left) = b["remaining_fraction"].as_f64() else {
                continue;
            };
            let span = match b["window"].as_str() {
                Some("5h") => window_label(5 * 3600),
                Some("weekly") => window_label(604_800),
                Some(w) => w.into(),
                None => String::new(),
            };
            let limit = LimitWindow {
                label: format!("{short}, {span}"),
                used: ((1.0 - left) * 100.0) as f32,
                resets_at: iso(&b["reset_time"]),
            };
            windows.push((b["window"] != "5h", limit));
        }
    }
    if windows.is_empty() {
        bail!(later!("the server sent limits in an unfamiliar format"));
    }
    // Short windows first: they run out sooner.
    windows.sort_by_key(|w| w.0);
    Ok(AgentLimits {
        windows: windows.into_iter().map(|w| w.1).collect(),
        ..Default::default()
    })
}

// ---------- Codex ----------

async fn codex(http: &reqwest::Client, online: bool) -> Result<AgentLimits> {
    let dir = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home().join(".codex"));
    let auth: Value = std::fs::read(dir.join("auth.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut online_err = None;
    if let (true, Some(token)) = (online, auth["tokens"]["access_token"].as_str()) {
        let mut req = http
            .get("https://chatgpt.com/backend-api/wham/usage")
            .bearer_auth(token);
        if let Some(acc) = auth["tokens"]["account_id"].as_str() {
            req = req.header("ChatGPT-Account-Id", acc);
        }
        match get_json(req).await.and_then(|v| parse_codex_online(&v)) {
            Ok(l) => return Ok(l),
            Err(e) => online_err = Some(e),
        }
    }
    let sessions = dir.join("sessions");
    match tokio::task::spawn_blocking(move || codex_local(sessions)).await? {
        Some(l) => Ok(l),
        None => Err(online_err.unwrap_or_else(|| {
            anyhow!(
                later!("no data yet. It will appear after the first request in Codex with a ChatGPT subscription")
            )
        })),
    }
}

fn parse_codex_online(v: &Value) -> Result<AgentLimits> {
    let r = &v["rate_limit"];
    let windows: Vec<_> = ["primary_window", "secondary_window"]
        .iter()
        .filter_map(|k| {
            Some(LimitWindow {
                label: window_label(r[*k]["limit_window_seconds"].as_i64()?),
                used: r[*k]["used_percent"].as_f64()? as f32,
                resets_at: r[*k]["reset_at"].as_i64(),
            })
        })
        .collect();
    if windows.is_empty() {
        bail!(later!("the server sent limits in an unfamiliar format"));
    }
    Ok(AgentLimits {
        plan: v["plan_type"].as_str().unwrap_or("").into(),
        windows,
        ..Default::default()
    })
}

/// Codex writes limits to the conversation log after every reply.
fn codex_local(dir: PathBuf) -> Option<AgentLimits> {
    let mut files = vec![];
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(_) if e.path().extension().is_some_and(|x| x == "jsonl") => {
                    let time = e.metadata().and_then(|m| m.modified()).ok()?;
                    files.push((time, e.path()));
                }
                _ => {}
            }
        }
    }
    files.sort();
    files
        .iter()
        .rev()
        .take(10)
        .find_map(|(_, p)| parse_codex_log(&std::fs::read_to_string(p).ok()?))
}

fn parse_codex_log(text: &str) -> Option<AgentLimits> {
    let now = chrono::Utc::now().timestamp();
    text.lines()
        .rev()
        .filter(|l| l.contains("\"rate_limits\""))
        .find_map(|l| {
            let v: Value = serde_json::from_str(l).ok()?;
            let r = &v["payload"]["rate_limits"];
            let windows: Vec<_> = ["primary", "secondary"]
                .iter()
                .filter_map(|k| {
                    let resets_at = r[*k]["resets_at"].as_i64();
                    let past = resets_at.is_some_and(|t| t < now);
                    Some(LimitWindow {
                        label: window_label(r[*k]["window_minutes"].as_i64()? * 60),
                        // The window has already reset, the old percentage no longer applies.
                        used: if past {
                            0.0
                        } else {
                            r[*k]["used_percent"].as_f64()? as f32
                        },
                        resets_at: resets_at.filter(|_| !past),
                    })
                })
                .collect();
            (!windows.is_empty()).then(|| AgentLimits {
                plan: r["plan_type"].as_str().unwrap_or("").into(),
                windows,
                notes: vec![later!("from the log of the last conversation")],
                ..Default::default()
            })
        })
}

// ---------- OpenCode ----------

async fn opencode(http: &reqwest::Client, online: bool) -> Result<AgentLimits> {
    let dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home().join(".local/share"))
        .join("opencode");
    let db = dir.join("opencode.db");
    let notes = tokio::task::spawn_blocking(move || opencode_usage(db)).await?;
    let mut out = AgentLimits::default();
    match notes {
        Ok(n) => out.notes = n,
        Err(e) => out
            .notes
            .push(later!("could not read the spending: {error}", error = e)),
    }
    let auth: Value = std::fs::read(dir.join("auth.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if let (true, Some(key)) = (online, auth["openrouter"]["key"].as_str()) {
        match get_json(
            http.get("https://openrouter.ai/api/v1/key")
                .bearer_auth(key),
        )
        .await
        {
            Ok(v) => {
                let d = &v["data"];
                match (d["limit"].as_f64(), d["limit_remaining"].as_f64()) {
                    (Some(l), Some(left)) if l > 0.0 => out.windows.push(LimitWindow {
                        label: "OpenRouter".into(),
                        used: ((l - left) / l * 100.0).clamp(0.0, 100.0) as f32,
                        resets_at: None,
                    }),
                    _ => out.notes.push(later!(
                        "OpenRouter: {cost} spent, no limit set",
                        cost = format!("${:.2}", d["usage"].as_f64().unwrap_or(0.0))
                    )),
                }
            }
            Err(e) if e.is::<Denied>() => out.notes.push(later!(
                "OpenRouter: the key was rejected, check it in OpenCode"
            )),
            Err(e) => out.notes.push(format!("OpenRouter: {e}")),
        }
    }
    Ok(out)
}

fn opencode_usage(db: PathBuf) -> Result<Vec<String>> {
    use rusqlite::{Connection, OpenFlags};
    if !db.exists() {
        bail!(later!("OpenCode has not been started yet"));
    }
    let c = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(Duration::from_secs(2))?;
    let v2: bool = c.query_row(
        "select count(*) from sqlite_master where type='table' and name='session_message'",
        [],
        |r| r.get::<_, i64>(0).map(|n| n > 0),
    )?;
    let from = if v2 {
        "session_message where type='assistant'"
    } else {
        "message where json_extract(data,'$.role')='assistant'"
    };
    let sql = format!(
        "select coalesce(sum(json_extract(data,'$.cost')),0.0)+0.0,
                coalesce(sum(coalesce(json_extract(data,'$.tokens.input'),0)
                           + coalesce(json_extract(data,'$.tokens.output'),0)),0)
         from {from} and time_created >= ?1"
    );
    let midnight = chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|d| d.and_local_timezone(chrono::Local).earliest())
        .map(|d| d.timestamp_millis())
        .unwrap_or(0);
    let week = chrono::Utc::now().timestamp_millis() - 7 * 86_400_000;
    [(later!("Today"), midnight), (later!("7 days"), week)]
        .iter()
        .map(|(label, since)| {
            let (cost, tokens) = c.query_row(&sql, [since], |r| {
                Ok((r.get::<_, f64>(0)?, r.get::<_, i64>(1)?))
            })?;
            Ok(later!(
                "{period}: {cost}, {count} tokens",
                period = label,
                cost = format!("${cost:.2}"),
                count = human(tokens)
            ))
        })
        .collect()
}

pub fn human(n: i64) -> String {
    match n {
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 1_000 => format!("{:.1}K", n as f64 / 1e3),
        n => n.to_string(),
    }
}

pub fn available(agent: &AgentDef) -> bool {
    supported(&agent.id) && which(&agent.command).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_answer() {
        let v = json!({"five_hour":{"utilization":33.0,"utilization_precise":32.6,"resets_at":"2026-12-29T00:40:00+00:00"},
                       "seven_day":{"utilization":3.0,"resets_at":null},"seven_day_opus":null});
        let l = parse_claude(&v, "max").unwrap();
        assert_eq!(l.windows.len(), 2);
        assert_eq!(l.windows[0].used, 32.6);
        assert!(l.windows[0].resets_at.is_some());
        // An unfamiliar reply must become an error, not a zero.
        assert!(parse_claude(&json!({}), "").is_err());
    }

    #[test]
    fn agy_answer() {
        let v = json!({"command":{"data":{"groups":[{"name":"Gemini Models","buckets":[
            {"window":"weekly","remaining_fraction":0.75,"reset_time":"2027-01-04T16:46:07Z"},
            {"window":"5h","remaining_fraction":1}]}]}}});
        let l = parse_agy(&v).unwrap();
        assert_eq!(crate::i18n::ready(&l.windows[0].label), "Gemini, 5 h");
        assert_eq!(l.windows[1].used, 25.0);
        assert!(parse_agy(&json!({})).is_err());
    }

    #[test]
    fn codex_answers() {
        let v = json!({"plan_type":"plus","rate_limit":{"primary_window":{"used_percent":12,"limit_window_seconds":18000,"reset_at":1}}});
        let l = parse_codex_online(&v).unwrap();
        assert_eq!(crate::i18n::ready(&l.windows[0].label), "5 h");
        let log = r#"{"payload":{"rate_limits":{"primary":{"used_percent":40.0,"window_minutes":300,"resets_at":99999999999},"secondary":{"used_percent":80.0,"window_minutes":10080,"resets_at":5}}}}
{"payload":{"rate_limits":null}}"#;
        let l = parse_codex_log(log).unwrap();
        assert_eq!((l.windows[0].used, l.windows[1].used), (40.0, 0.0));
        assert_eq!(crate::i18n::ready(&l.windows[1].label), "Week");
        assert!(parse_codex_log("{}").is_none());
    }
}
