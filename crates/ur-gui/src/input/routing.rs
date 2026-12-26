//! Decides who reacts to a shortcut when several places ask for the same one.
//!
//! Ported from `imgui.cpp`: `SetShortcutRouting`, `CalcRoutingScore`, `UpdateKeyRoutingTable`.

use super::{Input, Key, KeyChord, Modifiers};
use crate::id::Id;
use crate::text::FastMap;

/// Whose press of a key or button is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    /// Only if it belongs to nobody.
    None,
    /// If it belongs to this item or window, or to nobody.
    Id(Id),
}

/// When a [shortcut](crate::Ui::shortcut_with) applies. If several places ask for the same one,
/// the one with the highest priority gets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Route {
    /// The window or one of its children has the focus. Among those that apply, the innermost
    /// window wins.
    #[default]
    Focused,
    /// Always, unless a focused window or an active item uses it.
    Global,
    /// Always, even if a focused window would use it, but not while an item is active that
    /// takes keyboard input.
    GlobalOverFocused,
    /// Always, even over an active item.
    GlobalOverActive,
    /// Always, and without keeping anyone else from reacting too.
    Unfiltered,
}

/// What the decision depends on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RouteContext<'a> {
    /// The focused window and its ancestors, from the inside out.
    pub focus_path: &'a [Id],
    pub active: Option<Id>,
    /// The active item wants to have the whole keyboard.
    pub active_uses_keyboard: bool,
    /// The active item takes text.
    pub wants_text: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Entry {
    /// Who asked with the highest score in the last frame, and has the shortcut in this one.
    current: Option<Id>,
    next: Option<Id>,
    next_score: u16,
}

#[derive(Debug, Default)]
pub(crate) struct Router {
    entries: FastMap<KeyChord, Entry>,
}

impl Router {
    /// Puts the requests of the last frame into effect.
    pub fn begin_frame(&mut self, input: &mut Input) {
        self.entries.retain(|chord, entry| {
            entry.current = entry.next.take();
            entry.next_score = 0;
            if let Some(id) = entry.current
                && chord.modifiers == input.modifiers()
                && !input.key_has_owner(chord.key)
            {
                input.route_key_to(chord.key, id);
            }
            entry.current.is_some()
        });
    }

    /// All shortcuts that somebody asked for, and who has them.
    pub fn routes(&self) -> impl Iterator<Item = (KeyChord, Option<Id>)> {
        let entries = self.entries.iter();
        entries.map(|(chord, entry)| (*chord, entry.current))
    }

    /// Asks for a shortcut on behalf of `owner`. Returns whether it has it in this frame, which
    /// is decided by what everyone asked for in the last one.
    pub fn request(
        &mut self,
        chord: KeyChord,
        route: Route,
        owner: Id,
        context: RouteContext<'_>,
    ) -> bool {
        if route == Route::Unfiltered {
            return true;
        }
        if context.active.is_some_and(|active| active != owner) {
            if context.wants_text && may_type(chord) {
                return false;
            }
            if context.active_uses_keyboard && route != Route::GlobalOverActive {
                return false;
            }
        }
        let score = score(route, owner, context);
        if score == 0 {
            return false;
        }
        let entry = self.entries.entry(chord).or_default();
        if score > entry.next_score {
            entry.next = Some(owner);
            entry.next_score = score;
        }
        entry.current == Some(owner)
    }
}

/// The highest score wins, and 0 stands for not at all.
fn score(route: Route, owner: Id, context: RouteContext<'_>) -> u16 {
    match route {
        Route::GlobalOverActive => 400,
        _ if context.active == Some(owner) => 300,
        Route::GlobalOverFocused => 200,
        Route::Focused => context
            .focus_path
            .iter()
            .position(|id| *id == owner)
            .map_or(0, |depth| 199 - depth.min(98) as u16),
        Route::Global | Route::Unfiltered => 1,
    }
}

/// Whether pressing the chord could be meant to type a character. Ctrl with Alt can, since that
/// is what AltGr is on some systems.
pub(super) fn may_type(chord: KeyChord) -> bool {
    let modifiers = chord.modifiers;
    let is_command = modifiers.contains(Modifiers::CTRL) && !modifiers.contains(Modifiers::ALT)
        || cfg!(target_os = "macos") && modifiers.intersects(Modifiers::CTRL | Modifiers::SUPER);
    !is_command && Key::may_type(chord.key)
}
