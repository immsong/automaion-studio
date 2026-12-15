//! Windows 입력으로 문자열과 키를 넣는다.
//!
//! 문자열은 `KEYEVENTF_UNICODE`로 글자를 직접 넣는다. 키보드 레이아웃이나
//! IME를 거치지 않는다. 문자열 안의 줄바꿈은 Enter 키를 누르지 않고 CR 문자로
//! 넣는다. Enter, Tab, 단축키는 가상 키 동작으로 따로 넣는다.
//!
//! 단축키는 수정 키를 준 순서대로 누른 뒤 본 키를 누르고 떼고, 수정 키를
//! 역순으로 뗀다. `SendInput`가 일부만 넣으면 앞쪽 키가 눌린 채 남을 수 있다.
//! 그 실패는 호출한 동작의 오류로 돌려준다.

#![allow(dead_code)]

#[cfg(windows)]
mod windows;

use std::fmt;

use thiserror::Error;

struct KeyInfo {
    name: &'static str,
    virtual_key: u16,
    extended: bool,
    modifier: bool,
}

macro_rules! define_keys {
    ($($variant:ident, $name:literal, $virtual_key:literal, $extended:literal, $modifier:literal;)*) => {
        /// 키 동작에 쓰는 Windows 가상 키.
        ///
        /// 글자 키는 문자 그대로가 아니라 키 위치다. `A`를 문자로 넣으려면
        /// [`type_text`]를 쓰고, Shift와 함께 누르려면 [`shortcut`]를 쓴다.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Key {
            $($variant,)*
        }

        const ALL_KEYS: &[Key] = &[$(Key::$variant,)*];

        impl Key {
            fn info(self) -> KeyInfo {
                match self {
                    $(Self::$variant => KeyInfo {
                        name: $name,
                        virtual_key: $virtual_key,
                        extended: $extended,
                        modifier: $modifier,
                    },)*
                }
            }
        }
    };
}

define_keys! {
    Ctrl, "ctrl", 0x11, false, true;
    LCtrl, "left_ctrl", 0xA2, false, true;
    RCtrl, "right_ctrl", 0xA3, true, true;
    Shift, "shift", 0x10, false, true;
    LShift, "left_shift", 0xA0, false, true;
    RShift, "right_shift", 0xA1, false, true;
    Alt, "alt", 0x12, false, true;
    LAlt, "left_alt", 0xA4, false, true;
    RAlt, "right_alt", 0xA5, true, true;
    LWin, "left_win", 0x5B, true, true;
    RWin, "right_win", 0x5C, true, true;

    Enter, "enter", 0x0D, false, false;
    Tab, "tab", 0x09, false, false;
    Space, "space", 0x20, false, false;
    Backspace, "backspace", 0x08, false, false;
    Escape, "escape", 0x1B, false, false;
    Insert, "insert", 0x2D, true, false;
    Delete, "delete", 0x2E, true, false;

    Home, "home", 0x24, true, false;
    End, "end", 0x23, true, false;
    PageUp, "page_up", 0x21, true, false;
    PageDown, "page_down", 0x22, true, false;
    Left, "left", 0x25, true, false;
    Up, "up", 0x26, true, false;
    Right, "right", 0x27, true, false;
    Down, "down", 0x28, true, false;

    CapsLock, "caps_lock", 0x14, false, false;
    NumLock, "num_lock", 0x90, true, false;
    ScrollLock, "scroll_lock", 0x91, false, false;
    PrintScreen, "print_screen", 0x2C, true, false;
    Pause, "pause", 0x13, false, false;
    Apps, "apps", 0x5D, true, false;
    Hangul, "hangul", 0x15, false, false;
    Hanja, "hanja", 0x19, false, false;

    A, "a", 0x41, false, false;
    B, "b", 0x42, false, false;
    C, "c", 0x43, false, false;
    D, "d", 0x44, false, false;
    E, "e", 0x45, false, false;
    F, "f", 0x46, false, false;
    G, "g", 0x47, false, false;
    H, "h", 0x48, false, false;
    I, "i", 0x49, false, false;
    J, "j", 0x4A, false, false;
    K, "k", 0x4B, false, false;
    L, "l", 0x4C, false, false;
    M, "m", 0x4D, false, false;
    N, "n", 0x4E, false, false;
    O, "o", 0x4F, false, false;
    P, "p", 0x50, false, false;
    Q, "q", 0x51, false, false;
    R, "r", 0x52, false, false;
    S, "s", 0x53, false, false;
    T, "t", 0x54, false, false;
    U, "u", 0x55, false, false;
    V, "v", 0x56, false, false;
    W, "w", 0x57, false, false;
    X, "x", 0x58, false, false;
    Y, "y", 0x59, false, false;
    Z, "z", 0x5A, false, false;

    Digit0, "digit_0", 0x30, false, false;
    Digit1, "digit_1", 0x31, false, false;
    Digit2, "digit_2", 0x32, false, false;
    Digit3, "digit_3", 0x33, false, false;
    Digit4, "digit_4", 0x34, false, false;
    Digit5, "digit_5", 0x35, false, false;
    Digit6, "digit_6", 0x36, false, false;
    Digit7, "digit_7", 0x37, false, false;
    Digit8, "digit_8", 0x38, false, false;
    Digit9, "digit_9", 0x39, false, false;

    Numpad0, "numpad_0", 0x60, false, false;
    Numpad1, "numpad_1", 0x61, false, false;
    Numpad2, "numpad_2", 0x62, false, false;
    Numpad3, "numpad_3", 0x63, false, false;
    Numpad4, "numpad_4", 0x64, false, false;
    Numpad5, "numpad_5", 0x65, false, false;
    Numpad6, "numpad_6", 0x66, false, false;
    Numpad7, "numpad_7", 0x67, false, false;
    Numpad8, "numpad_8", 0x68, false, false;
    Numpad9, "numpad_9", 0x69, false, false;
    NumpadAdd, "numpad_add", 0x6B, false, false;
    NumpadSubtract, "numpad_subtract", 0x6D, false, false;
    NumpadMultiply, "numpad_multiply", 0x6A, false, false;
    NumpadDivide, "numpad_divide", 0x6F, true, false;
    NumpadDecimal, "numpad_decimal", 0x6E, false, false;
    NumpadEnter, "numpad_enter", 0x0D, true, false;

    Semicolon, "semicolon", 0xBA, false, false;
    Equal, "equal", 0xBB, false, false;
    Comma, "comma", 0xBC, false, false;
    Minus, "minus", 0xBD, false, false;
    Period, "period", 0xBE, false, false;
    Slash, "slash", 0xBF, false, false;
    Backquote, "backquote", 0xC0, false, false;
    BracketLeft, "bracket_left", 0xDB, false, false;
    Backslash, "backslash", 0xDC, false, false;
    BracketRight, "bracket_right", 0xDD, false, false;
    Quote, "quote", 0xDE, false, false;
    Oem102, "oem_102", 0xE2, false, false;

    F1, "f1", 0x70, false, false;
    F2, "f2", 0x71, false, false;
    F3, "f3", 0x72, false, false;
    F4, "f4", 0x73, false, false;
    F5, "f5", 0x74, false, false;
    F6, "f6", 0x75, false, false;
    F7, "f7", 0x76, false, false;
    F8, "f8", 0x77, false, false;
    F9, "f9", 0x78, false, false;
    F10, "f10", 0x79, false, false;
    F11, "f11", 0x7A, false, false;
    F12, "f12", 0x7B, false, false;
}

impl Key {
    fn name(self) -> &'static str {
        self.info().name
    }

    fn virtual_key(self) -> u16 {
        self.info().virtual_key
    }

    fn is_extended(self) -> bool {
        self.info().extended
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        ALL_KEYS.iter().copied().find(|key| key.name() == name)
    }

    pub(crate) fn is_modifier(self) -> bool {
        self.info().modifier
    }
}

impl fmt::Display for Key {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardAction {
    TypeText,
    Press,
    KeyDown,
    KeyUp,
    Shortcut,
}

impl fmt::Display for KeyboardAction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::TypeText => "text input",
            Self::Press => "key press",
            Self::KeyDown => "key down",
            Self::KeyUp => "key up",
            Self::Shortcut => "keyboard shortcut",
        };
        formatter.write_str(name)
    }
}

#[derive(Debug, Error)]
pub enum KeyboardError {
    #[error("keyboard input is supported only on Windows")]
    UnsupportedPlatform,

    #[error("{action} failed: {message}")]
    Failed {
        action: KeyboardAction,
        message: String,
    },
}

/// `text`의 문자를 키보드 레이아웃과 무관하게 넣는다.
///
/// 빈 문자열과 널 문자는 거부한다. `\n`, `\r\n`, `\r`은 CR 한 글자로 넣는다.
pub fn type_text(text: &str) -> Result<(), KeyboardError> {
    dispatch(Request::TypeText { text })
}

/// `key`를 눌렀다가 바로 뗀다.
pub fn press(key: Key) -> Result<(), KeyboardError> {
    dispatch(Request::Press { key })
}

/// `key`를 누른 채로 둔다.
pub fn key_down(key: Key) -> Result<(), KeyboardError> {
    dispatch(Request::KeyDown { key })
}

/// `key`를 뗀다.
pub fn key_up(key: Key) -> Result<(), KeyboardError> {
    dispatch(Request::KeyUp { key })
}

/// `modifiers`를 순서대로 누른 뒤 `key`를 누르고 떼고, 수정 키를 역순으로 뗀다.
///
/// `modifiers`는 비어 있을 수 없고, 수정 키만 중복 없이 담아야 한다.
/// `key`는 그 수정 키와 달라야 한다.
pub fn shortcut(modifiers: &[Key], key: Key) -> Result<(), KeyboardError> {
    dispatch(Request::Shortcut { modifiers, key })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request<'a> {
    TypeText { text: &'a str },
    Press { key: Key },
    KeyDown { key: Key },
    KeyUp { key: Key },
    Shortcut { modifiers: &'a [Key], key: Key },
}

impl Request<'_> {
    fn action(self) -> KeyboardAction {
        match self {
            Self::TypeText { .. } => KeyboardAction::TypeText,
            Self::Press { .. } => KeyboardAction::Press,
            Self::KeyDown { .. } => KeyboardAction::KeyDown,
            Self::KeyUp { .. } => KeyboardAction::KeyUp,
            Self::Shortcut { .. } => KeyboardAction::Shortcut,
        }
    }

    fn check_arguments(self) -> Result<(), KeyboardError> {
        match self {
            Self::TypeText { text } => reject_invalid_text(text),
            Self::Shortcut { modifiers, key } => validate_shortcut(modifiers, key),
            Self::Press { .. } | Self::KeyDown { .. } | Self::KeyUp { .. } => Ok(()),
        }
    }
}

fn dispatch(request: Request<'_>) -> Result<(), KeyboardError> {
    request.check_arguments()?;

    #[cfg(windows)]
    {
        windows::execute(request)
    }
    #[cfg(not(windows))]
    {
        let _ = request;
        Err(KeyboardError::UnsupportedPlatform)
    }
}

fn failed(action: KeyboardAction, message: impl Into<String>) -> KeyboardError {
    KeyboardError::Failed {
        action,
        message: message.into(),
    }
}

fn reject_invalid_text(text: &str) -> Result<(), KeyboardError> {
    if text.is_empty() {
        return Err(failed(KeyboardAction::TypeText, "text is empty"));
    }
    if text.chars().any(|ch| ch == '\0') {
        return Err(failed(
            KeyboardAction::TypeText,
            "text contains a null character",
        ));
    }
    Ok(())
}

fn validate_shortcut(modifiers: &[Key], key: Key) -> Result<(), KeyboardError> {
    if modifiers.is_empty() {
        return Err(failed(
            KeyboardAction::Shortcut,
            "shortcut needs a modifier",
        ));
    }

    for (index, modifier) in modifiers.iter().copied().enumerate() {
        if !modifier.is_modifier() {
            return Err(failed(
                KeyboardAction::Shortcut,
                format!("{modifier} is not a modifier"),
            ));
        }
        if modifiers[..index].contains(&modifier) {
            return Err(failed(
                KeyboardAction::Shortcut,
                format!("{modifier} is repeated"),
            ));
        }
        if modifier == key {
            return Err(failed(
                KeyboardAction::Shortcut,
                format!("{key} is both a modifier and the shortcut key"),
            ));
        }
    }

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlannedEvent {
    Unicode { unit: u16, down: bool },
    VirtualKey { key: Key, down: bool },
}

fn plan(request: Request<'_>) -> Result<Vec<PlannedEvent>, KeyboardError> {
    request.check_arguments()?;

    match request {
        Request::TypeText { text } => plan_text(text),
        Request::Press { key } => Ok(vec![virtual_key(key, true), virtual_key(key, false)]),
        Request::KeyDown { key } => Ok(vec![virtual_key(key, true)]),
        Request::KeyUp { key } => Ok(vec![virtual_key(key, false)]),
        Request::Shortcut { modifiers, key } => plan_shortcut(modifiers, key),
    }
}

fn plan_text(text: &str) -> Result<Vec<PlannedEvent>, KeyboardError> {
    reject_invalid_text(text)?;

    let mut events = Vec::with_capacity(text.len().saturating_mul(2));
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let ch = if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            '\r'
        } else if ch == '\n' {
            '\r'
        } else {
            ch
        };

        let mut units = [0u16; 2];
        for unit in ch.encode_utf16(&mut units) {
            events.push(PlannedEvent::Unicode {
                unit: *unit,
                down: true,
            });
            events.push(PlannedEvent::Unicode {
                unit: *unit,
                down: false,
            });
        }
    }

    Ok(events)
}

fn plan_shortcut(modifiers: &[Key], key: Key) -> Result<Vec<PlannedEvent>, KeyboardError> {
    validate_shortcut(modifiers, key)?;

    let mut events = Vec::with_capacity(modifiers.len() * 2 + 2);
    for modifier in modifiers {
        events.push(virtual_key(*modifier, true));
    }
    events.push(virtual_key(key, true));
    events.push(virtual_key(key, false));
    for modifier in modifiers.iter().rev() {
        events.push(virtual_key(*modifier, false));
    }
    Ok(events)
}

fn virtual_key(key: Key, down: bool) -> PlannedEvent {
    PlannedEvent::VirtualKey { key, down }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn unicode_taps(ch: char) -> Vec<PlannedEvent> {
        let mut units = [0u16; 2];
        let mut events = Vec::new();
        for unit in ch.encode_utf16(&mut units) {
            events.push(PlannedEvent::Unicode {
                unit: *unit,
                down: true,
            });
            events.push(PlannedEvent::Unicode {
                unit: *unit,
                down: false,
            });
        }
        events
    }

    #[test]
    fn standard_virtual_keys_match_windows_codes() {
        assert_eq!(Key::Enter.virtual_key(), 0x0D);
        assert!(!Key::Enter.is_extended());
        assert_eq!(Key::NumpadEnter.virtual_key(), 0x0D);
        assert!(Key::NumpadEnter.is_extended());
        assert_eq!(Key::Tab.virtual_key(), 0x09);
        assert_eq!(Key::Ctrl.virtual_key(), 0x11);
        assert_eq!(Key::LCtrl.virtual_key(), 0xA2);
        assert!(!Key::LCtrl.is_extended());
        assert!(Key::RCtrl.is_extended());
        assert!(Key::RAlt.is_extended());
        assert!(!Key::RShift.is_extended());
        assert!(Key::Left.is_extended());
        assert!(Key::Up.is_extended());
        assert!(Key::Insert.is_extended());
        assert!(Key::Delete.is_extended());
        assert!(Key::NumpadDivide.is_extended());
        assert!(!Key::NumpadAdd.is_extended());
        assert!(Key::LWin.is_extended());
        assert_eq!(Key::A.virtual_key(), u16::from(b'A'));
        assert_eq!(Key::Digit0.virtual_key(), u16::from(b'0'));
        assert_eq!(Key::Numpad0.virtual_key(), 0x60);
        assert_eq!(Key::F1.virtual_key(), 0x70);
        assert_eq!(Key::F12.virtual_key(), 0x7B);
        assert_eq!(Key::Hangul.virtual_key(), 0x15);
        assert_eq!(Key::Hanja.virtual_key(), 0x19);
        assert_eq!(Key::Oem102.virtual_key(), 0xE2);
        assert!(Key::Ctrl.is_modifier());
        assert!(Key::RWin.is_modifier());
        assert!(!Key::Enter.is_modifier());
        assert!(!Key::A.is_modifier());
        assert_eq!(Key::PageUp.to_string(), "page_up");
    }

    #[test]
    fn key_codes_and_names_do_not_alias() {
        assert_eq!(ALL_KEYS.len(), 110);

        let mut seen_codes = BTreeSet::new();
        let mut seen_names = BTreeSet::new();
        for key in ALL_KEYS {
            let code = (key.virtual_key(), key.is_extended());
            assert!(seen_codes.insert(code), "{key} reuses {code:?}");
            assert!(seen_names.insert(key.name()), "{key} reuses a name");
            assert!(!key.name().is_empty(), "{key}");
        }
    }

    #[test]
    fn text_uses_unicode_and_key_press_uses_virtual_keys() {
        let typed = plan(Request::TypeText { text: "A" }).expect("text");
        assert_eq!(typed, unicode_taps('A'));
        assert!(matches!(
            typed[0],
            PlannedEvent::Unicode {
                unit: 0x41,
                down: true
            }
        ));

        let pressed = plan(Request::Press { key: Key::A }).expect("press");
        assert_eq!(
            pressed,
            vec![virtual_key(Key::A, true), virtual_key(Key::A, false)]
        );

        let tab_text = plan(Request::TypeText { text: "\t" }).expect("tab text");
        assert_eq!(tab_text, unicode_taps('\t'));
        let tab_key = plan(Request::Press { key: Key::Tab }).expect("tab key");
        assert_eq!(
            tab_key,
            vec![virtual_key(Key::Tab, true), virtual_key(Key::Tab, false)]
        );
    }

    #[test]
    fn newlines_in_text_become_one_carriage_return() {
        let newline = plan(Request::TypeText { text: "\n" }).expect("lf");
        let cr = plan(Request::TypeText { text: "\r" }).expect("cr");
        let crlf = plan(Request::TypeText { text: "\r\n" }).expect("crlf");
        assert_eq!(newline, unicode_taps('\r'));
        assert_eq!(cr, newline);
        assert_eq!(crlf, newline);

        let mixed = plan(Request::TypeText { text: "a\r\nb\nc" }).expect("mixed");
        let mut expected = unicode_taps('a');
        expected.extend(unicode_taps('\r'));
        expected.extend(unicode_taps('b'));
        expected.extend(unicode_taps('\r'));
        expected.extend(unicode_taps('c'));
        assert_eq!(mixed, expected);

        let enter = plan(Request::Press { key: Key::Enter }).expect("enter");
        assert!(matches!(
            enter[0],
            PlannedEvent::VirtualKey {
                key: Key::Enter,
                down: true
            }
        ));
    }

    #[test]
    fn text_preserves_non_latin_characters_and_surrogate_pairs() {
        let korean = plan(Request::TypeText { text: "안녕" }).expect("korean");
        let mut expected = Vec::new();
        for ch in "안녕".chars() {
            expected.extend(unicode_taps(ch));
        }
        assert_eq!(korean, expected);
        assert_eq!(expected.len(), 4);

        let emoji = plan(Request::TypeText { text: "😀" }).expect("emoji");
        assert_eq!(emoji, unicode_taps('😀'));
        assert_eq!(emoji.len(), 4);
        assert!(matches!(emoji[0], PlannedEvent::Unicode { down: true, .. }));
        assert_ne!(emoji[0], emoji[2]);
    }

    #[test]
    fn key_down_and_key_up_are_single_events() {
        let down = plan(Request::KeyDown { key: Key::Shift }).expect("down");
        assert_eq!(down, vec![virtual_key(Key::Shift, true)]);

        let up = plan(Request::KeyUp { key: Key::Shift }).expect("up");
        assert_eq!(up, vec![virtual_key(Key::Shift, false)]);
    }

    #[test]
    fn shortcut_presses_modifiers_around_the_key_and_releases_in_reverse() {
        let chord = plan(Request::Shortcut {
            modifiers: &[Key::Ctrl, Key::Shift, Key::Alt],
            key: Key::Delete,
        })
        .expect("shortcut");
        assert_eq!(
            chord,
            vec![
                virtual_key(Key::Ctrl, true),
                virtual_key(Key::Shift, true),
                virtual_key(Key::Alt, true),
                virtual_key(Key::Delete, true),
                virtual_key(Key::Delete, false),
                virtual_key(Key::Alt, false),
                virtual_key(Key::Shift, false),
                virtual_key(Key::Ctrl, false),
            ]
        );

        let alt_tab = plan(Request::Shortcut {
            modifiers: &[Key::LAlt],
            key: Key::Tab,
        })
        .expect("alt tab");
        assert_eq!(
            alt_tab,
            vec![
                virtual_key(Key::LAlt, true),
                virtual_key(Key::Tab, true),
                virtual_key(Key::Tab, false),
                virtual_key(Key::LAlt, false),
            ]
        );
    }

    #[test]
    fn invalid_text_and_shortcuts_name_the_failing_action() {
        let empty = type_text("").expect_err("empty");
        assert!(
            matches!(
                empty,
                KeyboardError::Failed {
                    action: KeyboardAction::TypeText,
                    ..
                }
            ),
            "{empty}"
        );
        assert!(empty.to_string().contains("text is empty"), "{empty}");

        let nul = type_text("a\0b").expect_err("nul");
        assert!(nul.to_string().contains("null character"), "{nul}");

        let missing = shortcut(&[], Key::Enter).expect_err("missing");
        assert!(
            matches!(
                missing,
                KeyboardError::Failed {
                    action: KeyboardAction::Shortcut,
                    ..
                }
            ),
            "{missing}"
        );
        assert!(
            missing.to_string().contains("needs a modifier"),
            "{missing}"
        );

        let letter = shortcut(&[Key::A], Key::B).expect_err("letter");
        assert!(
            letter.to_string().contains("a is not a modifier"),
            "{letter}"
        );

        let repeated = shortcut(&[Key::Ctrl, Key::Shift, Key::Ctrl], Key::C).expect_err("repeat");
        assert!(
            repeated.to_string().contains("ctrl is repeated"),
            "{repeated}"
        );

        let both = shortcut(&[Key::Ctrl, Key::Shift], Key::Shift).expect_err("both");
        assert!(
            both.to_string()
                .contains("shift is both a modifier and the shortcut key"),
            "{both}"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn keyboard_input_requires_windows() {
        let typed = type_text("a").expect_err("text");
        let pressed = press(Key::Enter).expect_err("press");
        let down = key_down(Key::Tab).expect_err("down");
        let up = key_up(Key::Tab).expect_err("up");
        let chord = shortcut(&[Key::Ctrl], Key::C).expect_err("shortcut");

        for error in [typed, pressed, down, up, chord] {
            assert!(
                matches!(error, KeyboardError::UnsupportedPlatform),
                "{error}"
            );
        }
    }
}
