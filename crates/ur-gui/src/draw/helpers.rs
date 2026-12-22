//! Symbols and shapes that widgets are made of.
//!
//! Ported from `imgui_draw.cpp`, "ImGui Internal Render Helpers".

use std::f32::consts::PI;

use super::{Corners, Painter, ShapeKind};
use crate::math::round::round;
use crate::math::{Color, Dir, Rect, Vec2, vec2};

/// How an arrow looks. Comes from the style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowShape {
    /// Width and height relative to the space it gets.
    pub size: Vec2,
    /// Stroke width relative to the space it gets, up to 0.5. 0 fills it.
    pub thickness: f32,
}

impl Painter<'_> {
    /// An arrow in the middle of a square, which has its upper left corner at `pos` and is
    /// `size` wide.
    ///
    /// Ported from `RenderArrowEx`.
    pub fn arrow(
        &mut self,
        pos: impl Into<Vec2>,
        size: f32,
        dir: Dir,
        shape: ArrowShape,
        color: impl Into<Color>,
    ) {
        let (pos, color) = (pos.into(), color.into());
        if color.is_invisible() {
            return;
        }
        if !self.is_on_pixels(pos) {
            self.arrow_uncached(pos, size, dir, shape, color);
            return;
        }
        let sizes = [size, shape.size.x, shape.size.y, shape.thickness];
        self.repeated(ShapeKind::Arrow(dir), sizes, pos, color, |p| {
            p.arrow_uncached(pos, size, dir, shape, color);
        });
    }

    fn arrow_uncached(&mut self, pos: Vec2, size: f32, dir: Dir, shape: ArrowShape, color: Color) {
        let forward = match dir {
            Dir::Left => vec2(-1.0, 0.0),
            Dir::Right => vec2(1.0, 0.0),
            Dir::Up => vec2(0.0, -1.0),
            Dir::Down => vec2(0.0, 1.0),
        };
        let sideways = vec2(-forward.y, forward.x);
        let density = self.pixel_density();
        let snap = |v: f32| round(v * density) / density;

        let radius = size * 0.5;
        let is_filled = shape.thickness <= 0.0;
        let thickness = if is_filled {
            0.0
        } else {
            // At least a pixel, even if the arrow is hardly larger than that.
            snap(
                (radius * shape.thickness)
                    .min(radius * 0.5)
                    .max(1.0 / density),
            )
        };
        // Moved a little, so that it looks as if it was in the middle.
        let bias = if is_filled {
            radius * 0.05
        } else {
            thickness * 0.8 * std::f32::consts::FRAC_1_SQRT_2
        };
        let center = pos + Vec2::splat(radius) + forward * bias;
        let height = forward * (shape.size.y * radius);
        let width = sideways * (shape.size.x * radius);
        let points = [
            center - height - width,
            center + height,
            center - height + width,
        ];
        if is_filled {
            self.triangle(points.map(|p| vec2(snap(p.x), snap(p.y))))
                .fill(color);
        } else {
            self.polyline(&points)
                .inside()
                .anti_aliased_ends()
                .stroke(color, thickness);
        }
    }

    /// An arrow with a line above it, for a button that opens a menu. It fills a square.
    ///
    /// Ported from `RenderArrowDockMenu`.
    pub fn menu_arrow(&mut self, pos: impl Into<Vec2>, size: f32, color: impl Into<Color>) {
        let (pos, color) = (pos.into(), color.into());
        if color.is_invisible() {
            return;
        }
        if !self.is_on_pixels(pos) {
            self.menu_arrow_uncached(pos, size, color);
            return;
        }
        let sizes = [size];
        self.repeated(ShapeKind::MenuArrow, sizes, pos, color, |p| {
            p.menu_arrow_uncached(pos, size, color);
        });
    }

    fn menu_arrow_uncached(&mut self, pos: Vec2, size: f32, color: Color) {
        let density = self.pixel_density();
        let at = |x: f32, y: f32| {
            let at = pos + vec2(x, y) * size;
            vec2(
                round(at.x * density) / density,
                round(at.y * density) / density,
            )
        };
        self.rect(Rect::new(at(0.2, 0.15), at(0.8, 0.3)))
            .fill(color);
        let (left, right) = (at(0.2, 0.45), at(0.8, 0.45));
        // In the middle even if that is not on a pixel, or it would be crooked.
        let tip = vec2((left.x + right.x) * 0.5, at(0.5, 0.85).y);
        self.triangle([left, right, tip]).fill(color);
    }

    /// A dot, for a line of text that is `line_height` high.
    pub fn bullet(&mut self, center: impl Into<Vec2>, line_height: f32, color: impl Into<Color>) {
        self.circle(center, line_height * 0.2).fill(color.into());
    }

    /// A check mark that fills a square.
    ///
    /// Ported from `RenderCheckMark`.
    pub fn check_mark(&mut self, pos: impl Into<Vec2>, size: f32, color: impl Into<Color>) {
        let (origin, color) = (pos.into(), color.into());
        if color.is_invisible() {
            return;
        }
        let sizes = [size];
        self.repeated(ShapeKind::CheckMark, sizes, origin, color, |p| {
            let thickness = (size / 5.0).max(1.0 / p.pixel_density());
            let size = size - thickness * 0.5;
            let pos = origin + Vec2::splat(thickness * 0.25);
            let third = size / 3.0;
            let bottom = vec2(pos.x + third, pos.y + size - third * 0.5);
            p.path()
                .line_to(bottom - vec2(third, third))
                .line_to(bottom)
                .line_to(bottom + vec2(third * 2.0, -third * 2.0))
                .anti_aliased_ends()
                .stroke(color, thickness);
        });
    }

    /// The part of a rounded rectangle between two horizontal positions, such as the bar in a
    /// progress bar.
    ///
    /// Ported from `RenderRectFilledInRangeH`.
    pub fn rect_part(
        &mut self,
        rect: impl Into<Rect>,
        x: [f32; 2],
        rounding: f32,
        color: impl Into<Color>,
    ) {
        let (rect, color) = (rect.into(), color.into());
        let [x0, x1] = x.map(|x| x.clamp(rect.min.x, rect.max.x));
        if x0 >= x1 {
            return;
        }
        let rounding = rounding
            .min(rect.width() * 0.5 - 1.0)
            .min(rect.height() * 0.5 - 1.0);
        if rounding <= 0.0 {
            self.rect(([x0, rect.min.y], [x1, rect.max.y])).fill(color);
            return;
        }
        // How far around a corner the edge at this distance from the side is: from 90 degrees
        // at the side to 0 where the corner ends.
        let angle = |distance: f32| (1.0 - distance / rounding).clamp(0.0, 1.0).acos();
        let mut path = self.path();

        let (begin, end) = (angle(x0 - rect.min.x), angle(x1 - rect.min.x));
        let x = x0.max(rect.min.x + rounding);
        if begin == end {
            path.line_to([x, rect.max.y]).line_to([x, rect.min.y]);
        } else {
            path.arc_to([x, rect.max.y - rounding], rounding, PI - end, PI - begin);
            path.arc_to([x, rect.min.y + rounding], rounding, PI + begin, PI + end);
        }
        if x1 > rect.min.x + rounding {
            let (begin, end) = (angle(rect.max.x - x1), angle(rect.max.x - x0));
            let x = x1.min(rect.max.x - rounding);
            if begin == end {
                path.line_to([x, rect.min.y]).line_to([x, rect.max.y]);
            } else {
                path.arc_to([x, rect.min.y + rounding], rounding, -end, -begin);
                path.arc_to([x, rect.max.y - rounding], rounding, begin, end);
            }
        }
        path.fill(color);
    }
}

/// The radius for the corners of a shape that is this far inside of a rounded one, so that the
/// distance between them is the same all around. With the outer radius, the corners in between
/// would be thicker than the sides.
pub(crate) fn inner_rounding(rounding: f32, inset: f32) -> f32 {
    (rounding - inset).max(0.0)
}

/// How far inside of a rounded shape something ends that fills it up to its border, and the radius
/// of its corners. The border has to be drawn after it.
///
/// It goes on below the border up to the middle of that. If both only touched, the smooth edges
/// of the two would let the background shine through in the corners. Straight edges have no such
/// gap, so without round corners, it does not go below a border that may be translucent.
pub(crate) fn below_border(rounding: f32, border: f32) -> (f32, f32) {
    if rounding > 0.0 {
        (border * 0.5, inner_rounding(rounding, border * 0.5))
    } else {
        (border, 0.0)
    }
}

impl Corners {
    /// The corners of `rect` that are also corners of `outer`, give or take `tolerance`.
    ///
    /// Ported from `CalcRoundingFlagsForRectInRect`.
    pub(crate) fn shared_with(rect: Rect, outer: Rect, tolerance: f32) -> Self {
        let mut corners = Self::ALL;
        if rect.min.x > outer.min.x + tolerance {
            corners -= Self::LEFT;
        }
        if rect.max.x < outer.max.x - tolerance {
            corners -= Self::RIGHT;
        }
        if rect.min.y > outer.min.y + tolerance {
            corners -= Self::TOP;
        }
        if rect.max.y < outer.max.y - tolerance {
            corners -= Self::BOTTOM;
        }
        corners
    }
}
