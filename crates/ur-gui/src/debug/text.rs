//! Fonts, the glyphs of them that are in the atlas, and what becomes of a text.
//!
//! Ported from `ShowFontAtlas`, `DebugNodeFont`, `DebugNodeTexture` and `DebugTextEncoding` in
//! `imgui.cpp`.

use crate::draw::Painter;
use crate::math::{Color, Rect, Vec2, vec2};
use crate::style::Col;
use crate::text::TextRequest;
use crate::texture::{TextureId, TextureKind};
use crate::{Column, HoveredFlags, InputText, TableFlags, Ui};

/// How wide a glyph is in the list of all of them.
const GLYPH: f32 = 34.0;

impl Ui {
    pub(super) fn debug_text(&mut self) {
        let entries = self.shared.fonts().describe();
        self.show_entries(&entries, true);

        self.separator_text("A text");
        let mut text = std::mem::take(&mut self.debug.view.inspected_text);
        self.with_item_width(-1.0, |ui| {
            InputText::new("##text", &mut text)
                .hint("Type something to see what it is made of")
                .show(ui);
        });
        if !text.is_empty() {
            self.explain_text(&text);
        }
        self.debug.view.inspected_text = text;

        self.separator_text("Glyphs");
        self.debug_glyphs();

        self.separator_text("Textures");
        let entries = self.shared.atlas().describe();
        for (page, entry) in entries.iter().enumerate() {
            self.show_entries(std::slice::from_ref(entry), false);
            let texture = self.shared.atlas().page(page);
            let (id, [width, height]) = (texture.id(), texture.size());
            let is_color = texture.kind() == TextureKind::Color;
            let scale = (self.available_size().x / width as f32).min(1.0);
            let size = vec2(width as f32, height as f32) * scale;
            let start = self.cursor_pos();
            let whole = Rect::from_min_size([0.0, 0.0], [width as f32, height as f32]);
            self.draw_texels(Rect::from_min_size(start, size), id, whole, is_color);
            self.dummy(size);
            if self.item_hovered(HoveredFlags::empty())
                && let Some(mouse) = self.input.mouse_pos()
            {
                // A part of it, four times as large.
                let center = (mouse - start) / scale;
                let half = Vec2::splat(24.0);
                let part = Rect::new(center - half, center + half).intersect(whole);
                self.tooltip(|ui| {
                    let start = ui.cursor_pos();
                    let size = part.size() * 4.0;
                    ui.draw_texels(Rect::from_min_size(start, size), id, part, is_color);
                    ui.dummy(size);
                    ui.text_fmt(format_args!("{:.0}, {:.0}", center.x, center.y));
                });
            }
        }
    }

    /// Shows what is in a texture.
    fn draw_texels(&mut self, rect: Rect, texture: TextureId, part: Rect, is_color: bool) {
        let back = self.color(Col::FrameBg);
        let color = if is_color {
            Color::WHITE
        } else {
            self.color(Col::Text)
        };
        let mut p: Painter<'_> = self.draw_list();
        p.rect(rect).fill(back);
        p.image(texture, rect).uv(part).tint(color).draw();
    }

    /// A table of what a text is made of: the characters, how they are stored, and the glyphs that
    /// they become. This is for finding out why a text does not look as expected.
    ///
    /// Ported from `DebugTextEncoding`.
    pub fn explain_text(&mut self, text: &str) {
        let columns = [
            Column::new("Text"),
            Column::new("Characters"),
            Column::new("Bytes"),
            Column::new("Glyph"),
            Column::new("Width").align_right(),
            Column::new("Font").stretch(1.0),
        ];
        let request = TextRequest {
            wrap_width: None,
            ..self.text_request(text, None)
        };
        let glyphs = self.shared.fonts_mut().describe_text(&request);
        self.table("text", &columns)
            .flags(TableFlags::BORDERS)
            .show(|ui| {
                ui.table_headers_row();
                let mut last = None;
                for glyph in &glyphs {
                    let part = text.get(glyph.text.clone()).unwrap_or_default();
                    // Several glyphs can stand for the same text.
                    let is_new = last.replace(glyph.text.start) != Some(glyph.text.start);
                    let part = if is_new { part } else { "" };
                    ui.next_column();
                    ui.text(part);
                    ui.next_column();
                    let characters = part.chars().map(|c| format!("U+{:04X}", c as u32));
                    ui.text(&characters.collect::<Vec<_>>().join(" "));
                    ui.next_column();
                    let bytes = part.bytes().map(|byte| format!("{byte:02X}"));
                    ui.text(&bytes.collect::<Vec<_>>().join(" "));
                    ui.next_column();
                    match glyph.id {
                        Some(0) => ui.text("missing"),
                        Some(id) => ui.text(&id.to_string()),
                        None => ui.text("space"),
                    }
                    ui.next_column();
                    ui.text(&format!("{:.2}", glyph.advance));
                    ui.next_column();
                    let direction = if glyph.is_rtl { ", right to left" } else { "" };
                    ui.text(&format!("{}{direction}", glyph.face));
                }
            });
    }

    /// The glyphs of one font at one size.
    fn debug_glyphs(&mut self) {
        let count = self.shared.fonts().size_count();
        if count == 0 {
            return;
        }
        let shown = self.debug.view.shown_size.min(count - 1);
        let (name, glyphs) = self
            .shared
            .fonts()
            .stored_glyphs(shown, self.shared.atlas());
        let mut chosen = shown;
        self.combo("Font and size", &name).show(|ui| {
            for i in 0..count {
                let (name, _) = ui.shared.fonts().stored_glyphs(i, ui.shared.atlas());
                ui.with_id(i, |ui| {
                    if ui.selectable(&name, i == shown) {
                        chosen = i;
                    }
                });
            }
        });
        self.debug.view.shown_size = chosen;

        let columns = ((self.available_size().x / GLYPH) as usize).max(1);
        let rows = glyphs.len().div_ceil(columns);
        let start = self.cursor_pos();
        let border = self.color(Col::Border);
        let color = self.color(Col::Text);
        let clip = self.clip_rect();
        let mut hovered = None;
        for (i, glyph) in glyphs.iter().enumerate() {
            let at = vec2((i % columns) as f32, (i / columns) as f32) * GLYPH;
            let cell = Rect::from_min_size(start + at, Vec2::splat(GLYPH));
            if !cell.overlaps(clip) {
                continue;
            }
            // In the size that it has on the screen, as far as there is room for it.
            let size = glyph.rect.size() / self.grid.density();
            let scale = (GLYPH - 4.0) / size.x.max(size.y).max(GLYPH - 4.0);
            let size = size * scale;
            let corner = self.grid.round(cell.center() - size * 0.5);
            let rect = Rect::from_min_size(corner, size);
            let is_color = self.shared.atlas().is_color(glyph.texture);
            let mut p = self.draw_list();
            p.rect(cell).stroke(border, 1.0);
            p.image(glyph.texture, rect)
                .uv(glyph.rect)
                .tint(if is_color { Color::WHITE } else { color })
                .draw();
            if self.is_mouse_in(cell) {
                hovered = Some(*glyph);
            }
        }
        self.dummy([columns as f32 * GLYPH, rows as f32 * GLYPH]);
        if let Some(glyph) = hovered
            && self.item_hovered(HoveredFlags::empty())
        {
            self.tooltip(|ui| {
                ui.text(&crate::text::describe_glyph(&glyph));
                let start = ui.cursor_pos();
                let size = glyph.rect.size() * (160.0 / glyph.rect.height().max(16.0)).min(8.0);
                let is_color = ui.shared.atlas().is_color(glyph.texture);
                let area = Rect::from_min_size(start, size);
                ui.draw_texels(area, glyph.texture, glyph.rect, is_color);
                ui.dummy(size);
            });
        }
    }
}
