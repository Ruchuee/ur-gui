//! IDs, colors, fonts and other things that apply to everything inside of a closure.
//!
//! Ported from `imgui.cpp`, "ID STACK" and "STYLING", where they are pairs of `Push` and `Pop`
//! functions.

use std::any::Any;
use std::hash::Hash;

use crate::Ui;
use crate::context::MouseCursor;
use crate::id::Id;
use crate::input::{Input, KeyChord, Route};
use crate::input::{Owner, RouteContext};
use crate::item::ItemFlags;
use crate::math::{Color, Rect, Vec2};
use crate::style::{Col, Style, StyleVar};
use crate::text::{Antialiasing, FontId, TextStyle, Weight};

impl Ui {
    #[inline]
    pub(crate) fn id_scope(&self) -> Id {
        let window = &self.windows[self.current_window()];
        // There is always the window's own.
        window.ids.last().copied().unwrap_or(window.id)
    }

    /// The ID that a widget with this label has, if it is submitted here.
    pub fn id(&self, label: &str) -> Id {
        let scope = self.id_scope();
        let id = scope.child(label);
        if self.debug.ids.is_on {
            self.debug.ids.note_label(id, scope, label);
        }
        id
    }

    /// The [`id`](Self::id) for a label, and the part of the label that is shown.
    #[inline]
    pub(crate) fn id_and_visible<'l>(&self, label: &'l str) -> (Id, &'l str) {
        let scope = self.id_scope();
        let (id, visible) = scope.child_and_visible(label);
        if self.debug.ids.is_on {
            self.debug.ids.note_label(id, scope, label);
        }
        (id, visible)
    }

    /// Gives everything inside IDs of its own. Without it, widgets with the same label could not
    /// be told apart.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, files: &mut Vec<String>) {
    /// let mut deleted = None;
    /// for (i, file) in files.iter().enumerate() {
    ///     ui.with_id(i, |ui| {
    ///         ui.text(file);
    ///         ui.same_line();
    ///         if ui.button("Delete") {
    ///             deleted = Some(i);
    ///         }
    ///     });
    /// }
    /// # }
    /// ```
    pub fn with_id<R>(&mut self, key: impl Hash, content: impl FnOnce(&mut Self) -> R) -> R {
        let scope = self.id_scope();
        let id = scope.key(&key);
        if self.debug.ids.is_on {
            self.debug.ids.note_key(id, scope, &key);
        }
        self.with_raw_id(id, content)
    }

    /// Makes `id` itself the scope of everything inside, whatever the current one is.
    pub fn with_raw_id<R>(&mut self, id: Id, content: impl FnOnce(&mut Self) -> R) -> R {
        if self.debug.ids.is_on {
            // Unless it is known where it comes from.
            self.debug.ids.note_raw(id);
        }
        let current = self.current_window();
        self.windows[current].ids.push(id);
        let result = content(self);
        self.windows[current].ids.pop();
        result
    }

    /// The style as changed by the scopes around. To change it for good, use
    /// [`Context::style_mut`](crate::Context::style_mut).
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// A color of the style, at the opacity that things have here.
    pub fn color(&self, col: Col) -> Color {
        self.with_opacity(self.style.colors[col])
    }

    /// Applies the opacity of the style to a color.
    pub fn with_opacity(&self, color: Color) -> Color {
        color.multiply_alpha(self.style.alpha)
    }

    pub fn with_color<R>(
        &mut self,
        col: Col,
        color: impl Into<Color>,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = std::mem::replace(&mut self.style.colors[col], color.into());
        let result = content(self);
        self.style.colors[col] = previous;
        result
    }

    /// Changes a value of the style.
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// # use ur_gui::style::StyleVar;
    /// # fn example(ui: &mut Ui) {
    /// ui.with_style(StyleVar::FrameRounding(6.0), |ui| ui.button("Round"));
    /// # }
    /// ```
    pub fn with_style<R>(&mut self, var: StyleVar, content: impl FnOnce(&mut Self) -> R) -> R {
        let previous = self.style.replace_var(var.snapped(self.grid));
        let result = content(self);
        self.style.replace_var(previous);
        result
    }

    /// Changes several values of the style.
    pub fn with_styles<R>(&mut self, vars: &[StyleVar], content: impl FnOnce(&mut Self) -> R) -> R {
        match vars {
            [] => content(self),
            [var, rest @ ..] => {
                let previous = self.style.replace_var(var.snapped(self.grid));
                // Not a call of `with_style`, whose closure would be a new type each time.
                let result = self.with_styles(rest, content);
                self.style.replace_var(previous);
                result
            }
        }
    }

    /// Changes the font and its size. The size is the em size in logical pixels.
    pub fn with_font<R>(
        &mut self,
        font: FontId,
        size: f32,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = self.font;
        self.set_font(font, size);
        let result = content(self);
        self.font = previous;
        self.shared.set_default_text(previous.id, previous.size);
        self.shared.set_default_style(previous.style);
        result
    }

    pub fn with_font_size<R>(&mut self, size: f32, content: impl FnOnce(&mut Self) -> R) -> R {
        self.with_font(self.font.id, size, content)
    }

    /// Bold text, in whatever font is the current one.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui) {
    /// ui.with_bold(|ui| ui.text("Important"));
    /// # }
    /// ```
    pub fn with_bold<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> R {
        self.with_font_weight(Weight::BOLD, content)
    }

    /// Text as heavy as this, for example 600. If a font does not come in that weight, it is the
    /// closest one.
    pub fn with_font_weight<R>(
        &mut self,
        weight: impl Into<Weight>,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let style = TextStyle {
            weight: Some(weight.into()),
            ..self.font.style
        };
        self.with_text_style(style, content)
    }

    /// Italic text, in whatever font is the current one.
    pub fn with_italic<R>(&mut self, content: impl FnOnce(&mut Self) -> R) -> R {
        let style = TextStyle {
            italic: Some(true),
            ..self.font.style
        };
        self.with_text_style(style, content)
    }

    fn with_text_style<R>(&mut self, style: TextStyle, content: impl FnOnce(&mut Self) -> R) -> R {
        let previous = self.font.style;
        self.set_font_style(style);
        let result = content(self);
        self.set_font_style(previous);
        result
    }

    /// Changes how the edges of letters are smoothed. A font that wants less smoothing than this
    /// still gets less.
    pub fn with_text_antialiasing<R>(
        &mut self,
        antialiasing: Antialiasing,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = self.shared.antialiasing();
        self.shared.set_antialiasing(antialiasing);
        let result = content(self);
        self.shared.set_antialiasing(previous);
        result
    }

    /// The size of the current font, for asking for a larger or smaller one with
    /// [`with_font_size`](Self::with_font_size).
    pub fn font_size(&self) -> f32 {
        self.font.base_size
    }

    /// Cuts off everything inside that is not in the rectangle. It cannot be clicked there
    /// either.
    pub fn with_clip_rect<R>(
        &mut self,
        rect: impl Into<Rect>,
        content: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let current = self.current_window();
        let previous = self.windows[current].clip_rect;
        let mut rect = rect.into().intersect(previous);
        rect.max = rect.max.max(rect.min);
        self.set_clip_rect(rect);
        let result = content(self);
        self.set_clip_rect(previous);
        result
    }

    pub(crate) fn set_clip_rect(&mut self, rect: Rect) {
        let current = self.current_window();
        let window = &mut self.windows[current];
        window.clip_rect = rect;
        window.draw_list.set_clip_rect(rect);
    }

    /// The part of the current window that can be seen.
    pub fn clip_rect(&self) -> Rect {
        self.windows[self.current_window()].clip_rect
    }

    /// Mouse and keyboard in this frame.
    pub fn input(&self) -> &Input {
        &self.input
    }

    /// Whether the mouse is in a rectangle and nothing cuts it off there. A window may be in
    /// front of it.
    pub fn is_mouse_in(&self, rect: impl Into<Rect>) -> bool {
        let clipped = rect.into().intersect(self.clip_rect());
        self.input
            .mouse_is_in(clipped, self.style.touch_extra_padding)
    }

    /// Where the mouse is, relative to a position. `None` when it is outside of the window.
    pub fn mouse_pos_from(&self, origin: impl Into<Vec2>) -> Option<Vec2> {
        self.input.mouse_pos().map(|pos| pos - origin.into())
    }

    /// The text that was copied last, in this or another application.
    pub fn clipboard_text(&mut self) -> Option<String> {
        self.clipboard.text()
    }

    /// Copies text, for this and other applications.
    pub fn set_clipboard_text(&mut self, text: &str) {
        self.clipboard.set_text(text);
    }

    /// Asks the platform to open an address in the browser.
    pub fn open_url(&mut self, url: &str) {
        self.open_url = Some(url.to_owned());
    }

    /// Changes what the mouse looks like, for this frame.
    pub fn set_mouse_cursor(&mut self, cursor: MouseCursor) {
        self.cursor = cursor;
    }

    /// Whether a shortcut was pressed that belongs to the current window: it only works while
    /// that has the focus, or one of its children.
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// # use ur_gui::input::{Key, Modifiers};
    /// # fn example(ui: &mut Ui) {
    /// if ui.shortcut(Modifiers::COMMAND + Key::S) {
    ///     // Save.
    /// }
    /// # }
    /// ```
    pub fn shortcut(&mut self, chord: impl Into<KeyChord>) -> bool {
        self.shortcut_with(chord, Route::Focused)
    }

    /// Whether a shortcut was pressed, for other conditions than the focus.
    ///
    /// It has to be asked for in every frame. If several places do, it is decided by the time of
    /// the next frame who gets it.
    ///
    /// Ported from `Shortcut`.
    pub fn shortcut_with(&mut self, chord: impl Into<KeyChord>, route: Route) -> bool {
        if self.items.flags.contains(ItemFlags::DISABLED) {
            return false;
        }
        self.shortcut_for(chord.into(), route, self.focus_scope())
    }

    pub(crate) fn shortcut_for(&mut self, chord: KeyChord, route: Route, owner: Id) -> bool {
        self.is_shortcut_routed(chord, route, owner)
            && self.input.is_chord_pressed(chord)
            && (route == Route::Unfiltered || self.input.key_allows(chord.key, Owner::Id(owner)))
    }

    /// The same, and also while the keys are held.
    pub(crate) fn shortcut_repeated(&mut self, chord: KeyChord, route: Route, owner: Id) -> bool {
        self.is_shortcut_routed(chord, route, owner)
            && self.input.modifiers() == chord.modifiers
            && self.input.is_key_pressed_or_repeated(chord.key)
            && (route == Route::Unfiltered || self.input.key_allows(chord.key, Owner::Id(owner)))
    }

    fn is_shortcut_routed(&mut self, chord: KeyChord, route: Route, owner: Id) -> bool {
        let context = RouteContext {
            focus_path: &self.windows.focus_path,
            active: self.items.active,
            active_uses_keyboard: self.items.active_uses_keyboard,
            wants_text: self.items.active.is_some() && self.items.active == self.text_edit.id,
        };
        self.router.request(chord, route, owner, context)
    }

    /// Something that a widget of your own has to remember, such as how far it has been scrolled. It
    /// starts as the default, and is kept for as long as the [`Context`](crate::Context).
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// # use ur_gui::math::Vec2;
    /// #[derive(Default)]
    /// struct Map {
    ///     scroll: Vec2,
    /// }
    ///
    /// fn map(ui: &mut Ui, name: &str) {
    ///     let id = ui.id(name);
    ///     let delta = ui.input().mouse_delta();
    ///     ui.state::<Map>(id).scroll += delta;
    /// }
    /// ```
    ///
    /// If it was asked for with another type before, it starts over.
    ///
    /// Takes the place of `GetStateStorage`.
    pub fn state<T: Any + Default + Send>(&mut self, id: Id) -> &mut T {
        let id = id.key("state");
        let entry = self.state.get_or_insert_with(id, || Box::new(T::default()));
        if !entry.is::<T>() {
            *entry = Box::new(T::default());
        }
        entry.downcast_mut().expect("it is of this type now")
    }

    /// Seconds since the first frame, or since what [`Context::set_time`] counts from.
    ///
    /// [`Context::set_time`]: crate::Context::set_time
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Seconds since the last frame. That may have been long ago; to move something, use
    /// [`animate`](Self::animate).
    pub fn delta_time(&self) -> f32 {
        self.delta_time
    }

    /// The number of frames so far, including this one.
    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }
}
