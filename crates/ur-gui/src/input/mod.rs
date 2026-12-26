//! What a platform backend reports: mouse, keyboard, text and focus.
//!
//! Ported from `imgui.h`, "ImGuiKey", "ImGuiMouseButton" and the `Add*Event` functions of
//! `ImGuiIO`, and from `imgui.cpp`, "INPUTS". Upstream has a function for each kind of event,
//! here they are one type. [`Input`] spreads them over frames and answers questions about the
//! current one; [`Ui::shortcut`](crate::Ui::shortcut) decides who gets a key.

mod describe;
mod routing;
mod state;

pub use routing::Route;
pub(crate) use routing::{Owner, RouteContext, Router};
pub use state::Input;

use crate::ViewportId;
use crate::math::Vec2;

/// Something that happened since the last event.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// The mouse is at this position, in logical pixels, counted from the upper left corner of the
    /// application's window.
    MouseMove {
        pos: Vec2,
    },
    /// The mouse has left the window, and no button is held that would keep it captured.
    MouseLeave,
    /// Which window is under the mouse, not counting any with
    /// [`ViewportFlags::NO_INPUTS`](crate::ViewportFlags::NO_INPUTS). `None` if the platform does not
    /// know, as while a button is held. Then ur-gui goes by where the windows are and which one had
    /// the focus last.
    MouseViewport(Option<ViewportId>),
    MouseButton {
        button: MouseButton,
        pressed: bool,
    },
    /// A finger has touched the screen, at the position of the [`MouseMove`](Self::MouseMove) that
    /// has to come right before. From here on it is the left mouse button: its movements are those of
    /// the mouse, and when it is lifted, the button is released and the mouse leaves.
    ///
    /// Unlike a mouse, it was not over anything before. So what is below it gets a frame to notice
    /// that it is hovered.
    TouchStart,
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
    /// The application has gained or lost the keyboard focus. When it is lost, the releases of
    /// keys that are held will not be reported. It makes no difference which one of the
    /// application's windows has it.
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

impl MouseButton {
    pub(crate) const ALL: [Self; 5] = [Self::Left, Self::Right, Self::Middle, Self::X1, Self::X2];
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
        /// The one most shortcuts use: Command on macOS, Ctrl elsewhere.
        const COMMAND = if cfg!(target_os = "macos") {
            Self::SUPER.bits()
        } else {
            Self::CTRL.bits()
        };
    }
}

/// A key and the modifiers held along with it: `Modifiers::COMMAND + Key::S`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub modifiers: Modifiers,
    pub key: Key,
}

/// As in a menu: `Ctrl+Shift+S`.
impl std::fmt::Display for KeyChord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let is_mac = cfg!(target_os = "macos");
        let names = [
            (Modifiers::CTRL, "Ctrl"),
            (Modifiers::ALT, if is_mac { "Option" } else { "Alt" }),
            (Modifiers::SHIFT, "Shift"),
            (Modifiers::SUPER, if is_mac { "Cmd" } else { "Super" }),
        ];
        for (modifier, name) in names {
            if self.modifiers.contains(modifier) {
                write!(f, "{name}+")?;
            }
        }
        write!(f, "{}", self.key)
    }
}

impl std::ops::Add<Key> for Modifiers {
    type Output = KeyChord;

    fn add(self, key: Key) -> KeyChord {
        KeyChord {
            modifiers: self,
            key,
        }
    }
}

impl From<Key> for KeyChord {
    fn from(key: Key) -> Self {
        Modifiers::empty() + key
    }
}

macro_rules! keys {
    ($($(#[$attribute:meta])* $key:ident),* $(,)?) => {
        /// A key, named after what it does in the current keyboard layout: `Key::A` is the key that
        /// types an "a", wherever it is.
        ///
        /// Where a layout has no Latin letters, the letter keys are those of a US keyboard, so that
        /// shortcuts such as Ctrl+C work there as well.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Key {
            $($(#[$attribute])* $key,)*
        }

        impl Key {
            /// All keys, for example for a list in which one can be chosen.
            pub const ALL: &[Self] = &[$(Self::$key),*];
        }
    };
}

#[rustfmt::skip]
keys! {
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

/// What is printed on the key.
impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use Key::*;
        let index = *self as usize;
        if (Digit0 as usize..=Digit9 as usize).contains(&index) {
            return write!(f, "{}", index - Digit0 as usize);
        }
        if (Keypad0 as usize..=Keypad9 as usize).contains(&index) {
            return write!(f, "Num {}", index - Keypad0 as usize);
        }
        f.write_str(match self {
            LeftArrow => "Left",
            RightArrow => "Right",
            UpArrow => "Up",
            DownArrow => "Down",
            PageUp => "Page Up",
            PageDown => "Page Down",
            LeftCtrl | RightCtrl => "Ctrl",
            LeftShift | RightShift => "Shift",
            LeftAlt | RightAlt => "Alt",
            LeftSuper | RightSuper => "Super",
            Apostrophe => "'",
            Comma => ",",
            Minus => "-",
            Period => ".",
            Slash => "/",
            Semicolon => ";",
            Equal => "=",
            LeftBracket => "[",
            Backslash => "\\",
            RightBracket => "]",
            GraveAccent => "`",
            CapsLock => "Caps Lock",
            ScrollLock => "Scroll Lock",
            NumLock => "Num Lock",
            PrintScreen => "Print Screen",
            KeypadDecimal => "Num .",
            KeypadDivide => "Num /",
            KeypadMultiply => "Num *",
            KeypadSubtract => "Num -",
            KeypadAdd => "Num +",
            KeypadEnter => "Num Enter",
            KeypadEqual => "Num =",
            AppBack => "Back",
            AppForward => "Forward",
            Oem102 => "<",
            // Letters, function keys and the like are called what they are.
            other => return write!(f, "{other:?}"),
        })
    }
}

impl Key {
    pub(crate) const COUNT: usize = Self::Oem102 as usize + 1;

    /// Whether it is one of those that [`Modifiers`] are about.
    pub(crate) fn is_modifier(self) -> bool {
        use Key::*;
        matches!(
            self,
            LeftCtrl
                | LeftShift
                | LeftAlt
                | LeftSuper
                | RightCtrl
                | RightShift
                | RightAlt
                | RightSuper
        )
    }

    /// Whether the key can type something when no modifier that prevents it is held.
    ///
    /// Ported from `ImGuiContext::KeysMayBeCharInput`.
    pub(crate) fn may_type(self) -> bool {
        use Key::*;
        let index = self as usize;
        self == Space
            || self == Oem102
            || (Digit0 as usize..=Z as usize).contains(&index)
            || (Apostrophe as usize..=GraveAccent as usize).contains(&index)
            || (Keypad0 as usize..=KeypadAdd as usize).contains(&index)
            || self == KeypadEqual
    }
}
