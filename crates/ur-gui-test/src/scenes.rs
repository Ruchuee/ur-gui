//! Scenes with every drawing primitive, to compare renderers with.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use ur_gui::draw::{
    Corners, DrawData, DrawFlags, DrawList, DrawShared, Gradient, Painter, RendererCapabilities,
    Shadow, StrokePosition, Subpixels, Vertex,
};
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::text::{Antialiasing, Font, FontEntry, HintEngine, Hinting};
use ur_gui::texture::{TextureFormat, TextureId, TextureKind, TextureRequest};

use crate::fonts::{
    COLOR, DEJAVU, EMOJI, HEROS, IMAGES, INTER, INTER_VARIABLE, SCRIPTS, load_fonts,
};

/// Something to draw.
#[derive(Clone, Copy, Debug)]
pub struct Scene {
    pub name: &'static str,
    /// In logical pixels.
    pub size: [f32; 2],
    pub draw: fn(&mut Painter<'_>),
    /// If it is not [`Subpixels::Unknown`], only renderers with dual-source blending can draw it.
    pub subpixels: Subpixels,
}

impl Scene {
    /// The pixel densities at which scenes are compared, with names for them.
    pub const DENSITIES: [(&str, f32); 3] = [("1x", 1.0), ("1.5x", 1.5), ("2x", 2.0)];

    /// What scenes are drawn on.
    pub const BACKGROUND: [u8; 4] = [30, 30, 34, 255];

    /// Every scene.
    pub const ALL: &[Self] = &[
        Self::new("line", [130.0, 100.0], line),
        Self::new("line_positions", [110.0, 90.0], line_positions),
        Self::new("line_h_v", [130.0, 80.0], line_h_v),
        Self::new("polyline", [220.0, 110.0], polyline),
        Self::new("rect", [170.0, 130.0], rect),
        Self::new("rect_rounded", [210.0, 130.0], rect_rounded),
        Self::new("rect_corners", [220.0, 150.0], rect_corners),
        Self::new("rect_filled", [200.0, 110.0], rect_filled),
        Self::new("quad_triangle", [170.0, 120.0], quad_triangle),
        Self::new("circle", [230.0, 130.0], circle),
        Self::new("ngon", [220.0, 90.0], ngon),
        Self::new("ellipse", [180.0, 110.0], ellipse),
        Self::new("bezier", [220.0, 100.0], bezier),
        Self::new("polygon", [200.0, 120.0], polygon),
        Self::new("path", [230.0, 120.0], path),
        Self::new("image", [190.0, 110.0], image),
        Self::new("mesh", [60.0, 60.0], mesh),
        Self::new("clip_rect", [110.0, 60.0], clip_rect),
        Self::new("channels", [70.0, 60.0], channels),
        Self::new("flags", [150.0, 60.0], flags),
        Self::new("gradient_transform", [130.0, 60.0], gradient_transform),
        Self::new("gradients", [330.0, 190.0], gradients),
        Self::new("shadows", [330.0, 230.0], shadows),
        Self::new("text", [330.0, 190.0], text),
        Self::new("text_hinting", [330.0, 215.0], text_hinting),
        Self::new("text_layout", [330.0, 170.0], text_layout),
        Self::new("text_colors", [330.0, 110.0], text_colors),
        Self::new("text_large", [220.0, 160.0], text_large),
        Self::new("text_styles", [330.0, 150.0], text_styles),
        Self::new("text_scripts", [330.0, 190.0], text_scripts),
        Self::new("text_options", [330.0, 150.0], text_options),
        Self::new("text_lcd", [330.0, 190.0], text).with_subpixels(Subpixels::Rgb),
        Self::new("text_lcd_colors", [330.0, 110.0], text_colors).with_subpixels(Subpixels::Bgr),
        Self::new("text_lcd_layout", [330.0, 170.0], text_layout).with_subpixels(Subpixels::Rgb),
        Self::new("text_smoothing", [330.0, 100.0], text_smoothing).with_subpixels(Subpixels::Rgb),
        Self::new("text_in_color", [330.0, 170.0], text_in_color),
    ];

    const fn new(name: &'static str, size: [f32; 2], draw: fn(&mut Painter<'_>)) -> Self {
        Self {
            name,
            size,
            draw,
            subpixels: Subpixels::Unknown,
        }
    }

    const fn with_subpixels(self, subpixels: Subpixels) -> Self {
        Self { subpixels, ..self }
    }

    /// Everything a renderer needs to draw the scene.
    pub fn build(&self, density: f32) -> (Vec<TextureRequest>, DrawData) {
        let mut shared = DrawShared::new();
        load_fonts(shared.fonts_mut());
        shared.set_renderer(RendererCapabilities {
            dual_source_blending: true,
            max_texture_size: 4096,
        });
        shared.set_subpixels(self.subpixels);
        let mut requests = vec![picture()];
        let mut list = DrawList::new(&shared, density);
        (self.draw)(&mut Painter::new(&mut list, &mut shared));
        let mut data = DrawData::default();
        data.begin([0.0, 0.0], self.size, density);
        data.subpixels = self.subpixels;
        data.add_list(&mut list);
        // Only now it is known which glyphs there have to be.
        shared.take_texture_requests(&mut requests);
        (requests, data)
    }
}

const BLUE: Color = Color::hex(0x4296FA);
const ORANGE: Color = Color::hex(0xFFA040);
const WHITE: Color = Color::WHITE;
/// Shows where triangles overlap.
const GLASS: Color = Color::rgba(0.4, 0.9, 0.6, 0.5);

const PICTURE: TextureId = TextureId::User(7);

/// An 8x8 image with a different color in each corner, fading out towards the bottom.
fn picture() -> TextureRequest {
    let mut pixels = Vec::new();
    for y in 0..8u8 {
        for x in 0..8u8 {
            let alpha = 255 - y * 24;
            let checker = if (x + y) % 2 == 0 { 255 } else { 190 };
            let color = [x * 36, y * 36, 255 - x * 36].map(|c: u8| c.max(40).min(checker));
            // Premultiplied.
            pixels.extend(color.map(|c| (u32::from(c) * u32::from(alpha) / 255) as u8));
            pixels.push(alpha);
        }
    }
    TextureRequest::Create {
        id: PICTURE,
        size: [8, 8],
        format: TextureFormat::Rgba8,
        kind: TextureKind::Color,
        pixels: Arc::from(pixels),
    }
}

fn star(center: Vec2, outer: f32, inner: f32) -> Vec<Vec2> {
    (0..10)
        .map(|i| {
            let radius = if i % 2 == 0 { outer } else { inner };
            center + Vec2::from_angle(i as f32 * PI / 5.0 - PI / 2.0) * radius
        })
        .collect()
}

const POSITIONS: [StrokePosition; 4] = [
    StrokePosition::Inside,
    StrokePosition::Center,
    StrokePosition::CenterBiased,
    StrokePosition::Outside,
];

fn line(p: &mut Painter<'_>) {
    for i in 0..12 {
        let direction = Vec2::from_angle(i as f32 / 12.0 * TAU);
        let center = vec2(50.0, 50.0);
        p.line(center + direction * 10.0, center + direction * 45.0)
            .stroke(WHITE, 0.5 + i as f32 * 0.5);
    }
    p.line([105.0, 10.0], [120.0, 25.0])
        .square_caps()
        .stroke(GLASS, 8.0);
    p.line([105.0, 40.0], [120.0, 55.0])
        .anti_aliased_ends()
        .stroke(GLASS, 8.0);
    p.line([105.0, 70.0], [120.0, 85.0]).stroke(GLASS, 8.0);
}

fn line_positions(p: &mut Painter<'_>) {
    for (i, position) in POSITIONS.into_iter().enumerate() {
        let y = 8.0 + i as f32 * 20.0;
        for (j, thickness) in [1.0, 2.0, 5.0].into_iter().enumerate() {
            let x = 5.0 + j as f32 * 35.0;
            p.line([x, y], [x + 25.0, y + 6.0])
                .position(position)
                .stroke(WHITE, thickness);
            p.line([x, y], [x + 25.0, y + 6.0]).stroke(ORANGE, 0.5);
        }
    }
}

fn line_h_v(p: &mut Painter<'_>) {
    for (i, position) in POSITIONS.into_iter().enumerate() {
        let offset = i as f32 * 16.0;
        p.line_h(4.0, 30.0, 8.0 + offset)
            .position(position)
            .stroke(WHITE, 1.0);
        p.line_h(34.0, 60.0, 8.0 + offset)
            .position(position)
            .stroke(BLUE, 3.0);
        p.line_v(70.0 + offset, 4.0, 30.0)
            .position(position)
            .stroke(WHITE, 1.0);
        p.line_v(70.0 + offset, 34.0, 60.0)
            .position(position)
            .stroke(BLUE, 3.0);
    }
    // Off the grid, thinner than a pixel, and with caps.
    p.line_h(4.0, 60.0, 72.4).stroke(ORANGE, 1.0);
    p.line_v(122.4, 34.0, 60.0).stroke(ORANGE, 1.0);
    p.line_h(70.0, 120.0, 68.0).stroke(ORANGE, 0.4);
    p.line_h(74.0, 116.0, 74.0)
        .square_caps()
        .stroke(ORANGE, 4.0);
}

fn polyline(p: &mut Painter<'_>) {
    // Corners from blunt to sharp, where miters turn into bevels.
    for (i, width) in [24.0, 12.0, 6.0, 2.0].into_iter().enumerate() {
        let x = 10.0 + i as f32 * 30.0;
        let points = [
            vec2(x, 45.0),
            vec2(x + width * 0.5, 10.0),
            vec2(x + width, 45.0),
        ];
        p.polyline(&points).stroke(GLASS, 6.0);
    }
    // The same for corners in the other direction, with one side of the line only.
    for (i, position) in [StrokePosition::Inside, StrokePosition::Outside]
        .iter()
        .enumerate()
    {
        let x = 135.0 + i as f32 * 40.0;
        let points = [
            vec2(x, 10.0),
            vec2(x + 8.0, 40.0),
            vec2(x + 16.0, 10.0),
            vec2(x + 24.0, 40.0),
        ];
        p.polyline(&points).position(*position).stroke(GLASS, 5.0);
        p.polyline(&points).stroke(WHITE, 0.5);
    }
    // Closed, in both winding orders, stroked inside.
    let mut shape = star(vec2(35.0, 80.0), 25.0, 12.0);
    p.polyline(&shape).closed().inside().stroke(GLASS, 3.0);
    p.polyline(&shape).closed().stroke(WHITE, 0.5);
    for point in &mut shape {
        point.x += 55.0;
    }
    shape.reverse();
    p.polyline(&shape).closed().inside().stroke(GLASS, 3.0);
    p.polyline(&shape).closed().stroke(WHITE, 0.5);
    // Turning back on itself, and duplicate points.
    let back = [vec2(130.0, 65.0), vec2(170.0, 65.0), vec2(150.0, 65.0)];
    p.polyline(&back).stroke(GLASS, 8.0);
    let duplicate = [
        vec2(130.0, 85.0),
        vec2(150.0, 85.0),
        vec2(150.0, 85.0),
        vec2(170.0, 100.0),
    ];
    p.polyline(&duplicate)
        .anti_aliased_ends()
        .stroke(GLASS, 8.0);
    // Many points, as in a plot.
    let wave: Vec<Vec2> = (0..60)
        .map(|i| vec2(180.0 + i as f32 * 0.6, 80.0 + (i as f32 * 0.4).sin() * 15.0))
        .collect();
    p.polyline(&wave).stroke(ORANGE, 1.5);
}

fn rect(p: &mut Painter<'_>) {
    for (i, position) in POSITIONS.into_iter().enumerate() {
        for (j, thickness) in [1.0, 2.0, 4.0].into_iter().enumerate() {
            let rect = Rect::from_min_size(
                [10.0 + i as f32 * 40.0, 10.0 + j as f32 * 40.0],
                [24.0, 24.0],
            );
            p.rect(rect).fill(BLUE.with_alpha(0.4));
            p.rect(rect).position(position).stroke(GLASS, thickness);
        }
    }
}

fn rect_rounded(p: &mut Painter<'_>) {
    // Prerendered corners, tessellated ones, and ones rounder than the texture has.
    for (i, rounding) in [1.0, 3.0, 5.5, 8.0, 40.0].into_iter().enumerate() {
        for (j, thickness) in [1.0, 2.5, 7.0].into_iter().enumerate() {
            let rect =
                Rect::from_min_size([6.0 + i as f32 * 40.0, 6.0 + j as f32 * 40.0], [34.0, 34.0]);
            p.rect(rect).rounding(rounding).stroke(GLASS, thickness);
        }
    }
}

fn rect_corners(p: &mut Painter<'_>) {
    let sets = [
        Corners::TOP_LEFT,
        Corners::BOTTOM_RIGHT,
        Corners::TOP,
        Corners::RIGHT,
        Corners::TOP_RIGHT | Corners::BOTTOM_LEFT,
        Corners::empty(),
    ];
    for (i, corners) in sets.into_iter().enumerate() {
        let x = 6.0 + i as f32 * 36.0;
        // On and off the pixel grid.
        for (j, offset) in [0.0, 0.3].into_iter().enumerate() {
            let y = 6.0 + j as f32 * 72.0 + offset;
            let rect = Rect::from_min_size([x + offset, y], [28.0, 28.0]);
            p.rect(rect).rounding(8.0).corners(corners).fill(GLASS);
            let rect = rect.translate([0.0, 36.0]);
            p.rect(rect)
                .rounding(8.0)
                .corners(corners)
                .stroke(GLASS, 3.0);
        }
    }
}

fn rect_filled(p: &mut Painter<'_>) {
    for (i, rounding) in [0.0, 2.0, 6.0, 12.0, 40.0].into_iter().enumerate() {
        let x = 6.0 + i as f32 * 38.0;
        p.rect(([x, 6.0], [x + 32.0, 38.0]))
            .rounding(rounding)
            .fill(GLASS);
        // Off the pixel grid.
        p.rect(([x + 0.4, 44.4], [x + 32.4, 64.4]))
            .rounding(rounding)
            .fill(GLASS);
    }
    // Thinner than a pixel.
    for i in 0..8 {
        let x = 6.0 + i as f32 * 10.0;
        p.rect(([x, 72.0], [x + (i + 1) as f32 * 0.25, 100.0]))
            .fill(WHITE);
    }
    p.rect(([100.0, 72.0], [190.0, 72.3])).fill(WHITE);
    p.rect(([100.0, 80.0], [190.0, 100.0])).fill_corners([
        BLUE,
        ORANGE,
        GLASS,
        WHITE.with_alpha(0.0),
    ]);
}

fn quad_triangle(p: &mut Painter<'_>) {
    let quad = [[10.0, 20.0], [40.0, 8.0], [48.0, 40.0], [20.0, 50.0]];
    p.quad(quad).fill(GLASS);
    p.quad(quad.map(|[x, y]| [x + 50.0, y])).stroke(GLASS, 3.0);
    p.quad(quad.map(|[x, y]| [x + 105.0, y]))
        .outside()
        .stroke(GLASS, 3.0);
    // The winding order does not matter.
    let triangle = [[10.0, 100.0], [30.0, 65.0], [50.0, 100.0]];
    let reversed = [triangle[2], triangle[1], triangle[0]];
    p.triangle(triangle).fill(GLASS);
    p.triangle(reversed.map(|[x, y]| [x + 40.0, y])).fill(GLASS);
    p.triangle(triangle.map(|[x, y]| [x + 80.0, y]))
        .stroke(GLASS, 3.0);
    p.triangle(reversed.map(|[x, y]| [x + 115.0, y]))
        .stroke(GLASS, 3.0);
}

fn circle(p: &mut Painter<'_>) {
    let mut x = 4.0;
    for radius in [0.2, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0] {
        x += radius;
        p.circle([x, 20.0], radius).fill(WHITE);
        p.circle([x, 60.0], radius).stroke(GLASS, 1.0);
        p.circle([x, 100.0], radius).stroke(GLASS, 5.0);
        x += radius + 5.0;
    }
    p.circle([150.0, 25.0], 18.0).outside().stroke(GLASS, 3.0);
    p.circle([150.0, 25.0], 18.0).stroke(ORANGE, 0.5);
    // Beyond the lookup table for arcs.
    p.circle([165.0, 110.0], 62.0).stroke(BLUE, 1.0);
}

fn ngon(p: &mut Painter<'_>) {
    for sides in 3..8 {
        let x = 22.0 + (sides - 3) as f32 * 42.0;
        p.ngon([x, 22.0], 18.0, sides).fill(GLASS);
        p.ngon([x, 65.0], 18.0, sides)
            .stroke(GLASS, 1.0 + sides as f32 * 0.5);
    }
}

fn ellipse(p: &mut Painter<'_>) {
    p.ellipse([35.0, 25.0], [30.0, 15.0]).fill(GLASS);
    p.ellipse([35.0, 75.0], [30.0, 15.0]).stroke(GLASS, 4.0);
    p.ellipse([100.0, 35.0], [30.0, 12.0])
        .rotation(0.6)
        .fill(GLASS);
    p.ellipse([100.0, 80.0], [30.0, 12.0])
        .rotation(-0.6)
        .stroke(GLASS, 2.0);
    p.ellipse([155.0, 25.0], [20.0, 15.0])
        .segments(6)
        .fill(GLASS);
    // Thinner than a pixel.
    p.ellipse([155.0, 60.0], [20.0, 0.2]).fill(WHITE);
    p.ellipse([155.0, 85.0], [0.2, 18.0]).fill(WHITE);
}

fn bezier(p: &mut Painter<'_>) {
    let cubic = [[10.0, 80.0], [20.0, 0.0], [60.0, 100.0], [70.0, 20.0]];
    p.bezier_cubic(cubic).stroke(WHITE, 1.0);
    p.bezier_cubic(cubic.map(|[x, y]| [x + 70.0, y]))
        .stroke(GLASS, 7.0);
    let quadratic = [[150.0, 80.0], [175.0, -30.0], [200.0, 80.0]];
    p.bezier_quadratic(quadratic).stroke(WHITE, 1.5);
    p.bezier_quadratic(quadratic)
        .segments(4)
        .stroke(ORANGE, 1.0);
}

fn polygon(p: &mut Painter<'_>) {
    // A needle, whose corner has to be beveled.
    let needle = [vec2(10.0, 15.0), vec2(90.0, 18.0), vec2(10.0, 21.0)];
    p.convex_polygon(&needle).fill(WHITE);
    let shape = star(vec2(40.0, 75.0), 32.0, 13.0);
    p.concave_polygon(&shape).fill(GLASS);
    let mut reversed: Vec<Vec2> = shape.iter().map(|&v| v + vec2(65.0, 0.0)).collect();
    reversed.reverse();
    p.concave_polygon(&reversed).fill(GLASS);
    p.concave_polygon(&reversed).stroke(WHITE, 1.0);
    let l_shape = [
        vec2(150.0, 20.0),
        vec2(190.0, 20.0),
        vec2(190.0, 35.0),
        vec2(165.0, 35.0),
        vec2(165.0, 100.0),
        vec2(150.0, 100.0),
    ];
    p.concave_polygon(&l_shape).fill(BLUE);
}

fn path(p: &mut Painter<'_>) {
    // Arcs that start and end off the lookup table's directions, in both directions.
    p.path()
        .arc_to([30.0, 30.0], 22.0, 0.3, 4.0)
        .stroke(GLASS, 5.0);
    p.path()
        .arc_to([85.0, 30.0], 22.0, 4.0, 0.3)
        .stroke(GLASS, 5.0);
    p.path()
        .arc_to_n([140.0, 30.0], 22.0, 0.0, PI, 3)
        .stroke(GLASS, 5.0);
    // A pie, and a very short arc.
    p.path()
        .line_to([30.0, 90.0])
        .arc_to([30.0, 90.0], 25.0, -0.4, 1.8)
        .fill(ORANGE);
    p.path()
        .arc_to([85.0, 90.0], 25.0, 1.0, 1.05)
        .square_caps()
        .stroke(WHITE, 3.0);
    p.path()
        .arc_to_fast([85.0, 90.0], 20.0, 6, 12)
        .stroke(BLUE, 2.0);
    // Everything in one outline.
    p.path()
        .line_to([125.0, 100.0])
        .line_to([125.0, 80.0])
        .bezier_cubic_to([125.0, 60.0], [150.0, 60.0], [150.0, 80.0])
        .bezier_quadratic_to([165.0, 80.0], [165.0, 100.0])
        .closed()
        .stroke(WHITE, 2.0);
    p.path()
        .elliptical_arc_to([200.0, 40.0], [20.0, 30.0], 0.3, 0.0, 4.5)
        .stroke(GLASS, 3.0);
    p.path()
        .rect(([180.0, 80.0], [220.0, 110.0]), 8.0, Corners::LEFT)
        .fill_concave(BLUE);
}

fn image(p: &mut Painter<'_>) {
    p.image(PICTURE, ([8.0, 8.0], [48.0, 48.0])).draw();
    p.image(PICTURE, ([58.0, 8.0], [98.0, 48.0]))
        .rounding(12.0)
        .draw();
    p.image(PICTURE, ([108.0, 8.0], [148.0, 48.0]))
        .rounding(20.0)
        .corners(Corners::TOP_LEFT | Corners::BOTTOM_RIGHT)
        .draw();
    // Flipped, cropped, and tinted.
    p.image(PICTURE, ([8.0, 60.0], [48.0, 100.0]))
        .uv(([1.0, 0.0], [0.0, 1.0]))
        .draw();
    p.image(PICTURE, ([58.0, 60.0], [98.0, 100.0]))
        .uv(([0.5, 0.0], [1.0, 0.5]))
        .tint(Color::rgba(1.0, 0.6, 0.6, 0.7))
        .draw();
    p.image_quad(
        PICTURE,
        [[120.0, 60.0], [160.0, 70.0], [150.0, 105.0], [110.0, 95.0]],
    )
    .draw();
}

fn mesh(p: &mut Painter<'_>) {
    let vertex = |x: f32, y: f32, color| Vertex {
        pos: vec2(x, y),
        uv: p.white_uv(),
        color,
    };
    let vertices = [
        vertex(30.0, 5.0, [255, 0, 0, 255]),
        vertex(55.0, 50.0, [0, 255, 0, 255]),
        vertex(5.0, 50.0, [0, 0, 255, 255]),
    ];
    p.mesh(&vertices, &[0, 1, 2]);
}

fn clip_rect(p: &mut Painter<'_>) {
    p.with_clip_rect(([10.0, 10.0], [50.0, 50.0]), |p| {
        p.circle([30.0, 30.0], 24.0).fill(BLUE);
        p.with_clip_rect(([20.0, 0.0], [100.0, 30.0]), |p| {
            p.circle([30.0, 30.0], 24.0).fill(ORANGE);
        });
        p.with_absolute_clip_rect(([60.0, 20.0], [100.0, 40.0]), |p| {
            p.circle([80.0, 30.0], 24.0).fill(ORANGE);
        });
        p.line([0.0, 0.0], [60.0, 60.0]).stroke(WHITE, 2.0);
    });
}

fn channels(p: &mut Painter<'_>) {
    p.with_channels(3, |channels| {
        channels
            .channel(2)
            .line([0.0, 0.0], [70.0, 60.0])
            .stroke(WHITE, 3.0);
        channels
            .channel(0)
            .rect(([5.0, 5.0], [45.0, 45.0]))
            .fill(BLUE);
        channels
            .channel(1)
            .with_clip_rect(([0.0, 0.0], [70.0, 40.0]), |p| {
                p.circle([45.0, 35.0], 20.0).fill(ORANGE);
            });
    });
}

fn flags(p: &mut Painter<'_>) {
    let draw = |p: &mut Painter<'_>, x: f32| {
        p.circle([x + 12.0, 14.0], 10.0).fill(GLASS);
        p.line([x + 2.0, 30.0], [x + 30.0, 40.0]).stroke(WHITE, 3.0);
        p.rect(([x + 2.0, 44.0], [x + 34.0, 56.0]))
            .rounding(5.0)
            .stroke(GLASS, 2.0);
    };
    draw(p, 0.0);
    p.with_flags(
        DrawFlags::ANTI_ALIASED_FILL | DrawFlags::ANTI_ALIASED_LINES,
        false,
        |p| draw(p, 38.0),
    );
    p.with_flags(DrawFlags::ANTI_ALIASED_LINE_ENDS, true, |p| draw(p, 76.0));
    p.with_flags(DrawFlags::BAKED_CORNERS, false, |p| draw(p, 114.0));
}

fn gradient_transform(p: &mut Painter<'_>) {
    p.with_gradient(([10.0, 0.0], BLUE), ([50.0, 0.0], ORANGE), |p| {
        p.rect(([5.0, 5.0], [55.0, 55.0]))
            .rounding(10.0)
            .fill(WHITE);
    });
    p.with_transform([95.0, 30.0], 0.5, [0.0, 0.0], |p| {
        p.rect(([75.0, 15.0], [115.0, 45.0]))
            .rounding(6.0)
            .fill(GLASS);
        p.rect(([75.0, 15.0], [115.0, 45.0]))
            .rounding(6.0)
            .stroke(WHITE, 1.0);
    });
}

/// Linear and radial gradients, with several stops and hard edges, on all kinds of shapes.
fn gradients(p: &mut Painter<'_>) {
    let clear = Color::TRANSPARENT;
    let red = Color::hex(0xE04050);
    // A few triangles, and many.
    p.rect(([10.0, 10.0], [70.0, 50.0])).fill(Gradient::linear(
        [10.0, 10.0],
        [10.0, 50.0],
        [BLUE, ORANGE],
    ));
    p.rect(([80.0, 10.0], [140.0, 50.0]))
        .rounding(10.0)
        .fill(Gradient::linear(
            [80.0, 10.0],
            [140.0, 50.0],
            [ORANGE, clear],
        ));
    let stops = [
        (0.0, red),
        (0.4, ORANGE),
        (0.5, BLUE),
        (0.5, WHITE),
        (1.0, red),
    ];
    p.rect(([150.4, 10.4], [210.3, 50.7]))
        .rounding(6.0)
        .fill(Gradient::linear([155.0, 0.0], [205.0, 15.0], &stops));
    // Shorter than the shape, and without any length.
    p.circle([245.0, 30.0], 22.0)
        .fill(Gradient::linear([235.0, 0.0], [255.0, 0.0], [BLUE, red]));
    p.circle([295.0, 30.0], 22.0)
        .fill(Gradient::linear([0.0, 0.0], [0.0, 0.0], [BLUE, red]));

    p.circle([35.0, 90.0], 25.0)
        .fill(Gradient::radial([28.0, 82.0], 30.0, [WHITE, BLUE]));
    p.rect(([70.0, 65.0], [160.0, 115.0]))
        .fill(Gradient::radial([100.0, 90.0], 40.0, &stops));
    let rings = [
        (0.0, clear),
        (0.5, clear),
        (0.5, GLASS),
        (0.8, GLASS),
        (0.8, ORANGE),
    ];
    p.concave_polygon(&star([200.0, 90.0].into(), 30.0, 14.0))
        .fill(Gradient::radial([200.0, 90.0], 28.0, &rings));
    p.path()
        .line_to([240.0, 115.0])
        .line_to([240.0, 90.0])
        .arc_to([265.0, 90.0], 25.0, PI, TAU)
        .line_to([290.0, 115.0])
        .fill(Gradient::linear([240.0, 0.0], [290.0, 0.0], &stops));

    p.text([10.0, 125.0], "Gradient \u{1f680}")
        .size(36.0)
        .fill(Gradient::linear([10.0, 0.0], [170.0, 0.0], &stops));
    p.text([222.0, 125.0], "Radial")
        .size(36.0)
        .fill(Gradient::radial([272.0, 145.0], 60.0, [WHITE, red]));
}

/// Shadows of all shapes that can have one, with and without the shape.
fn shadows(p: &mut Painter<'_>) {
    p.rect(([0.0, 0.0], [330.0, 230.0]))
        .fill(Color::hex(0xD8DCE2));
    let black = Color::BLACK;
    let soft = Shadow::new(black.with_alpha(0.5), 14.0).offset([0.0, 5.0]);
    let mut card = p.rect(([20.0, 16.0], [90.0, 56.0]));
    card.shadow(soft);
    card.fill(WHITE);
    let mut card = p.rect(([115.0, 16.0], [185.0, 56.0])).rounding(8.0);
    card.shadow(soft);
    card.fill(WHITE);
    // What is translucent shows that there is nothing behind it.
    let mut card = p.rect(([210.0, 16.0], [280.0, 56.0])).rounding(8.0);
    card.shadow(soft);
    card.fill(WHITE.with_alpha(0.3));

    // Without blur, with some spread, and one that is larger than the shape.
    let mut card = p.rect(([20.0, 90.0], [70.0, 120.0])).rounding(4.0);
    card.shadow(Shadow::new(BLUE, 0.0).offset([4.0, 4.0]));
    card.fill(WHITE);
    let mut card = p.rect(([100.0, 90.0], [150.0, 120.0])).rounding(4.0);
    card.shadow(Shadow::new(BLUE.with_alpha(0.8), 4.0).spread(4.0));
    card.fill(WHITE);
    let mut card = p.rect(([190.0, 95.0], [210.0, 115.0]));
    card.shadow(Shadow::new(black, 30.0));
    card.fill(WHITE);
    p.rect(([255.4, 90.6], [305.2, 120.3]))
        .rounding(10.0)
        .corners(Corners::TOP)
        .shadow(Shadow::new(black.with_alpha(0.7), 8.0));

    let mut circle = p.circle([45.0, 175.0], 20.0);
    circle.shadow(soft);
    circle.fill(ORANGE);
    p.circle([110.0, 175.0], 8.0)
        .shadow(Shadow::new(black, 12.0).offset([3.0, 0.0]));
    let mut triangle = p.triangle([[150.0, 195.0], [175.0, 150.0], [200.0, 195.0]]);
    triangle.shadow(Shadow::new(black.with_alpha(0.7), 10.0).offset([0.0, 4.0]));
    triangle.fill(ORANGE);
    // The other way around.
    p.quad([
        [230.0, 160.0],
        [240.0, 200.0],
        [300.0, 190.0],
        [290.0, 155.0],
    ])
    .shadow(soft);
}

const PANGRAM: &str = "The quick brown fox jumps over the lazy dog";

/// Each kind of outline at several sizes, among them some that are not whole.
fn text(p: &mut Painter<'_>) {
    let mut y = 4.0;
    for family in [INTER, DEJAVU, HEROS] {
        let font = p.fonts().add(Font::new([family]));
        for size in [9.0, 12.5, 14.0] {
            p.text([4.0, y], PANGRAM).font(font).size(size).fill(WHITE);
            y += p
                .text([0.0, 0.0], PANGRAM)
                .font(font)
                .size(size)
                .measure()
                .y;
        }
    }
    // Every position within a pixel.
    for i in 0..9 {
        let x = 4.0 + i as f32 * 20.125;
        p.text([x, y], "lit").fill(ORANGE);
    }
}

fn text_hinting(p: &mut Painter<'_>) {
    let mut y = 4.0;
    for family in [INTER, DEJAVU] {
        for font in [
            Font::new([family]).hinting(Hinting::None),
            Font::new([family]).hinting(Hinting::Vertical),
            Font::new([family]).hint_engine(HintEngine::Autohinter),
            Font::new([family]).hinting(Hinting::Full),
            Font::new([family]).round_advances(true),
            Font::new([family]).crisp(),
        ] {
            let font = p.fonts().add(font);
            let text = p.text([4.0, y], PANGRAM).font(font).size(13.3);
            text.fill(WHITE);
            y += 17.0;
        }
    }
}

fn text_layout(p: &mut Painter<'_>) {
    let text = "Words, wrapped to\ta width.\r\n\nAnincrediblylongword is cut; 1,234.5 is not.\n";
    let size = p.text([0.0, 0.0], text).wrap_width(100.0).measure();
    p.rect(Rect::from_min_size([4.0, 4.0], size))
        .fill(BLUE.with_alpha(0.3));
    p.text([4.0, 4.0], text).wrap_width(100.0).fill(WHITE);

    // Cut off at all sides, by a clip rectangle and by the text itself.
    let clip = Rect::new([123.3, 9.0], [190.6, 36.4]);
    let lines = "Clipped text\nin the middle\nof two lines";
    p.with_clip_rect(clip, |p| p.text([118.0, 2.0], lines).fill(ORANGE));
    p.text([118.0, 42.0], lines)
        .clip_rect(clip.translate([0.0, 40.0]))
        .fill(ORANGE);

    // Moved into view, and turned.
    p.with_transform([0.0, 0.0], 0.0, [220.0, 1010.0], |p| {
        p.text([0.0, -1000.0], "Moved").fill(WHITE);
    });
    p.with_transform([250.0, 60.0], 0.4, [0.0, 0.0], |p| {
        p.text([215.0, 50.0], "Turned").size(20.0).fill(WHITE);
    });
    p.with_gradient(([200.0, 0.0], BLUE), ([320.0, 0.0], ORANGE), |p| {
        p.text([200.0, 100.0], "Gradient").size(28.0).fill(WHITE);
    });
    // Characters that the font does not have, or only another one.
    let font = p.fonts().add(Font::new([INTER, DEJAVU]));
    p.text([118.0, 140.0], "a \u{2192} b \u{2713} \u{4e00}!")
        .font(font)
        .fill(WHITE);
}

fn text_colors(p: &mut Painter<'_>) {
    p.rect(([165.0, 0.0], [330.0, 110.0])).fill(WHITE);
    let colors = [
        (WHITE, Color::BLACK),
        (BLUE, Color::hex(0x1060C0)),
        (Color::hex(0x808080), Color::hex(0x808080)),
        (ORANGE, Color::hex(0xB04000)),
        (WHITE.with_alpha(0.5), Color::BLACK.with_alpha(0.5)),
    ];
    for (i, (light, dark)) in colors.into_iter().enumerate() {
        let y = 6.0 + i as f32 * 20.0;
        p.text([6.0, y], "Sphinx of black quartz").fill(light);
        p.text([171.0, y], "Sphinx of black quartz").fill(dark);
    }
}

/// Larger than glyphs are rasterized, and large enough to need a larger atlas.
fn text_large(p: &mut Painter<'_>) {
    p.text([-60.0, -290.0], "ag").size(520.0).fill(GLASS);
    p.text([4.0, 60.0], "Large").size(80.0).fill(WHITE);
}

/// Bold and italic text, made by the family, by the axes of a variable font, or from what there is.
fn text_styles(p: &mut Painter<'_>) {
    let mut y = 4.0;
    for family in [INTER, DEJAVU, HEROS, INTER_VARIABLE] {
        let font = p.fonts().add(Font::new([family]));
        let mut x = 4.0;
        for (weight, italic) in [(400, false), (700, false), (400, true), (700, true)] {
            p.text([x, y], "Bag 135&")
                .font(font)
                .weight(weight)
                .italic(italic)
                .fill(WHITE);
            x += 82.0;
        }
        y += 20.0;
    }
    // Every weight there is.
    let font = p.fonts().add(Font::new([INTER_VARIABLE]).weight(100));
    p.text([4.0, y], "100").font(font).fill(ORANGE);
    for i in 2..10 {
        let x = 4.0 + (i - 1) as f32 * 30.0;
        let weight = format!("{i}00");
        p.text([x, y], &weight)
            .font(font)
            .weight(i * 100)
            .fill(ORANGE);
    }
    // Large enough to grow upward.
    for (i, family) in [INTER, HEROS].into_iter().enumerate() {
        let font = p.fonts().add(Font::new([family]).weight(700).italic());
        let x = 4.0 + i as f32 * 160.0;
        p.text([x, y + 16.0], "Rag&8")
            .font(font)
            .size(36.0)
            .fill(WHITE);
    }
}

/// Scripts whose letters join, change places, stack up or run from right to left.
fn text_scripts(p: &mut Painter<'_>) {
    let families = SCRIPTS.map(|(family, _)| family);
    let font = Font::new([INTER]);
    let font = families
        .into_iter()
        .fold(font, |font, family| font.or(family));
    let font = p.fonts().add(font);
    let mut y = 4.0;
    for (_, text) in SCRIPTS {
        p.text([4.0, y], text).font(font).size(16.0).fill(WHITE);
        y += 24.0;
    }
    y += 10.0;
    let mixed = "In English שלום means السلام (123).";
    p.text([4.0, y], mixed).font(font).fill(ORANGE);
    p.text([4.0, y + 22.0], "שלום, English (عليكم) 45!")
        .font(font)
        .fill(ORANGE);

    // Lines that start at the right.
    let text = "السلام عليكم 123 السلام Hello عليكم.\nEnglish";
    let area = Rect::from_min_size([170.0, 4.0], [150.0, 60.0]);
    p.rect(area).fill(BLUE.with_alpha(0.3));
    p.text(area.min, text)
        .font(font)
        .size(16.0)
        .wrap_width(150.0)
        .fill(WHITE);
    let text = "日本語の文字、日本語の「文字」。";
    p.text([170.0, 70.0], text)
        .font(font)
        .size(16.0)
        .wrap_width(100.0)
        .fill(WHITE);
}

fn text_options(p: &mut Painter<'_>) {
    let digits = FontEntry::new(DEJAVU)
        .range('0'..='9')
        .scale(1.4)
        .offset([0.0, 0.1]);
    let fonts = [
        Font::new([FontEntry::new(INTER).letter_spacing(0.2)]),
        Font::new([digits]).or(INTER),
        Font::new([FontEntry::new(INTER).min_advance(0.8).max_advance(0.8)]),
        Font::new([INTER_VARIABLE]),
        Font::new([INTER_VARIABLE]).feature(b"tnum", 1),
        Font::new([INTER_VARIABLE]).feature(b"kern", 0),
        Font::new([INTER_VARIABLE]).axis(b"opsz", 32.0),
    ];
    let mut y = 4.0;
    for font in fonts {
        let font = p.fonts().add(font);
        p.text([4.0, y], "AVATAR 11:17 Tomorrow, 1,234")
            .font(font)
            .size(13.0)
            .fill(WHITE);
        y += 20.0;
    }
}

/// The same text with each kind of smoothing. The one with the least counts.
fn text_smoothing(p: &mut Painter<'_>) {
    let mut y = 4.0;
    let sharp = p
        .fonts()
        .add(Font::new([DEJAVU]).crisp().antialiasing(Antialiasing::None));
    for (font, antialiasing) in [
        (None, Antialiasing::Auto),
        (None, Antialiasing::Greyscale),
        (None, Antialiasing::None),
        (Some(sharp), Antialiasing::Auto),
    ] {
        let mut text = p.text([4.0, y], PANGRAM).antialiasing(antialiasing);
        if let Some(font) = font {
            text = text.font(font);
        }
        text.fill(WHITE);
        y += 20.0;
    }
    p.text([4.0, y], "In a translucent color")
        .fill(ORANGE.with_alpha(0.6));
}

/// Glyphs with colors of their own: layers and gradients, images in several sizes, and emoji that
/// are made of several characters.
fn text_in_color(p: &mut Painter<'_>) {
    let font = p.fonts().add(Font::new([INTER, COLOR, IMAGES, EMOJI]));
    let paintings = "\u{1f600}\u{1f308}\u{1f3a1}\u{1f4a0}\u{1f500}\u{2764}\u{fe0f}";
    p.text([4.0, 4.0], paintings)
        .font(font)
        .size(40.0)
        .fill(WHITE);
    let mut x = 4.0;
    for size in [10.0, 14.0, 20.0, 40.0] {
        p.text([x, 60.0], "a\u{2b50}b")
            .font(font)
            .size(size)
            .fill(WHITE);
        x += size * 3.0;
    }
    let sentence = "Text \u{1f600} with \u{1f44d}\u{1f3fd} emoji \u{1f469}\u{200d}\u{1f680} \
                    in \u{1f1e9}\u{1f1ea} it 1\u{fe0f}\u{20e3} \u{1f680}.";
    p.text([4.0, 118.0], sentence).font(font).fill(BLUE);
    // The opacity applies to them, but the color does not.
    p.text([4.0, 140.0], "\u{1f600}\u{1f44d}\u{2764}\u{fe0f} a")
        .font(font)
        .size(20.0)
        .fill(ORANGE.with_alpha(0.5));
}
