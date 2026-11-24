//! Key presses to the bytes a terminal program expects (xterm conventions).
//!
//! Pure: takes GPUI-style key names (`"left"`, `"f5"`, `"a"`) and modifier
//! flags, so it is testable without a window. Plain printable text is not
//! encoded here; it arrives through the IME/text path instead.

/// A key press, in GPUI's naming.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyInput<'a> {
    /// GPUI key name: `"a"`, `"enter"`, `"left"`, `"f5"`, `"space"`, `"["`…
    pub key: &'a str,
    /// The character the key would type with the current modifiers, if any.
    pub key_char: Option<&'a str>,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl<'a> KeyInput<'a> {
    pub fn new(key: &'a str) -> Self {
        Self { key, ..Self::default() }
    }

    pub fn ctrl(mut self) -> Self {
        self.ctrl = true;
        self
    }

    pub fn alt(mut self) -> Self {
        self.alt = true;
        self
    }

    pub fn shift(mut self) -> Self {
        self.shift = true;
        self
    }

    /// xterm's modifier parameter: 1 + shift + 2·alt + 4·ctrl (1 means none).
    fn modifier_param(&self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }
}

/// Encodes `input`, or `None` when the key should go through as typed text
/// (plain characters, Shift+character) or means nothing to a terminal.
///
/// `app_cursor` is the DECCKM mode: arrows and Home/End send `ESC O x` then.
pub fn encode_key(input: &KeyInput<'_>, app_cursor: bool) -> Option<Vec<u8>> {
    let mods = input.modifier_param();
    let esc_prefixed = |bytes: &[u8]| {
        let mut out = Vec::with_capacity(bytes.len() + 1);
        if input.alt {
            out.push(0x1b);
        }
        out.extend_from_slice(bytes);
        out
    };

    // Cursor keys and the like: `CSI 1;m X`, or `SS3 X` / `CSI X` unmodified.
    let letter_key = |letter: u8| {
        if mods > 1 {
            format!("\x1b[1;{mods}{}", letter as char).into_bytes()
        } else if app_cursor {
            vec![0x1b, b'O', letter]
        } else {
            vec![0x1b, b'[', letter]
        }
    };
    // Editing keys and F5+: `CSI n ~` or `CSI n;m ~`.
    let tilde_key = |code: u8| {
        if mods > 1 {
            format!("\x1b[{code};{mods}~").into_bytes()
        } else {
            format!("\x1b[{code}~").into_bytes()
        }
    };
    // F1–F4: `SS3 X`, or `CSI 1;m X` with modifiers.
    let ss3_key = |letter: u8| {
        if mods > 1 {
            format!("\x1b[1;{mods}{}", letter as char).into_bytes()
        } else {
            vec![0x1b, b'O', letter]
        }
    };

    let bytes = match input.key {
        "up" => letter_key(b'A'),
        "down" => letter_key(b'B'),
        "right" => letter_key(b'C'),
        "left" => letter_key(b'D'),
        "home" => letter_key(b'H'),
        "end" => letter_key(b'F'),
        "insert" => tilde_key(2),
        "delete" => tilde_key(3),
        "pageup" => tilde_key(5),
        "pagedown" => tilde_key(6),
        "f1" => ss3_key(b'P'),
        "f2" => ss3_key(b'Q'),
        "f3" => ss3_key(b'R'),
        "f4" => ss3_key(b'S'),
        "f5" => tilde_key(15),
        "f6" => tilde_key(17),
        "f7" => tilde_key(18),
        "f8" => tilde_key(19),
        "f9" => tilde_key(20),
        "f10" => tilde_key(21),
        "f11" => tilde_key(23),
        "f12" => tilde_key(24),
        "f13" => tilde_key(25),
        "f14" => tilde_key(26),
        "f15" => tilde_key(28),
        "f16" => tilde_key(29),
        "f17" => tilde_key(31),
        "f18" => tilde_key(32),
        "f19" => tilde_key(33),
        "f20" => tilde_key(34),
        "enter" => esc_prefixed(b"\r"),
        "escape" => esc_prefixed(b"\x1b"),
        "tab" if input.shift => b"\x1b[Z".to_vec(),
        "tab" => esc_prefixed(b"\t"),
        // ^H for Ctrl+Backspace (word delete in PSReadLine), DEL otherwise.
        "backspace" if input.ctrl => esc_prefixed(b"\x08"),
        "backspace" => esc_prefixed(b"\x7f"),
        "space" if input.ctrl => esc_prefixed(b"\0"),
        "space" if input.alt => b"\x1b ".to_vec(),
        "space" => return None,
        key if input.ctrl => {
            let mut chars = key.chars();
            let (Some(ch), None) = (chars.next(), chars.next()) else {
                return None;
            };
            esc_prefixed(&[control_byte(ch)?])
        }
        key if input.alt => {
            // Prefer the character the key types (layout-aware), else the key name.
            let text = input.key_char.filter(|text| !text.is_empty()).unwrap_or(key);
            let mut chars = text.chars();
            let first = chars.next()?;
            let text = if chars.next().is_none() && input.shift && first.is_ascii_lowercase() {
                first.to_ascii_uppercase().to_string()
            } else {
                text.to_string()
            };
            if text.chars().count() != 1 {
                return None;
            }
            esc_prefixed(text.as_bytes())
        }
        _ => return None,
    };
    Some(bytes)
}

/// The C0 control byte for Ctrl+`ch`, as xterm sends it.
fn control_byte(ch: char) -> Option<u8> {
    Some(match ch.to_ascii_lowercase() {
        ch @ 'a'..='z' => ch as u8 - b'a' + 1,
        '@' | '2' | ' ' => 0x00,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' | '~' | '`' => 0x1e,
        '_' | '-' | '7' | '/' => 0x1f,
        '8' | '?' => 0x7f,
        _ => return None,
    })
}

/// Bytes for pasting `text`: line endings become CR (what Enter sends), and
/// the text is wrapped in bracketed-paste markers when the program enabled them.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    let mut out = Vec::with_capacity(normalized.len() + 12);
    if bracketed {
        // A pasted end marker must not end the paste early.
        let cleaned = normalized.replace("\x1b[201~", "");
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(cleaned.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
    } else {
        out.extend_from_slice(normalized.as_bytes());
    }
    out
}

/// The SGR mouse-wheel report for one notch at a 0-based cell.
pub fn sgr_wheel(up: bool, col: usize, row: usize) -> Vec<u8> {
    let button = if up { 64 } else { 65 };
    format!("\x1b[<{button};{};{}M", col + 1, row + 1).into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(input: KeyInput<'_>) -> Option<Vec<u8>> {
        encode_key(&input, false)
    }

    #[test]
    fn arrows_plain_app_and_modified() {
        assert_eq!(enc(KeyInput::new("up")), Some(b"\x1b[A".to_vec()));
        assert_eq!(encode_key(&KeyInput::new("left"), true), Some(b"\x1bOD".to_vec()));
        assert_eq!(enc(KeyInput::new("right").ctrl()), Some(b"\x1b[1;5C".to_vec()));
        assert_eq!(enc(KeyInput::new("down").shift()), Some(b"\x1b[1;2B".to_vec()));
        assert_eq!(enc(KeyInput::new("up").alt().ctrl()), Some(b"\x1b[1;7A".to_vec()));
        // Modifiers win over application mode.
        assert_eq!(encode_key(&KeyInput::new("up").ctrl(), true), Some(b"\x1b[1;5A".to_vec()));
    }

    #[test]
    fn home_end_and_editing_keys() {
        assert_eq!(enc(KeyInput::new("home")), Some(b"\x1b[H".to_vec()));
        assert_eq!(enc(KeyInput::new("end")), Some(b"\x1b[F".to_vec()));
        assert_eq!(encode_key(&KeyInput::new("home"), true), Some(b"\x1bOH".to_vec()));
        assert_eq!(enc(KeyInput::new("pageup")), Some(b"\x1b[5~".to_vec()));
        assert_eq!(enc(KeyInput::new("pagedown").ctrl()), Some(b"\x1b[6;5~".to_vec()));
        assert_eq!(enc(KeyInput::new("delete")), Some(b"\x1b[3~".to_vec()));
        assert_eq!(enc(KeyInput::new("insert")), Some(b"\x1b[2~".to_vec()));
    }

    #[test]
    fn function_keys() {
        assert_eq!(enc(KeyInput::new("f1")), Some(b"\x1bOP".to_vec()));
        assert_eq!(enc(KeyInput::new("f4").shift()), Some(b"\x1b[1;2S".to_vec()));
        assert_eq!(enc(KeyInput::new("f5")), Some(b"\x1b[15~".to_vec()));
        assert_eq!(enc(KeyInput::new("f12")), Some(b"\x1b[24~".to_vec()));
        assert_eq!(enc(KeyInput::new("f10").ctrl()), Some(b"\x1b[21;5~".to_vec()));
    }

    #[test]
    fn enter_tab_escape_backspace() {
        assert_eq!(enc(KeyInput::new("enter")), Some(b"\r".to_vec()));
        assert_eq!(enc(KeyInput::new("enter").alt()), Some(b"\x1b\r".to_vec()));
        assert_eq!(enc(KeyInput::new("tab")), Some(b"\t".to_vec()));
        assert_eq!(enc(KeyInput::new("tab").shift()), Some(b"\x1b[Z".to_vec()));
        assert_eq!(enc(KeyInput::new("escape")), Some(b"\x1b".to_vec()));
        assert_eq!(enc(KeyInput::new("backspace")), Some(b"\x7f".to_vec()));
        assert_eq!(enc(KeyInput::new("backspace").ctrl()), Some(b"\x08".to_vec()));
        assert_eq!(enc(KeyInput::new("backspace").alt()), Some(b"\x1b\x7f".to_vec()));
    }

    #[test]
    fn ctrl_combinations() {
        assert_eq!(enc(KeyInput::new("c").ctrl()), Some(vec![0x03]));
        assert_eq!(enc(KeyInput::new("a").ctrl()), Some(vec![0x01]));
        assert_eq!(enc(KeyInput::new("z").ctrl().shift()), Some(vec![0x1a]));
        assert_eq!(enc(KeyInput::new("[").ctrl()), Some(vec![0x1b]));
        assert_eq!(enc(KeyInput::new("\\").ctrl()), Some(vec![0x1c]));
        assert_eq!(enc(KeyInput::new("space").ctrl()), Some(vec![0x00]));
        assert_eq!(enc(KeyInput::new("c").ctrl().alt()), Some(vec![0x1b, 0x03]));
        assert_eq!(enc(KeyInput::new(";").ctrl()), None);
    }

    #[test]
    fn alt_combinations() {
        assert_eq!(enc(KeyInput::new("b").alt()), Some(b"\x1bb".to_vec()));
        assert_eq!(enc(KeyInput::new("b").alt().shift()), Some(b"\x1bB".to_vec()));
        let mut input = KeyInput::new("2").alt();
        input.key_char = Some("@");
        assert_eq!(enc(input), Some(b"\x1b@".to_vec()));
        assert_eq!(enc(KeyInput::new("space").alt()), Some(b"\x1b ".to_vec()));
    }

    #[test]
    fn plain_text_goes_through_ime() {
        assert_eq!(enc(KeyInput::new("a")), None);
        assert_eq!(enc(KeyInput::new("a").shift()), None);
        assert_eq!(enc(KeyInput::new("space")), None);
        assert_eq!(enc(KeyInput::new("menu")), None);
    }

    #[test]
    fn paste_normalizes_and_brackets() {
        assert_eq!(paste_bytes("a\r\nb\nc", false), b"a\rb\rc".to_vec());
        assert_eq!(paste_bytes("ls", true), b"\x1b[200~ls\x1b[201~".to_vec());
        assert_eq!(paste_bytes("x\x1b[201~y", true), b"\x1b[200~xy\x1b[201~".to_vec());
    }

    #[test]
    fn wheel_reports() {
        assert_eq!(sgr_wheel(true, 0, 0), b"\x1b[<64;1;1M".to_vec());
        assert_eq!(sgr_wheel(false, 9, 4), b"\x1b[<65;10;5M".to_vec());
    }
}
