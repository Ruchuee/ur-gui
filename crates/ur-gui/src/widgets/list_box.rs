use crate::Ui;
use crate::id::visible_label;
use crate::math::{Rect, Vec2, vec2};
use crate::window::ChildFlags;

/// A framed list that can be scrolled. See [`Ui::list_box`].
#[must_use = "a list is not shown until `show` is called"]
#[derive(Debug)]
pub struct ListBox<'u, 'a> {
    ui: &'u mut Ui,
    label: &'a str,
    size: Vec2,
}

impl Ui {
    /// A framed list that can be scrolled, for [`selectable`](Self::selectable)s.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, fruits: &[&str], current: &mut usize) {
    /// ui.list_box("Fruit").show(|ui| {
    ///     for (i, fruit) in fruits.iter().enumerate() {
    ///         ui.selectable_value(fruit, current, i);
    ///     }
    /// });
    /// # }
    /// ```
    pub fn list_box<'a>(&mut self, label: &'a str) -> ListBox<'_, 'a> {
        ListBox {
            ui: self,
            label,
            size: Vec2::ZERO,
        }
    }

    /// A [`list_box`](Self::list_box) for one of several names, of which `index` is the current
    /// one. It is as high as `lines` of them. Returns whether the choice was changed.
    pub fn list_box_index<S: AsRef<str>>(
        &mut self,
        label: &str,
        index: &mut usize,
        names: &[S],
        lines: usize,
    ) -> bool {
        // A part of the next line shows that there is more.
        let lines = lines as f32 + 0.25;
        let step = self.font.line_height + self.style.item_spacing.y;
        let height = self
            .grid
            .floor1(step * lines + self.style.frame_padding.y * 2.0);
        let mut changed = false;
        self.list_box(label).size([0.0, height]).show(|ui| {
            let mut clipper = ui.clipper(names.len()).item_height(step);
            clipper.include(*index..*index + 1);
            while let Some(range) = clipper.step(ui) {
                for i in range {
                    ui.with_id(i, |ui| {
                        let is_selected = i == *index;
                        if ui.selectable(names[i].as_ref(), is_selected) {
                            changed |= !is_selected;
                            *index = i;
                        }
                        if is_selected {
                            ui.set_focus_on_selected();
                        }
                    });
                }
            }
        });
        if changed {
            let id = self.id(label);
            self.mark_edited(id);
        }
        changed
    }
}

impl ListBox<'_, '_> {
    /// For each axis, 0 is the default: the width of other widgets, and about 7 lines. A negative
    /// value is the distance to keep from the lower right corner of the window.
    pub fn size(mut self, size: impl Into<Vec2>) -> Self {
        self.size = size.into();
        self
    }

    /// Shows the list with what `content` adds to it. Returns the result of `content`, or `None`
    /// if the list is out of sight.
    ///
    /// Ported from `BeginListBox` and `EndListBox`.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let Self { ui, label, size } = self;
        if ui.is_skipping() {
            return None;
        }
        let shown = visible_label(label);
        let label_size = ui.text_size(shown);
        let step = ui.font.line_height + ui.style.item_spacing.y;
        let default = vec2(
            ui.item_width(),
            ui.grid.floor1(step * 7.25 + ui.style.frame_padding.y * 2.0),
        );
        let size = ui.resolve_size(size, default);
        let size = vec2(size.x, size.y.max(label_size.y));
        let rect = Rect::from_min_size(ui.cursor_pos(), size);
        let total = ui.rect_with_label(rect, label_size);
        if !total.overlaps(ui.clip_rect()) {
            ui.item_size(total.size(), Some(ui.frame_baseline()));
            ui.item_add(total, None);
            return None;
        }
        ui.group(|ui| {
            if !shown.is_empty() {
                ui.draw_label(rect, shown);
                let layout = ui.layout();
                layout.cursor_max = layout.cursor_max.max(total.max);
                ui.align_text_to_frame();
            }
            ui.child(label)
                .size(size)
                .flags(ChildFlags::FRAME_STYLE)
                .show(content)
        })
    }
}
