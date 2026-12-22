//! Looking at the user interface from the outside: its text, its state, and where things come from.
//!
//! Ported from `imgui.cpp`, "LOGGING/CAPTURING", "METRICS/DEBUGGER WINDOW", "DEBUG LOG WINDOW" and
//! "OTHER DEBUG TOOLS". Upstream has a window for each of the last three. Here they are tabs of one,
//! see [`Ui::debug_window`](crate::Ui::debug_window).
//!
//! What the window shows of the parts of ur-gui is described by these themselves, as [`Entry`]s, so
//! that their fields can stay private.

mod capture;
mod drawing;
mod ids;
mod input;
mod log;
mod pick;
mod report;
mod text;
mod window;

use std::time::Instant;

pub(crate) use capture::Capture;
pub use log::LogEvents;
pub(crate) use log::log;
pub(crate) use report::Entry;

use crate::Ui;
use crate::context::FrameOutput;
use crate::draw::DrawData;
use crate::id::Id;
use crate::input::KeyChord;
use crate::math::{Color, Rect, Vec2};
use crate::style::Col;
use crate::texture::TextureId;
use crate::viewport::ViewportId;

/// What marks something on the screen that the debug window is about.
const HIGHLIGHT: Color = Color::rgb(0.2, 1.0, 0.3);

/// A color that is shown to be used blinks for this many seconds.
const FLASH_DURATION: f64 = 0.8;

#[derive(Debug, Default)]
pub(crate) struct Debug {
    pub log: log::Log,
    pub ids: ids::IdRecorder,
    pub picker: pick::Picker,
    /// Items have to be compared with those that something is wanted of.
    pub is_watching: bool,
    /// An item to mark on the screen, and whether it was asked for in this frame.
    located: Option<(Id, bool)>,
    /// Where the item under the mouse is, while one is being picked.
    hovered_rect: Option<Rect>,
    flash: Option<(Col, f64)>,
    view: window::View,
    snapshot: Snapshot,
    begun: Option<Instant>,
    known: Known,
}

/// What has been written to the log about things that only change now and then.
#[derive(Debug, Default)]
struct Known {
    conflict: Option<Id>,
    textures: Vec<(TextureId, [u32; 2])>,
    faces: Vec<String>,
    shortcuts: Vec<(KeyChord, Option<Id>)>,
}

/// What the last frame was like, for as long as somebody looks at it.
#[derive(Debug, Default)]
struct Snapshot {
    wants_drawing: bool,
    wants_counts: bool,
    drawing: Vec<(ViewportId, DrawData)>,
    counts: Counts,
}

/// How much there was to do in a frame.
#[derive(Clone, Copy, Debug, Default)]
struct Counts {
    vertices: usize,
    indices: usize,
    commands: usize,
    /// Rectangles of textures that were sent to the renderer, and their bytes.
    uploads: usize,
    uploaded_bytes: usize,
    /// How long it took from the beginning to the end of the frame, in milliseconds.
    build_time: f32,
}

/// An ID as it is shown everywhere here.
pub(crate) fn shown_id(id: Option<Id>) -> String {
    id.map_or_else(|| "none".into(), |id| format!("{:#010X}", id.raw()))
}

pub(crate) fn shown_vec(v: Vec2) -> String {
    format!("{:.1}, {:.1}", v.x, v.y)
}

pub(crate) fn shown_rect(rect: Rect) -> String {
    let size = rect.size();
    format!(
        "({:.1}, {:.1}) to ({:.1}, {:.1}), {:.1} x {:.1}",
        rect.min.x, rect.min.y, rect.max.x, rect.max.y, size.x, size.y
    )
}

/// The names of flags, or "none".
pub(crate) fn shown_flags<F: bitflags::Flags>(flags: F) -> String {
    let names: Vec<_> = flags.iter_names().map(|(name, _)| name).collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(" | ")
    }
}

impl Debug {
    pub fn shows_groups(&self) -> bool {
        self.view.shows_groups
    }
}

/// Called by the rest of ur-gui.
impl Ui {
    /// Called for each group, while [`shows_groups`](Debug::shows_groups).
    #[cold]
    pub(crate) fn note_group(&mut self, rect: Rect) {
        let viewport = self.viewports.current;
        self.debug.view.groups.push((viewport, rect));
    }

    pub(crate) fn begin_debug_frame(&mut self) {
        self.debug.ids.begin_frame();
        self.debug.begun = std::mem::take(&mut self.debug.snapshot.wants_counts).then(Instant::now);
        self.debug.located = match self.debug.located {
            // Asked for in the last frame.
            Some((id, true)) => Some((id, false)),
            _ => None,
        };
        self.update_picker();
        let debug = &mut self.debug;
        let is_picking = debug.picker.is_on;
        let wants_callers = debug.picker.picked.as_ref();
        debug.is_watching = is_picking
            || debug.located.is_some()
            || wants_callers.is_some_and(|picked| picked.callers.is_none());

        if let Some((col, start)) = self.debug.flash {
            let elapsed = self.time - start;
            if elapsed > FLASH_DURATION {
                self.debug.flash = None;
            } else {
                // Between what it is not and what it is not either.
                let is_on = ((elapsed * 8.0) as u32).is_multiple_of(2);
                self.style.colors[col] = if is_on {
                    Color::rgb(1.0, 0.1, 0.9)
                } else {
                    Color::rgb(0.1, 1.0, 0.2)
                };
                self.repaint.now();
            }
        }
    }

    /// Called for each item, while [`is_watching`](Debug::is_watching).
    #[cold]
    pub(crate) fn watch_item(&mut self, id: Id, rect: Rect) {
        if self.debug.picker.is_on && self.items.hovered_previous == Some(id) {
            self.debug.hovered_rect = Some(rect);
        }
        if self.debug.picker.wants(id) {
            self.note_picked(rect);
        }
        if self.debug.located.is_some_and(|(located, _)| located == id) {
            let mouse = self.input.mouse_pos();
            let current = self.viewports.current;
            let is_same_viewport = current == self.viewports.mouse;
            let mut p = self.foreground_of(current);
            let rect = rect.expand(Vec2::splat(3.0));
            p.rect(rect).stroke(HIGHLIGHT, 1.0);
            // To what may be far away.
            if let Some(mouse) = mouse.filter(|_| is_same_viewport) {
                p.line(mouse, mouse.max(rect.min).min(rect.max))
                    .stroke(HIGHLIGHT, 1.0);
            }
        }
    }

    /// Marks an item in the next frame.
    fn locate_item(&mut self, id: Id) {
        let is_new = self.debug.located.is_none_or(|(located, _)| located != id);
        self.debug.located = Some((id, true));
        if is_new {
            self.repaint.now();
        }
    }

    /// Lets a color of the style blink for a moment, to find out where it is used.
    ///
    /// Ported from `DebugFlashStyleColor`.
    pub fn flash_color(&mut self, col: Col) {
        self.debug.flash = Some((col, self.time));
        self.repaint.now();
    }

    /// Writes to the log what has changed in the parts that do not write to it themselves.
    fn log_changes(&mut self) {
        let events = self.debug.log.events;
        let conflict = self.items.conflicting;
        if conflict.is_some() && conflict != self.debug.known.conflict {
            log!(
                self,
                ERRORS,
                "Several items have the ID {}",
                shown_id(conflict)
            );
        }
        self.debug.known.conflict = conflict;
        if events.contains(LogEvents::TEXT) {
            let atlas = self.shared.atlas();
            let pages = (0..atlas.page_count()).map(|i| atlas.page(i));
            let textures: Vec<_> = pages.map(|page| (page.id(), page.size())).collect();
            for texture in &textures {
                if !self.debug.known.textures.contains(texture) {
                    let (id, [width, height]) = texture;
                    log!(self, TEXT, "{id:?} has a size of {width} x {height} now");
                }
            }
            self.debug.known.textures = textures;
            let faces = self.shared.fonts().face_names();
            for face in faces.iter().skip(self.debug.known.faces.len()) {
                log!(self, TEXT, "{face} is used");
            }
            self.debug.known.faces = faces;
        }
        if events.contains(LogEvents::SHORTCUTS) {
            let shortcuts: Vec<_> = self.router.routes().collect();
            for shortcut in &shortcuts {
                if !self.debug.known.shortcuts.contains(shortcut) {
                    let (chord, owner) = shortcut;
                    log!(self, SHORTCUTS, "{chord} is for {}", shown_id(*owner));
                }
            }
            self.debug.known.shortcuts = shortcuts;
        }
    }

    pub(crate) fn end_debug_frame(&mut self, output: &FrameOutput) {
        self.log_changes();
        if let Some(begun) = self.debug.begun.take() {
            let mut counts = Counts {
                build_time: begun.elapsed().as_secs_f32() * 1000.0,
                ..Counts::default()
            };
            let others = output.viewports.iter().map(|viewport| &viewport.draw_data);
            for data in std::iter::once(&output.draw_data).chain(others) {
                counts.vertices += data.total_vertices();
                counts.indices += data.total_indices();
                let commands = data.lists().iter().map(|list| list.commands.len());
                counts.commands += commands.sum::<usize>();
            }
            for request in &output.texture_requests {
                counts.uploads += 1;
                counts.uploaded_bytes += request.byte_count();
            }
            self.debug.snapshot.counts = counts;
        }
        if std::mem::take(&mut self.debug.snapshot.wants_drawing) {
            let others = output.viewports.iter().map(|out| (out.id, &out.draw_data));
            let all = std::iter::once((ViewportId::MAIN, &output.draw_data)).chain(others);
            let drawing = &mut self.debug.snapshot.drawing;
            drawing.clear();
            drawing.extend(all.map(|(id, data)| (id, data.clone())));
        } else {
            self.debug.snapshot.drawing = Vec::new();
        }
    }
}
