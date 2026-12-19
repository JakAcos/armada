use rune::{Key, KeyEvent};

pub fn encode(event: &KeyEvent, application: bool) -> Option<String> {
    let m = event.mods;
    let alt = m.alt && !cfg!(target_os = "macos");
    let modifier = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.ctrl);
    let sequence = |code: char, ss3: bool| {
        if modifier > 1 {
            format!("\x1b[1;{modifier}{code}")
        } else if ss3 {
            format!("\x1bO{code}")
        } else {
            format!("\x1b[{code}")
        }
    };
    let numbered = |n: u8| {
        if modifier > 1 {
            format!("\x1b[{n};{modifier}~")
        } else {
            format!("\x1b[{n}~")
        }
    };
    let control = |c: char| match c.to_ascii_uppercase() {
        'A'..='Z' | '@' | '['..='_' => Some(char::from(c as u8 & 0x1f).to_string()),
        ' ' | '2' => Some("\0".into()),
        '?' | '8' => Some("\x7f".into()),
        '3'..='7' => Some(char::from(c as u8 - b'3' + 27).to_string()),
        _ => None,
    };
    Some(match &event.key {
        Key::Text(s) if m.ctrl && !alt => return control(s.chars().next()?),
        Key::Text(s) if alt && !m.ctrl => format!("\x1b{s}"),
        Key::Text(s) if !m.logo => s.clone(),
        Key::Command(c) if m.ctrl && !m.logo => return control(*c),
        Key::Enter => if m.alt { "\x1b\r" } else { "\r" }.into(),
        Key::Backspace => if m.alt {
            "\x1b\x7f"
        } else if m.ctrl {
            "\x08"
        } else {
            "\x7f"
        }
        .into(),
        Key::Tab => if m.shift { "\x1b[Z" } else { "\t" }.into(),
        Key::Escape => "\x1b".into(),
        Key::Up => sequence('A', application),
        Key::Down => sequence('B', application),
        Key::Right => sequence('C', application),
        Key::Left => sequence('D', application),
        Key::Home => sequence('H', application),
        Key::End => sequence('F', application),
        Key::Insert => numbered(2),
        Key::Delete => numbered(3),
        Key::PageUp => numbered(5),
        Key::PageDown => numbered(6),
        Key::Function(n @ 1..=4) => sequence(char::from(b'P' + n - 1), true),
        Key::Function(n @ 5..=12) => numbered([15, 17, 18, 19, 20, 21, 23, 24][*n as usize - 5]),
        _ => return None,
    })
}

pub fn paste(text: &str, bracketed: bool) -> String {
    let data = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace(['\x1b', '\x03', '\0'], "");
    if bracketed {
        format!("\x1b[200~{data}\x1b[201~")
    } else {
        data.replace('\n', "\r")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Mods;

    #[test]
    fn sends_terminal_controls_and_prevents_paste_from_terminating_its_frame() {
        let mut event = KeyEvent {
            key: Key::Left,
            mods: Mods::NONE,
        };
        assert_eq!(encode(&event, true).unwrap(), "\x1bOD");
        event.mods.ctrl = true;
        assert_eq!(encode(&event, true).unwrap(), "\x1b[1;5D");
        event.key = Key::Command('c');
        assert_eq!(encode(&event, false).unwrap(), "\x03");
        assert_eq!(
            paste("a\r\nb\x1b[201~", true),
            "\x1b[200~a\nb[201~\x1b[201~"
        );
        assert_eq!(paste("a\r\nb", false), "a\rb");
    }
}
