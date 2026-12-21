//! What a platform backend reports: mouse, keyboard, text and focus.
//!
//! Ported from `imgui.h`, "ImGuiKey", "ImGuiMouseButton" and the `Add*Event` functions of
//! `ImGuiIO`. Upstream has a function for each kind of event, here they are one type. The
//! queue that spreads them over frames comes with the context.

use crate::math::Vec2;

/// Something that happened since the last event.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// The mouse is at this position, in logical pixels.
    MouseMove {
        pos: Vec2,
    },
    /// The mouse has left the window, and no button is held that would keep it captured.
    MouseLeave,
    MouseButton {
        button: MouseButton,
        pressed: bool,
    },
    MouseWheel {
        delta: WheelDelta,
    },
    /// A key went down or up, or is repeated while it is held (`pressed` again).
    Key {
        key: Key,
        pressed: bool,
    },
    /// These modifiers are held now, whichever keys they come from.
    Modifiers(Modifiers),
    /// Text was typed. It contains no control characters.
    Text(String),
    /// An input method is composing text, which is not part of the document yet. It replaces
    /// the previous composition; an empty one ends it.
    Compose {
        text: String,
        /// The selected bytes, or the position of the cursor when the range is empty. `None`
        /// hides the cursor.
        cursor: Option<(usize, usize)>,
    },
    /// The window has gained or lost the keyboard focus. When it is lost, the releases of
    /// keys that are held will not be reported.
    Focus(bool),
}

/// How far the content should move: positive values move it right and down, which reveals
/// what is further left and up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelDelta {
    /// Notches of a mouse wheel.
    Lines(Vec2),
    /// Logical pixels, from devices that scroll smoothly.
    Pixels(Vec2),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    /// The first extra button, usually "back".
    X1,
    /// The second extra button, usually "forward".
    X2,
}

bitflags::bitflags! {
    /// Modifier keys that are held.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct Modifiers: u8 {
        const CTRL = 1 << 0;
        const SHIFT = 1 << 1;
        const ALT = 1 << 2;
        /// The Windows key, or Command on macOS.
        const SUPER = 1 << 3;
    }
}

/// A key, named after what it does in the current keyboard layout: `Key::A` is the key that
/// types an "a", wherever it is.
///
/// Where a layout has no Latin letters, the letter keys are those of a US keyboard, so that
/// shortcuts such as Ctrl+C work there as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[rustfmt::skip]
pub enum Key {
    Tab,
    LeftArrow, RightArrow, UpArrow, DownArrow,
    PageUp, PageDown, Home, End,
    Insert, Delete, Backspace,
    Space, Enter, Escape,
    LeftCtrl, LeftShift, LeftAlt, LeftSuper,
    RightCtrl, RightShift, RightAlt, RightSuper,
    /// Opens the context menu.
    Menu,
    Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    F13, F14, F15, F16, F17, F18, F19, F20, F21, F22, F23, F24,
    Apostrophe, Comma, Minus, Period, Slash, Semicolon, Equal,
    LeftBracket, Backslash, RightBracket, GraveAccent,
    CapsLock, ScrollLock, NumLock, PrintScreen, Pause,
    Keypad0, Keypad1, Keypad2, Keypad3, Keypad4,
    Keypad5, Keypad6, Keypad7, Keypad8, Keypad9,
    KeypadDecimal, KeypadDivide, KeypadMultiply, KeypadSubtract, KeypadAdd,
    KeypadEnter, KeypadEqual,
    /// Often called "browser back", on some keyboards.
    AppBack,
    AppForward,
    /// The extra key next to the left shift key of keyboards that are not American.
    Oem102,
}
