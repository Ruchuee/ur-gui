//! Ported from `SplitterBehavior` in `imgui_widgets.cpp`.

use crate::Ui;
use crate::context::MouseCursor;
use crate::id::Id;
use crate::math::{Color, Rect, Vec2, vec2};
use crate::style::Col;
use crate::widgets::ButtonFlags;

/// A line is only highlighted once the mouse has been over it for this long, to keep things calm
/// when it passes by.
const FEEDBACK_DELAY: f32 = 0.04;

/// The sizes of what is on either side of a splitter.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SplitterSizes {
    pub sizes: [f32; 2],
    pub min: [f32; 2],
}

impl Ui {
    /// A line that can be dragged to share space between what is on either side of it.
    /// `is_horizontal` is the direction of the line.
    pub(crate) fn splitter_behavior(
        &mut self,
        rect: Rect,
        id: Id,
        is_horizontal: bool,
        sizes: &mut SplitterSizes,
        background: Color,
    ) {
        if !self.item_add_no_nav(rect, id) {
            return;
        }
        let along = |v: Vec2| if is_horizontal { v.y } else { v.x };
        let margin = self.border_hover_padding();
        let target = rect.expand(if is_horizontal {
            vec2(0.0, margin)
        } else {
            vec2(margin, 0.0)
        });
        let button = self.button_behavior(target, id, ButtonFlags::FLATTEN_CHILDREN);
        let mut is_hovered = button.hovered;
        if is_hovered && !button.held && self.items.hovered_time <= FEEDBACK_DELAY {
            is_hovered = false;
            self.repaint.after(FEEDBACK_DELAY - self.items.hovered_time);
        }
        if button.held || is_hovered {
            self.cursor = if is_horizontal {
                MouseCursor::ResizeVertical
            } else {
                MouseCursor::ResizeHorizontal
            };
        }

        let mut rect = rect;
        if button.held
            && let Some(mouse) = self.input.mouse_pos()
        {
            let wanted = along(mouse - self.items.active_click_offset - target.min);
            let room = [0, 1].map(|i| (sizes.sizes[i] - sizes.min[i]).max(0.0));
            let moved = self.grid.round1(wanted.clamp(-room[0], room[1]));
            if moved != 0.0 {
                sizes.sizes[0] += moved;
                sizes.sizes[1] -= moved;
                rect = rect.translate(if is_horizontal {
                    vec2(0.0, moved)
                } else {
                    vec2(moved, 0.0)
                });
                self.mark_edited(id);
            }
        }
        let color = self.color(if button.held {
            Col::SeparatorActive
        } else if is_hovered {
            Col::SeparatorHovered
        } else {
            Col::Separator
        });
        let mut p = self.draw_list();
        p.rect(rect).fill(background);
        p.rect(rect).fill(color);
    }
}
