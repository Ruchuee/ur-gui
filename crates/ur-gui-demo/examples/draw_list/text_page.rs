//! Text at many sizes, in several ways of rasterizing it.

use ur_gui::draw::Painter;
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::style::{Col, Style};
use ur_gui::text::{Family, Font, FontId, Fonts, Hinting};
use ur_gui::texture::TextureId;

const PANGRAM: &str = "The quick brown fox jumps over the lazy dog";
const PARAGRAPH: &str = "Glyphs are rasterized when they are first drawn, at exactly the \
    size they are needed, and kept in a texture they share with shapes. Nothing has to be \
    prepared: no list of characters, no list of sizes.\n\nLines break between words, or \
    inside of one that is too long for a line.";

pub struct TextPage {
    monospace: FontId,
    crisp: FontId,
    unhinted: FontId,
}

impl TextPage {
    pub fn new(fonts: &mut Fonts) -> Self {
        Self {
            monospace: fonts.add(Font::new([Family::Monospace])),
            crisp: fonts.add(Font::new([Family::SystemUi]).crisp()),
            unhinted: fonts.add(Font::new([Family::SystemUi]).hinting(Hinting::None)),
        }
    }

    /// `size` is the font size for the right column.
    pub fn draw(&self, p: &mut Painter<'_>, style: &Style, area: Rect, size: f32) {
        let text = style.colors[Col::Text];
        let muted = style.colors[Col::TextDisabled];
        let left = Rect::new(area.min, [area.center().x - 10.0, area.max.y]);
        let right = Rect::new([area.center().x + 10.0, area.min.y], area.max);

        p.with_clip_rect(left, |p| {
            let mut y = left.min.y;
            for size in [
                9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 16.0, 18.0, 21.0, 24.0, 32.0,
            ] {
                let height = line_height(p, FontId::DEFAULT, size);
                let label = format!("{size}");
                let baseline = |p: &mut Painter<'_>, size| {
                    let density = p.pixel_density();
                    p.fonts().metrics(FontId::DEFAULT, size, density).ascent
                };
                let label_y = y + baseline(p, size) - baseline(p, 11.0);
                p.text([left.min.x, label_y], &label).size(11.0).fill(muted);
                p.text([left.min.x + 24.0, y], PANGRAM)
                    .size(size)
                    .fill(text);
                y += height + 4.0;
            }
        });

        p.with_clip_rect(right, |p| self.right_column(p, style, right, size));
    }

    fn right_column(&self, p: &mut Painter<'_>, style: &Style, right: Rect, size: f32) {
        let text = style.colors[Col::Text];
        let mut pos = right.min;
        for (name, font) in [
            ("Smooth: hinted vertically", FontId::DEFAULT),
            ("Crisp: hinted, whole pixels", self.crisp),
            ("Not hinted", self.unhinted),
            ("Monospace: fn main() { 0x1F; }", self.monospace),
        ] {
            p.text(pos, name).font(font).size(size).fill(text);
            pos.y += line_height(p, font, size) + 4.0;
        }

        pos.y += 10.0;
        // Equally heavy on light and dark, and in any color.
        let samples = [
            (Color::rgb(0.08, 0.08, 0.1), Color::WHITE),
            (Color::rgb(0.08, 0.08, 0.1), Color::hex(0x6AB0FF)),
            (Color::WHITE, Color::BLACK),
            (Color::WHITE, Color::hex(0xB04000)),
        ];
        let cell = vec2(
            (right.width() / samples.len() as f32).floor(),
            line_height(p, FontId::DEFAULT, size) + 12.0,
        );
        for (i, (background, color)) in samples.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos + vec2(i as f32 * cell.x, 0.0), cell);
            p.rect(rect).fill(background);
            p.text(rect.min + vec2(8.0, 6.0), "Contrast")
                .size(size)
                .clip_rect(rect)
                .fill(color);
        }

        pos.y += cell.y + 14.0;
        let paragraph = |p: &mut Painter<'_>| {
            p.text(pos, PARAGRAPH)
                .size(size)
                .wrap_width(right.width())
                .measure()
        };
        let extent = paragraph(p);
        p.text(pos, PARAGRAPH)
            .size(size)
            .wrap_width(right.width())
            .fill(text);

        pos.y += extent.y + 14.0;
        self.atlas(p, style, Rect::new(pos, right.max));
    }

    /// The first texture of the atlas, in physical pixels.
    fn atlas(&self, p: &mut Painter<'_>, style: &Style, area: Rect) {
        if area.height() < 40.0 {
            return;
        }
        let [width, height] = p.atlas().page(0).size();
        let label = format!("The atlas, {width}x{height} texels");
        p.text(area.min, &label)
            .size(11.0)
            .fill(style.colors[Col::TextDisabled]);
        let min = area.min + vec2(0.0, 18.0);
        let rect = Rect::from_min_size(min, vec2(width as f32, height as f32) / p.pixel_density());
        p.with_clip_rect(area, |p| {
            p.rect(rect).fill(Color::BLACK);
            p.image(TextureId::Managed(0), rect).draw();
        });
    }
}

fn line_height(p: &mut Painter<'_>, font: FontId, size: f32) -> f32 {
    let density = p.pixel_density();
    p.fonts().metrics(font, size, density).line_height
}

/// The upper-left corner of text that is centered at a point.
pub fn centered(p: &mut Painter<'_>, text: &str, size: f32, center: Vec2) -> Vec2 {
    center - p.text([0.0, 0.0], text).size(size).measure() * 0.5
}
