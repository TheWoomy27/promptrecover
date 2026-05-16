use std::collections::HashMap;

use anyhow::{bail, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    trigger_code: u16,
    mods: Mods,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Mods {
    shift: bool,
    ctrl: bool,
    alt: bool,
    super_key: bool,
}

#[derive(Debug, Default)]
pub struct PressedKeys {
    counts: HashMap<u16, u32>,
}

impl PressedKeys {
    pub fn update(&mut self, code: u16, value: i32) {
        match value {
            1 => {
                *self.counts.entry(code).or_insert(0) += 1;
            }
            0 => {
                if let Some(count) = self.counts.get_mut(&code) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        self.counts.remove(&code);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn has_ctrl(&self) -> bool {
        self.down(KEY_LEFTCTRL) || self.down(KEY_RIGHTCTRL)
    }

    pub fn has_alt(&self) -> bool {
        self.down(KEY_LEFTALT) || self.down(KEY_RIGHTALT)
    }

    pub fn has_super(&self) -> bool {
        self.down(KEY_LEFTMETA) || self.down(KEY_RIGHTMETA)
    }

    fn down(&self, code: u16) -> bool {
        self.counts.get(&code).copied().unwrap_or(0) > 0
    }

    fn mods(&self) -> Mods {
        Mods {
            shift: self.down(KEY_LEFTSHIFT) || self.down(KEY_RIGHTSHIFT),
            ctrl: self.has_ctrl(),
            alt: self.has_alt(),
            super_key: self.has_super(),
        }
    }
}

impl Hotkey {
    pub fn parse(input: &str) -> Result<Self> {
        let mut mods = Mods::default();
        let mut trigger_code = None;
        let parts = if input.contains('+') {
            input.split('+').collect::<Vec<_>>()
        } else {
            input.split_whitespace().collect::<Vec<_>>()
        };

        for raw in parts {
            let part = normalize(raw);
            match part.as_str() {
                "SHIFT" => mods.shift = true,
                "CTRL" | "CONTROL" => mods.ctrl = true,
                "ALT" | "MOD1" => mods.alt = true,
                "SUPER" | "WIN" | "LOGO" | "META" | "MOD4" => mods.super_key = true,
                "" => {}
                _ => {
                    if trigger_code.replace(key_code(&part)?).is_some() {
                        bail!("hotkey `{input}` has more than one non-modifier key");
                    }
                }
            }
        }

        let Some(trigger_code) = trigger_code else {
            bail!("hotkey `{input}` has no trigger key");
        };

        Ok(Self { trigger_code, mods })
    }

    pub fn matches_press(&self, code: u16, pressed: &PressedKeys) -> bool {
        code == self.trigger_code && self.mods.is_satisfied_by(pressed.mods())
    }
}

impl Mods {
    fn is_satisfied_by(self, actual: Mods) -> bool {
        (!self.shift || actual.shift)
            && (!self.ctrl || actual.ctrl)
            && (!self.alt || actual.alt)
            && (!self.super_key || actual.super_key)
    }
}

fn normalize(value: &str) -> String {
    value
        .trim()
        .replace('-', "_")
        .replace(' ', "")
        .to_ascii_uppercase()
}

fn key_code(name: &str) -> Result<u16> {
    if name.len() == 1 {
        let ch = name.as_bytes()[0] as char;
        if ch.is_ascii_alphabetic() {
            return letter_code(ch);
        }
        if ch.is_ascii_digit() {
            return Ok(match ch {
                '1' => 2,
                '2' => 3,
                '3' => 4,
                '4' => 5,
                '5' => 6,
                '6' => 7,
                '7' => 8,
                '8' => 9,
                '9' => 10,
                '0' => 11,
                _ => unreachable!(),
            });
        }
    }

    match name {
        "SPACE" => Ok(57),
        "TAB" => Ok(15),
        "ENTER" | "RETURN" => Ok(28),
        "ESC" | "ESCAPE" => Ok(1),
        "BACKSPACE" => Ok(14),
        "MINUS" => Ok(12),
        "EQUAL" | "EQUALS" => Ok(13),
        "LEFTBRACE" | "LEFT_BRACE" | "LBRACKET" | "LEFTBRACKET" => Ok(26),
        "RIGHTBRACE" | "RIGHT_BRACE" | "RBRACKET" | "RIGHTBRACKET" => Ok(27),
        "SEMICOLON" => Ok(39),
        "APOSTROPHE" | "QUOTE" => Ok(40),
        "GRAVE" | "BACKTICK" => Ok(41),
        "BACKSLASH" => Ok(43),
        "COMMA" => Ok(51),
        "DOT" | "PERIOD" => Ok(52),
        "SLASH" => Ok(53),
        "F1" => Ok(59),
        "F2" => Ok(60),
        "F3" => Ok(61),
        "F4" => Ok(62),
        "F5" => Ok(63),
        "F6" => Ok(64),
        "F7" => Ok(65),
        "F8" => Ok(66),
        "F9" => Ok(67),
        "F10" => Ok(68),
        "F11" => Ok(87),
        "F12" => Ok(88),
        _ => bail!("unsupported key name `{name}`"),
    }
}

fn letter_code(ch: char) -> Result<u16> {
    Ok(match ch.to_ascii_uppercase() {
        'Q' => 16,
        'W' => 17,
        'E' => 18,
        'R' => 19,
        'T' => 20,
        'Y' => 21,
        'U' => 22,
        'I' => 23,
        'O' => 24,
        'P' => 25,
        'A' => 30,
        'S' => 31,
        'D' => 32,
        'F' => 33,
        'G' => 34,
        'H' => 35,
        'J' => 36,
        'K' => 37,
        'L' => 38,
        'Z' => 44,
        'X' => 45,
        'C' => 46,
        'V' => 47,
        'B' => 48,
        'N' => 49,
        'M' => 50,
        _ => bail!("unsupported key name `{ch}`"),
    })
}

const KEY_LEFTCTRL: u16 = 29;
const KEY_LEFTSHIFT: u16 = 42;
const KEY_RIGHTSHIFT: u16 = 54;
const KEY_LEFTALT: u16 = 56;
const KEY_RIGHTCTRL: u16 = 97;
const KEY_RIGHTALT: u16 = 100;
const KEY_LEFTMETA: u16 = 125;
const KEY_RIGHTMETA: u16 = 126;

#[cfg(test)]
mod tests {
    use super::{Hotkey, PressedKeys};

    #[test]
    fn parses_and_matches_default_hotkey() {
        let hotkey = Hotkey::parse("Super+Alt+V").unwrap();
        let mut keys = PressedKeys::default();
        keys.update(125, 1);
        keys.update(56, 1);
        keys.update(47, 1);
        assert!(hotkey.matches_press(47, &keys));
    }

    #[test]
    fn parses_p_key() {
        let hotkey = Hotkey::parse("Super+Shift+P").unwrap();
        let mut keys = PressedKeys::default();
        keys.update(125, 1);
        keys.update(42, 1);
        keys.update(25, 1);
        assert!(hotkey.matches_press(25, &keys));
    }
}
