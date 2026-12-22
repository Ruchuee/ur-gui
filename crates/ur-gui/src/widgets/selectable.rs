use crate::Ui;
use crate::id::visible_label;
use crate::item::{ItemFlags, ItemOptions, ItemStatus};
use crate::math::{Rect, Vec2, vec2};
use crate::style::Col;
use crate::widgets::ButtonFlags;

bitflags::bitflags! {
    /// How a [`Selectable`] reacts.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct SelectableFlags: u8 {
        /// Choosing it leaves the popup open that it is in.
        const KEEP_POPUPS_OPEN = 1 << 0;
        /// A double click counts as well. Ask [`Input::is_mouse_double_clicked`] which one it was.
        ///
        /// [`Input::is_mouse_double_clicked`]: crate::input::Input::is_mouse_double_clicked
        const ALLOW_DOUBLE_CLICK = 1 << 1;
        /// Later items on top of this one get the mouse.
        const ALLOW_OVERLAP = 1 << 2;
        /// Look as if the mouse was over it.
        const HIGHLIGHT = 1 << 3;
        /// Moving there with the arrow keys chooses it, unless Ctrl is held. Always the case in a
        /// [`Ui::multi_select`].
        const SELECT_ON_NAV = 1 << 4;
        /// In a table: all of the row reacts, not only the column that it is in.
        const SPAN_ALL_COLUMNS = 1 << 5;
    }
}

/// Text that fills the line and can be chosen, as in a list. See [`Ui::selectable`].
#[must_use = "it is not shown until `show` is called"]
#[derive(Clone, Copy, Debug)]
pub struct Selectable<'a> {
    label: &'a str,
    selected: bool,
    disabled: bool,
    size: Vec2,
    flags: SelectableFlags,
    selection_index: Option<usize>,
    pub(crate) behavior: ButtonFlags,
    /// Reach to the right edge although the size says less.
    pub(crate) spans_width: bool,
    /// The mouse alone moves the keyboard focus here.
    pub(crate) focus_on_hover: bool,
    /// The mouse gets here even if a popup is open that would be in the way.
    pub(crate) ignores_popups: bool,
    pub(crate) rounding: Option<f32>,
}

impl<'a> Selectable<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            selected: false,
            disabled: false,
            size: Vec2::ZERO,
            flags: SelectableFlags::empty(),
            selection_index: None,
            behavior: ButtonFlags::empty(),
            spans_width: false,
            focus_on_hover: false,
            ignores_popups: false,
            rounding: None,
        }
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Dims it, and does not let it be chosen.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// For each axis, 0 is the default: all of the line, and the height of the text.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.size = size.into();
        self
    }

    /// Adds flags to those that are set.
    pub fn flags(mut self, flags: SelectableFlags) -> Self {
        self.flags |= flags;
        self
    }

    /// Which item this is, inside of a [`Ui::multi_select`].
    pub fn selection_index(mut self, index: usize) -> Self {
        self.selection_index = Some(index);
        self
    }

    /// Returns whether it was chosen.
    ///
    /// Ported from `Selectable`.
    pub fn show(self, ui: &mut Ui) -> bool {
        if ui.is_skipping() {
            return false;
        }
        let id = ui.id(self.label);
        let label = visible_label(self.label);
        let label_size = ui.text_size(label);
        let mut size = ui.grid.round(vec2(
            if self.size.x == 0.0 {
                label_size.x
            } else {
                self.size.x
            },
            if self.size.y == 0.0 {
                label_size.y
            } else {
                self.size.y
            },
        ));
        let ascent = ui.font.ascent;
        let offset = (ui.layout().baseline - ascent).max(0.0);
        let pos = ui.cursor_pos() + vec2(0.0, offset);
        ui.item_size(size, Some(ascent));

        // Only the text is part of the layout, but all of the line reacts.
        let work_right = ui.windows[ui.current_window()].work_rect.max.x;
        if self.size.x == 0.0 || self.spans_width {
            size.x = label_size.x.max(work_right - pos.x);
        }
        // There are no gaps between several of them, since each covers half of the spacing.
        let spacing = ui.style.item_spacing;
        let before = ui.grid.floor(spacing * 0.5);
        let mut rect = Rect::new(pos - before, pos + size + spacing - before);
        let spans_columns = self.flags.contains(SelectableFlags::SPAN_ALL_COLUMNS);
        let span = ui.table_span().filter(|_| spans_columns);
        if let Some([left, right]) = span {
            rect.min.x = left;
            rect.max.x = right;
        }
        let align_offset = ui.column_align_offset(label_size.x);

        let options = ItemOptions {
            flags: if self.disabled {
                ItemFlags::DISABLED
            } else {
                ItemFlags::empty()
            },
            ignores_popups: self.ignores_popups,
            ..ItemOptions::default()
        };
        if self.selection_index.is_some() {
            ui.items.next_selection = self.selection_index;
        }
        let is_visible = ui.item_add_spanning(rect, id, options, span);
        let is_multi_select = ui.is_multi_select_item();
        if !is_visible && !(is_multi_select && ui.multi_select.box_covers(rect)) {
            return false;
        }

        // The background is behind what is in the other columns.
        let outside = span.and_then(|_| ui.enter_table_background());

        let mut flags = self.behavior;
        if self.flags.contains(SelectableFlags::ALLOW_DOUBLE_CLICK) {
            flags |= ButtonFlags::ON_CLICK_RELEASE | ButtonFlags::ON_DOUBLE_CLICK;
        }
        if self.flags.contains(SelectableFlags::ALLOW_OVERLAP) {
            flags |= ButtonFlags::ALLOW_OVERLAP;
        }
        let was_selected = self.selected;
        let mut selected = self.selected;
        if is_multi_select {
            (selected, flags) = ui.multi_select_item_header(id, selected, flags);
        }
        let button = ui.button_behavior(rect, id, flags);
        let mut pressed = button.pressed;
        let mut auto_selected = false;
        if is_multi_select {
            (selected, pressed) = ui.multi_select_item_footer(id, selected, pressed);
        } else if self.flags.contains(SelectableFlags::SELECT_ON_NAV)
            && let Some(moved) = ui.nav.just_moved
            && moved.id == id
            && !moved.is_init
            && moved.to_scope == Some(ui.focus_scope())
            && !moved.modifiers.contains(crate::input::Modifiers::CTRL)
        {
            selected = true;
            pressed = true;
            auto_selected = true;
        }

        // So that the keyboard goes on from here.
        if (pressed || button.hovered && self.focus_on_hover) && !ui.nav.overrides_mouse {
            ui.focus_item_quietly(id, rect);
        }
        if pressed {
            ui.mark_edited(id);
        }
        let status = &mut ui.items.last.status;
        status.set(ItemStatus::TOGGLED_SELECTION, selected != was_selected);

        if is_visible {
            let highlighted = button.hovered || self.flags.contains(SelectableFlags::HIGHLIGHT);
            let rounding = self.rounding.unwrap_or(ui.style.selectable_rounding);
            if highlighted || selected {
                let color = ui.color(if button.held && highlighted {
                    Col::HeaderActive
                } else if highlighted {
                    Col::HeaderHovered
                } else {
                    Col::Header
                });
                ui.draw_list().rect(rect).rounding(rounding).fill(color);
            }
            if is_multi_select {
                ui.draw_nav_cursor_always(rect, id, rounding);
            } else {
                ui.draw_nav_cursor_with(rect, id, rounding, true);
            }
        }
        if let Some(outside) = outside {
            ui.leave_table_background(outside);
        }
        if is_visible {
            let right = (pos.x + size.x).min(work_right);
            let area = Rect::new(pos + vec2(align_offset, 0.0), [right, pos.y + size.y]);
            let align = ui.style.selectable_text_align;
            let dims = self.disabled && !ui.items.flags.contains(ItemFlags::DISABLED);
            ui.disabled(dims, |ui| {
                ui.draw_text_aligned(area, label, label_size, align, rect);
            });
        }

        if pressed
            && !auto_selected
            && !self.flags.contains(SelectableFlags::KEEP_POPUPS_OPEN)
            && !ui.items.last.flags.contains(ItemFlags::KEEP_POPUPS_OPEN)
            && ui.windows[ui.current_window()].role.is_popup()
        {
            ui.close_popup();
        }
        pressed
    }
}

impl Ui {
    /// Text that fills the line and can be chosen, as in a list. Returns whether that happened,
    /// which closes the popup it is in.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, files: &[String], current: &mut usize) {
    /// for (i, file) in files.iter().enumerate() {
    ///     if ui.selectable(file, i == *current) {
    ///         *current = i;
    ///     }
    /// }
    /// # }
    /// ```
    pub fn selectable(&mut self, label: &str, selected: bool) -> bool {
        Selectable::new(label).selected(selected).show(self)
    }

    /// A [`selectable`](Self::selectable) that sets `value` to `option`.
    pub fn selectable_value<T: PartialEq>(
        &mut self,
        label: &str,
        value: &mut T,
        option: T,
    ) -> bool {
        let is_selected = *value == option;
        let pressed = self.selectable(label, is_selected);
        if is_selected {
            // In a popup, the keyboard starts with what is chosen.
            self.set_focus_on_selected();
        }
        if pressed {
            *value = option;
        }
        pressed
    }

    /// Lets the keyboard continue from an item that the mouse was used on.
    pub(crate) fn focus_item_quietly(&mut self, id: crate::id::Id, rect: Rect) {
        let current = self.current_window();
        let layer = self.windows[current].layout.nav_layer;
        if self.windows.focused != Some(current) || self.nav.layer != layer {
            return;
        }
        let rect = self.nav_relative(current, rect);
        let scope = self.focus_scope();
        self.set_nav_id(Some(id), layer, Some(scope), rect);
        self.nav.cursor_visible = false;
    }
}
