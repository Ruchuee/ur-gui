use crate::Ui;
use crate::draw::inner_rounding;
use crate::math::{Color, Rect, Vec2, vec2};
use crate::style::Col;
use crate::texture::TextureId;
use crate::widgets::ButtonFlags;

/// A picture. See [`Ui::image`].
#[must_use = "an image is not shown until `show` is called"]
#[derive(Clone, Copy, Debug)]
pub struct Image {
    texture: TextureId,
    size: Vec2,
    uv: Rect,
    tint: Color,
    background: Color,
}

impl Ui {
    /// A picture that was registered with the renderer.
    pub fn image(&mut self, texture: TextureId, size: impl Into<Vec2>) {
        Image::new(texture, size).show(self);
    }

    /// A button with a picture instead of a label. Returns whether it was pressed.
    pub fn image_button(&mut self, name: &str, texture: TextureId, size: impl Into<Vec2>) -> bool {
        ImageButton::new(name, Image::new(texture, size)).show(self)
    }
}

impl Image {
    pub fn new(texture: TextureId, size: impl Into<Vec2>) -> Self {
        Self {
            texture,
            size: size.into(),
            uv: Rect::new([0.0, 0.0], [1.0, 1.0]),
            tint: Color::WHITE,
            background: Color::TRANSPARENT,
        }
    }

    /// The part of the texture to show. `(0, 0)` is its upper left corner, `(1, 1)` its lower
    /// right.
    pub fn uv(mut self, uv: impl Into<Rect>) -> Self {
        self.uv = uv.into();
        self
    }

    /// Multiplies the colors.
    pub fn tint(mut self, color: impl Into<Color>) -> Self {
        self.tint = color.into();
        self
    }

    /// The color behind pictures with transparent parts.
    pub fn background(mut self, color: impl Into<Color>) -> Self {
        self.background = color.into();
        self
    }

    pub fn show(self, ui: &mut Ui) {
        if ui.is_skipping() {
            return;
        }
        let (border, rounding) = (ui.style.image_border_size, ui.style.image_rounding);
        let size = ui.grid.round(self.size) + Vec2::splat(border * 2.0);
        let rect = Rect::from_min_size(ui.cursor_pos(), size);
        ui.item_size(size, None);
        if !ui.item_add(rect, None) {
            return;
        }
        // Not below the border, as that would scale the picture.
        let inner = rect.expand(Vec2::splat(-border));
        self.draw(ui, inner, inner_rounding(rounding, border));
        if border > 0.0 {
            let color = ui.color(Col::Border);
            ui.draw_list()
                .rect(rect)
                .rounding(rounding)
                .stroke(color, border);
        }
    }

    fn draw(&self, ui: &mut Ui, rect: Rect, rounding: f32) {
        let (background, tint) = (ui.with_opacity(self.background), ui.with_opacity(self.tint));
        let mut p = ui.draw_list();
        if !background.is_invisible() {
            p.rect(rect).rounding(rounding).fill(background);
        }
        p.image(self.texture, rect)
            .uv(self.uv)
            .tint(tint)
            .rounding(rounding)
            .draw();
    }
}

/// A button with a picture. See [`Ui::image_button`].
#[must_use = "a button is not shown until `show` is called"]
#[derive(Clone, Copy, Debug)]
pub struct ImageButton<'a> {
    name: &'a str,
    image: Image,
    flags: ButtonFlags,
}

impl<'a> ImageButton<'a> {
    pub fn new(name: &'a str, image: Image) -> Self {
        Self {
            name,
            image,
            flags: ButtonFlags::empty(),
        }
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
        let id = ui.id(self.name);
        let padding = ui.style.frame_padding;
        let size = ui.grid.round(self.image.size) + padding * 2.0;
        let rect = Rect::from_min_size(ui.cursor_pos(), size);
        ui.item_size(size, None);
        if !ui.item_add(rect, Some(id)) {
            return false;
        }
        let button = ui.button_behavior(rect, id, self.flags);
        let (normal, hovered, active) = (Col::Button, Col::ButtonHovered, Col::ButtonActive);
        let color = ui.button_color(id, button, normal, hovered, active);
        let frame_rounding = ui.style.frame_rounding;
        ui.draw_nav_cursor(rect, id);
        ui.draw_frame(rect, color, frame_rounding);
        let rounding = (frame_rounding - padding.x.max(padding.y)).max(ui.style.image_rounding);
        self.image
            .draw(ui, rect.expand(vec2(-padding.x, -padding.y)), rounding);
        button.pressed
    }
}
