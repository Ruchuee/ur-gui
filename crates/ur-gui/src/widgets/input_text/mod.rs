//! Boxes for typing text.
//!
//! Ported from `InputTextEx` in `imgui_widgets.cpp`. The text belongs to the application, as a
//! `String`. While it is being edited, [`TextEdit`] has a copy, and what the application does to
//! its own in the meantime is ignored.

mod edit;
mod lines;

use std::ops::Range;

use edit::Editor;
pub(crate) use lines::Lines;

use crate::Ui;
use crate::context::{MouseCursor, TextInputArea};
use crate::id::{Id, visible_label};
use crate::input::{Key, KeyChord, Modifiers, MouseButton, Owner, Route};
use crate::item::{ItemFlags, ItemOptions, LastItem};
use crate::math::{Dir, Rect, Vec2, vec2};
use crate::nav::ActivateFlags;
use crate::style::{Col, StyleVar};
use crate::widgets::slider::NumberFrame;
use crate::window::{ChildFlags, Cond, WindowFlags, WindowIdx, WindowRequest};

/// The cursor is visible for this long, and then hidden until the end of [`BLINK_CYCLE`].
const BLINK_ON: f64 = 0.80;
const BLINK_CYCLE: f64 = 1.20;
/// After something was typed, the cursor stays visible for longer.
const BLINK_PAUSE: f64 = 0.30;
/// What is shown for each character of a password, and what if the font does not have that.
const PASSWORD_CHARS: [char; 2] = ['•', '*'];

bitflags::bitflags! {
    /// How an [`InputText`] behaves.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct InputTextFlags: u32 {
        /// Only `0123456789.+-*/` can be typed.
        const CHARS_DECIMAL = 1 << 0;
        /// Only `0123456789ABCDEFabcdef` can be typed.
        const CHARS_HEXADECIMAL = 1 << 1;
        /// Only `0123456789.+-*/eE` can be typed.
        const CHARS_SCIENTIFIC = 1 << 2;
        /// Everything becomes upper case.
        const CHARS_UPPERCASE = 1 << 3;
        /// No spaces and tabs.
        const CHARS_NO_BLANK = 1 << 4;
        /// Tab types a tab, instead of going to the next item.
        const ALLOW_TAB = 1 << 5;
        /// Escape deletes the text at first. Otherwise it goes back to what the text was before.
        const ESCAPE_CLEARS = 1 << 6;
        /// With several lines: Enter is done with the text, and Ctrl+Enter starts a new line. The
        /// default is the other way around.
        const CTRL_ENTER_FOR_NEW_LINE = 1 << 7;
        /// The text can be selected and copied, but not changed.
        const READ_ONLY = 1 << 8;
        /// Show dots, and do not let the text be copied.
        const PASSWORD = 1 << 9;
        /// What is typed replaces what comes after the cursor.
        const OVERWRITE = 1 << 10;
        /// Clicking it for the first time selects everything.
        const AUTO_SELECT_ALL = 1 << 11;
        /// The text does not follow the cursor to the side.
        const NO_HORIZONTAL_SCROLL = 1 << 12;
        const NO_UNDO = 1 << 13;
        /// If the text is too long, show its end and not its beginning. For paths.
        const ELIDE_LEFT = 1 << 14;
        /// With several lines: wrap those that are too long.
        const WORD_WRAP = 1 << 15;
        /// It is a number, whose decimal point may also be a comma.
        #[doc(hidden)]
        const NUMBER = 1 << 16;
    }
}

/// What happened to an [`InputText`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputTextResponse {
    /// The text is not what it was before.
    pub changed: bool,
    /// The user has pressed Enter to say that they are done.
    pub submitted: bool,
}

/// The text of an [`InputText`] while it is being edited, for functions that take part in that.
#[derive(Debug)]
pub struct TextEditor<'a> {
    editor: &'a mut Editor,
}

impl TextEditor<'_> {
    pub fn text(&self) -> &str {
        self.editor.text()
    }

    /// Where the cursor is, in bytes.
    pub fn cursor(&self) -> usize {
        self.editor.cursor
    }

    pub fn set_cursor(&mut self, pos: usize) {
        self.editor.move_to(pos, false);
    }

    /// The selected bytes. Empty if nothing is selected.
    pub fn selection(&self) -> Range<usize> {
        self.editor.selection()
    }

    pub fn select(&mut self, range: Range<usize>) {
        self.editor.select(range);
    }

    /// Replaces the selection.
    pub fn insert(&mut self, text: &str) {
        self.editor.paste(text);
    }

    /// Replaces some bytes. The user can undo it.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        self.editor.replace(range, text);
    }

    pub fn set_text(&mut self, text: &str) {
        let all = 0..self.editor.text().len();
        self.editor.replace(all, text);
    }
}

/// The text input that is being used. There is only one at a time.
#[derive(Debug, Default)]
pub(crate) struct TextEdit {
    /// Stays the same after the input was left, so that everything is still there when the user
    /// comes back.
    pub id: Option<Id>,
    editor: Editor,
    /// To go back to with Escape.
    initial: String,
    /// How far the text is scrolled to the left. Several lines are scrolled by their window.
    scroll_x: f32,
    /// Since when the cursor blinks.
    blink_start: f64,
    /// Scroll to the cursor.
    follows_cursor: bool,
    is_edited: bool,
    /// The click that has started it has also selected everything. Moving the mouse does not
    /// change that until the button is released.
    selection_locked: bool,
    lines: Lines,
    /// It takes the place of a slider or a drag.
    number_id: Option<Id>,
    /// Text that was not written back when something else became active.
    pub left_behind: Option<(Id, String)>,
    /// Starts again in the next frame, after Enter.
    reactivate: Option<Id>,
    flags: InputTextFlags,
    /// A line that is being looked at, so that the text can be borrowed at the same time.
    line_buffer: String,
}

impl TextEdit {
    /// Whether the user is typing the number of this slider or drag.
    pub fn is_typing_number(&self, id: Id) -> bool {
        self.number_id == Some(id)
    }

    /// Called when `id` is about to be no longer active.
    pub fn leave(&mut self, id: Id) {
        if self.id == Some(id) && self.is_edited && !self.flags.contains(InputTextFlags::READ_ONLY)
        {
            self.left_behind = Some((id, self.editor.text().to_owned()));
        }
        self.is_edited = false;
        self.editor.end_step();
    }

    fn show_cursor(&mut self, time: f64) {
        self.blink_start = time + BLINK_PAUSE;
    }

    fn is_cursor_on(&self, time: f64) -> bool {
        let t = time - self.blink_start;
        t <= 0.0 || t.rem_euclid(BLINK_CYCLE) <= BLINK_ON
    }

    /// How long until the cursor appears or disappears.
    fn next_blink(&self, time: f64) -> f64 {
        let t = time - self.blink_start;
        if t <= 0.0 {
            return BLINK_ON - t;
        }
        let t = t.rem_euclid(BLINK_CYCLE);
        if t <= BLINK_ON {
            BLINK_ON - t
        } else {
            BLINK_CYCLE - t
        }
    }
}

type EditCallback<'a> = &'a mut dyn FnMut(&mut TextEditor<'_>);
type HistoryCallback<'a> = &'a mut dyn FnMut(&mut TextEditor<'_>, Dir);
type Filter<'a> = &'a dyn Fn(char) -> Option<char>;

/// A box for typing text. See [`Ui::input_text`].
///
/// ```
/// # use ur_gui::{InputText, Ui};
/// # fn search(query: &str) {}
/// # fn example(ui: &mut Ui, query: &mut String) {
/// let response = InputText::new("Search", query)
///     .hint("Press Enter to search")
///     .show(ui);
/// if response.submitted {
///     search(query);
/// }
/// # }
/// ```
#[must_use = "a text input is not shown until `show` is called"]
pub struct InputText<'a> {
    label: &'a str,
    text: &'a mut String,
    hint: &'a str,
    flags: InputTextFlags,
    is_multiline: bool,
    size: Vec2,
    max_length: usize,
    filter: Option<Filter<'a>>,
    on_edit: Option<EditCallback<'a>>,
    on_tab: Option<EditCallback<'a>>,
    on_history: Option<HistoryCallback<'a>>,
    on_frame: Option<EditCallback<'a>>,
    /// Stands for each character of a password.
    dot: char,
    /// Goes here instead of having an item of its own.
    in_place: Option<(Id, Rect)>,
}

impl std::fmt::Debug for InputText<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InputText")
            .field("label", &self.label)
            .field("flags", &self.flags)
            .field("is_multiline", &self.is_multiline)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl<'a> InputText<'a> {
    pub fn new(label: &'a str, text: &'a mut String) -> Self {
        Self {
            label,
            text,
            hint: "",
            flags: InputTextFlags::empty(),
            is_multiline: false,
            size: Vec2::ZERO,
            max_length: usize::MAX,
            filter: None,
            on_edit: None,
            on_tab: None,
            on_history: None,
            on_frame: None,
            dot: PASSWORD_CHARS[0],
            in_place: None,
        }
    }

    /// Shown while there is no text.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    /// Lets the text have several lines. For the size, 0 is the default for each axis, and a
    /// negative value the distance to keep from the lower right corner of the window.
    pub fn multiline(mut self, size: impl Into<Vec2>) -> Self {
        self.is_multiline = true;
        self.size = size.into();
        self
    }

    /// Wraps lines that are too long, if there can be several.
    pub fn word_wrap(self) -> Self {
        self.flags(InputTextFlags::WORD_WRAP)
    }

    /// Shows dots, and does not let the text be copied.
    pub fn password(self) -> Self {
        self.flags(InputTextFlags::PASSWORD)
    }

    pub fn read_only(self, read_only: bool) -> Self {
        let mut this = self;
        this.flags.set(InputTextFlags::READ_ONLY, read_only);
        this
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: InputTextFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// The user cannot make the text longer than this many bytes.
    pub fn max_length(mut self, bytes: usize) -> Self {
        self.max_length = bytes;
        self
    }

    /// Decides for each character that is typed or pasted what it becomes, or leaves it out.
    ///
    /// ```
    /// # use ur_gui::{InputText, Ui};
    /// # fn example(ui: &mut Ui, name: &mut String) {
    /// InputText::new("File name", name)
    ///     .filter(&|c| if c == '/' { None } else { Some(c) })
    ///     .show(ui);
    /// # }
    /// ```
    pub fn filter(mut self, filter: &'a dyn Fn(char) -> Option<char>) -> Self {
        self.filter = Some(filter);
        self
    }

    /// Called when the text has been changed, and can change it further.
    pub fn on_edit(mut self, edit: &'a mut dyn FnMut(&mut TextEditor<'_>)) -> Self {
        self.on_edit = Some(edit);
        self
    }

    /// Called when Tab is pressed, for completing what was typed. Tab does not go to the next
    /// item then.
    pub fn on_tab(mut self, complete: &'a mut dyn FnMut(&mut TextEditor<'_>)) -> Self {
        self.on_tab = Some(complete);
        self
    }

    /// Called when the up or down arrow key is pressed, for going through what was typed before.
    /// Only without several lines.
    pub fn on_history(mut self, browse: &'a mut dyn FnMut(&mut TextEditor<'_>, Dir)) -> Self {
        self.on_history = Some(browse);
        self
    }

    /// Called in every frame while the text is being edited.
    pub fn on_frame(mut self, edit: &'a mut dyn FnMut(&mut TextEditor<'_>)) -> Self {
        self.on_frame = Some(edit);
        self
    }

    /// Takes the place of a slider or a drag, whose item has been submitted.
    pub(crate) fn in_place_of(mut self, number: &NumberFrame) -> Self {
        self.in_place = Some((number.id, number.frame));
        self
    }

    /// Shows it.
    pub fn show(mut self, ui: &mut Ui) -> InputTextResponse {
        if ui.is_skipping() {
            return InputTextResponse::default();
        }
        if self.flags.contains(InputTextFlags::PASSWORD) {
            let font = ui.font.id;
            if !ui.shared.fonts_mut().has_glyph(font, self.dot) {
                self.dot = PASSWORD_CHARS[1];
            }
        }
        if self.is_multiline {
            self.show_multiline(ui)
        } else {
            self.show_line(ui)
        }
    }

    fn is_read_only(&self) -> bool {
        self.flags.contains(InputTextFlags::READ_ONLY)
    }

    fn show_line(mut self, ui: &mut Ui) -> InputTextResponse {
        let shown = visible_label(self.label);
        let (id, frame) = match self.in_place {
            Some((id, frame)) => (id, frame),
            None => {
                let id = ui.id(self.label);
                let label_size = ui.text_size(shown);
                let default = vec2(ui.item_width(), ui.frame_height());
                let size = ui.resolve_size([self.size.x, 0.0], default);
                let frame = Rect::from_min_size(ui.cursor_pos(), size);
                let total = ui.rect_with_label(frame, label_size);
                ui.item_size(total.size(), Some(ui.frame_baseline()));
                let options = ItemOptions {
                    nav_rect: Some(frame),
                    inputable: true,
                    ..ItemOptions::default()
                };
                if !ui.item_add_with(total, Some(id), options) {
                    return InputTextResponse::default();
                }
                (id, frame)
            }
        };
        if ui.items.last.flags.contains(ItemFlags::READ_ONLY) {
            self.flags |= InputTextFlags::READ_ONLY;
        }
        if self.in_place.is_some() {
            if ui.text_edit.number_id != Some(id) && ui.items.active == Some(id) {
                // The slider lets go, so that this can take over.
                ui.clear_active_id();
            }
            ui.items.keep_alive(id);
        }
        let padding = ui.style.frame_padding;
        let area = TextArea {
            id,
            frame,
            origin: frame.min + padding,
            window: ui.current_window(),
            inner_width: frame.width() - padding.x * 2.0,
            wrap_width: None,
            page_lines: 1,
            scrollbar: None,
        };
        let response = self.edit(ui, &area);
        if self.in_place.is_some() {
            let is_active = ui.items.active == Some(id);
            ui.text_edit.number_id = is_active.then_some(id);
        }

        let rounding = ui.style.frame_rounding;
        ui.draw_nav_cursor(frame, id);
        let background = ui.color(Col::FrameBg);
        ui.draw_frame(frame, background, rounding);
        let border = ui.style.frame_border_size;
        if border > 0.0 && ui.items.active == Some(id) {
            // Text goes here, which is worth more than a blinking line.
            let color = ui.color(Col::NavCursor);
            let mut p = ui.draw_list();
            p.rect(frame).rounding(rounding).stroke(color, border);
        }
        let clip = Rect::new(
            [area.origin.x, frame.min.y],
            [area.origin.x + area.inner_width, frame.max.y],
        );
        // The cursor at the end of the text may go a little beyond.
        let clip = clip.expand([ui.style.input_text_cursor_size.min(padding.x), 0.0]);
        if self.is_shown_as_active(ui, &area) {
            ui.with_clip_rect(clip, |ui| self.draw_line(ui, &area, None));
        } else {
            // A clip rectangle for each input would take a draw call for each.
            self.draw_line(ui, &area, Some(clip));
        }
        let label_frame = frame;
        ui.draw_label(label_frame, shown);
        response
    }

    fn show_multiline(mut self, ui: &mut Ui) -> InputTextResponse {
        let id = ui.id(self.label);
        let shown = visible_label(self.label);
        let label_size = ui.text_size(shown);
        let padding = ui.style.frame_padding;
        let line_height = ui.font.line_height;
        let default = vec2(ui.item_width(), line_height * 8.0 + padding.y * 2.0);
        let size = ui.resolve_size(self.size, default);
        let frame = Rect::from_min_size(ui.cursor_pos(), size);
        let total = ui.rect_with_label(frame, label_size);
        let options = ItemOptions {
            nav_rect: Some(frame),
            inputable: true,
            ..ItemOptions::default()
        };
        let is_visible = ui.item_add_with(total, Some(id), options);
        if ui.items.last.flags.contains(ItemFlags::READ_ONLY) {
            self.flags |= InputTextFlags::READ_ONLY;
        }
        let is_used = ui.items.active == Some(id)
            || ui.nav.activate == Some(id)
            || matches!(&ui.text_edit.left_behind, Some((left, _)) if *left == id);
        if !is_visible && !is_used {
            ui.item_size(total.size(), Some(ui.frame_baseline()));
            return InputTextResponse::default();
        }
        // Otherwise one could never get past it with Tab.
        let flags = ui.nav.activate_flags;
        if ui.nav.activate == Some(id)
            && self.flags.contains(InputTextFlags::ALLOW_TAB)
            && flags.contains(ActivateFlags::FROM_TABBING)
            && !flags.contains(ActivateFlags::FROM_APPLICATION)
        {
            ui.nav.activate = None;
        }

        let parent = ui.current_window();
        let last = ui.items.last;
        let is_wrapped = self.flags.contains(InputTextFlags::WORD_WRAP);
        let mut window_flags = WindowFlags::NO_TITLE_BAR
            | WindowFlags::NO_COLLAPSE
            | WindowFlags::NO_MOVE
            | WindowFlags::NO_RESIZE
            | WindowFlags::NO_SAVED_SETTINGS;
        if is_wrapped {
            // If the scrollbar came and went, the lines would be wrapped differently each time.
            window_flags |= WindowFlags::ALWAYS_VERTICAL_SCROLLBAR;
        } else {
            window_flags |= WindowFlags::HORIZONTAL_SCROLLBAR;
        }
        let request = WindowRequest {
            size: Some((size, Cond::Always)),
            child: Some((id, ChildFlags::BORDER)),
            ..WindowRequest::default()
        };
        let style = &ui.style;
        let vars = [
            StyleVar::ChildRounding(style.frame_rounding),
            StyleVar::ChildBorderSize(style.frame_border_size),
            StyleVar::WindowPadding(padding),
        ];
        let background = style.colors[Col::FrameBg];
        ui.with_color(Col::ChildBg, background, |ui| {
            ui.with_styles(&vars, |ui| {
                ui.begin_window(self.label, None, window_flags, &request)
            })
        });
        ui.items.last = last;
        let child = ui.current_window();
        let window = &ui.windows[child];
        let inner = window.inner_rect;
        let scrollbar = window.id.child("#SCROLLY");
        // Without a border there is no padding, but text needs some.
        let origin = inner.min + padding - window.scroll;
        let inner_width = inner.width() - padding.x * 2.0;
        let area = TextArea {
            id,
            frame: Rect::new(inner.min, inner.max),
            origin,
            window: parent,
            inner_width,
            wrap_width: is_wrapped.then(|| inner_width.max(1.0)),
            page_lines: ((inner.height() - padding.y) / line_height).max(1.0) as usize,
            scrollbar: Some(scrollbar),
        };
        let response = self.edit(ui, &area);
        self.draw_lines(ui, &area);
        // It was submitted in the parent. This one is not a part of the window that the keyboard
        // could go to.
        ui.windows[child].nav.next_layers = 0;
        ui.end_window();

        ui.items.last = LastItem {
            status: ui.items.last.status | last.status,
            ..last
        };
        let edited = response.changed;
        ui.item_size(total.size(), Some(ui.frame_baseline()));
        ui.draw_nav_cursor(frame, id);
        ui.draw_label(frame, shown);
        if edited {
            ui.items.last.status.insert(crate::item::ItemStatus::EDITED);
        }
        response
    }

    /// Reacts to the mouse and the keyboard.
    fn edit(&mut self, ui: &mut Ui, area: &TextArea) -> InputTextResponse {
        let id = area.id;
        let mut response = InputTextResponse::default();

        // Hovered even while the keyboard is used, as far as the look of the mouse is concerned.
        let hovered = ui.item_hoverable(area.frame, id);
        if ui.items.hovered == Some(id) && ui.is_mouse_in(area.frame) {
            ui.set_mouse_cursor(MouseCursor::TextInput);
        }
        let clicked = hovered
            && ui.input.is_mouse_clicked(MouseButton::Left)
            && ui.input.button_allows(MouseButton::Left, Owner::Id(id));
        let is_active = ui.items.active == Some(id);
        let by_keyboard = !is_active && ui.nav.activate == Some(id);
        let again = ui.text_edit.reactivate == Some(id);
        // A slider that has just turned into this one.
        let takes_over = self.in_place.is_some()
            && ui.items.active.is_none()
            && ui.text_edit.number_id != Some(id)
            && ui.items.deactivated.id != Some(id);
        // Dragging the scrollbar interrupts editing.
        let scrolled = area.scrollbar.is_some_and(|scrollbar| {
            ui.text_edit.id == Some(id)
                && ui.items.active.is_none()
                && ui.items.active_previous == Some(scrollbar)
        });
        let starts = !is_active && (clicked || by_keyboard || again || takes_over || scrolled);
        if again {
            ui.text_edit.reactivate = None;
        }

        let mut selects_all = false;
        if starts {
            selects_all = self.start(ui, area, clicked, by_keyboard, scrolled);
        }
        let mut ends = false;
        let mut reverts = false;
        let mut is_edited = false;
        if ui.items.active == Some(id) && ui.text_edit.id != Some(id) {
            // Made active by something else.
            ui.clear_active_id();
        }
        if ui.items.active == Some(id) {
            ui.text_edit.flags = self.flags;
            self.claim_keys(ui, id);
            if ui.input.is_mouse_clicked(MouseButton::Left) && !starts && !hovered {
                ends = true;
            }
            // Other items may be hovered, except while something is being selected.
            ui.items.active_allows_overlap = !ui.input.is_mouse_down(MouseButton::Left);
            if self.is_read_only() && ui.text_edit.editor.text() != self.text.as_str() {
                let editor = &mut ui.text_edit.editor;
                let (cursor, anchor) = (editor.cursor, editor.anchor);
                editor.reset(self.text);
                editor.move_to(anchor, false);
                editor.move_to(cursor, true);
            }
            let before = ui.text_edit.editor.revision;
            self.update_lines(ui, area);
            if selects_all {
                ui.text_edit.editor.select_all();
                ui.text_edit.selection_locked = true;
            } else {
                self.select_with_mouse(ui, area, hovered);
            }
            if !ui.input.is_mouse_down(MouseButton::Left) {
                ui.text_edit.selection_locked = false;
            }
            self.type_text(ui, by_keyboard);
            // While an input method is at work, the keys are for that.
            if !starts && !ends && ui.input.composition().is_empty() {
                (ends, reverts, response.submitted) = self.press_keys(ui, area);
            }
            if reverts && !self.is_read_only() {
                self.revert(ui);
            }
            self.call_back(ui, before);
            if ui.text_edit.editor.revision != before {
                is_edited = true;
                ui.text_edit.is_edited = true;
                ui.text_edit.follows_cursor = true;
                ui.text_edit.show_cursor(ui.time);
            }
            self.update_lines(ui, area);
        }

        // While a number is being typed, it looks different from how it is shown afterwards. That
        // is not a change by itself.
        let is_live = !ui.items.flags.contains(ItemFlags::NO_LIVE_EDIT)
            && (is_edited || !self.flags.contains(InputTextFlags::NUMBER));
        let writes = is_live || ends || response.submitted || reverts;
        response.changed = self.write_back(ui, id, writes);
        if ends && ui.items.active == Some(id) {
            // Everything has been written back.
            ui.text_edit.is_edited = false;
            if response.submitted
                && ui.config.input_text_enter_keeps_active
                && !self.is_multiline
                && self.in_place.is_none()
            {
                ui.text_edit.editor.select_all();
                ui.text_edit.reactivate = Some(id);
                ui.repaint.now();
            }
            ui.clear_active_id();
        }
        if ui.items.active == Some(id) {
            self.request_input(ui, area);
        }
        if response.changed {
            ui.mark_edited(id);
        }
        response
    }

    /// Takes a copy of the text. Returns whether all of it should be selected.
    fn start(
        &mut self,
        ui: &mut Ui,
        area: &TextArea,
        clicked: bool,
        by_keyboard: bool,
        scrolled: bool,
    ) -> bool {
        let id = area.id;
        // Whatever was edited before may need its text back.
        if let Some(active) = ui.items.active
            && ui.text_edit.id == Some(active)
        {
            ui.text_edit.leave(active);
        }
        let edit = &mut ui.text_edit;
        if !scrolled {
            edit.initial.clone_from(self.text);
        }
        // Coming back, everything is still there, unless the text is another one by now.
        let is_same = edit.id == Some(id) && edit.editor.text() == self.text.as_str();
        edit.id = Some(id);
        edit.is_edited = false;
        if !is_same {
            edit.editor.reset(self.text);
            edit.scroll_x = 0.0;
        }
        edit.show_cursor(ui.time);

        let keeps_state = is_same && ui.nav.activate_flags.contains(ActivateFlags::KEEP_STATE);
        let with_ctrl = clicked && ui.input.modifiers().contains(Modifiers::COMMAND);
        let selects_all = !self.is_multiline
            && !scrolled
            && (self.flags.contains(InputTextFlags::AUTO_SELECT_ALL)
                || by_keyboard && !keeps_state
                || with_ctrl);
        if by_keyboard && !is_same {
            // At the end, where one would go on typing.
            let end = ui.text_edit.editor.text().len();
            ui.text_edit.editor.move_to(end, false);
        }

        let current = area.window;
        ui.set_active_id_in(id, current);
        ui.items.active_button = clicked.then_some(MouseButton::Left);
        if clicked {
            ui.input.set_button_owner(MouseButton::Left, id);
        }
        ui.set_focus_id(id, current);
        ui.focus_window(Some(current));
        if by_keyboard {
            ui.nav_show_cursor();
        }
        ui.text_edit.follows_cursor = !clicked && !scrolled;
        selects_all
    }

    /// Keys that mean something here are not for moving the focus.
    fn claim_keys(&self, ui: &mut Ui, id: Id) {
        for key in [
            Key::LeftArrow,
            Key::RightArrow,
            Key::Delete,
            Key::Backspace,
            Key::Home,
            Key::End,
        ] {
            ui.input.set_key_owner(key, id);
        }
        ui.items.claim_dirs(&[Dir::Left, Dir::Right]);
        if self.is_multiline || self.on_history.is_some() {
            ui.items.claim_dirs(&[Dir::Up, Dir::Down]);
            ui.input.set_key_owner(Key::UpArrow, id);
            ui.input.set_key_owner(Key::DownArrow, id);
        }
        if self.is_multiline {
            ui.input.set_key_owner(Key::PageUp, id);
            ui.input.set_key_owner(Key::PageDown, id);
        }
        // While an input method is at work, it uses these keys.
        if !ui.input.composition().is_empty() {
            for key in [Key::Enter, Key::Escape, Key::Tab, Key::Space] {
                ui.input.set_key_owner(key, id);
            }
        }
    }

    /// Brings the lines up to date, if there can be several.
    fn update_lines(&self, ui: &mut Ui, area: &TextArea) {
        let request = ui.text_request("", area.wrap_width);
        let edit = &mut ui.text_edit;
        edit.lines.update(
            edit.editor.text(),
            edit.editor.revision,
            self.is_multiline,
            &request,
            ui.shared.fonts_mut(),
        );
    }

    /// What is shown for a part of the text. Passwords are dots.
    fn shown<'t>(&self, text: &'t str, buffer: &'t mut String) -> &'t str {
        if !self.flags.contains(InputTextFlags::PASSWORD) {
            return text;
        }
        use unicode_segmentation::UnicodeSegmentation;
        buffer.clear();
        buffer.extend(text.graphemes(true).map(|_| self.dot));
        buffer
    }

    /// How far a place in a line is from its start.
    fn x_of(&self, ui: &mut Ui, line: &str, at: usize) -> f32 {
        let mut buffer = std::mem::take(&mut ui.shortened);
        let shown_at = self.shown(&line[..at], &mut buffer).len();
        let shown = self.shown(line, &mut buffer);
        let request = ui.text_request(shown, None);
        let x = ui.shared.fonts_mut().caret_x(&request, shown_at);
        ui.shortened = buffer;
        x
    }

    /// The place in a line that is closest to a position.
    fn place_at(&self, ui: &mut Ui, line: &str, x: f32) -> usize {
        let mut buffer = std::mem::take(&mut ui.shortened);
        let shown = self.shown(line, &mut buffer);
        let request = ui.text_request(shown, None);
        let mut at = ui.shared.fonts_mut().caret_at(&request, x);
        if self.flags.contains(InputTextFlags::PASSWORD) {
            use unicode_segmentation::UnicodeSegmentation;
            let index = at / self.dot.len_utf8();
            let mut graphemes = line.grapheme_indices(true);
            at = graphemes.nth(index).map_or(line.len(), |(at, _)| at);
        }
        ui.shortened = buffer;
        at
    }

    /// Where a position on the screen is in the text, and whether it is at the end of a wrapped
    /// line.
    fn hit(&self, ui: &mut Ui, area: &TextArea, pos: Vec2) -> (usize, bool) {
        let line_height = ui.font.line_height;
        let row = ((pos.y - area.origin.y) / line_height).floor().max(0.0) as usize;
        let row = if self.is_multiline { row } else { 0 };
        self.place_in_row(ui, row, pos.x - area.origin.x + ui.text_edit.scroll_x)
    }

    fn place_in_row(&self, ui: &mut Ui, row: usize, x: f32) -> (usize, bool) {
        let mut text = std::mem::take(&mut ui.text_edit.line_buffer);
        let range = ui.text_edit.lines.range(row);
        text.clear();
        text.push_str(&ui.text_edit.editor.text()[range.clone()]);
        let at = self.place_at(ui, &text, x);
        ui.text_edit.line_buffer = text;
        let at = range.start + at;
        (at, at == range.end && ui.text_edit.lines.is_wrapped(row))
    }

    fn select_with_mouse(&self, ui: &mut Ui, area: &TextArea, hovered: bool) {
        let Some(mouse) = ui.input.mouse_pos() else {
            return;
        };
        let is_down = ui.input.is_mouse_down(MouseButton::Left);
        let clicks = if hovered {
            ui.input.mouse_click_count(MouseButton::Left)
        } else {
            0
        };
        let shift = ui.input.modifiers().contains(Modifiers::SHIFT);
        if clicks > 0 {
            ui.input.set_button_owner(MouseButton::Left, area.id);
        }
        if clicks >= 2 && !shift {
            let (at, _) = self.hit(ui, area, mouse);
            let editor = &mut ui.text_edit.editor;
            let range = if clicks % 2 == 0 {
                if self.flags.contains(InputTextFlags::PASSWORD) {
                    0..editor.text().len()
                } else {
                    editor.word_at(at)
                }
            } else {
                // Along with the line break.
                let line = editor.line_at(at);
                line.start..(line.end + 1).min(editor.text().len())
            };
            editor.select(range);
            // Moving the mouse a little should not change it.
            ui.text_edit.selection_locked = true;
            ui.text_edit.show_cursor(ui.time);
        } else if clicks == 1 && !ui.text_edit.selection_locked {
            let (at, prefers_end) = self.hit(ui, area, mouse);
            let editor = &mut ui.text_edit.editor;
            editor.move_to(at, shift);
            editor.prefers_line_end = prefers_end;
            editor.end_step();
            ui.text_edit.show_cursor(ui.time);
        } else if is_down
            && clicks == 0
            && !ui.text_edit.selection_locked
            && ui.items.active_button.is_some()
            && !ui.items.active_just_activated
        {
            let is_outside = !area.frame.contains(mouse);
            if ui.input.mouse_delta() != Vec2::ZERO || is_outside {
                let (at, prefers_end) = self.hit(ui, area, mouse);
                let editor = &mut ui.text_edit.editor;
                if editor.cursor != at {
                    editor.move_to(at, true);
                    editor.prefers_line_end = prefers_end;
                    ui.text_edit.follows_cursor = true;
                    ui.text_edit.show_cursor(ui.time);
                }
            }
        }
    }

    /// What a character becomes that is typed or pasted.
    ///
    /// Ported from `InputTextFilterCharacter`.
    fn filter_char(&self, c: char) -> Option<char> {
        let flags = self.flags;
        let mut c = c;
        if c.is_control() {
            let is_allowed = c == '\n' && self.is_multiline
                || c == '\t' && flags.contains(InputTextFlags::ALLOW_TAB);
            if !is_allowed {
                return None;
            }
        }
        // Full-width digits, as typed with some input methods.
        if flags.intersects(
            InputTextFlags::CHARS_DECIMAL
                | InputTextFlags::CHARS_SCIENTIFIC
                | InputTextFlags::CHARS_HEXADECIMAL,
        ) && ('\u{ff01}'..='\u{ff5e}').contains(&c)
        {
            c = char::from_u32(c as u32 - 0xff01 + 0x21)?;
        }
        if flags.contains(InputTextFlags::NUMBER) && c == ',' {
            c = '.';
        }
        let is_sign = matches!(c, '.' | '-' | '+' | '*' | '/');
        if flags.contains(InputTextFlags::CHARS_DECIMAL) && !(c.is_ascii_digit() || is_sign) {
            return None;
        }
        if flags.contains(InputTextFlags::CHARS_SCIENTIFIC)
            && !(c.is_ascii_digit() || is_sign || matches!(c, 'e' | 'E'))
        {
            return None;
        }
        if flags.contains(InputTextFlags::CHARS_HEXADECIMAL)
            && !(c.is_ascii_hexdigit() || flags.contains(InputTextFlags::NUMBER) && c == '-')
        {
            return None;
        }
        if flags.contains(InputTextFlags::CHARS_NO_BLANK) && c.is_whitespace() {
            return None;
        }
        if flags.contains(InputTextFlags::CHARS_UPPERCASE) {
            let mut upper = c.to_uppercase();
            if let (Some(only), None) = (upper.next(), upper.next()) {
                c = only;
            }
        }
        self.filter.map_or(Some(c), |filter| filter(c))
    }

    /// The part of a text that can be inserted.
    fn filtered(&self, ui: &mut Ui, text: &str) -> String {
        let edit = &ui.text_edit;
        let used = edit.editor.text().len() - edit.editor.selection().len();
        let mut room = self.max_length.saturating_sub(used);
        let mut out = String::with_capacity(text.len());
        let mut previous = None;
        for c in text.chars() {
            // One kind of line break is enough.
            let follows_return = previous == Some('\r');
            previous = Some(c);
            let c = match c {
                '\n' if follows_return => continue,
                '\r' => '\n',
                c => c,
            };
            // Several lines become one if there is no other way.
            let c = if c == '\n' && !self.is_multiline {
                ' '
            } else {
                c
            };
            if let Some(c) = self.filter_char(c) {
                if c.len_utf8() > room {
                    break;
                }
                room -= c.len_utf8();
                out.push(c);
            }
        }
        out
    }

    fn type_text(&self, ui: &mut Ui, by_keyboard: bool) {
        let id = ui.text_edit.id;
        if self.is_read_only() {
            return;
        }
        if self.flags.contains(InputTextFlags::ALLOW_TAB)
            && let Some(id) = id
            && ui.shortcut_repeated(Key::Tab.into(), Route::Focused, id)
        {
            let tab = self.filtered(ui, "\t");
            ui.text_edit.editor.insert(&tab, false);
        }
        let modifiers = ui.input.modifiers();
        // On some keyboards, Ctrl with Alt types characters.
        let is_command = modifiers.contains(Modifiers::CTRL)
            && (!modifiers.contains(Modifiers::ALT) || cfg!(target_os = "macos"));
        if ui.input.text().is_empty() || is_command || by_keyboard {
            return;
        }
        let typed = ui.input.take_text();
        let text = self.filtered(ui, &typed);
        ui.input.give_back_text(typed);
        if !text.is_empty() {
            let overwrite = self.flags.contains(InputTextFlags::OVERWRITE);
            ui.text_edit.editor.insert(&text, overwrite);
        }
    }

    /// Returns whether editing ends, whether the text goes back to what it was, and whether the
    /// user is done with it.
    fn press_keys(&self, ui: &mut Ui, area: &TextArea) -> (bool, bool, bool) {
        let id = area.id;
        let modifiers = ui.input.modifiers();
        let shift = modifiers.contains(Modifiers::SHIFT);
        let is_mac = cfg!(target_os = "macos");
        let by_word = modifiers.contains(if is_mac {
            Modifiers::ALT
        } else {
            Modifiers::CTRL
        });
        // Command with the arrow keys goes to the ends, as there are no other keys for that.
        let to_end = is_mac && modifiers.contains(Modifiers::SUPER);
        let is_password = self.flags.contains(InputTextFlags::PASSWORD);
        let can_edit = !self.is_read_only();
        let revision = ui.text_edit.editor.revision;
        let before = (ui.text_edit.editor.cursor, ui.text_edit.editor.anchor);

        let command = |key| Modifiers::COMMAND + key;
        let chord = |ui: &mut Ui, chord: KeyChord, repeat: bool| {
            if repeat {
                ui.shortcut_repeated(chord, Route::Focused, id)
            } else {
                ui.shortcut_for(chord, Route::Focused, id)
            }
        };
        let is_cut =
            chord(ui, command(Key::X), true) | chord(ui, Modifiers::SHIFT + Key::Delete, true);
        let is_copy =
            chord(ui, command(Key::C), false) | chord(ui, Modifiers::CTRL + Key::Insert, false);
        let is_paste =
            chord(ui, command(Key::V), true) | chord(ui, Modifiers::SHIFT + Key::Insert, true);
        let is_undo = chord(ui, command(Key::Z), true);
        let is_redo = chord(ui, command(Key::Y), true)
            | chord(ui, (Modifiers::COMMAND | Modifiers::SHIFT) + Key::Z, true);
        let is_select_all = chord(ui, command(Key::A), false);
        let mut enter = [false; 3];
        for (pressed, modifiers) in
            enter
                .iter_mut()
                .zip([Modifiers::empty(), Modifiers::CTRL, Modifiers::SHIFT])
        {
            for key in [Key::Enter, Key::KeypadEnter] {
                *pressed |= chord(ui, modifiers + key, true);
            }
        }
        let [enter, ctrl_enter, shift_enter] = enter;
        let is_cancel = chord(ui, Key::Escape.into(), true);
        let pressed = |ui: &Ui, key| ui.input.is_key_pressed_or_repeated(key);
        fn editor(ui: &mut Ui) -> &mut Editor {
            &mut ui.text_edit.editor
        }

        if pressed(ui, Key::LeftArrow) {
            let e = &ui.text_edit.editor;
            let to = if to_end {
                self.row_start(ui)
            } else if by_word && !is_password {
                e.word_start(e.cursor)
            } else if by_word {
                0
            } else if e.has_selection() && !shift {
                e.selection().start
            } else {
                e.previous(e.cursor)
            };
            editor(ui).move_to(to, shift);
        } else if pressed(ui, Key::RightArrow) {
            let e = &ui.text_edit.editor;
            let to = if to_end {
                self.row_end(ui)
            } else if by_word && is_password {
                e.text().len()
            } else if by_word && is_mac {
                e.word_end(e.cursor)
            } else if by_word {
                e.next_word_start(e.cursor)
            } else if e.has_selection() && !shift {
                e.selection().end
            } else {
                e.next(e.cursor)
            };
            editor(ui).move_to(to, shift);
        } else if self.is_multiline && (pressed(ui, Key::UpArrow) || pressed(ui, Key::DownArrow)) {
            let up = pressed(ui, Key::UpArrow);
            if to_end {
                let to = if up {
                    0
                } else {
                    ui.text_edit.editor.text().len()
                };
                editor(ui).move_to(to, shift);
            } else if modifiers.contains(Modifiers::CTRL) {
                let line = ui.font.line_height;
                let scroll = ui.scroll().y + if up { -line } else { line };
                ui.set_scroll_y(scroll);
            } else {
                self.move_rows(ui, if up { -1 } else { 1 }, shift);
            }
        } else if self.is_multiline && (pressed(ui, Key::PageUp) || pressed(ui, Key::PageDown)) {
            let page = area.page_lines as isize;
            let up = pressed(ui, Key::PageUp);
            self.move_rows(ui, if up { -page } else { page }, shift);
        } else if pressed(ui, Key::Home) {
            let to = if modifiers.contains(Modifiers::CTRL) {
                0
            } else {
                self.row_start(ui)
            };
            editor(ui).move_to(to, shift);
        } else if pressed(ui, Key::End) {
            if modifiers.contains(Modifiers::CTRL) {
                let end = ui.text_edit.editor.text().len();
                editor(ui).move_to(end, shift);
            } else {
                let to = self.row_end(ui);
                let row = ui.text_edit.lines.row_of(&ui.text_edit.editor);
                let is_wrapped = ui.text_edit.lines.is_wrapped(row);
                editor(ui).move_to(to, shift);
                editor(ui).prefers_line_end = is_wrapped;
            }
        } else if pressed(ui, Key::Delete) && can_edit && !is_cut {
            let e = &ui.text_edit.editor;
            let to = if by_word && !is_password {
                if is_mac {
                    e.word_end(e.cursor)
                } else {
                    e.next_word_start(e.cursor)
                }
            } else {
                e.next(e.cursor)
            };
            editor(ui).delete_to(to);
        } else if pressed(ui, Key::Backspace) && can_edit {
            let e = &ui.text_edit.editor;
            let to = if to_end {
                self.row_start(ui)
            } else if by_word && !is_password {
                e.word_start(e.cursor)
            } else {
                e.previous(e.cursor)
            };
            editor(ui).delete_to(to);
        } else if enter || ctrl_enter || shift_enter {
            let swaps = self.flags.contains(InputTextFlags::CTRL_ENTER_FOR_NEW_LINE);
            let is_new_line =
                self.is_multiline && (shift_enter || enter && !swaps || ctrl_enter && swaps);
            if !is_new_line {
                return (true, false, true);
            }
            if can_edit {
                let text = self.filtered(ui, "\n");
                editor(ui).insert(&text, false);
            }
        } else if is_cancel {
            let clears = self.flags.contains(InputTextFlags::ESCAPE_CLEARS);
            if clears && !ui.text_edit.editor.text().is_empty() && can_edit {
                return (false, true, false);
            }
            return (true, !clears, false);
        } else if (is_undo || is_redo) && can_edit && !self.flags.contains(InputTextFlags::NO_UNDO)
        {
            if is_undo {
                editor(ui).undo();
            } else {
                editor(ui).redo();
            }
        } else if is_select_all {
            editor(ui).select_all();
        } else if (is_cut || is_copy) && !is_password {
            // Without a selection it is all of the text, but only if that is one line.
            let e = &ui.text_edit.editor;
            let range = if e.has_selection() {
                e.selection()
            } else if self.is_multiline {
                0..0
            } else {
                0..e.text().len()
            };
            if !range.is_empty() {
                let text = &ui.text_edit.editor.text()[range.clone()];
                ui.clipboard.set_text(text);
                if is_cut && can_edit {
                    editor(ui).replace(range, "");
                }
            }
        } else if is_paste
            && can_edit
            && let Some(text) = ui.clipboard.text()
        {
            let text = self.filtered(ui, &text);
            if !text.is_empty() {
                editor(ui).paste(&text);
            }
        }

        let after = (ui.text_edit.editor.cursor, ui.text_edit.editor.anchor);
        if after != before || is_select_all {
            ui.text_edit.show_cursor(ui.time);
            // Selecting everything does not scroll away from what one is looking at.
            ui.text_edit.follows_cursor |= !is_select_all;
            if ui.text_edit.editor.revision == revision {
                ui.text_edit.editor.end_step();
            }
        }
        (false, false, false)
    }

    fn row_start(&self, ui: &Ui) -> usize {
        let row = ui.text_edit.lines.row_of(&ui.text_edit.editor);
        ui.text_edit.lines.range(row).start
    }

    fn row_end(&self, ui: &Ui) -> usize {
        let row = ui.text_edit.lines.row_of(&ui.text_edit.editor);
        ui.text_edit.lines.range(row).end
    }

    /// Moves the cursor up and down, and back to its old column after shorter lines.
    fn move_rows(&self, ui: &mut Ui, by: isize, select: bool) {
        let edit = &ui.text_edit;
        let row = edit.lines.row_of(&edit.editor);
        let target = row.saturating_add_signed(by).min(edit.lines.count() - 1);
        let x = match edit.editor.wanted_x {
            Some(x) => x,
            None => self.cursor_x(ui),
        };
        if target == row {
            // At the first line it goes to the start, at the last to the end.
            let to = if by < 0 {
                self.row_start(ui)
            } else {
                self.row_end(ui)
            };
            ui.text_edit.editor.move_to(to, select);
            return;
        }
        let (at, prefers_end) = self.place_in_row(ui, target, x);
        let editor = &mut ui.text_edit.editor;
        editor.move_to(at, select);
        editor.wanted_x = Some(x);
        editor.prefers_line_end = prefers_end;
    }

    /// How far the cursor is from the start of its line.
    fn cursor_x(&self, ui: &mut Ui) -> f32 {
        let edit = &mut ui.text_edit;
        let row = edit.lines.row_of(&edit.editor);
        let range = edit.lines.range(row);
        let mut line = std::mem::take(&mut edit.line_buffer);
        line.clear();
        line.push_str(&edit.editor.text()[range.clone()]);
        let at = edit.editor.cursor - range.start;
        let x = self.x_of(ui, &line, at);
        ui.text_edit.line_buffer = line;
        x
    }

    fn revert(&self, ui: &mut Ui) {
        let edit = &mut ui.text_edit;
        let all = 0..edit.editor.text().len();
        if self.flags.contains(InputTextFlags::ESCAPE_CLEARS) {
            edit.editor.replace(all, "");
        } else if edit.editor.text() != edit.initial {
            let initial = std::mem::take(&mut edit.initial);
            // As a step, so that it can be undone by who did not mean it.
            edit.editor.replace(all, &initial);
            edit.initial = initial;
        }
    }

    /// Lets the application take part.
    fn call_back(&mut self, ui: &mut Ui, before: u64) {
        let Some(id) = ui.text_edit.id else {
            return;
        };
        let mut history = None;
        if self.on_history.is_some() {
            for (key, dir) in [(Key::UpArrow, Dir::Up), (Key::DownArrow, Dir::Down)] {
                if ui.input.is_key_pressed_or_repeated(key) {
                    history = Some(dir);
                }
            }
        }
        let completes =
            self.on_tab.is_some() && ui.shortcut_for(Key::Tab.into(), Route::Focused, id);
        let is_changed = ui.text_edit.editor.revision != before;
        let (cursor, revision) = (ui.text_edit.editor.cursor, ui.text_edit.editor.revision);
        let mut editor = TextEditor {
            editor: &mut ui.text_edit.editor,
        };
        if completes && let Some(complete) = &mut self.on_tab {
            complete(&mut editor);
        }
        if let Some(dir) = history
            && let Some(browse) = &mut self.on_history
        {
            browse(&mut editor, dir);
        }
        if is_changed && let Some(edit) = &mut self.on_edit {
            edit(&mut editor);
        }
        if let Some(edit) = &mut self.on_frame {
            edit(&mut editor);
        }
        let editor = &ui.text_edit.editor;
        if editor.cursor != cursor || editor.revision != revision {
            ui.text_edit.follows_cursor = true;
            ui.text_edit.show_cursor(ui.time);
        }
    }

    /// Gives the application its text. Returns whether that has changed.
    fn write_back(&mut self, ui: &mut Ui, id: Id, writes: bool) -> bool {
        let mut changed = false;
        let mut write = |text: &mut String, new: &str| {
            if text != new {
                new.clone_into(text);
                changed = true;
            }
        };
        if writes && ui.items.active == Some(id) && !self.is_read_only() {
            write(self.text, ui.text_edit.editor.text());
        }
        // Something else has become active before this could write its text back.
        if let Some((left, text)) = ui.text_edit.left_behind.take_if(|(left, _)| *left == id)
            && left == id
            && !self.is_read_only()
        {
            write(self.text, &text);
        }
        changed
    }

    /// Tells the platform where the text is that is being typed.
    fn request_input(&self, ui: &mut Ui, area: &TextArea) {
        let x = self.cursor_x(ui);
        let edit = &ui.text_edit;
        let row = edit.lines.row_of(&edit.editor);
        let line_height = ui.font.line_height;
        let pos = area.origin + vec2(x - edit.scroll_x, row as f32 * line_height);
        let clip = ui.clip_rect();
        let pos = pos.max(clip.min).min(clip.max);
        if !self.is_read_only() {
            ui.text_input_area = Some(TextInputArea {
                cursor: Rect::from_min_size(pos, [1.0, line_height]),
                viewport: ui.viewports.current,
            });
        }
    }
}

/// Where the text is on the screen.
struct TextArea {
    id: Id,
    /// What can be clicked.
    frame: Rect,
    /// The upper left corner of the text, if it is not scrolled to the side.
    origin: Vec2,
    /// The window that the item belongs to.
    window: WindowIdx,
    inner_width: f32,
    wrap_width: Option<f32>,
    page_lines: usize,
    /// Of the window of several lines.
    scrollbar: Option<Id>,
}

/// Drawing.
impl InputText<'_> {
    /// Whether the cursor and the selection are shown.
    fn is_shown_as_active(&self, ui: &Ui, area: &TextArea) -> bool {
        let is_scrolling = area.scrollbar.is_some() && ui.items.active == area.scrollbar;
        ui.text_edit.id == Some(area.id) && (ui.items.active == Some(area.id) || is_scrolling)
    }

    /// Scrolls to the side to keep the cursor in sight.
    fn follow_sideways(&self, ui: &mut Ui, area: &TextArea, cursor_x: f32) -> f32 {
        let step = area.inner_width * 0.25;
        let scroll = ui.text_edit.scroll_x;
        if self.flags.contains(InputTextFlags::NO_HORIZONTAL_SCROLL) {
            return 0.0;
        }
        if cursor_x < scroll {
            ui.grid.floor1((cursor_x - step).max(0.0))
        } else if cursor_x - area.inner_width >= scroll {
            ui.grid.floor1(cursor_x - area.inner_width + step)
        } else {
            scroll
        }
    }

    /// `clip` is for the text, unless everything is clipped already.
    fn draw_line(&self, ui: &mut Ui, area: &TextArea, clip: Option<Rect>) {
        let is_active = self.is_shown_as_active(ui, area);
        let is_mixed = ui.items.last.flags.contains(ItemFlags::MIXED_VALUE) && !is_active;
        let mut line = std::mem::take(&mut ui.text_edit.line_buffer);
        line.clear();
        let source = if is_active {
            ui.text_edit.editor.text()
        } else {
            self.text.as_str()
        };
        // An endless line would take forever to shape, and nobody can see all of it.
        line.push_str(&source[..source.floor_char_boundary(MAX_LINE)]);
        let composition = self.composition(ui, is_active);
        let has_text = !line.is_empty() || composition;
        let cursor = ui.text_edit.editor.cursor.min(line.len());
        if composition {
            line.insert_str(cursor, ui.input.composition());
        }

        if !has_text || is_mixed {
            let hint = if is_mixed { "-" } else { self.hint };
            let color = ui.color(Col::TextDisabled);
            ui.mark_next_text("{", "}");
            ui.note_text(area.origin, hint);
            let mut p = ui.draw_list();
            let text = p.text(area.origin, hint);
            match clip {
                Some(clip) => text.clip_rect(clip),
                None => text,
            }
            .fill(color);
        }
        let mut origin = area.origin;
        if is_active {
            if std::mem::take(&mut ui.text_edit.follows_cursor) {
                let x = self.x_of(ui, &line, cursor);
                ui.text_edit.scroll_x = self.follow_sideways(ui, area, x);
            }
            origin.x -= ui.text_edit.scroll_x;
            let selection = ui.text_edit.editor.selection();
            if !composition && !selection.is_empty() {
                let end = selection.end.min(line.len());
                self.draw_selection(ui, origin, &line, selection.start.min(end)..end);
            }
        } else if self.flags.contains(InputTextFlags::ELIDE_LEFT) && has_text {
            let end = line.len();
            let width = self.x_of(ui, &line, end);
            origin.x -= (width - area.inner_width).max(0.0);
        }
        if has_text && !is_mixed {
            ui.mark_next_text("{", "}");
            self.draw_text(ui, origin, &line, clip);
        }
        if composition {
            self.draw_composition(ui, origin, &line, cursor);
        }
        if is_active {
            self.draw_cursor(ui, origin, &line, cursor);
        }
        ui.text_edit.line_buffer = line;
    }

    /// Whether an input method is composing text here.
    fn composition(&self, ui: &Ui, is_active: bool) -> bool {
        is_active && !self.is_read_only() && !ui.input.composition().is_empty()
    }

    fn draw_text(&self, ui: &mut Ui, pos: Vec2, line: &str, clip: Option<Rect>) {
        let mut buffer = std::mem::take(&mut ui.shortened);
        let shown = self.shown(line, &mut buffer);
        let color = ui.color(Col::Text);
        let mut p = ui.draw_list();
        let text = p.text(pos, shown);
        match clip {
            Some(clip) => text.clip_rect(clip),
            None => text,
        }
        .fill(color);
        // Nobody should find a password in a bug report, not even how long it is.
        let is_password = self.flags.contains(InputTextFlags::PASSWORD);
        ui.note_text(pos, if is_password { "***" } else { shown });
        ui.shortened = buffer;
    }

    fn draw_selection(&self, ui: &mut Ui, origin: Vec2, line: &str, range: Range<usize>) {
        let start = self.x_of(ui, line, range.start);
        let end = self.x_of(ui, line, range.end);
        let height = ui.font.line_height;
        let (start, end) = (
            ui.grid.floor1(origin.x + start),
            ui.grid.round1(origin.x + end),
        );
        let rect = Rect::new([start, origin.y], [end.max(start), origin.y + height]);
        let color = ui.color(Col::TextSelectedBg);
        ui.draw_list().rect(rect).fill(color);
    }

    /// A line below what is being composed, and a thicker one below the selected part of that.
    fn draw_composition(&self, ui: &mut Ui, origin: Vec2, line: &str, start: usize) {
        let end = start + ui.input.composition().len();
        let selected = ui
            .input
            .composition_cursor()
            .filter(|(from, to)| from < to)
            .map(|(from, to)| start + from..start + to);
        let y = origin.y + ui.font.ascent + ui.grid.length(2.0);
        let color = ui.color(Col::Text);
        for (range, thickness) in [(Some(start..end), 1.0), (selected, 2.0)] {
            let Some(range) = range.filter(|range| {
                line.is_char_boundary(range.start)
                    && range.end <= line.len()
                    && line.is_char_boundary(range.end)
            }) else {
                continue;
            };
            let from = origin.x + self.x_of(ui, line, range.start);
            let to = origin.x + self.x_of(ui, line, range.end);
            let thickness = ui.grid.length(thickness);
            ui.draw_list()
                .rect(Rect::new([from, y], [to, y + thickness]))
                .fill(color);
        }
    }

    fn draw_cursor(&self, ui: &mut Ui, origin: Vec2, line: &str, cursor: usize) {
        if ui.items.active != ui.text_edit.id {
            return;
        }
        let mut at = cursor;
        if self.composition(ui, true) {
            // The input method says where, or wants to have none.
            let Some((_, end)) = ui.input.composition_cursor() else {
                return;
            };
            at += end;
        }
        if ui.config.input_text_cursor_blink && ui.input.has_focus() {
            let wait = ui.text_edit.next_blink(ui.time);
            ui.repaint.after(wait as f32);
            if !ui.text_edit.is_cursor_on(ui.time) {
                return;
            }
        }
        let at = line.floor_char_boundary(at);
        let x = ui.grid.round1(origin.x + self.x_of(ui, line, at));
        let width = ui.style.input_text_cursor_size.max(ui.grid.pixel());
        let height = ui.font.line_height;
        let color = ui.color(Col::InputTextCursor);
        ui.draw_list()
            .rect(Rect::from_min_size([x, origin.y], [width, height]))
            .fill(color);
    }

    fn draw_lines(&self, ui: &mut Ui, area: &TextArea) {
        let is_active = self.is_shown_as_active(ui, area);
        let line_height = ui.font.line_height;
        let clip = ui.clip_rect();
        let mut line = std::mem::take(&mut ui.text_edit.line_buffer);
        let mut lines = std::mem::take(if is_active {
            &mut ui.text_edit.lines
        } else {
            // Those of the text itself.
            &mut ui.other_lines
        });
        if !is_active {
            let request = ui.text_request("", area.wrap_width);
            let fonts = ui.shared.fonts_mut();
            lines.update_for(area.id, self.text, &request, fonts);
        }
        let count = lines.count();
        let row_at = |y: f32| ((y - area.origin.y) / line_height).max(0.0) as usize;
        let rows = if ui.is_capturing() {
            0..count
        } else {
            row_at(clip.min.y)..(row_at(clip.max.y) + 1).min(count)
        };
        let cursor_row = is_active.then(|| lines.row_of(&ui.text_edit.editor));
        let composition = self.composition(ui, is_active);

        let is_empty = if is_active {
            ui.text_edit.editor.text().is_empty() && !composition
        } else {
            self.text.is_empty()
        };
        if is_empty {
            let color = ui.color(Col::TextDisabled);
            if !self.hint.is_empty() {
                ui.mark_next_text("{", "}");
                ui.note_text(area.origin, self.hint);
            }
            ui.draw_list().text(area.origin, self.hint).fill(color);
        }

        let mut width = 0.0_f32;
        let mut cursor_x = 0.0;
        for row in rows.clone() {
            let range = lines.range(row);
            line.clear();
            let source = if is_active {
                ui.text_edit.editor.text()
            } else {
                self.text.as_str()
            };
            line.push_str(&source[range.clone()]);
            let origin = area.origin + vec2(0.0, row as f32 * line_height);
            if is_active {
                let selection = ui.text_edit.editor.selection();
                let start = selection.start.max(range.start);
                let end = selection.end.min(range.end);
                if start < end || selection.start <= range.end && selection.end > range.end {
                    let start = start.min(range.end);
                    self.draw_selection(
                        ui,
                        origin,
                        &line,
                        start - range.start..end.max(start) - range.start,
                    );
                    if selection.end > range.end && !lines.is_wrapped(row) {
                        // The line break is selected as well.
                        let x = origin.x + self.x_of(ui, &line, line.len());
                        let color = ui.color(Col::TextSelectedBg);
                        let size = vec2(ui.grid.floor1(line_height * 0.4), line_height);
                        let x = ui.grid.round1(x);
                        ui.draw_list()
                            .rect(Rect::from_min_size([x, origin.y], size))
                            .fill(color);
                    }
                }
            }
            let is_cursor_row = cursor_row == Some(row);
            let cursor = if is_cursor_row {
                (ui.text_edit.editor.cursor - range.start).min(line.len())
            } else {
                0
            };
            if is_cursor_row && composition {
                line.insert_str(cursor, ui.input.composition());
            }
            if !is_empty || self.hint.is_empty() {
                let (first, last) = (row == 0, row + 1 == count);
                ui.mark_next_text(if first { "{" } else { "" }, if last { "}" } else { "" });
            }
            self.draw_text(ui, origin, &line, None);
            if is_cursor_row {
                if composition {
                    self.draw_composition(ui, origin, &line, cursor);
                }
                self.draw_cursor(ui, origin, &line, cursor);
            }
            width = width.max(ui.text_size(&line).x);
        }
        if is_active {
            ui.text_edit.lines = lines;
        } else {
            ui.other_lines = lines;
        }
        ui.text_edit.line_buffer = line;

        if is_active && std::mem::take(&mut ui.text_edit.follows_cursor) {
            cursor_x = self.cursor_x(ui);
            let row = cursor_row.unwrap_or(0);
            let top = area.origin.y + row as f32 * line_height;
            let (x, gap) = (area.origin.x + cursor_x, line_height);
            let left = (x - gap).max(area.origin.x);
            // In the window only. What is around it stays.
            let padding = ui.style.frame_padding;
            let rect = Rect::new([left, top], [x + gap, top + line_height]);
            ui.scroll_text_into_view(rect, padding, area.wrap_width.is_none());
        }
        // The window finds out how far it can be scrolled. The widest line counts even if it is
        // out of sight now.
        let wide = lines_width(ui, area, width.max(cursor_x));
        let size = vec2(
            if area.wrap_width.is_some() { 0.0 } else { wide },
            count as f32 * line_height,
        );
        let current = ui.current_window();
        let layout = &mut ui.windows[current].layout;
        layout.cursor = area.origin;
        layout.cursor_max = layout.cursor_max.max(area.origin + size);
    }
}

/// Lines longer than this are cut off on display.
const MAX_LINE: usize = 1 << 20;

/// Keeps the width that the window has been scrolled through already.
fn lines_width(ui: &Ui, area: &TextArea, visible: f32) -> f32 {
    let window = &ui.windows[ui.current_window()];
    let scrolled = window.scroll.x + area.inner_width;
    if window.scroll.x > 0.0 {
        visible.max(scrolled.min(window.content_size.x))
    } else {
        visible
    }
}

impl Ui {
    /// Moves the content of the current window so that a part of it can be seen.
    fn scroll_text_into_view(&mut self, rect: Rect, padding: Vec2, sideways: bool) {
        let current = self.current_window();
        let window = &mut self.windows[current];
        let view = window.inner_rect.expand(-padding);
        let scroll = window.scroll;
        if rect.min.y < view.min.y {
            window.set_scroll(1, scroll.y + rect.min.y - view.min.y);
        } else if rect.max.y > view.max.y {
            window.set_scroll(1, scroll.y + rect.max.y - view.max.y);
        }
        if !sideways {
            return;
        }
        if rect.min.x < view.min.x {
            window.set_scroll(0, scroll.x + rect.min.x - view.min.x);
        } else if rect.max.x > view.max.x {
            window.set_scroll(0, scroll.x + rect.max.x - view.max.x);
        }
    }

    /// A box for typing a line of text. Returns whether the text was changed.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, name: &mut String) {
    /// if ui.input_text("Name", name) {
    ///     println!("Hello, {name}!");
    /// }
    /// # }
    /// ```
    ///
    /// Options are in [`InputText`], which also tells when Enter was pressed.
    pub fn input_text(&mut self, label: &str, text: &mut String) -> bool {
        InputText::new(label, text).show(self).changed
    }

    /// A box for typing text that can have several lines. For the size, 0 is the default for each
    /// axis, and a negative value the distance to keep from the lower right corner of the window.
    /// Returns whether the text was changed.
    pub fn input_text_multiline(
        &mut self,
        label: &str,
        text: &mut String,
        size: impl Into<Vec2>,
    ) -> bool {
        InputText::new(label, text)
            .multiline(size)
            .show(self)
            .changed
    }

    /// Whether the user is typing into a text input.
    pub fn is_typing(&self) -> bool {
        self.items.active.is_some() && self.items.active == self.text_edit.id
    }
}
