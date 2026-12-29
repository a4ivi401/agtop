//! Client commands and the state the background process broadcasts to them.

use crate::config::AgentDef;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    #[serde(flatten)]
    pub cmd: Cmd,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Cmd {
    Spawn {
        agent: String,
        root: String,
        /// A separate project copy with its own branch.
        #[serde(default)]
        isolate: bool,
        #[serde(default)]
        branch: String,
        #[serde(default)]
        prompt: String,
    },
    Kill {
        sid: u32,
    },
    Remove {
        sid: u32,
    },
    Restart {
        sid: u32,
    },
    Attach {
        sid: u32,
    },
    Detach {
        sid: u32,
    },
    Input {
        sid: u32,
        data: String,
    },
    Resize {
        sid: u32,
        cols: u16,
        rows: u16,
    },

    AddProject {
        path: String,
    },
    RemoveProject {
        path: String,
    },

    Tree {
        root: String,
    },
    File {
        root: String,
        path: String,
    },
    /// Ready HTML of a file for the phone.
    FileHtml {
        root: String,
        path: String,
    },
    Diff {
        root: String,
        path: String,
        /// Compare with the base branch instead of the last commit.
        #[serde(default)]
        base: bool,
        /// Show the whole file, not only the changed places.
        #[serde(default)]
        full: bool,
    },
    Graph {
        root: String,
    },
    Conflicts {
        root: String,
    },
    ConflictFile {
        root: String,
        a: String,
        b: String,
        path: String,
    },
    Commit {
        root: String,
        message: String,
    },
    Merge {
        root: String,
        source: String,
    },
    CreateBranch {
        root: String,
        name: String,
    },
    RemoveWorktree {
        root: String,
        path: String,
    },

    RefreshLimits,
    /// Interface language, one for every client.
    SetLang {
        code: String,
    },
    Web {
        on: bool,
    },
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Working,
    Waiting,
    Idle,
    Exited,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub sid: u32,
    pub agent: String,
    pub title: String,
    /// The project the agent belongs to.
    pub project: String,
    /// The folder it works in: the project itself or its copy.
    pub cwd: String,
    pub branch: String,
    pub isolated: bool,
    pub status: Status,
    pub exit_code: Option<u32>,
    pub cols: u16,
    pub rows: u16,
    pub started_at: i64,
    pub changed: usize,
    pub added: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub path: String,
    pub name: String,
    pub is_git: bool,
    pub branch: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LimitWindow {
    pub label: String,
    /// Used, percent.
    pub used: f32,
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentLimits {
    pub agent: String,
    pub plan: String,
    pub windows: Vec<LimitWindow>,
    /// Spending, when there are no percentages: money, tokens.
    pub notes: Vec<String>,
    pub error: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WebInfo {
    pub enabled: bool,
    /// Address without the key. Only a local client adds the key.
    pub url: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub version: String,
    pub sessions: Vec<SessionInfo>,
    pub projects: Vec<ProjectInfo>,
    pub agents: Vec<AgentDef>,
    pub limits: Vec<AgentLimits>,
    pub web: WebInfo,
    #[serde(default)]
    pub lang: String,
}

/// A text message from the background process.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ServerMsg {
    State { ev: StateTag, state: Box<State> },
    Ok { id: u64, ok: Value },
    Err { id: u64, err: String },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateTag {
    State,
}

pub const FRAME_DATA: u8 = 0;
pub const FRAME_SNAPSHOT: u8 = 1;
/// New screen size: `u16 LE` columns, `u16 LE` rows. Travels in the same stream so it stays in step with the output.
pub const FRAME_SIZE: u8 = 2;

pub fn size_frame(sid: u32, cols: u16, rows: u16) -> Vec<u8> {
    let mut b = cols.to_le_bytes().to_vec();
    b.extend_from_slice(&rows.to_le_bytes());
    encode_frame(sid, FRAME_SIZE, &b)
}

/// Terminal output frame: agent number, kind, bytes.
pub fn encode_frame(sid: u32, kind: u8, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(data.len() + 5);
    v.extend_from_slice(&sid.to_le_bytes());
    v.push(kind);
    v.extend_from_slice(data);
    v
}

pub fn decode_frame(b: &[u8]) -> Option<(u32, u8, &[u8])> {
    let sid = u32::from_le_bytes(b.get(..4)?.try_into().ok()?);
    Some((sid, *b.get(4)?, &b[5..]))
}

// ---------- git replies ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeEntry {
    pub path: String,
    /// Change letter as in `git status`: M, A, D, R, ?, U. Empty if the file is untouched.
    pub mark: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileText {
    pub text: String,
    pub binary: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphRow {
    /// Graph characters and the lane colour number.
    pub cells: Vec<(char, u8)>,
    pub commit: Option<Commit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Commit {
    pub hash: String,
    pub refs: Vec<String>,
    pub author: String,
    pub time: i64,
    pub subject: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchInfo {
    pub name: String,
    /// The folder where the branch is open now.
    pub path: Option<String>,
    pub is_base: bool,
    pub ahead: usize,
    pub behind: usize,
    /// Uncommitted files.
    pub dirty: usize,
    /// All files that differ from the base branch, uncommitted ones included.
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchPair {
    pub a: String,
    pub b: String,
    /// Files that will not merge by themselves.
    pub conflicts: Vec<String>,
    /// Files changed in both branches that merge cleanly.
    pub shared: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictReport {
    pub base: String,
    pub branches: Vec<BranchInfo>,
    pub pairs: Vec<BranchPair>,
    /// Branches left out of the check because of the number limit.
    pub skipped: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_and_requests() {
        let f = encode_frame(7, FRAME_SNAPSHOT, b"hi");
        assert_eq!(decode_frame(&f), Some((7, FRAME_SNAPSHOT, &b"hi"[..])));
        assert_eq!(decode_frame(b"abc"), None);
        let r: Request = serde_json::from_str(r#"{"id":1,"cmd":"kill","sid":3}"#).unwrap();
        assert!(matches!(r.cmd, Cmd::Kill { sid: 3 }));
        let e: ServerMsg = serde_json::from_str(r#"{"id":1,"err":"x"}"#).unwrap();
        assert!(matches!(e, ServerMsg::Err { .. }));
    }
}
