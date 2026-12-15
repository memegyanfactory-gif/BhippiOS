//! Key combos for `computer_key`: "ctrl+s", "alt+tab", "enter", or several
//! separated by spaces ("ctrl+a backspace"). Parsed to Windows virtual-key
//! codes (US layout for punctuation); pure, so it is tested without sending
//! anything.

/// One combo: modifiers first, then the key, pressed in order and released
/// in reverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub keys: Vec<u16>,
}

const SHIFT: u16 = 0x10;
const CONTROL: u16 = 0x11;
const ALT: u16 = 0x12;
const WIN: u16 = 0x5B;

fn modifier(name: &str) -> Option<u16> {
    Some(match name {
        "ctrl" | "control" => CONTROL,
        "shift" => SHIFT,
        "alt" | "option" => ALT,
        "win" | "windows" | "super" | "meta" | "cmd" | "command" => WIN,
        _ => return None,
    })
}

fn key(name: &str) -> Option<u16> {
    let named = match name {
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" | "back" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "space" | "spacebar" => 0x20,
        "up" | "arrowup" => 0x26,
        "down" | "arrowdown" => 0x28,
        "left" | "arrowleft" => 0x25,
        "right" | "arrowright" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "capslock" => 0x14,
        "printscreen" | "prtsc" => 0x2C,
        "menu" | "apps" | "contextmenu" => 0x5D,
        ";" | "semicolon" => 0xBA,
        "=" | "equals" | "plus" => 0xBB,
        "," | "comma" => 0xBC,
        "-" | "minus" => 0xBD,
        "." | "period" => 0xBE,
        "/" | "slash" => 0xBF,
        "`" | "backquote" => 0xC0,
        "[" => 0xDB,
        "\\" | "backslash" => 0xDC,
        "]" => 0xDD,
        "'" | "quote" => 0xDE,
        _ => 0,
    };
    if named != 0 {
        return Some(named);
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphabetic() {
            return Some(c.to_ascii_uppercase() as u16);
        }
        if c.is_ascii_digit() {
            return Some(c as u16);
        }
    }
    let n: u16 = name.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&n).then_some(0x70 + n - 1)
}

/// Parses `keys` into combos, or says what it did not understand.
pub fn parse(keys: &str) -> Result<Vec<Combo>, String> {
    let mut combos = Vec::new();
    for part in keys.split_whitespace() {
        let lower = part.to_ascii_lowercase();
        // "ctrl++" means Ctrl and the plus key.
        let names: Vec<&str> = if let Some(head) = lower.strip_suffix("++") {
            head.split('+').chain(std::iter::once("plus")).collect()
        } else {
            lower.split('+').collect()
        };
        let mut combo = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let last = i + 1 == names.len();
            let code = if last { key(name).or_else(|| modifier(name)) } else { modifier(name) };
            match code {
                Some(code) if !combo.contains(&code) => combo.push(code),
                Some(_) => {}
                None => return Err(format!("Unknown key \"{name}\" in \"{part}\".")),
            }
        }
        if combo.is_empty() {
            return Err(format!("No key in \"{part}\"."));
        }
        combos.push(Combo { keys: combo });
    }
    if combos.is_empty() {
        return Err("No keys given.".into());
    }
    if combos.len() > 20 {
        return Err("At most 20 key combos per call.".into());
    }
    if combos.iter().any(is_blocked) {
        return Err("Ctrl+Alt+Delete and Win+L are left to the user.".into());
    }
    Ok(combos)
}

/// Most presses one `computer_key` call may send (combos × repeat).
pub const MAX_PRESSES: u32 = 100;
/// The longest a combo may be held down.
pub const MAX_HOLD: std::time::Duration = std::time::Duration::from_millis(5000);

/// How a `computer_key` call presses its combos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// All the combos in order, this many times.
    Press(u32),
    /// The one combo held down for this long.
    Hold(std::time::Duration),
}

/// Checks `repeat` and `hold` for a call with `combos` combos: a hold takes
/// exactly one combo and no repeat; a repeat sends at most [`MAX_PRESSES`]
/// presses in all.
pub fn plan(combos: usize, repeat: u32, hold: std::time::Duration) -> Result<Plan, String> {
    if !hold.is_zero() {
        if combos != 1 || repeat > 1 {
            return Err("`hold_ms` takes one key combo and no `repeat`.".into());
        }
        if hold > MAX_HOLD {
            return Err(format!("`hold_ms` is at most {}.", MAX_HOLD.as_millis()));
        }
        return Ok(Plan::Hold(hold));
    }
    let repeat = repeat.max(1);
    if (combos as u64) * u64::from(repeat) > u64::from(MAX_PRESSES) {
        return Err(format!("At most {MAX_PRESSES} key presses per call (combos × repeat)."));
    }
    Ok(Plan::Press(repeat))
}

/// Parses modifiers held during a click or scroll ("ctrl+shift"; shift,
/// ctrl, alt, win). Empty text is no modifiers.
pub fn parse_modifiers(text: &str) -> Result<Vec<u16>, String> {
    let mut held = Vec::new();
    for name in text.split('+').map(|n| n.trim().to_ascii_lowercase()) {
        if name.is_empty() {
            continue;
        }
        match modifier(&name) {
            Some(code) if !held.contains(&code) => held.push(code),
            Some(_) => {}
            None => {
                return Err(format!(
                    "Unknown modifier \"{name}\" in \"{text}\": use shift, ctrl, alt or win."
                ));
            }
        }
    }
    Ok(held)
}

/// "Ctrl+Shift+" for the replies ("" for none).
pub fn modifiers_label(held: &[u16]) -> String {
    held.iter()
        .map(|code| match *code {
            SHIFT => "Shift+",
            CONTROL => "Ctrl+",
            ALT => "Alt+",
            _ => "Win+",
        })
        .collect()
}

/// Combos Windows reserves or that lock the user out.
fn is_blocked(combo: &Combo) -> bool {
    let has = |k: u16| combo.keys.contains(&k);
    (has(CONTROL) && has(ALT) && has(0x2E)) || (has(WIN) && has(u16::from(b'L')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(text: &str) -> Vec<Vec<u16>> {
        parse(text).unwrap().into_iter().map(|c| c.keys).collect()
    }

    #[test]
    fn combos_parse_to_virtual_keys() {
        assert_eq!(codes("ctrl+s"), vec![vec![CONTROL, u16::from(b'S')]]);
        assert_eq!(codes("Alt+Tab"), vec![vec![ALT, 0x09]]);
        assert_eq!(codes("enter"), vec![vec![0x0D]]);
        assert_eq!(codes("ctrl+shift+t f5"), vec![vec![CONTROL, SHIFT, 0x54], vec![0x74]]);
        assert_eq!(codes("ctrl+a backspace"), vec![vec![CONTROL, 0x41], vec![0x08]]);
        assert_eq!(codes("ctrl++"), vec![vec![CONTROL, 0xBB]]);
        assert_eq!(codes("win"), vec![vec![WIN]], "a lone modifier is a key");
        assert_eq!(codes("ctrl+1"), vec![vec![CONTROL, u16::from(b'1')]]);
        assert_eq!(codes("f12"), vec![vec![0x7B]]);
    }

    #[test]
    fn bad_and_blocked_combos_are_refused() {
        assert!(parse("").is_err());
        assert!(parse("ctrl+banana").is_err());
        assert!(parse("s+ctrl").is_err(), "the key goes last");
        assert!(parse("f25").is_err());
        assert!(parse("ctrl+alt+delete").is_err());
        assert!(parse("win+l").is_err());
        assert!(parse(&"a ".repeat(21)).is_err());
    }

    #[test]
    fn click_modifiers_parse() {
        assert_eq!(parse_modifiers(""), Ok(vec![]));
        assert_eq!(parse_modifiers("ctrl"), Ok(vec![CONTROL]));
        assert_eq!(parse_modifiers("Ctrl+Shift"), Ok(vec![CONTROL, SHIFT]));
        assert_eq!(parse_modifiers(" alt + win "), Ok(vec![ALT, WIN]));
        assert_eq!(parse_modifiers("shift+shift"), Ok(vec![SHIFT]));
        assert!(parse_modifiers("ctrl+a").unwrap_err().contains("\"a\""));
        assert!(parse_modifiers("hyper").is_err());
        assert_eq!(modifiers_label(&[CONTROL, SHIFT]), "Ctrl+Shift+");
        assert_eq!(modifiers_label(&[]), "");
    }

    #[test]
    fn repeats_and_holds_are_bounded() {
        let ms = std::time::Duration::from_millis;
        assert_eq!(plan(1, 0, ms(0)), Ok(Plan::Press(1)), "no repeat given is once");
        assert_eq!(plan(2, 50, ms(0)), Ok(Plan::Press(50)));
        assert!(plan(2, 51, ms(0)).is_err(), "102 presses");
        assert_eq!(plan(1, 100, ms(0)), Ok(Plan::Press(100)));
        assert_eq!(plan(1, 1, ms(800)), Ok(Plan::Hold(ms(800))));
        assert!(plan(2, 1, ms(800)).is_err(), "a hold is one combo");
        assert!(plan(1, 3, ms(800)).is_err(), "a hold is not repeated");
        assert!(plan(1, 1, ms(5001)).is_err());
    }
}
