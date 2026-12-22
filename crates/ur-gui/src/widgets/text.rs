use std::fmt::{Arguments, Write};

use crate::Ui;
use crate::context::MouseCursor;
use crate::id::visible_label;
use crate::math::{Color, Rect, Vec2, vec2};
use crate::style::Col;
use crate::text::TextRequest;
use crate::widgets::ButtonFlags;

/// Text longer than this is only looked at where it can be seen.
const LONG_TEXT: usize = 2000;

impl Ui {
    /// The size that text has in the current font, without wrapping.
    pub fn text_size(&mut self, text: &str) -> Vec2 {
        self.wrapped_text_size(text, None)
    }

    /// The size that text has when it is wrapped at this width.
    pub fn wrapped_text_size(&mut self, text: &str, wrap_width: Option<f32>) -> Vec2 {
        let request = self.text_request(text, wrap_width);
        self.shared.fonts_mut().measure(&request)
    }

    pub(crate) fn text_request<'t>(
        &self,
        text: &'t str,
        wrap_width: Option<f32>,
    ) -> TextRequest<'t> {
        TextRequest {
            text,
            font: self.font.id,
            style: self.font.style,
            size: self.font.size,
            density: self.grid.density(),
            wrap_width,
            is_rtl: None,
        }
    }

    /// Text into a rectangle, for example (0.5, 0.5) for the center. What is outside of `clip`
    /// is cut off.
    ///
    /// Ported from `RenderTextClippedEx`.
    pub(crate) fn draw_text_aligned(
        &mut self,
        rect: Rect,
        text: &str,
        text_size: Vec2,
        align: Vec2,
        clip: Rect,
    ) {
        if text.is_empty() {
            return;
        }
        let free = (rect.size() - text_size).max(Vec2::ZERO);
        let pos = self.grid.round(rect.min + free * align);
        self.note_text(pos, text);
        let color = self.color(Col::Text);
        let fits = clip.contains_rect(Rect::from_min_size(pos, text_size));
        let mut p = self.draw_list();
        let text = p.text(pos, text);
        // Cutting glyphs is cheaper than a draw call of their own, but not free.
        if fits { text } else { text.clip_rect(clip) }.fill(color);
    }

    /// Text that ends with "…" if it would go beyond `max_x`. Returns its width.
    ///
    /// Ported from `RenderTextEllipsis`.
    pub(crate) fn draw_text_ellipsis(
        &mut self,
        pos: Vec2,
        max_x: f32,
        text: &str,
        text_size: Vec2,
    ) -> f32 {
        self.note_text(pos, text);
        let color = self.color(Col::Text);
        if !self.grid.exceeds(pos.x + text_size.x, max_x) {
            self.draw_list().text(pos, text).fill(color);
            return text_size.x;
        }
        let ellipsis = "…";
        let available = max_x - pos.x - self.text_size(ellipsis).x;
        if available <= 0.0 {
            return 0.0;
        }
        let request = self.text_request(text, None);
        let end = self.shared.fonts_mut().fit(&request, available);
        // As one text, so that the ellipsis is at the left if the text ends there.
        let mut shortened = std::mem::take(&mut self.shortened);
        shortened.clear();
        shortened.push_str(text[..end].trim_end());
        shortened.push_str(ellipsis);
        let width = self.text_size(&shortened).x;
        self.draw_list().text(pos, &shortened).fill(color);
        self.shortened = shortened;
        width
    }

    /// Text, with a line break wherever it has one.
    ///
    /// Ported from `TextEx`.
    pub fn text(&mut self, text: &str) {
        if self.is_skipping() {
            return;
        }
        let current = self.current_window();
        let window = &self.windows[current];
        let layout = &window.layout;
        // Text goes on the baseline of what is already in the line.
        let offset = (layout.baseline - self.font.ascent).max(0.0);
        let pos = layout.cursor + vec2(0.0, offset);
        let wrap_width = layout.text_wrap.map(|wrap| {
            let right = if wrap == 0.0 {
                window.work_rect.max.x
            } else {
                window.pos.x - window.scroll.x + wrap
            };
            (right - layout.cursor.x).max(1.0)
        });
        if wrap_width.is_none() && text.len() > LONG_TEXT {
            self.long_text(pos, text);
            return;
        }
        let size = self.wrapped_text_size(text, wrap_width);
        // As far as the layout is concerned, it is at the left. That is how the width of the
        // column is found out.
        let align_offset = self.column_align_offset(size.x);
        self.item_size(size, Some(self.font.ascent));
        self.layout().previous_cursor.x += align_offset;
        let pos = pos + vec2(align_offset, 0.0);
        if !self.item_add(Rect::from_min_size(pos, size), None) {
            return;
        }
        self.note_text(pos, text);
        let color = self.color(Col::Text);
        let mut p = self.draw_list();
        let text = p.text(pos, text);
        match wrap_width {
            Some(width) => text.wrap_width(width),
            None => text,
        }
        .fill(color);
    }

    /// Text of which most cannot be seen. Its width is that of the visible lines only.
    fn long_text(&mut self, pos: Vec2, text: &str) {
        let line_height = self.font.line_height;
        let clip = self.windows[self.current_window()].clip_rect;
        let line_at = |y: f32| ((y - pos.y) / line_height).max(0.0) as usize;
        let (first, last) = (line_at(clip.min.y), line_at(clip.max.y));

        let text = text.strip_suffix('\n').unwrap_or(text);
        let breaks = |text: &str| text.bytes().filter(|b| *b == b'\n').count();
        let line_start = |text: &str, line: usize| match line {
            0 => Some(0),
            _ => text
                .bytes()
                .enumerate()
                .filter(|(_, b)| *b == b'\n')
                .nth(line - 1)
                .map(|(at, _)| at + 1),
        };
        let start = line_start(text, first).unwrap_or(text.len());
        let rest = &text[start..];
        let visible = match line_start(rest, last - first + 1) {
            Some(end) => &rest[..end],
            None => rest,
        };
        let count = breaks(text) + 1;

        let width = self.text_size(visible).x;
        let size = vec2(width, count as f32 * line_height);
        self.item_size(size, Some(self.font.ascent));
        if self.item_add(Rect::from_min_size(pos, size), None) {
            self.note_text(pos, text);
            let color = self.color(Col::Text);
            let pos = pos + vec2(0.0, first as f32 * line_height);
            self.draw_list().text(pos, visible).fill(color);
        }
    }

    /// Lets `show` have formatted text, without allocating memory for it each time.
    fn with_formatted<R>(
        &mut self,
        text: Arguments<'_>,
        show: impl FnOnce(&mut Self, &str) -> R,
    ) -> R {
        if let Some(text) = text.as_str() {
            return show(self, text);
        }
        let mut buffer = std::mem::take(&mut self.scratch);
        buffer.clear();
        // Fails only if an implementation of `Display` does, and then the rest is missing.
        let _ = buffer.write_fmt(text);
        let result = show(self, &buffer);
        self.scratch = buffer;
        result
    }

    /// Formatted text. Unlike with `ui.text(&format!(...))`, no memory is allocated.
    ///
    /// ```
    /// # fn example(ui: &mut ur_gui::Ui, count: u32) {
    /// ui.text_fmt(format_args!("{count} items"));
    /// # }
    /// ```
    pub fn text_fmt(&mut self, text: Arguments<'_>) {
        self.with_formatted(text, Self::text);
    }

    pub fn text_colored(&mut self, color: impl Into<Color>, text: &str) {
        self.with_color(Col::Text, color, |ui| ui.text(text));
    }

    /// Text that looks less important.
    pub fn text_disabled(&mut self, text: &str) {
        let color = self.style.colors[Col::TextDisabled];
        self.text_colored(color, text);
    }

    /// Text that wraps at the right edge of the window, or where
    /// [`with_text_wrap_at`](Self::with_text_wrap_at) says.
    pub fn text_wrapped(&mut self, text: &str) {
        if self.layout().text_wrap.is_some() {
            self.text(text);
        } else {
            self.with_text_wrap(|ui| ui.text(text));
        }
    }

    /// One line of text in a space of the given width, from 0 for the left to 1 for the right. A
    /// width of 0 takes all the space that is left, a negative one leaves that much of it. Text
    /// that does not fit ends with "…".
    pub fn text_aligned(&mut self, align: f32, width: f32, text: &str) {
        if self.is_skipping() {
            return;
        }
        let text_size = self.text_size(text);
        let available = self.grid.floor1(self.available_size().x.max(1.0));
        let width = self.resolve_size([width, 0.0], [available, 0.0]).x;
        let size = vec2(width, text_size.y);
        let layout = self.layout();
        let baseline = layout.baseline;
        let cursor = layout.cursor;
        let pos = cursor + vec2(0.0, (baseline - self.font.ascent).max(0.0));

        // The window should become large enough for the text, but not for the space around
        // it, or it could never get smaller.
        let max_x = self.layout().cursor_max.x;
        self.item_size(size, Some(self.font.ascent));
        let layout = self.layout();
        layout.cursor_max.x = max_x.max(cursor.x + text_size.x.min(width));
        layout.ideal_max.x = layout.ideal_max.x.max(cursor.x + text_size.x);
        if !self.item_add(Rect::from_min_size(pos, size), None) {
            return;
        }
        let free = (width - text_size.x).max(0.0);
        let start = pos + vec2(self.grid.floor1(free * align), 0.0);
        self.draw_text_ellipsis(start, pos.x + width, text, text_size);
    }

    /// Text with a label, laid out like a widget that has a value and a label.
    pub fn label_text(&mut self, label: &str, text: &str) {
        if self.is_skipping() {
            return;
        }
        let label = visible_label(label);
        let width = self.item_width();
        let (padding, spacing) = (self.style.frame_padding, self.style.item_inner_spacing.x);
        let text_size = self.text_size(text);
        let label_size = self.text_size(label);
        let label_space = if label.is_empty() {
            0.0
        } else {
            spacing + label_size.x
        };
        let pos = self.cursor_pos();
        let height = text_size.y.max(label_size.y) + padding.y * 2.0;
        let size = vec2(width + label_space, height);
        self.item_size(size, Some(self.frame_baseline()));
        if !self.item_add(Rect::from_min_size(pos, size), None) {
            return;
        }
        let area = Rect::from_min_size(pos, [width, height]);
        let inner = Rect::new(area.min + padding, area.max);
        self.draw_text_aligned(inner, text, text_size, Vec2::ZERO, area);
        let label_pos = pos + vec2(width + spacing, padding.y);
        self.note_text(label_pos, label);
        let color = self.color(Col::Text);
        self.draw_list().text(label_pos, label).fill(color);
    }

    /// Text with a dot in front of it.
    pub fn bullet_text(&mut self, text: &str) {
        if self.is_skipping() {
            return;
        }
        let line_height = self.font.line_height;
        let padding = self.style.frame_padding.x;
        let text_size = self.text_size(text);
        let gap = if text.is_empty() { 0.0 } else { padding * 2.0 };
        let size = vec2(line_height + gap + text_size.x, text_size.y);
        let offset = (self.layout().baseline - self.font.ascent).max(0.0);
        let pos = self.cursor_pos() + vec2(0.0, offset);
        self.item_size(size, Some(self.font.ascent));
        if !self.item_add(Rect::from_min_size(pos, size), None) {
            return;
        }
        let color = self.color(Col::Text);
        let center = pos + vec2(padding + line_height * 0.5, line_height * 0.5);
        let mut p = self.draw_list();
        p.bullet(center, line_height, color);
        p.text(pos + vec2(line_height + gap, 0.0), text).fill(color);
        self.mark_next_text("-", "");
        self.note_text(pos, text);
    }

    /// Text that opens an address in the browser when it is clicked. The right mouse button offers
    /// to copy the address. Returns whether it was clicked.
    ///
    /// Ported from `TextLinkOpenURL`.
    pub fn text_link_url(&mut self, label: &str, url: &str) -> bool {
        let pressed = self.text_link(label);
        if pressed {
            self.open_url = Some(url.to_owned());
        }
        if self.is_skipping() {
            return pressed;
        }
        self.item_tooltip(url);
        let last = self.items.last;
        self.item_context_menu(|ui| {
            let messages = std::mem::take(&mut ui.config.messages);
            if ui.menu_item(&messages.copy_link) {
                ui.clipboard.set_text(url);
            }
            ui.config.messages = messages;
        });
        self.items.last = last;
        pressed
    }

    /// Text that can be clicked like a link. Returns whether it was.
    pub fn text_link(&mut self, label: &str) -> bool {
        if self.is_skipping() {
            return false;
        }
        let id = self.id(label);
        let label = visible_label(label);
        let size = self.text_size(label);
        let offset = (self.layout().baseline - self.font.ascent).max(0.0);
        let rect = Rect::from_min_size(self.cursor_pos() + vec2(0.0, offset), size);
        self.item_size(size, Some(self.font.ascent));
        if !self.item_add(rect, Some(id)) {
            return false;
        }
        let button = self.button_behavior(rect, id, ButtonFlags::empty());
        self.draw_nav_cursor(rect, id);
        if button.hovered {
            self.cursor = MouseCursor::Hand;
        }

        // There is only one color for links, so what it looks like in use follows from that.
        let color = self.style.colors[Col::TextLink];
        let [mut hue, saturation, mut value] = color.to_hsv();
        if button.held || button.hovered {
            value = (value + if button.held { 0.4 } else { 0.3 }).min(1.0);
            hue = (hue + 0.02) % 1.0;
        }
        let alpha = color.a * self.style.alpha;
        let color = Color::hsv(hue, saturation, value).with_alpha(alpha);
        let line_value = (value - 0.2).max(0.0);
        let line_color = Color::hsv(hue, saturation, line_value).with_alpha(alpha);
        let line_y = self
            .grid
            .round1(rect.min.y + self.font.ascent + self.font.descent * 0.4);
        let thickness = self.grid.length(1.0);
        let mut p = self.draw_list();
        p.line_h(rect.min.x, rect.max.x, line_y)
            .stroke(line_color, thickness);
        p.text(rect.min, label).fill(color);
        self.note_text(rect.min, label);
        button.pressed
    }
}
