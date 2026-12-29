//! Interface languages. The English text is the key; `locales/<code>.json` maps it to a translation.
//!
//! A key with `|` holds plural forms. `{name}` parts are filled in by the `t!` macro.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

pub struct Lang {
    pub code: &'static str,
    /// The name in the language itself, so that anyone can find their own.
    pub name: &'static str,
    json: &'static str,
}

macro_rules! langs {
    ($($code:literal $name:literal),+ $(,)?) => {
        &[
            Lang { code: "en", name: "English", json: "{}" },
            $(Lang {
                code: $code,
                name: $name,
                json: include_str!(concat!("../locales/", $code, ".json")),
            }),+
        ]
    };
}

pub const LANGS: &[Lang] = langs![
    "es" "Español",
    "pt" "Português",
    "fr" "Français",
    "de" "Deutsch",
    "it" "Italiano",
    "pl" "Polski",
    "uk" "Українська",
    "ru" "Русский",
    "tr" "Türkçe",
    "id" "Bahasa Indonesia",
    "vi" "Tiếng Việt",
    "zh" "简体中文",
    "zh-TW" "繁體中文",
    "ja" "日本語",
    "ko" "한국어",
];

type Catalog = HashMap<String, String>;

fn catalog(lang: usize) -> &'static Catalog {
    static ALL: [OnceLock<Catalog>; LANGS.len()] = [const { OnceLock::new() }; LANGS.len()];
    ALL[lang].get_or_init(|| serde_json::from_str(LANGS[lang].json).unwrap_or_default())
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

// Tests run in parallel, so each one gets a language of its own.
#[cfg(test)]
thread_local!(static TEST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

pub fn current() -> usize {
    #[cfg(test)]
    return TEST.get();
    #[cfg(not(test))]
    CURRENT.load(Ordering::Relaxed)
}

pub fn code() -> &'static str {
    LANGS[current()].code
}

/// Switches the language of this process. Returns `false` for an unknown code.
pub fn set(code: &str) -> bool {
    let Some(i) = find(code) else { return false };
    #[cfg(test)]
    TEST.set(i);
    CURRENT.store(i, Ordering::Relaxed);
    true
}

fn find(code: &str) -> Option<usize> {
    LANGS.iter().position(|l| l.code.eq_ignore_ascii_case(code))
}

/// The user's choice, or the system language when there is none.
pub fn init(saved: Option<&str>) {
    if saved.is_some_and(set) {
        return;
    }
    let known = sys_locale::get_locales().find_map(|l| from_locale(&l));
    set(known.unwrap_or("en"));
}

/// `ru_RU.UTF-8`, `zh-Hant-HK` and the like to a code from the list.
fn from_locale(locale: &str) -> Option<&'static str> {
    let mut parts = locale.split(['-', '_', '.', '@']);
    let first = parts.next()?;
    let traditional = parts.any(|p| {
        ["hant", "tw", "hk", "mo"]
            .iter()
            .any(|x| p.eq_ignore_ascii_case(x))
    });
    let code = match first {
        "zh" if traditional => "zh-TW",
        c => c,
    };
    find(code).map(|i| LANGS[i].code)
}

pub fn tr(key: &'static str) -> &'static str {
    catalog(current()).get(key).map_or(key, String::as_str)
}

/// Fills `{name}` in one pass, so a value that itself contains braces stays as is.
pub fn fill(text: &str, args: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(a) = rest.find('{') {
        out.push_str(&rest[..a]);
        rest = &rest[a..];
        let hit = rest
            .find('}')
            .and_then(|b| Some((b, args.iter().find(|x| x.0 == &rest[1..b])?)));
        match hit {
            Some((b, (_, v))) => {
                out.push_str(v);
                rest = &rest[b + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// Text that is kept for a while: `later!` packs the key with its values, `ready` translates it
/// when shown, so a language change reaches messages that were made before it.
pub fn pack(key: &str, args: &[(&str, String)]) -> String {
    let mut out = format!("{OPEN}{key}");
    for (name, value) in args {
        out += &format!("{ARG}{name}{IS}{value}");
    }
    out.push(CLOSE);
    out
}

const OPEN: char = '\u{1}';
const ARG: char = '\u{2}';
const IS: char = '\u{3}';
const CLOSE: char = '\u{4}';

/// Translates the packed parts from the innermost out, the rest stays as is.
pub fn ready(text: &str) -> String {
    let mut s = text.to_string();
    while let Some(end) = s.find(CLOSE) {
        let Some(start) = s[..end].rfind(OPEN) else {
            break;
        };
        let mut parts = s[start + 1..end].split(ARG);
        let key = parts.next().unwrap_or("");
        let args: Vec<(&str, String)> = parts
            .filter_map(|p| p.split_once(IS))
            .map(|(n, v)| (n, v.to_string()))
            .collect();
        let known = catalog(current()).get(key).map_or(key, String::as_str);
        let shown = fill(known, &args);
        s.replace_range(start..=end, &shown);
    }
    s
}

/// Pads to a width in terminal columns: Chinese characters take two each.
pub fn pad(s: &str, width: usize) -> String {
    let have = unicode_width::UnicodeWidthStr::width(s);
    format!("{s}{}", " ".repeat(width.saturating_sub(have)))
}

/// How many plural forms a language has and which one fits the number.
fn form(code: &str, n: usize) -> (usize, usize) {
    match code {
        "ru" | "uk" | "pl" => {
            let i = match (n % 10, n % 100) {
                (1, _) if code == "pl" => usize::from(n != 1) * 2,
                (_, 11..=14) => 2,
                (1, _) => 0,
                (2..=4, _) => 1,
                _ => 2,
            };
            (3, i)
        }
        "id" | "vi" | "zh" | "zh-TW" | "ja" | "ko" => (1, 0),
        "fr" | "pt" => (2, usize::from(n > 1)),
        _ => (2, usize::from(n != 1)),
    }
}

pub fn plural(key: &'static str, n: usize) -> String {
    let text = tr(key);
    // An untranslated key falls back to English together with its rule.
    let code = if text == key { "en" } else { code() };
    let one = text.split('|').nth(form(code, n).1).unwrap_or(text);
    fill(one, &[("n", n.to_string())])
}

/// Everything the phone page needs to speak the current language.
pub fn for_web() -> String {
    serde_json::json!({
        "lang": code(),
        "langs": LANGS.iter().map(|l| (l.code, l.name)).collect::<Vec<_>>(),
        "text": catalog(current()),
    })
    .to_string()
}

/// `t!("text")` gives `&'static str`, `t!("text {x}", x = 1)` gives `String`.
macro_rules! t {
    ($k:literal) => { $crate::i18n::tr($k) };
    ($k:literal, $($n:ident = $v:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($k), &[$((stringify!($n), ($v).to_string())),+])
    };
}

/// Same as `t!`, but translated only by `ready`.
macro_rules! later {
    ($k:literal $(, $n:ident = $v:expr)* $(,)?) => {
        $crate::i18n::pack($k, &[$((stringify!($n), ($v).to_string())),*])
    };
}

/// `plural!("{n} file|{n} files", count)`.
macro_rules! plural {
    ($k:literal, $n:expr) => {
        $crate::i18n::plural($k, $n)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Every key used in the program and on the phone page.
    fn used() -> BTreeSet<String> {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    walk(&p, out);
                } else if !p.ends_with("i18n.rs") {
                    out.push(p);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = vec![root.join("web/app.js"), root.join("web/index.html")];
        walk(&root.join("src"), &mut files);
        let mut keys = BTreeSet::new();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            let marks: &[(&str, char)] = match f.extension().unwrap().to_str().unwrap() {
                "rs" => &[("t!(", '"'), ("later!(", '"'), ("plural!(", '"')],
                "js" => &[("t(", '\''), ("plural(", '\'')],
                _ => &[("data-t=", '"'), ("data-label=", '"')],
            };
            for (mark, quote) in marks {
                for (at, _) in text.match_indices(mark) {
                    let before = text[..at].chars().next_back().unwrap_or(' ');
                    let rest = text[at + mark.len()..].trim_start();
                    let Some(rest) = rest.strip_prefix(*quote) else {
                        continue;
                    };
                    if before.is_alphanumeric() || before == '_' || before == '.' {
                        continue;
                    }
                    keys.insert(rest[..rest.find(*quote).unwrap()].to_string());
                }
            }
        }
        keys
    }

    fn holes(s: &str) -> BTreeSet<&str> {
        s.split('{')
            .skip(1)
            .filter_map(|p| p.split('}').next())
            .collect()
    }

    #[test]
    fn catalogs_are_complete() {
        let used = used();
        assert!(used.len() > 200, "{}", used.len());
        for (i, l) in LANGS.iter().enumerate().skip(1) {
            let c: Catalog = serde_json::from_str(l.json).unwrap();
            let have: BTreeSet<String> = c.keys().cloned().collect();
            let missing: Vec<_> = used.difference(&have).collect();
            let extra: Vec<_> = have.difference(&used).collect();
            assert!(missing.is_empty(), "{}: no translation {missing:?}", l.code);
            assert!(extra.is_empty(), "{}: unused {extra:?}", l.code);
            for (k, v) in catalog(i) {
                let forms: Vec<_> = v.split('|').collect();
                let want = if k.contains('|') {
                    form(l.code, 1).0
                } else {
                    1
                };
                assert_eq!(forms.len(), want, "{}: {k}", l.code);
                for f in forms {
                    assert_eq!(holes(f), holes(k), "{}: {k}", l.code);
                    assert!(!f.trim().is_empty(), "{}: {k}", l.code);
                }
            }
        }
    }

    #[test]
    fn plural_forms() {
        let p = |code, n| {
            set(code);
            plural!("{n} file|{n} files", n)
        };
        assert_eq!(
            (p("en", 1), p("en", 0)),
            ("1 file".into(), "0 files".into())
        );
        for (n, want) in [
            (1, "1 файл"),
            (3, "3 файла"),
            (12, "12 файлов"),
            (21, "21 файл"),
        ] {
            assert_eq!(p("ru", n), want);
        }
        assert_eq!(p("pl", 1), "1 plik");
        assert_eq!(p("pl", 21), "21 plików");
        assert_eq!(p("pl", 22), "22 pliki");
        assert_eq!(p("ja", 5), p("ja", 1).replace('1', "5"));
    }

    #[test]
    fn system_languages() {
        for (l, want) in [
            ("ru-UA", Some("ru")),
            ("pt_BR.UTF-8", Some("pt")),
            ("zh-Hant-HK", Some("zh-TW")),
            ("zh_CN", Some("zh")),
            ("xx", None),
        ] {
            assert_eq!(from_locale(l), want, "{l}");
        }
    }

    #[test]
    fn packed_text_follows_the_language() {
        let inner = later!("{n} h", n = 5);
        let s = format!(
            "Gemini, {inner}: {}",
            later!("error in {path}", path = inner)
        );
        assert_eq!(ready(&s), "Gemini, 5 h: error in 5 h");
        set("ru");
        assert_eq!(ready(&s), "Gemini, 5 ч: ошибка в 5 ч");
        assert_eq!(ready("\u{4} plain"), "\u{4} plain");
    }

    #[test]
    fn values_are_not_templates() {
        let s = fill("{a} {b} {c}", &[("a", "{b}".into()), ("b", "2".into())]);
        assert_eq!(s, "{b} 2 {c}");
    }
}
