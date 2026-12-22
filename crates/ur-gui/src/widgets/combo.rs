use crate::Ui;
use crate::draw::Corners;
use crate::id::{Id, visible_label};
use crate::item::ItemOptions;
use crate::math::{Dir, Rect, Vec2, vec2};
use crate::popup::{PopupFlags, PopupPlacement, find_popup_pos};
use crate::style::{Col, StyleVar};
use crate::widgets::ButtonFlags;
use crate::window::{Cond, Role, WindowFlags, WindowRequest};

/// How much of a list is shown before it has to be scrolled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ComboHeight {
    /// About 4 entries.
    Small,
    /// About 8 entries.
    #[default]
    Regular,
    /// About 20 entries.
    Large,
    /// As many as fit on the screen.
    Largest,
}

/// A box that opens a list of options. See [`Ui::combo`].
#[must_use = "a combo box is not shown until `show` is called"]
#[derive(Debug)]
pub struct Combo<'u, 'a> {
    ui: &'u mut Ui,
    label: &'a str,
    preview: &'a str,
    height: ComboHeight,
    align_left: bool,
    arrow_button: bool,
    show_preview: bool,
    fit_preview: bool,
}

impl Ui {
    /// A box that shows `preview`, which should be the current choice, and opens a list when it is
    /// clicked. `content` fills that list, usually with [`selectable`](Self::selectable)s.
    ///
    /// ```
    /// # use ur_gui::Ui;
    /// #[derive(Clone, Copy, Debug, PartialEq)]
    /// enum Quality { Low, High }
    ///
    /// fn choose_quality(ui: &mut Ui, quality: &mut Quality) {
    ///     let name = |q| match q { Quality::Low => "Low", Quality::High => "High" };
    ///     ui.combo("Quality", name(*quality)).show(|ui| {
    ///         for option in [Quality::Low, Quality::High] {
    ///             ui.selectable_value(name(option), quality, option);
    ///         }
    ///     });
    /// }
    /// ```
    pub fn combo<'a>(&mut self, label: &'a str, preview: &'a str) -> Combo<'_, 'a> {
        Combo {
            ui: self,
            label,
            preview,
            height: ComboHeight::Regular,
            align_left: false,
            arrow_button: true,
            show_preview: true,
            fit_preview: false,
        }
    }

    /// A [`combo`](Self::combo) for one of several names, of which `index` is the current one.
    /// Returns whether that was changed.
    pub fn combo_index<S: AsRef<str>>(
        &mut self,
        label: &str,
        index: &mut usize,
        names: &[S],
    ) -> bool {
        let preview = names.get(*index).map_or("", |name| name.as_ref());
        let mut changed = false;
        self.combo(label, preview).show(|ui| {
            let mut clipper = ui.clipper(names.len());
            clipper.include(*index..*index + 1);
            while let Some(range) = clipper.step(ui) {
                for i in range {
                    ui.with_id(i, |ui| {
                        if ui.selectable(names[i].as_ref(), i == *index) && i != *index {
                            *index = i;
                            changed = true;
                        }
                        if i == *index {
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

    /// The height of a popup that shows this many lines.
    fn popup_height_for(&self, lines: f32) -> f32 {
        let spacing = self.style.item_spacing.y;
        (self.font.line_height + spacing) * lines - spacing + self.style.window_padding.y * 2.0
    }
}

impl Combo<'_, '_> {
    /// How much of the list is shown.
    pub fn height(mut self, height: ComboHeight) -> Self {
        self.height = height;
        self
    }

    /// If the list is wider than the box, let it reach further to the left and not to the right.
    pub fn align_left(mut self) -> Self {
        self.align_left = true;
        self
    }

    /// Whether there is a button with an arrow at the right end.
    pub fn arrow_button(mut self, show: bool) -> Self {
        self.arrow_button = show;
        self
    }

    /// Only show the button with the arrow.
    pub fn without_preview(mut self) -> Self {
        self.show_preview = false;
        self.arrow_button = true;
        self
    }

    /// As wide as the preview needs it, instead of as wide as other widgets.
    pub fn fit_preview(mut self) -> Self {
        self.fit_preview = true;
        self
    }

    /// Shows the box, and the list with what `content` adds to it if that is open. Returns the
    /// result of `content`.
    ///
    /// Ported from `BeginCombo` and `EndCombo`.
    pub fn show<R>(self, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let Self { ui, .. } = self;
        if ui.is_skipping() {
            return None;
        }
        let id = ui.id(self.label);
        let label = visible_label(self.label);
        let label_size = ui.text_size(label);
        let padding = ui.style.frame_padding;
        let height = ui.frame_height();
        let arrow = if self.arrow_button { height } else { 0.0 };
        let width = if !self.show_preview {
            arrow
        } else if self.fit_preview {
            arrow + ui.text_size(self.preview).x + padding.x * 2.0
        } else {
            ui.item_width()
        };
        let pos = ui.cursor_pos();
        let rect = Rect::from_min_size(pos, [width, height]);
        let total = ui.rect_with_label(rect, label_size);
        ui.item_size(total.size(), Some(ui.frame_baseline()));
        let options = ItemOptions {
            nav_rect: Some(rect),
            ..ItemOptions::default()
        };
        if !ui.item_add_with(total, Some(id), options) {
            return None;
        }
        let button = ui.button_behavior(rect, id, ButtonFlags::empty());
        let popup = id.child("##ComboPopup");
        if button.pressed && !ui.popups.is_open_here(popup) {
            ui.open_popup_id(popup, PopupFlags::empty());
        }
        let is_open = ui.popups.is_open_here(popup);

        let rounding = ui.style.frame_rounding;
        let split = (rect.max.x - arrow).max(rect.min.x);
        ui.draw_nav_cursor(rect, id);
        if self.show_preview {
            let colors = [Col::FrameBg, Col::FrameBgHovered, Col::FrameBgHovered];
            let colors = colors.map(|col| ui.color(col));
            let color = ui.level_color(id, button.hovered.into(), colors);
            // The arrow may have no background of its own.
            let is_split = self.arrow_button && !ui.style.colors[Col::ComboArrowBg].is_invisible();
            let (corners, right) = if is_split {
                (Corners::LEFT, split)
            } else {
                (Corners::ALL, rect.max.x)
            };
            ui.draw_list()
                .rect(Rect::new(rect.min, [right, rect.max.y]))
                .rounding(rounding)
                .corners(corners)
                .fill(color);
        }
        if self.arrow_button {
            let colors = [Col::ComboArrowBg, Col::ButtonHovered, Col::ButtonHovered];
            let colors = colors.map(|col| ui.color(col));
            let is_used = is_open || button.hovered;
            let color = ui.level_color(id.child("##Arrow"), is_used.into(), colors);
            let corners = if width <= arrow {
                Corners::ALL
            } else {
                Corners::RIGHT
            };
            ui.draw_list()
                .rect(Rect::new([split, rect.min.y], rect.max))
                .rounding(rounding)
                .corners(corners)
                .fill(color);
            if split + arrow - padding.x <= rect.max.x {
                let size = ui.font.line_height;
                ui.draw_arrow(
                    vec2(split, rect.min.y) + Vec2::splat(padding.y),
                    size,
                    Dir::Down,
                );
            }
        }
        ui.draw_frame_border(rect, rounding);
        if self.show_preview {
            let area = Rect::new(rect.min + padding, [split, rect.max.y]);
            let size = ui.text_size(self.preview);
            ui.mark_next_text("{", "}");
            ui.draw_text_aligned(area, self.preview, size, Vec2::ZERO, area);
        }
        ui.draw_label(rect, label);
        if !is_open {
            return None;
        }
        let last = ui.items.last;
        let result = ui.combo_popup(popup, rect, self.height, self.align_left, content);
        ui.items.last = last;
        result
    }
}

impl Ui {
    /// The list of a combo box, connected to `rect`.
    ///
    /// Ported from `BeginComboPopup`.
    fn combo_popup<R>(
        &mut self,
        id: Id,
        rect: Rect,
        height: ComboHeight,
        align_left: bool,
        content: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        let lines = match height {
            ComboHeight::Small => Some(4.0),
            ComboHeight::Regular => Some(8.0),
            ComboHeight::Large => Some(20.0),
            ComboHeight::Largest => None,
        };
        let max_height = lines.map_or(f32::INFINITY, |lines| self.popup_height_for(lines));
        let limits = Rect::new([rect.width(), 0.0], [f32::INFINITY, max_height]);
        let mut request = WindowRequest {
            role: Role::Popup,
            limits: Some(limits),
            ..WindowRequest::default()
        };
        // One window for each level of combo boxes inside of combo boxes.
        let window_id = Id::new("##Combo").key(self.popups.depth);
        let mut pos = rect.bottom_left();
        if let Some(window) = self.windows.find(window_id)
            && self.windows[window].was_active
        {
            // The size that it is about to have.
            let size = self.next_auto_fit_size(window, &request);
            let mut side = Some(if align_left { Dir::Left } else { Dir::Down });
            let outer = self.popup_limits(window);
            let placement = PopupPlacement::Combo;
            pos = find_popup_pos(pos, size, &mut side, outer, rect, placement);
            self.windows[window].auto_pos_side = side;
        }
        request.pos = Some((pos, Cond::Always, Vec2::ZERO));
        let flags = WindowFlags::ALWAYS_AUTO_RESIZE
            | WindowFlags::NO_TITLE_BAR
            | WindowFlags::NO_RESIZE
            | WindowFlags::NO_SAVED_SETTINGS
            | WindowFlags::NO_MOVE;
        // The text in the list is right below that in the box.
        let padding = vec2(self.style.frame_padding.x, self.style.window_padding.y);
        let previous = self.style.replace_var(StyleVar::WindowPadding(padding));
        let result = self.show_popup(id, "##Combo", window_id, None, flags, &request, |ui| {
            // Only for the list itself, not for what is inside.
            let inner = ui.style.replace_var(previous);
            let result = content(ui);
            ui.style.replace_var(inner);
            result
        });
        self.style.replace_var(previous);
        result
    }

    /// A rectangle along with the label to the right of it.
    pub(crate) fn rect_with_label(&self, rect: Rect, label_size: Vec2) -> Rect {
        let mut total = rect;
        if label_size.x > 0.0 {
            total.max.x += self.style.item_inner_spacing.x + label_size.x;
        }
        total
    }

    /// The label to the right of a widget with a frame.
    pub(crate) fn draw_label(&mut self, rect: Rect, label: &str) {
        if label.is_empty() {
            return;
        }
        let color = self.color(Col::Text);
        let pos = vec2(
            rect.max.x + self.style.item_inner_spacing.x,
            rect.min.y + self.style.frame_padding.y,
        );
        self.note_text(pos, label);
        self.draw_list().text(pos, label).fill(color);
    }
}
