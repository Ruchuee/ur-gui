use crate::Ui;
use crate::draw::{ArrowShape, ShapeKind};
use crate::id::Id;
use crate::input::{Key, KeyChord, Modifiers, MouseButton, Owner};
use crate::item::{HoveredFlags, ItemFlags, ItemOptions};
use crate::math::{Color, Dir, Rect, Vec2, vec2};
use crate::nav::ActivateFlags;
use crate::style::Col;
use crate::window::WindowIdx;

/// How long something has to be dragged over a closed tree node before that opens.
const DRAG_HOLD_TIME: f32 = 0.70;

bitflags::bitflags! {
    /// How [`Ui::button_behavior`] reacts. Without any flags: to the left mouse button, when it
    /// is released on the item it was pressed on.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct ButtonFlags: u32 {
        const MOUSE_LEFT = 1 << 0;
        const MOUSE_RIGHT = 1 << 1;
        const MOUSE_MIDDLE = 1 << 2;

        /// Pressed when the mouse button goes down.
        const ON_CLICK = 1 << 3;
        /// Pressed when the mouse button is released on the item it was pressed on.
        const ON_CLICK_RELEASE = 1 << 4;
        /// The same, wherever it is released.
        const ON_CLICK_RELEASE_ANYWHERE = 1 << 5;
        /// Pressed when the mouse button is released, wherever it was pressed.
        const ON_RELEASE = 1 << 6;
        const ON_DOUBLE_CLICK = 1 << 7;

        /// Get the mouse even where a child window is on top.
        const FLATTEN_CHILDREN = 1 << 8;
        /// Do not react while Ctrl, Shift or Alt is held.
        const NO_MODIFIERS = 1 << 9;
        /// With `ON_CLICK`: do not become active while the mouse button is held.
        const NO_HOLDING = 1 << 10;
        /// Do not give the window the focus.
        const NO_FOCUS = 1 << 11;
        /// Give the window the focus, but not the item.
        const KEEP_FOCUSED_ITEM = 1 << 12;
        /// Do not look hovered only because the keyboard is used and the item has the focus.
        const NO_HOVERED_ON_FOCUS = 1 << 13;
        /// Pressed when something is dragged over it and stays there for a moment.
        const ON_DRAG_HOLD = 1 << 14;
        /// Let other items see the mouse button as well, so that it can be pressed here and
        /// released there.
        const SHARE_MOUSE_BUTTON = 1 << 15;
        /// For invisible buttons: the keyboard can move there. Others always allow that.
        const ENABLE_NAV = 1 << 16;
        /// Later items on top of this one get the mouse.
        const ALLOW_OVERLAP = 1 << 17;
    }
}

impl ButtonFlags {
    const ANY_MOUSE_BUTTON: Self = Self::MOUSE_LEFT
        .union(Self::MOUSE_RIGHT)
        .union(Self::MOUSE_MIDDLE);
    const ANY_TRIGGER: Self = Self::ON_CLICK
        .union(Self::ON_CLICK_RELEASE)
        .union(Self::ON_CLICK_RELEASE_ANYWHERE)
        .union(Self::ON_RELEASE)
        .union(Self::ON_DOUBLE_CLICK);
}

/// What [`Ui::button_behavior`] has found out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ButtonResponse {
    /// It was used: do what the button is for.
    pub pressed: bool,
    pub hovered: bool,
    /// The mouse button is down since it was pressed on the item, wherever the mouse is now.
    pub held: bool,
}

impl ButtonResponse {
    /// 2 for pressed, 1 for hovered, 0 otherwise.
    pub(crate) fn level(self) -> u8 {
        match (self.held && self.hovered, self.hovered) {
            (true, _) => 2,
            (_, true) => 1,
            _ => 0,
        }
    }

    /// Picks one of three colors for something that is drawn like a button.
    /// [`Ui::button_color`] does the same, with a smooth transition between them.
    pub fn pick(self, normal: Col, hovered: Col, active: Col) -> Col {
        [normal, hovered, active][usize::from(self.level())]
    }
}

/// How often something that starts after `delay` and then happens every `interval` has happened
/// between two points in time.
///
/// Ported from `CalcTypematicRepeatAmount`.
fn repeat_count(from: f32, to: f32, delay: f32, interval: f32) -> u32 {
    let count = |t: f32| {
        if t < delay {
            0
        } else if interval > 0.0 {
            1 + ((t - delay) / interval) as u32
        } else {
            1
        }
    };
    count(to).saturating_sub(count(from))
}

impl Ui {
    /// Whether the mouse button was pressed in this frame, or it is held for so long that this
    /// counts as pressing it again.
    pub fn is_mouse_clicked_or_repeated(&mut self, button: MouseButton) -> bool {
        let Some(held) = self.input.mouse_down_duration(button) else {
            return false;
        };
        let (delay, interval) = (self.config.repeat_delay, self.config.repeat_interval);
        if held < delay {
            self.repaint.after(delay - held);
        } else if interval > 0.0 {
            self.repaint.after(interval - (held - delay) % interval);
        }
        held == 0.0 || repeat_count(held - self.delta_time, held, delay, interval) > 0
    }

    /// Makes an item react like a button. This is what everything that can be clicked is made
    /// of. Call it after [`item_add`](Self::item_add).
    ///
    /// ```
    /// # use ur_gui::{ButtonFlags, Ui};
    /// # use ur_gui::math::Rect;
    /// # use ur_gui::style::Col;
    /// /// A round button.
    /// fn dot(ui: &mut Ui, name: &str) -> bool {
    ///     if ui.is_skipping() {
    ///         return false;
    ///     }
    ///     let id = ui.id(name);
    ///     let rect = Rect::from_min_size(ui.cursor_pos(), [20.0, 20.0]);
    ///     ui.item_size(rect.size(), None);
    ///     if !ui.item_add(rect, Some(id)) {
    ///         return false;
    ///     }
    ///     let button = ui.button_behavior(rect, id, ButtonFlags::empty());
    ///     let colors = [Col::Button, Col::ButtonHovered, Col::ButtonActive];
    ///     let color = ui.button_color(id, button, colors[0], colors[1], colors[2]);
    ///     ui.draw_list().circle(rect.center(), 10.0).fill(color);
    ///     button.pressed
    /// }
    /// ```
    ///
    /// Ported from `ButtonBehavior`.
    pub fn button_behavior(&mut self, rect: Rect, id: Id, flags: ButtonFlags) -> ButtonResponse {
        let current = self.current_window();
        let item_flags = self.items.last.flags;
        let repeats = item_flags.contains(ItemFlags::BUTTON_REPEAT);
        let mut flags = flags;
        if item_flags.contains(ItemFlags::NO_FOCUS) {
            flags |= ButtonFlags::NO_FOCUS;
        }
        if flags.contains(ButtonFlags::ALLOW_OVERLAP) {
            self.items.last.flags |= ItemFlags::ALLOW_OVERLAP;
        }
        if !flags.intersects(ButtonFlags::ANY_MOUSE_BUTTON) {
            flags |= ButtonFlags::MOUSE_LEFT;
        }
        if !flags.intersects(ButtonFlags::ANY_TRIGGER) {
            flags |= if repeats {
                ButtonFlags::ON_CLICK
            } else {
                ButtonFlags::ON_CLICK_RELEASE
            };
        }

        let hovered_window = self.windows.hovered;
        if flags.contains(ButtonFlags::FLATTEN_CHILDREN)
            && hovered_window
                .is_some_and(|idx| self.windows[idx].dock_root == self.windows[current].dock_root)
        {
            self.windows.hovered = Some(current);
        }
        let mut hovered = self.item_hoverable(rect, id);
        let mut pressed = false;
        if self.drag_drop.is_active() {
            if flags.contains(ButtonFlags::ON_DRAG_HOLD)
                && self.drag_drop.opens_others()
                && self.item_hovered_now(HoveredFlags::WHEN_BLOCKED_BY_ACTIVE_ITEM)
            {
                hovered = true;
                self.set_hovered_id(id);
                let held = self.items.hovered_time;
                if held < DRAG_HOLD_TIME {
                    self.repaint.after(DRAG_HOLD_TIME - held);
                } else if held - self.delta_time < DRAG_HOLD_TIME {
                    pressed = true;
                    self.drag_drop.hold_pressed = Some(id);
                    self.focus_window_at(Some(current));
                }
            }
            hovered |= self.drag_drop.shows_as_hovered(id);
        }
        self.windows.hovered = hovered_window;

        let owner = Owner::Id(id);
        let blocking = Modifiers::CTRL | Modifiers::SHIFT | Modifiers::ALT;
        let modifiers_ok = !flags.contains(ButtonFlags::NO_MODIFIERS)
            || !self.input.modifiers().intersects(blocking);
        if hovered && modifiers_ok {
            let buttons = [
                (ButtonFlags::MOUSE_LEFT, MouseButton::Left),
                (ButtonFlags::MOUSE_RIGHT, MouseButton::Right),
                (ButtonFlags::MOUSE_MIDDLE, MouseButton::Middle),
            ];
            let mut usable = buttons
                .into_iter()
                .filter(|(flag, button)| {
                    flags.contains(*flag) && self.input.button_allows(*button, owner)
                })
                .map(|(_, button)| button);
            let clicked = usable
                .clone()
                .find(|&button| self.input.is_mouse_clicked(button));
            let released = usable.find(|&button| self.input.is_mouse_released(button));

            if let Some(button) = clicked
                && self.items.active != Some(id)
            {
                if !flags.contains(ButtonFlags::SHARE_MOUSE_BUTTON) {
                    self.input.set_button_owner(button, id);
                }
                let is_double = self.input.is_mouse_double_clicked(button);
                let is_pressed = flags.contains(ButtonFlags::ON_CLICK)
                    || flags.contains(ButtonFlags::ON_DOUBLE_CLICK) && is_double;
                pressed |= is_pressed;
                let waits = flags.intersects(
                    ButtonFlags::ON_CLICK_RELEASE
                        | ButtonFlags::ON_CLICK_RELEASE_ANYWHERE
                        | ButtonFlags::ON_RELEASE,
                );
                if waits || is_pressed {
                    if flags.contains(ButtonFlags::NO_HOLDING) {
                        self.clear_active_id();
                    } else {
                        self.set_active_id(id);
                        self.items.active_button = Some(button);
                    }
                    self.focus_by_click(current, id, flags);
                }
            }
            if let Some(button) = released
                && flags.contains(ButtonFlags::ON_RELEASE)
            {
                pressed |= !(repeats && self.has_repeated(button));
                if !flags.intersects(ButtonFlags::NO_FOCUS | ButtonFlags::KEEP_FOCUSED_ITEM) {
                    self.set_focus_id(id, current);
                }
                self.clear_active_id();
            }
            if repeats
                && self.items.active == Some(id)
                && let Some(button) = self.items.active_button
                && self.is_mouse_clicked_or_repeated(button)
                && !self.input.is_mouse_clicked(button)
            {
                pressed = true;
            }
            if pressed {
                self.hide_nav_cursor();
            }
        }

        // The keyboard. The item with the focus looks hovered, but the mouse may still hover
        // another one.
        if !item_flags.contains(ItemFlags::DISABLED) {
            if self.items.focused == Some(id)
                && self.nav.cursor_visible
                && self.nav.overrides_mouse
                && !flags.contains(ButtonFlags::NO_HOVERED_ON_FOCUS)
            {
                hovered = true;
            }
            if self.nav.activate_down == Some(id) {
                let by_code = self.nav.activate == Some(id);
                let by_key = self.nav.activate_pressed == Some(id)
                    || repeats && self.input.is_key_pressed_or_repeated(Key::Space);
                if by_code || by_key {
                    pressed = true;
                    let from_shortcut = self
                        .nav
                        .activate_flags
                        .contains(ActivateFlags::FROM_SHORTCUT);
                    self.set_active_id(id);
                    self.items.active_by_keyboard = true;
                    self.items.active_from_shortcut = from_shortcut;
                    if !flags.intersects(ButtonFlags::KEEP_FOCUSED_ITEM | ButtonFlags::NO_FOCUS)
                        && !from_shortcut
                    {
                        self.set_focus_id(id, current);
                    }
                }
            }
        }

        let mut held = false;
        if self.items.active == Some(id) && self.items.active_by_keyboard {
            if self.nav.activate_down == Some(id) {
                held = true;
            } else {
                self.clear_active_id();
            }
        } else if self.items.active == Some(id) {
            if self.items.active_just_activated {
                let mouse = self.input.mouse_pos().unwrap_or(rect.min);
                self.items.active_click_offset = mouse - rect.min;
            }
            match self.items.active_button {
                Some(button)
                    if self.input.is_mouse_down(button)
                        && self.input.button_allows(button, owner) =>
                {
                    held = true;
                }
                Some(button) => {
                    let counts = hovered && flags.contains(ButtonFlags::ON_CLICK_RELEASE)
                        || flags.contains(ButtonFlags::ON_CLICK_RELEASE_ANYWHERE);
                    // The second click has already been reported when it went down.
                    let was_double = flags.contains(ButtonFlags::ON_DOUBLE_CLICK)
                        && self.input.last_click_count(button) == 2;
                    pressed |= counts
                        && !self.drag_drop.is_active()
                        && !was_double
                        && !(repeats && self.has_repeated(button))
                        && self.input.is_mouse_released(button)
                        && self.input.button_allows(button, owner);
                    self.clear_active_id();
                }
                // Made active by something else than the mouse.
                None => self.clear_active_id(),
            }
        }
        if pressed && self.items.active == Some(id) {
            self.items.active_was_pressed = true;
        }
        if self.nav.is_highlighted(id) && !item_flags.contains(ItemFlags::DISABLED) {
            hovered = true;
        }
        ButtonResponse {
            pressed,
            hovered,
            held,
        }
    }

    /// Whether the button that was just released has been held for long enough to repeat, so
    /// that the release does not count.
    fn has_repeated(&self, button: MouseButton) -> bool {
        self.input
            .previous_mouse_down_duration(button)
            .is_some_and(|held| held >= self.config.repeat_delay)
    }

    fn focus_by_click(&mut self, window: WindowIdx, id: Id, flags: ButtonFlags) {
        if flags.contains(ButtonFlags::NO_FOCUS) {
            return;
        }
        if flags.contains(ButtonFlags::KEEP_FOCUSED_ITEM) {
            self.focus_window_or_last_child(window);
        } else {
            self.set_focus_id(id, window);
            self.focus_window_at(Some(window));
        }
    }

    /// A button. Returns whether it was pressed.
    pub fn button(&mut self, label: &str) -> bool {
        Button::new(label).show(self)
    }

    /// A button that is no higher than text, to be put into a line of it.
    pub fn small_button(&mut self, label: &str) -> bool {
        Button::new(label).small().show(self)
    }

    /// A button that shows nothing, for making something interactive that you draw yourself. On
    /// an axis where `size` is 0 it takes the space that is left.
    pub fn invisible_button(&mut self, name: &str, size: impl Into<Vec2>) -> bool {
        self.invisible_button_with(name, size, ButtonFlags::empty())
    }

    /// [`invisible_button`](Self::invisible_button) with options, for example to react to other
    /// mouse buttons.
    pub fn invisible_button_with(
        &mut self,
        name: &str,
        size: impl Into<Vec2>,
        flags: ButtonFlags,
    ) -> bool {
        if self.is_skipping() {
            return false;
        }
        let available = self.available_size().max(Vec2::splat(4.0));
        let size = self.resolve_size(size, self.grid.floor(available));
        let id = self.id(name);
        let rect = Rect::from_min_size(self.cursor_pos(), size);
        self.item_size(size, None);
        let options = ItemOptions {
            flags: if flags.contains(ButtonFlags::ENABLE_NAV) {
                ItemFlags::empty()
            } else {
                ItemFlags::NO_NAV
            },
            ..ItemOptions::default()
        };
        if !self.item_add_with(rect, Some(id), options) {
            return false;
        }
        let button = self.button_behavior(rect, id, flags);
        self.draw_nav_cursor(rect, id);
        button.pressed
    }

    /// A square button with an arrow.
    pub fn arrow_button(&mut self, name: &str, dir: Dir) -> bool {
        let size = Vec2::splat(self.frame_height());
        self.arrow_button_with(name, dir, size, ButtonFlags::empty())
    }

    pub(crate) fn arrow_button_with(
        &mut self,
        name: &str,
        dir: Dir,
        size: Vec2,
        flags: ButtonFlags,
    ) -> bool {
        if self.is_skipping() {
            return false;
        }
        let id = self.id(name);
        let rect = Rect::from_min_size(self.cursor_pos(), size);
        self.item_size(size, Some(self.frame_baseline()));
        if !self.item_add(rect, Some(id)) {
            return false;
        }
        let button = self.button_behavior(rect, id, flags);
        let (normal, hovered, active) = (Col::Button, Col::ButtonHovered, Col::ButtonActive);
        let color = self.button_color(id, button, normal, hovered, active);
        self.draw_nav_cursor(rect, id);
        self.draw_frame(rect, color, self.style.frame_rounding);
        let symbol = self.font.line_height;
        let pos = rect.center() - Vec2::splat(symbol * 0.5);
        self.draw_arrow(pos, symbol, dir);
        button.pressed
    }

    pub(crate) fn draw_arrow(&mut self, pos: Vec2, size: f32, dir: Dir) {
        let color = self.color(Col::Text);
        let shape = ArrowShape {
            size: self.style.symbol_arrow_size_factor,
            thickness: self.style.symbol_arrow_thickness_factor,
        };
        self.draw_list().arrow(pos, size, dir, shape, color);
    }

    /// An arrow on its way from pointing right, at 0, to pointing down, at 1.
    pub(crate) fn draw_turned_arrow(&mut self, pos: Vec2, size: f32, turned: f32) {
        let color = self.color(Col::Text);
        let shape = ArrowShape {
            size: self.style.symbol_arrow_size_factor,
            thickness: self.style.symbol_arrow_thickness_factor,
        };
        let center = pos + Vec2::splat(size * 0.5);
        let angle = turned * std::f32::consts::FRAC_PI_2;
        self.draw_list()
            .with_transform(center, angle, Vec2::ZERO, |p| {
                p.arrow(pos, size, Dir::Right, shape, color);
            });
    }

    /// The background of a widget, with the border that the style asks for.
    ///
    /// Ported from `RenderFrame`.
    pub fn draw_frame(&mut self, rect: Rect, color: Color, rounding: f32) {
        self.draw_list().rect(rect).rounding(rounding).fill(color);
        self.draw_frame_border(rect, rounding);
    }

    pub(crate) fn draw_frame_border(&mut self, rect: Rect, rounding: f32) {
        let border = self.style.frame_border_size;
        if border <= 0.0 {
            return;
        }
        let (color, shadow) = (self.color(Col::Border), self.color(Col::BorderShadow));
        let offset = Vec2::splat(self.grid.length(1.0));
        let mut p = self.draw_list();
        if !shadow.is_invisible() {
            p.rect(rect.translate(offset))
                .rounding(rounding)
                .stroke(shadow, border);
        }
        p.rect(rect).rounding(rounding).stroke(color, border);
    }

    /// The button that closes a window.
    pub(crate) fn close_button(&mut self, id: Id, pos: Vec2) -> bool {
        let size = self.font.line_height;
        let rect = Rect::from_min_size(pos, [size, size]);
        // When the button is nearly all there is to be seen of a window, leave something to
        // move it by.
        let current = self.current_window();
        let visible = self.windows[current].outer_clipped.area();
        let target = if visible < rect.area() * 1.5 {
            rect.expand(Vec2::splat(-self.grid.floor1(size * 0.25)))
        } else {
            rect
        };
        let is_visible = self.item_add(target, Some(id));
        let button = self.button_behavior(target, id, ButtonFlags::empty());
        if !is_visible {
            return button.pressed;
        }
        let level = if button.hovered && button.held {
            2
        } else {
            u8::from(button.hovered)
        };
        let colors = [
            Color::TRANSPARENT,
            self.color(Col::ButtonHovered),
            self.color(Col::ButtonActive),
        ];
        let background = self.level_color(id, level, colors);
        let rounding = self.style.frame_rounding;
        let color = self.color(Col::Text);
        let thickness = self.grid.length(1.0);
        let (center, arm) = (
            rect.center(),
            size * 0.5 * std::f32::consts::FRAC_1_SQRT_2 - 1.0,
        );
        let mut p = self.draw_list();
        p.rect(rect).rounding(rounding).fill(background);
        self.draw_nav_cursor_with(rect, id, rounding, true);
        let mut p = self.draw_list();
        let sizes = [arm, thickness];
        p.repeated(ShapeKind::Cross, sizes, center, color, |p| {
            for arm in [vec2(arm, arm), vec2(arm, -arm)] {
                p.line(center - arm, center + arm).stroke(color, thickness);
            }
        });
        button.pressed
    }

    /// The button that reduces a window to its title bar. Dragging it moves the window. With
    /// `node`, it is the one that opens the menu of a dock node.
    pub(crate) fn collapse_button(
        &mut self,
        window: WindowIdx,
        id: Id,
        pos: Vec2,
        node: Option<Id>,
    ) -> bool {
        let size = self.font.line_height;
        let rect = Rect::from_min_size(pos, [size, size]);
        let is_visible = self.item_add(rect, Some(id));
        let button = self.button_behavior(rect, id, ButtonFlags::empty());
        if is_visible {
            let idle = if button.held {
                self.color(Col::Button)
            } else {
                Color::TRANSPARENT
            };
            let hovered = self.color(Col::ButtonHovered);
            let colors = [idle, hovered, self.color(Col::ButtonActive)];
            let color = self.level_color(id, button.level(), colors);
            let rounding = self.style.frame_rounding;
            self.draw_list().rect(rect).rounding(rounding).fill(color);
            self.draw_nav_cursor_with(rect, id, rounding, true);
            if node.is_some() {
                let color = self.color(Col::Text);
                self.draw_list().menu_arrow(rect.min, size, color);
            } else {
                let dir = if self.windows[window].collapsed {
                    Dir::Right
                } else {
                    Dir::Down
                };
                self.draw_arrow(rect.min, size, dir);
            }
        }
        self.move_window_by_button(window, node);
        button.pressed
    }
}

/// A button with a label. See [`Ui::button`].
///
/// ```
/// # use ur_gui::{Button, Ui};
/// # fn example(ui: &mut Ui) {
/// // As wide as the window.
/// if Button::new("Save").size([-1.0, 0.0]).show(ui) {
///     // ...
/// }
/// # }
/// ```
#[must_use = "a button is not shown until `show` is called"]
#[derive(Clone, Copy, Debug)]
pub struct Button<'a> {
    label: &'a str,
    size: Vec2,
    small: bool,
    flags: ButtonFlags,
    shortcut: Option<KeyChord>,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            size: Vec2::ZERO,
            small: false,
            flags: ButtonFlags::empty(),
            shortcut: None,
        }
    }

    /// A shortcut that presses the button while its window has the focus.
    pub fn shortcut(mut self, chord: impl Into<KeyChord>) -> Self {
        self.shortcut = Some(chord.into());
        self
    }

    /// For each axis, 0 fits the label, and a negative value is the distance to keep from the
    /// lower right corner of the window.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.size = size.into();
        self
    }

    /// No higher than text.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// How it reacts to the mouse.
    pub fn flags(mut self, flags: ButtonFlags) -> Self {
        self.flags = flags;
        self
    }

    /// Returns whether it was pressed.
    pub fn show(self, ui: &mut Ui) -> bool {
        if ui.is_skipping() {
            return false;
        }
        let (id, label) = ui.id_and_visible(self.label);
        let text_size = ui.text_size(label);
        let mut padding = ui.style.frame_padding;
        let mut pos = ui.cursor_pos();
        if self.small {
            padding.y = 0.0;
            // Next to something with a frame, the text goes on the same baseline.
            pos.y += (ui.layout().baseline - ui.font.ascent).max(0.0);
        }
        let size = ui.resolve_size(self.size, text_size + padding * 2.0);
        let rect = Rect::from_min_size(pos, size);
        ui.item_size(size, Some(ui.font.ascent + padding.y));
        ui.items.next_shortcut = self.shortcut;
        if !ui.item_add(rect, Some(id)) {
            return false;
        }
        let button = ui.button_behavior(rect, id, self.flags);
        let (normal, hovered, active) = (Col::Button, Col::ButtonHovered, Col::ButtonActive);
        let color = ui.button_color(id, button, normal, hovered, active);
        ui.draw_nav_cursor(rect, id);
        ui.draw_frame(rect, color, ui.style.frame_rounding);
        ui.mark_next_text("[", "]");
        ui.draw_text_aligned(
            rect.expand(-padding),
            label,
            text_size,
            ui.style.button_text_align,
            rect,
        );
        button.pressed
    }
}

#[cfg(test)]
mod tests {
    use super::repeat_count;

    #[test]
    fn repetitions_are_counted_once() {
        let total: u32 = (0..100)
            .map(|i| repeat_count(i as f32 * 0.01, (i + 1) as f32 * 0.01, 0.275, 0.05))
            .sum();
        assert_eq!(total, 1 + ((1.0 - 0.275) / 0.05) as u32);
        assert_eq!(repeat_count(0.0, 1.0, 0.5, 0.0), 1);
        assert_eq!(repeat_count(0.0, 0.2, 0.275, 0.05), 0);
    }
}
