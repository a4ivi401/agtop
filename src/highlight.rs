//! Code highlighting shared by the console and the phone.

use std::path::Path;
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme};
use syntect::parsing::{SyntaxReference, SyntaxSet};

/// Highlighting gets noticeably slow past this many lines, so plain text is shown instead.
const MAX_LINES: usize = 6000;
const MAX_LINE_LEN: usize = 2000;

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Debug)]
pub struct Token {
    pub text: String,
    pub color: Option<Rgb>,
    pub bold: bool,
    pub italic: bool,
}

fn syntaxes() -> &'static SyntaxSet {
    static S: OnceLock<SyntaxSet> = OnceLock::new();
    S.get_or_init(two_face::syntax::extra_newlines)
}

fn theme() -> &'static Theme {
    static T: OnceLock<Theme> = OnceLock::new();
    T.get_or_init(|| {
        two_face::theme::extra()
            .get(two_face::theme::EmbeddedThemeName::OneHalfDark)
            .clone()
    })
}

fn syntax_for(name: &str) -> &'static SyntaxReference {
    let set = syntaxes();
    let file = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    let ext = Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or(file);
    set.find_syntax_by_extension(file)
        .or_else(|| set.find_syntax_by_extension(ext))
        .or_else(|| set.find_syntax_by_token(name))
        .unwrap_or_else(|| set.find_syntax_plain_text())
}

/// Highlights lines. `name` is a file path or a language name from a Markdown block.
pub fn lines<'a>(text: impl Iterator<Item = &'a str>, name: &str) -> Vec<Vec<Token>> {
    let mut h = HighlightLines::new(syntax_for(name), theme());
    text.enumerate()
        .map(|(i, raw)| {
            let line = raw.trim_end_matches(['\n', '\r']).replace('\t', "    ");
            let plain = |text: String| {
                vec![Token {
                    text,
                    color: None,
                    bold: false,
                    italic: false,
                }]
            };
            if i >= MAX_LINES || line.len() > MAX_LINE_LEN {
                return plain(line);
            }
            match h.highlight_line(&format!("{line}\n"), syntaxes()) {
                Ok(parts) => parts
                    .into_iter()
                    .map(|(st, s)| Token {
                        text: s.trim_end_matches('\n').to_string(),
                        color: Some((st.foreground.r, st.foreground.g, st.foreground.b)),
                        bold: st.font_style.contains(FontStyle::BOLD),
                        italic: st.font_style.contains(FontStyle::ITALIC),
                    })
                    .filter(|t| !t.text.is_empty())
                    .collect(),
                Err(_) => plain(line),
            }
        })
        .collect()
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Ready HTML for the phone. All text is escaped.
pub fn html(text: &str, name: &str) -> String {
    let mut out = String::from("<pre class=\"code\">");
    for line in lines(text.lines(), name) {
        out.push_str("<span class=\"ln\">");
        for t in line {
            let body = escape(&t.text);
            match t.color {
                Some((r, g, b)) => out.push_str(&format!(
                    "<i style=\"color:#{r:02x}{g:02x}{b:02x}\">{body}</i>"
                )),
                None => out.push_str(&body),
            }
        }
        out.push_str("\n</span>");
    }
    out.push_str("</pre>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_common_languages() {
        for f in [
            "a.rs",
            "a.ts",
            "a.tsx",
            "Cargo.toml",
            "Dockerfile",
            "a.py",
            "a.go",
            "rust",
            "bash",
        ] {
            assert_ne!(syntax_for(f).name, "Plain Text", "{f}");
        }
        let l = lines("fn main() {}\n\tx".lines(), "a.rs");
        assert!(l[0].len() > 1);
        let joined: String = l[1].iter().map(|t| t.text.as_str()).collect();
        assert_eq!(joined, "    x");
    }

    #[test]
    fn html_is_escaped() {
        let h = html("<script>alert('1')</script>", "a.txt");
        assert!(!h.contains("<script"), "{h}");
    }
}
