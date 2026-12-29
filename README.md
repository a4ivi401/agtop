<div align="center">

# ◆ agtop

**Run and monitor all your AI coding agents on one screen, or from your phone.**

![Version](https://img.shields.io/badge/version-0.2.0-f0a868?style=flat-square)
![Rust](https://img.shields.io/badge/built_with-Rust-d97757?style=flat-square&logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/platform-macOS-7ab0f5?style=flat-square&logo=apple&logoColor=white)
![Interface](https://img.shields.io/badge/interface-terminal_%2B_phone-8ccf8a?style=flat-square)
![Wi-Fi](https://img.shields.io/badge/remote-Wi--Fi-c792ea?style=flat-square)
![Languages](https://img.shields.io/badge/languages-16-f2cc60?style=flat-square)
[![License: MIT](https://img.shields.io/badge/license-MIT-6fd6d0?style=flat-square)](LICENSE)

[Install](#install) · [Quick start](#quick-start) · [Phone](#phone) · [Limits](#limits) · [Configuration](#configuration)

<img src="docs/agents.png" alt="Three agents side by side: Claude is working, Codex needs an answer, Antigravity is idle" width="900">

</div>

agtop runs Claude, Antigravity, Codex, OpenCode, Gemini, Qwen, Cursor or any other command-line agent in live terminals. It shows who is working, who is waiting for you, what has changed and which branches will conflict.

## Features

- **Live terminals.** Agents keep running in the background after you close the screen.
- **Clear status.** Each agent is working, idle, exited or waiting for your answer. Press `g` to jump to the next one waiting.
- **Separate branches.** Start an agent in the shared folder, or give it a branch and project copy of its own.
- **Early conflict warnings.** agtop compares every pair of recent branches, uncommitted edits included, without touching your files.
- **Files and diffs.** Browse the project tree and view a file with or without changes. Code is highlighted and Markdown is formatted.
- **Selection and links.** Drag to select text; it is copied when you release the button. Cmd+click opens a link, even one broken over several lines.
- **Limits in one place.** See how much of each agent's limit is used and when it resets.
- **Phone access.** Scan a QR code to answer agents, read diffs and merge branches.

## Install

You need git 2.38 or newer. agtop is developed on macOS; Linux is untested.

With [Homebrew](https://brew.sh):

```bash
brew install a4ivi401/tap/agtop
```

Use the full name: Homebrew does not load formulas from third-party taps by a short name until you trust them. agtop is built on your computer, which takes about a minute.

From source, with [Rust](https://rustup.rs) installed, run in the project folder:

```bash
cargo install --path . --locked
```

After an update, run `agtop stop` and start agtop again. This stops all running agents; press `r` to continue a conversation.

## Quick start

```bash
cd my-project
agtop
```

| Key | Action |
|---|---|
| `n` | start a new agent |
| `Enter` | type to the selected agent |
| `Ctrl+Q` | return from the agent to agtop |
| `g` | go to the agent waiting for an answer |
| `1` `2` `3` `4` | agents, files, branches, limits |
| drag | select text and copy it; double-click takes a word, triple-click a line |
| `Cmd`+click | open a link (`Ctrl`+click on Linux) |
| `?` | show all keys |
| `q` | close the screen; agents keep working |

Hotkeys also work in Russian and Ukrainian keyboard layouts.

If your terminal keeps Cmd+click for itself, Option+click and Ctrl+click also open links. Over SSH, agtop copies the link instead, because the browser is on your side.

<details>
<summary><b>Commands</b></summary>

| Command | Action |
|---|---|
| `agtop [folder]` | open the interface |
| `agtop ls` | list running agents |
| `agtop limits` | show agent limits |
| `agtop web` | turn on phone access and show the QR code; `--off` turns it off |
| `agtop lang [code]` | show or change the interface language |
| `agtop stop` | stop the background process and all agents |

</details>

## Branches and conflicts

The branches screen explains each branch in plain words and lists what overlaps. Press `Enter` on a conflict to see the exact lines.

<table>
<tr>
<td width="50%"><img src="docs/branches.png" alt="Branch list with two branches in conflict"></td>
<td width="50%"><img src="docs/conflict.png" alt="The conflicting lines of both branches"></td>
</tr>
</table>

You can also commit, create branches and merge from here. A merge starts only if a trial run is clean and the target has no uncommitted changes. agtop never runs forced git operations.

In the files screen, `d` switches between the file and its changes, `u` shows changes within the whole file, and `b` compares with the base branch.

## Phone

<div align="center">
<img src="docs/phone-agents.png" alt="Agent list on a phone" width="260">
&nbsp;&nbsp;&nbsp;
<img src="docs/phone-terminal.png" alt="Answering an agent from a phone" width="260">
</div>

1. Connect the phone to the same Wi-Fi as the computer.
2. In agtop, press `w`, then `Enter`.
3. Scan the QR code.

> [!WARNING]
> The code gives full access to your agents, so do not share it. To replace the key, run `agtop stop` and delete `~/.agtop/token`.

The page is served only on the local network address, answers only devices from the same network and requires the key from the code. When the computer joins another network, the address changes, so scan the code again.

The connection is plain HTTP, so use it only in a Wi-Fi you trust. If the page does not open, check that the phone is not on a guest network, that a VPN on it is not blocking local addresses, and that the router does not isolate devices from each other.

To reach the agents from anywhere, turn on [Tailscale](https://tailscale.com) on both devices and set `network = "tailscale"` in the `[web]` section. The page is then served only on the Tailscale address.

## Limits

| Agent | Source |
|---|---|
| Claude | Anthropic server, using the login saved on this computer ¹ |
| Antigravity | `agy usage` command |
| Codex | ChatGPT server ¹, or the log of the last conversation |
| OpenCode | spending from the local database and the OpenRouter key limit |

¹ Unofficial address that may change. If a limit cannot be read, agtop shows an error instead of 0%.

Logins are read only when needed and sent only to their own provider. Set `limits_online = false` to turn server requests off.

## Languages

English, Español, Português, Français, Deutsch, Italiano, Polski, Українська, Русский, Türkçe, Bahasa Indonesia, Tiếng Việt, 简体中文, 繁體中文, 日本語, 한국어.

agtop follows your system language. Press `L` to change it, pick one on the phone page, or run `agtop lang de`.

## Configuration

Settings live in `~/.agtop/config.toml`. Every field is optional, and changes apply after `agtop stop`.

```toml
leave_key = "q"                              # Ctrl+Q returns from the agent
copy_to_worktree = [".env", ".env.local"]    # copied only if git ignores them
limits_interval = 300                        # seconds
limits_online = true

[web]
network = "wifi"                             # or "tailscale"
port = 7717

# Your own agent. With a built-in id, only the given fields change.
[[agents]]
id = "aider"
name = "Aider"
command = "aider"
prompt_args = ["--message", "{}"]
color = "#14b014"
waiting = ["(Y)es/(N)o"]                     # phrases that mean it needs an answer
```

## Development

```bash
cargo test
cargo clippy --all-targets
cargo fmt
```

Set `AGTOP_HOME` to a short temporary path to try changes without affecting your running agents. Translations are in `locales/`; a test checks that none are missing.

## License

[MIT](LICENSE)

## Credits

Built with [ratatui](https://ratatui.rs) and [xterm.js](https://xtermjs.org) (MIT, see `web/vendor/LICENSE-xterm`). Agent names and logos belong to their owners. The screenshots show a demo project with scripted agents and sample limits.
