//! A golden image for every drawing primitive.
//!
//! Each scene is drawn at several pixel densities. The references are in `tests/golden`.

use std::f32::consts::{PI, TAU};
use std::path::Path;
use std::sync::Arc;

use ur_gui::draw::{
    Corners, DrawData, DrawFlags, DrawList, DrawShared, Painter, StrokePosition, Vertex,
};
use ur_gui::math::{Color, Rect, Vec2, vec2};
use ur_gui::texture::{TextureFormat, TextureId, TextureKind, TextureRequest};
use ur_gui_test::{Image, SoftwareRenderer, Tolerance, assert_golden};

const BACKGROUND: [u8; 4] = [30, 30, 34, 255];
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

fn render(size: [f32; 2], density: f32, scene: impl Fn(&mut Painter<'_>)) -> Image {
    let mut shared = DrawShared::new();
    let mut requests = vec![picture()];
    shared.texture().take_requests(&mut requests);
    let mut renderer = SoftwareRenderer::new();
    for request in &requests {
        renderer.apply(request);
    }

    let mut list = DrawList::new(&shared, density);
    scene(&mut Painter::new(&mut list, &mut shared));
    let mut data = DrawData::default();
    data.begin([0.0, 0.0], size, density);
    data.add_list(&mut list);

    let [width, height] = data.target_size();
    let mut image = Image::new(width, height, BACKGROUND);
    renderer.render(&data, &mut image);
    image
}

#[track_caller]
fn golden(name: &str, size: [f32; 2], scene: impl Fn(&mut Painter<'_>)) {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (suffix, density) in [("1x", 1.0), ("1.5x", 1.5), ("2x", 2.0)] {
        let image = render(size, density, &scene);
        let name = format!("{name}@{suffix}");
        assert_golden(&directory, &name, &image, Tolerance::SAME_RENDERER);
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

#[test]
fn line() {
    golden("line", [130.0, 100.0], |p| {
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
    });
}

#[test]
fn line_positions() {
    golden("line_positions", [110.0, 90.0], |p| {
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
    });
}

#[test]
fn line_h_and_line_v() {
    golden("line_h_v", [130.0, 80.0], |p| {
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
    });
}

#[test]
fn polyline() {
    golden("polyline", [220.0, 110.0], |p| {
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
    });
}

#[test]
fn rect() {
    golden("rect", [170.0, 130.0], |p| {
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
    });
}

#[test]
fn rect_rounded() {
    golden("rect_rounded", [210.0, 130.0], |p| {
        // Prerendered corners, tessellated ones, and ones rounder than the texture has.
        for (i, rounding) in [1.0, 3.0, 5.5, 8.0, 40.0].into_iter().enumerate() {
            for (j, thickness) in [1.0, 2.5, 7.0].into_iter().enumerate() {
                let rect = Rect::from_min_size(
                    [6.0 + i as f32 * 40.0, 6.0 + j as f32 * 40.0],
                    [34.0, 34.0],
                );
                p.rect(rect).rounding(rounding).stroke(GLASS, thickness);
            }
        }
    });
}

#[test]
fn rect_corners() {
    let sets = [
        Corners::TOP_LEFT,
        Corners::BOTTOM_RIGHT,
        Corners::TOP,
        Corners::RIGHT,
        Corners::TOP_RIGHT | Corners::BOTTOM_LEFT,
        Corners::empty(),
    ];
    golden("rect_corners", [220.0, 150.0], |p| {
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
    });
}

#[test]
fn rect_filled() {
    golden("rect_filled", [200.0, 110.0], |p| {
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
    });
}

#[test]
fn quad_and_triangle() {
    golden("quad_triangle", [170.0, 120.0], |p| {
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
    });
}

#[test]
fn circle() {
    golden("circle", [230.0, 130.0], |p| {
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
    });
}

#[test]
fn ngon() {
    golden("ngon", [220.0, 90.0], |p| {
        for sides in 3..8 {
            let x = 22.0 + (sides - 3) as f32 * 42.0;
            p.ngon([x, 22.0], 18.0, sides).fill(GLASS);
            p.ngon([x, 65.0], 18.0, sides)
                .stroke(GLASS, 1.0 + sides as f32 * 0.5);
        }
    });
}

#[test]
fn ellipse() {
    golden("ellipse", [180.0, 110.0], |p| {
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
    });
}

#[test]
fn bezier() {
    golden("bezier", [220.0, 100.0], |p| {
        let cubic = [[10.0, 80.0], [20.0, 0.0], [60.0, 100.0], [70.0, 20.0]];
        p.bezier_cubic(cubic).stroke(WHITE, 1.0);
        p.bezier_cubic(cubic.map(|[x, y]| [x + 70.0, y]))
            .stroke(GLASS, 7.0);
        let quadratic = [[150.0, 80.0], [175.0, -30.0], [200.0, 80.0]];
        p.bezier_quadratic(quadratic).stroke(WHITE, 1.5);
        p.bezier_quadratic(quadratic)
            .segments(4)
            .stroke(ORANGE, 1.0);
    });
}

#[test]
fn polygon() {
    golden("polygon", [200.0, 120.0], |p| {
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
    });
}

#[test]
fn path() {
    golden("path", [230.0, 120.0], |p| {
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
    });
}

#[test]
fn image() {
    golden("image", [190.0, 110.0], |p| {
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
    });
}

#[test]
fn mesh() {
    golden("mesh", [60.0, 60.0], |p| {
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
    });
}

#[test]
fn clip_rect() {
    golden("clip_rect", [110.0, 60.0], |p| {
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
    });
}

#[test]
fn channels() {
    golden("channels", [70.0, 60.0], |p| {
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
    });
}

#[test]
fn flags() {
    golden("flags", [150.0, 60.0], |p| {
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
    });
}

#[test]
fn gradient_and_transform() {
    golden("gradient_transform", [130.0, 60.0], |p| {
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
    });
}
