//! Keys: Cyrillic layouts and conversion of key presses to terminal bytes.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const CYRILLIC: &str = "йцукенгшщзхъфывапролджэячсмитьбюёіїєґ";
const LATIN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`s]'\\";

/// The letter on the same key in the English layout.
pub fn latin(c: char) -> char {
    let low = c.to_lowercase().next().unwrap_or(c);
    match CYRILLIC.chars().position(|r| r == low) {
        Some(i) => {
            let e = LATIN.chars().nth(i).unwrap_or(c);
            if c.is_uppercase() {
                e.to_ascii_uppercase()
            } else {
                e
            }
        }
        None => c,
    }
}

/// The bytes a program in the terminal expects.
pub fn encode(k: &KeyEvent, app_cursor: bool) -> Vec<u8> {
    let m = k.modifiers;
    let alt = m.contains(KeyModifiers::ALT);
    let ctrl = m.contains(KeyModifiers::CONTROL);
    let shift = m.contains(KeyModifiers::SHIFT);
    let code = 1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8;
    let letter = |c: char| match (code, app_cursor) {
        (1, true) => format!("\x1bO{c}"),
        (1, false) => format!("\x1b[{c}"),
        _ => format!("\x1b[1;{code}{c}"),
    };
    let tilde = |n: u8| match code {
        1 => format!("\x1b[{n}~"),
        _ => format!("\x1b[{n};{code}~"),
    };
    let esc = |b: &[u8]| {
        let mut v = if alt { vec![0x1b] } else { vec![] };
        v.extend_from_slice(b);
        v
    };
    match k.code {
        KeyCode::Char(c) if ctrl => match latin(c).to_ascii_lowercase() {
            l @ 'a'..='z' => esc(&[l as u8 & 0x1f]),
            ' ' | '@' | '2' => esc(&[0]),
            '[' | '3' => esc(&[0x1b]),
            '\\' | '4' => esc(&[0x1c]),
            ']' | '5' => esc(&[0x1d]),
            '^' | '6' => esc(&[0x1e]),
            '_' | '-' | '/' | '7' => esc(&[0x1f]),
            _ => vec![],
        },
        KeyCode::Char(c) => esc(c.to_string().as_bytes()),
        // This is how agents tell a line break from sending.
        KeyCode::Enter if shift || alt => b"\x1b\r".to_vec(),
        KeyCode::Enter => b"\r".to_vec(),
        KeyCode::Tab => esc(b"\t"),
        KeyCode::BackTab => b"\x1b[Z".to_vec(),
        KeyCode::Backspace if ctrl => esc(&[0x08]),
        KeyCode::Backspace => esc(&[0x7f]),
        KeyCode::Esc => esc(&[0x1b]),
        KeyCode::Up => letter('A').into_bytes(),
        KeyCode::Down => letter('B').into_bytes(),
        KeyCode::Right => letter('C').into_bytes(),
        KeyCode::Left => letter('D').into_bytes(),
        KeyCode::Home => letter('H').into_bytes(),
        KeyCode::End => letter('F').into_bytes(),
        KeyCode::Insert => tilde(2).into_bytes(),
        KeyCode::Delete => tilde(3).into_bytes(),
        KeyCode::PageUp => tilde(5).into_bytes(),
        KeyCode::PageDown => tilde(6).into_bytes(),
        KeyCode::F(n @ 1..=4) => format!("\x1bO{}", (b'P' + n - 1) as char).into_bytes(),
        KeyCode::F(n @ 5..=12) => {
            tilde([15, 17, 18, 19, 20, 21, 23, 24][n as usize - 5]).into_bytes()
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cyrillic_layouts() {
        assert_eq!(CYRILLIC.chars().count(), LATIN.chars().count());
        assert_eq!((latin('й'), latin('Т'), latin('і')), ('q', 'N', 's'));
    }

    #[test]
    fn bytes() {
        let k = |c, m| encode(&KeyEvent::new(c, m), false);
        assert_eq!(k(KeyCode::Char('с'), KeyModifiers::CONTROL), [3]);
        assert_eq!(k(KeyCode::Char('ж'), KeyModifiers::NONE), "ж".as_bytes());
        assert_eq!(k(KeyCode::Up, KeyModifiers::CONTROL), b"\x1b[1;5A");
        assert_eq!(k(KeyCode::Enter, KeyModifiers::SHIFT), b"\x1b\r");
        assert_eq!(
            encode(&KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), true),
            b"\x1bOA"
        );
    }
}
