//! The menu that the right mouse button opens on a header.
//!
//! Ported from `imgui_tables.cpp`, "Tables: Context Menu".

use super::{ColumnFlags, TableFlags, TableIdx, TableSizing, TableState};
use crate::Ui;
use crate::id::visible_label;
use crate::input::MouseButton;
use crate::item::{HoveredFlags, ItemFlags};
use crate::math::Rect;
use crate::popup::PopupFlags;
use crate::widgets::MenuItem;
use crate::window::{Role, WindowFlags, WindowRequest};

type Entries<'a> = Option<&'a mut dyn FnMut(&mut Ui, Option<usize>)>;

/// What the user can change with the menu.
const CHANGEABLE: TableFlags = TableFlags::RESIZABLE
    .union(TableFlags::REORDERABLE)
    .union(TableFlags::HIDEABLE);

impl TableState {
    fn has_default_menu(&self) -> bool {
        self.flags.intersects(CHANGEABLE)
            && !self.flags.contains(TableFlags::NO_DEFAULT_CONTEXT_MENU)
    }
}

impl Ui {
    /// Opens the menu, for a column or for the table as a whole.
    ///
    /// Ported from `TableOpenContextMenu`.
    pub(super) fn open_table_menu(&mut self, idx: TableIdx, column: Option<usize>) {
        let table = &mut self.tables[idx];
        if !table.has_default_menu() && !table.menu.has_entries {
            return;
        }
        table.menu.is_open = true;
        table.menu.column = column;
        table.interacted = table.instance;
        let id = table.id.child("##ContextMenu");
        self.open_popup_id(id, PopupFlags::empty());
    }

    pub(super) fn open_table_menu_in_body(&mut self, idx: TableIdx) {
        let table = &self.tables[idx];
        let Some(column) = table.hovered_column else {
            return;
        };
        if table.flags.contains(TableFlags::CONTEXT_MENU_IN_BODY)
            && self.items.hovered.is_none()
            && self.input.is_mouse_released(MouseButton::Right)
        {
            let column = Some(column).filter(|column| *column < table.columns.len());
            self.open_table_menu(idx, column);
        }
    }

    /// Shows the menu if it is open.
    ///
    /// Ported from `TableBeginContextMenuPopup`.
    pub(super) fn show_table_menu(&mut self, idx: TableIdx, entries: &mut Entries<'_>) {
        let table = &self.tables[idx];
        if !table.menu.is_open || !table.is_interacted() {
            return;
        }
        let id = table.id.child("##ContextMenu");
        let request = WindowRequest {
            role: Role::Popup,
            ..WindowRequest::default()
        };
        let flags = WindowFlags::ALWAYS_AUTO_RESIZE
            | WindowFlags::NO_TITLE_BAR
            | WindowFlags::NO_SAVED_SETTINGS;
        self.show_popup(id, "##table_menu", id, None, flags, &request, |ui| {
            let table = &ui.tables[idx];
            let column = table
                .menu
                .column
                .filter(|column| *column < table.columns.len());
            let has_default = table.has_default_menu();
            if has_default {
                ui.default_table_menu(idx, column);
            }
            if let Some(entries) = entries {
                if has_default {
                    ui.separator();
                }
                entries(ui, column);
            }
        });
        if !self.popups.is_open(id) {
            self.tables[idx].menu.is_open = false;
            // The header was highlighted.
            self.repaint.now();
        }
    }

    /// Ported from `TableDrawDefaultContextMenu`.
    fn default_table_menu(&mut self, idx: TableIdx, column: Option<usize>) {
        let messages = std::mem::take(&mut self.config.messages);
        let flags = self.tables[idx].flags;
        if flags.contains(TableFlags::RESIZABLE) {
            if let Some(column) = column {
                let state = &self.tables[idx].columns[column];
                let enabled = state.can_resize && state.is_enabled;
                let entry = MenuItem::new(&messages.size_column).enabled(enabled);
                if entry.show(self) {
                    self.tables[idx].fit_column(column);
                }
            }
            let table = &self.tables[idx];
            let fits = table.enabled_fixed_count == table.enabled_count
                && table.sizing != TableSizing::FixedSame;
            // With columns that stretch, the size of the others is not all that is reset.
            let text = if fits {
                &messages.size_all_columns
            } else {
                &messages.reset_all_columns
            };
            if self.menu_item(text) {
                self.tables[idx].fit_all_columns();
                self.note_table_changed(idx);
            }
        }

        self.menu(&messages.reset).show(|ui| {
            let table = &ui.tables[idx];
            let (order, visibility) = (table.is_default_order, table.is_default_visibility);
            if flags.contains(TableFlags::REORDERABLE) {
                let entry = MenuItem::new(&messages.reset_order).enabled(!order);
                let resets = entry.show(ui);
                ui.tables[idx].resets_order |= resets;
            }
            if flags.contains(TableFlags::HIDEABLE) {
                let entry = MenuItem::new(&messages.reset_visibility).enabled(!visibility);
                let resets = entry.show(ui);
                ui.tables[idx].resets_visibility |= resets;
            }
            if flags.contains(TableFlags::RESIZABLE) {
                let resets = ui.menu_item(&messages.reset_sizes);
                ui.tables[idx].resets_sizes |= resets;
            }
        });
        if flags.contains(TableFlags::HIDEABLE) {
            self.separator();
            self.with_item_flags(ItemFlags::KEEP_POPUPS_OPEN, true, |ui| {
                ui.table_column_entries(idx, &messages.unnamed_column);
            });
        }
        self.config.messages = messages;
    }

    pub(super) fn note_table_changed(&mut self, idx: TableIdx) {
        if !self.tables[idx]
            .flags
            .contains(TableFlags::NO_SAVED_SETTINGS)
        {
            self.mark_settings_dirty();
        }
    }

    /// An entry for each column, which shows and hides it. Dragging one moves the column.
    fn table_column_entries(&mut self, idx: TableIdx, unnamed: &str) {
        let count = self.tables[idx].columns.len();
        let names = std::mem::take(&mut self.tables[idx].names);
        // Where the one that is being dragged can go.
        let is_dragging = self.items.active.is_some()
            && self.items.active_window == Some(self.current_window())
            && self.items.active_was_edited;
        let table = &self.tables[idx];
        let dragged = table.reordered.filter(|_| is_dragging);
        let allowed = dragged.map_or(0..=count - 1, |column| {
            let from = table.columns[column].display_order;
            table.allowed_order(from, 0)..=table.allowed_order(from, count - 1)
        });

        for place in 0..count {
            let table = &self.tables[idx];
            let i = table.order[place];
            let column = &table.columns[i];
            if column.flags.contains(ColumnFlags::DISABLED) {
                continue;
            }
            let (order, is_shown) = (column.display_order, column.is_user_enabled);
            // At least one has to stay.
            let is_last = is_shown && table.enabled_count <= 1;
            let enabled = !column.flags.contains(ColumnFlags::NO_HIDE)
                && !is_last
                && allowed.contains(&order);
            let can_move = table.flags.contains(TableFlags::REORDERABLE);
            let name = match visible_label(&names[column.name.clone()]) {
                "" => unnamed,
                name => name,
            };
            let toggled = self.with_id(("column", i), |ui| {
                let mut entry = MenuItem::new(name).selected(is_shown).enabled(enabled);
                entry.is_draggable = can_move;
                entry.show(ui)
            });
            if toggled {
                self.tables[idx].columns[i].is_user_enabled_next = !is_shown;
            }

            let last = self.items.last;
            let is_held = can_move
                && last.id.is_some()
                && self.items.active == last.id
                && !self.items.active_by_keyboard
                && self.input.is_mouse_dragging(MouseButton::Left);
            if !is_held {
                continue;
            }
            // So that the entry is not toggled when it is released.
            self.items.active_was_edited = true;
            self.tables[idx].reordered = Some(i);
            if !self.item_hovered_now(HoveredFlags::empty())
                && let Some(mouse) = self.input.mouse_pos()
            {
                let to = order_below_mouse(order, last.rect, mouse.y, count);
                self.tables[idx].queue_reorder(i, to);
            }
        }
        self.tables[idx].names = names;
    }
}

/// Which place the entry should have, going by how far the mouse is from it.
fn order_below_mouse(order: usize, rect: Rect, mouse_y: f32, count: usize) -> usize {
    let steps = |distance: f32| (distance / rect.height()).ceil().max(0.0) as usize;
    if mouse_y < rect.center().y {
        order.saturating_sub(steps(rect.min.y - mouse_y))
    } else {
        (order + steps(mouse_y - rect.max.y)).min(count - 1)
    }
}
