//! Which [`Key`] a key of winit is.

use ur_gui::input::Key;
use winit::keyboard::{Key as Logical, KeyCode, KeyLocation, NamedKey, PhysicalKey};

/// Finds the key by what it does in the current layout, or else by its position.
///
/// `logical` is affected by modifiers and `unmodified` is not. A key has to stay the same
/// whatever modifiers are held, so `unmodified` decides, except on the keypad, where it
/// ignores Num Lock.
pub(crate) fn translate(
    logical: &Logical,
    unmodified: &Logical,
    physical: PhysicalKey,
    location: KeyLocation,
) -> Option<Key> {
    let by_function = match location {
        KeyLocation::Numpad => match logical {
            Logical::Named(NamedKey::Enter) => Some(Key::KeypadEnter),
            Logical::Named(name) => named(*name, location),
            // The digits of the keypad are not those of the rest of the keyboard.
            _ => None,
        },
        _ => match unmodified {
            Logical::Named(name) => named(*name, location),
            Logical::Character(text) => character(text),
            _ => None,
        },
    };
    by_function.or_else(|| match physical {
        PhysicalKey::Code(code) => position(code),
        PhysicalKey::Unidentified(_) => None,
    })
}

fn named(name: NamedKey, location: KeyLocation) -> Option<Key> {
    let side = |left, right| match location {
        KeyLocation::Right => right,
        _ => left,
    };
    Some(match name {
        NamedKey::Enter => Key::Enter,
        NamedKey::Control => side(Key::LeftCtrl, Key::RightCtrl),
        NamedKey::Shift => side(Key::LeftShift, Key::RightShift),
        NamedKey::Alt => side(Key::LeftAlt, Key::RightAlt),
        NamedKey::AltGraph => Key::RightAlt,
        NamedKey::Super | NamedKey::Meta => side(Key::LeftSuper, Key::RightSuper),
        NamedKey::Tab => Key::Tab,
        NamedKey::ArrowLeft => Key::LeftArrow,
        NamedKey::ArrowRight => Key::RightArrow,
        NamedKey::ArrowUp => Key::UpArrow,
        NamedKey::ArrowDown => Key::DownArrow,
        NamedKey::PageUp => Key::PageUp,
        NamedKey::PageDown => Key::PageDown,
        NamedKey::Home => Key::Home,
        NamedKey::End => Key::End,
        NamedKey::Insert => Key::Insert,
        NamedKey::Delete => Key::Delete,
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Space => Key::Space,
        NamedKey::Escape => Key::Escape,
        NamedKey::ContextMenu => Key::Menu,
        NamedKey::CapsLock => Key::CapsLock,
        NamedKey::ScrollLock => Key::ScrollLock,
        NamedKey::NumLock => Key::NumLock,
        NamedKey::PrintScreen => Key::PrintScreen,
        NamedKey::Pause => Key::Pause,
        NamedKey::BrowserBack => Key::AppBack,
        NamedKey::BrowserForward => Key::AppForward,
        NamedKey::F1 => Key::F1,
        NamedKey::F2 => Key::F2,
        NamedKey::F3 => Key::F3,
        NamedKey::F4 => Key::F4,
        NamedKey::F5 => Key::F5,
        NamedKey::F6 => Key::F6,
        NamedKey::F7 => Key::F7,
        NamedKey::F8 => Key::F8,
        NamedKey::F9 => Key::F9,
        NamedKey::F10 => Key::F10,
        NamedKey::F11 => Key::F11,
        NamedKey::F12 => Key::F12,
        NamedKey::F13 => Key::F13,
        NamedKey::F14 => Key::F14,
        NamedKey::F15 => Key::F15,
        NamedKey::F16 => Key::F16,
        NamedKey::F17 => Key::F17,
        NamedKey::F18 => Key::F18,
        NamedKey::F19 => Key::F19,
        NamedKey::F20 => Key::F20,
        NamedKey::F21 => Key::F21,
        NamedKey::F22 => Key::F22,
        NamedKey::F23 => Key::F23,
        NamedKey::F24 => Key::F24,
        _ => return None,
    })
}

fn character(text: &str) -> Option<Key> {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    Some(match c.to_ascii_lowercase() {
        'a' => Key::A,
        'b' => Key::B,
        'c' => Key::C,
        'd' => Key::D,
        'e' => Key::E,
        'f' => Key::F,
        'g' => Key::G,
        'h' => Key::H,
        'i' => Key::I,
        'j' => Key::J,
        'k' => Key::K,
        'l' => Key::L,
        'm' => Key::M,
        'n' => Key::N,
        'o' => Key::O,
        'p' => Key::P,
        'q' => Key::Q,
        'r' => Key::R,
        's' => Key::S,
        't' => Key::T,
        'u' => Key::U,
        'v' => Key::V,
        'w' => Key::W,
        'x' => Key::X,
        'y' => Key::Y,
        'z' => Key::Z,
        '0' => Key::Digit0,
        '1' => Key::Digit1,
        '2' => Key::Digit2,
        '3' => Key::Digit3,
        '4' => Key::Digit4,
        '5' => Key::Digit5,
        '6' => Key::Digit6,
        '7' => Key::Digit7,
        '8' => Key::Digit8,
        '9' => Key::Digit9,
        '\'' => Key::Apostrophe,
        ',' => Key::Comma,
        '-' => Key::Minus,
        '.' => Key::Period,
        '/' => Key::Slash,
        ';' => Key::Semicolon,
        '=' => Key::Equal,
        '[' => Key::LeftBracket,
        '\\' => Key::Backslash,
        ']' => Key::RightBracket,
        '`' => Key::GraveAccent,
        ' ' => Key::Space,
        _ => return None,
    })
}

/// The key at a position of a US keyboard. Only keys that type something are needed: the
/// others are the same in every layout.
fn position(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::Digit0 => Key::Digit0,
        KeyCode::Digit1 => Key::Digit1,
        KeyCode::Digit2 => Key::Digit2,
        KeyCode::Digit3 => Key::Digit3,
        KeyCode::Digit4 => Key::Digit4,
        KeyCode::Digit5 => Key::Digit5,
        KeyCode::Digit6 => Key::Digit6,
        KeyCode::Digit7 => Key::Digit7,
        KeyCode::Digit8 => Key::Digit8,
        KeyCode::Digit9 => Key::Digit9,
        KeyCode::KeyA => Key::A,
        KeyCode::KeyB => Key::B,
        KeyCode::KeyC => Key::C,
        KeyCode::KeyD => Key::D,
        KeyCode::KeyE => Key::E,
        KeyCode::KeyF => Key::F,
        KeyCode::KeyG => Key::G,
        KeyCode::KeyH => Key::H,
        KeyCode::KeyI => Key::I,
        KeyCode::KeyJ => Key::J,
        KeyCode::KeyK => Key::K,
        KeyCode::KeyL => Key::L,
        KeyCode::KeyM => Key::M,
        KeyCode::KeyN => Key::N,
        KeyCode::KeyO => Key::O,
        KeyCode::KeyP => Key::P,
        KeyCode::KeyQ => Key::Q,
        KeyCode::KeyR => Key::R,
        KeyCode::KeyS => Key::S,
        KeyCode::KeyT => Key::T,
        KeyCode::KeyU => Key::U,
        KeyCode::KeyV => Key::V,
        KeyCode::KeyW => Key::W,
        KeyCode::KeyX => Key::X,
        KeyCode::KeyY => Key::Y,
        KeyCode::KeyZ => Key::Z,
        KeyCode::Quote => Key::Apostrophe,
        KeyCode::Comma => Key::Comma,
        KeyCode::Minus => Key::Minus,
        KeyCode::Period => Key::Period,
        KeyCode::Slash => Key::Slash,
        KeyCode::Semicolon => Key::Semicolon,
        KeyCode::Equal => Key::Equal,
        KeyCode::BracketLeft => Key::LeftBracket,
        KeyCode::Backslash => Key::Backslash,
        KeyCode::BracketRight => Key::RightBracket,
        KeyCode::Backquote => Key::GraveAccent,
        KeyCode::IntlBackslash => Key::Oem102,
        KeyCode::Space => Key::Space,
        KeyCode::Numpad0 => Key::Keypad0,
        KeyCode::Numpad1 => Key::Keypad1,
        KeyCode::Numpad2 => Key::Keypad2,
        KeyCode::Numpad3 => Key::Keypad3,
        KeyCode::Numpad4 => Key::Keypad4,
        KeyCode::Numpad5 => Key::Keypad5,
        KeyCode::Numpad6 => Key::Keypad6,
        KeyCode::Numpad7 => Key::Keypad7,
        KeyCode::Numpad8 => Key::Keypad8,
        KeyCode::Numpad9 => Key::Keypad9,
        KeyCode::NumpadDecimal => Key::KeypadDecimal,
        KeyCode::NumpadComma => Key::KeypadDecimal,
        KeyCode::NumpadDivide => Key::KeypadDivide,
        KeyCode::NumpadMultiply => Key::KeypadMultiply,
        KeyCode::NumpadSubtract => Key::KeypadSubtract,
        KeyCode::NumpadAdd => Key::KeypadAdd,
        KeyCode::NumpadEnter => Key::KeypadEnter,
        KeyCode::NumpadEqual => Key::KeypadEqual,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(unmodified: &str, code: KeyCode) -> Option<Key> {
        let key = Logical::Character(unmodified.into());
        translate(&key, &key, PhysicalKey::Code(code), KeyLocation::Standard)
    }

    #[test]
    fn letters_follow_the_layout() {
        assert_eq!(typed("a", KeyCode::KeyA), Some(Key::A));
        // French and German keyboards.
        assert_eq!(typed("a", KeyCode::KeyQ), Some(Key::A));
        assert_eq!(typed("z", KeyCode::KeyY), Some(Key::Z));
        // Cyrillic letters and accents have no key of their own.
        assert_eq!(typed("с", KeyCode::KeyC), Some(Key::C));
        assert_eq!(typed("é", KeyCode::Digit2), Some(Key::Digit2));
        assert_eq!(typed("ä", KeyCode::Quote), Some(Key::Apostrophe));
    }

    #[test]
    fn modifiers_do_not_change_a_key() {
        let key = translate(
            &Logical::Character(":".into()),
            &Logical::Character(";".into()),
            PhysicalKey::Code(KeyCode::Semicolon),
            KeyLocation::Standard,
        );
        assert_eq!(key, Some(Key::Semicolon));
    }

    #[test]
    fn keypad_depends_on_num_lock() {
        let left = Logical::Named(NamedKey::ArrowLeft);
        let four = Logical::Character("4".into());
        let code = PhysicalKey::Code(KeyCode::Numpad4);
        let on = translate(&four, &left, code, KeyLocation::Numpad);
        assert_eq!(on, Some(Key::Keypad4));
        let off = translate(&left, &left, code, KeyLocation::Numpad);
        assert_eq!(off, Some(Key::LeftArrow));
        let enter = Logical::Named(NamedKey::Enter);
        let code = PhysicalKey::Code(KeyCode::NumpadEnter);
        let enter = translate(&enter, &enter, code, KeyLocation::Numpad);
        assert_eq!(enter, Some(Key::KeypadEnter));
    }

    #[test]
    fn sides_and_remapped_keys() {
        let translate = |name, code, location| {
            let key = Logical::Named(name);
            translate(&key, &key, PhysicalKey::Code(code), location)
        };
        assert_eq!(
            translate(NamedKey::Shift, KeyCode::ShiftRight, KeyLocation::Right),
            Some(Key::RightShift)
        );
        // Caps Lock turned into Escape by the system.
        assert_eq!(
            translate(NamedKey::Escape, KeyCode::CapsLock, KeyLocation::Standard),
            Some(Key::Escape)
        );
    }
}
