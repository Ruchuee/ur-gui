//! A log of what ur-gui does, for finding out why something happened.
//!
//! Ported from `imgui.cpp`, "DEBUG LOG WINDOW". The window itself is part of
//! [`debug_window`](crate::Ui::debug_window).

use std::collections::VecDeque;

bitflags::bitflags! {
    /// What is written to the log. See [`Context::set_log`](crate::Context::set_log).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct LogEvents: u32 {
        /// Mistakes in how ur-gui is used, such as several widgets with the same ID.
        const ERRORS = 1 << 0;
        /// Which item is being used, such as a button that is held.
        const ACTIVE = 1 << 1;
        /// Which window has the focus.
        const FOCUS = 1 << 2;
        /// Moving around with the keyboard.
        const NAVIGATION = 1 << 3;
        const POPUPS = 1 << 4;
        const DOCKING = 1 << 5;
        const VIEWPORTS = 1 << 6;
        /// Everything that comes from the platform.
        const INPUT = 1 << 7;
        /// Fonts that are found, and changes to the atlas.
        const TEXT = 1 << 8;
        const SELECTION = 1 << 9;
        const TABLES = 1 << 10;
        /// Which items of long lists are shown. This is written in every frame.
        const CLIPPER = 1 << 11;
        /// Who gets which shortcut.
        const SHORTCUTS = 1 << 12;
    }
}

impl LogEvents {
    /// Those that do not fill the log all the time.
    pub const USUAL: Self = Self::all()
        .difference(Self::CLIPPER)
        .difference(Self::SHORTCUTS);
}

impl Default for LogEvents {
    fn default() -> Self {
        Self::ERRORS
    }
}

/// Older lines are dropped.
const MAX_LINES: usize = 10_000;

#[derive(Debug, Default)]
pub(crate) struct Log {
    pub events: LogEvents,
    pub to_stderr: bool,
    lines: VecDeque<String>,
}

impl Log {
    pub fn push(&mut self, frame: u64, text: &str) {
        if self.to_stderr {
            eprintln!("[ur-gui] [{frame:05}] {text}");
        }
        if self.lines.len() == MAX_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(format!("[{frame:05}] {text}"));
    }

    pub fn lines(&self) -> &VecDeque<String> {
        &self.lines
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }
}

/// Writes a line, if anyone wants to know about that kind of event. The text is not even formatted
/// otherwise.
macro_rules! log {
    ($ui:expr, $event:ident, $($text:tt)+) => {
        if $ui.debug.log.events.contains($crate::debug::LogEvents::$event) {
            let text = format!($($text)+);
            let frame = $ui.frame_count;
            $ui.debug.log.push(frame, &text);
        }
    };
}
pub(crate) use log;
