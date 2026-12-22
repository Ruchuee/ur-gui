//! Outlines built point by point.
//!
//! Ported from `imgui_draw.cpp`, the `Path*` functions.

use std::f32::consts::TAU;

use super::arc::{ARC_SAMPLES, quarter_steps};
use super::painter::Painter;
use super::{Corners, Fill, StrokeOptions, StrokePosition};
use crate::math::{Color, Rect, Vec2, geometry};

/// Points are pushed onto the draw list's path buffer. Whoever uses one of these takes the
/// points out with [`Painter::take_path`] and gives the buffer back.
impl Painter<'_> {
    /// An arc in steps of the lookup table, both ends included.
    fn path_arc_samples(&mut self, center: Vec2, radius: f32, from: i32, to: i32, step: i32) {
        const SAMPLES: i32 = ARC_SAMPLES as i32;
        let mut push = |sample: i32| {
            let direction = self.shared.arc_points[sample.rem_euclid(SAMPLES) as usize];
            self.list.path.push(center + direction * radius);
        };
        let range = (to - from).abs();
        let sign = (to - from).signum();
        // When the range is not a multiple of the step, one long and one tiny segment at the
        // end would look awkward. Share the difference between the first and the last.
        let rest = range % step;
        let mut offset = 0;
        let mut next = if rest > 0 {
            step - (step - rest) / 2
        } else {
            step
        };
        while offset <= range {
            push(from + offset * sign);
            offset += next;
            next = step;
        }
        if rest > 0 {
            push(to);
        }
    }

    /// An arc of `segments` equal parts, both ends included.
    fn path_arc_segments(&mut self, center: Vec2, radius: f32, from: f32, to: f32, segments: u32) {
        for i in 0..=segments {
            let angle = from + (i as f32 / segments as f32) * (to - from);
            self.list
                .path
                .push(center + Vec2::from_angle(angle) * radius);
        }
    }

    /// The segments a full circle needs, by its radius in logical pixels.
    pub(super) fn circle_segments(&self, radius: f32) -> u32 {
        self.shared.circle_segment_count(radius * self.list.density)
    }

    /// Whether the lookup table is dense enough for a radius in logical pixels.
    pub(super) fn arc_table_suffices(&self, radius: f32) -> bool {
        radius * self.list.density <= self.shared.arc_radius_cutoff
    }

    /// An arc between two of the 48 directions of the lookup table, tessellated as its
    /// radius requires.
    pub(super) fn path_arc_fast(&mut self, center: Vec2, radius: f32, from: i32, to: i32) {
        if !self.list.has_rounding(radius) {
            self.list.path.push(center);
            return;
        }
        let (step, _) = quarter_steps(self.circle_segments(radius));
        self.path_arc_samples(center, radius, from, to, step as i32);
    }

    pub(super) fn path_arc(
        &mut self,
        center: Vec2,
        radius: f32,
        from: f32,
        to: f32,
        segments: u32,
    ) {
        if !self.list.has_rounding(radius) {
            self.list.path.push(center);
            return;
        }
        if segments > 0 {
            self.path_arc_segments(center, radius, from, to, segments);
            return;
        }
        let circle_segments = self.circle_segments(radius);
        if !self.arc_table_suffices(radius) {
            let count = (circle_segments as f32 * (to - from).abs() / TAU)
                .ceil()
                .max(1.0);
            self.path_arc_segments(center, radius, from, to, count as u32);
            return;
        }

        // Use the directions of the table that a full circle would use and that are within
        // the arc, plus the exact start and end where those are not among them.
        let (step, steps) = quarter_steps(circle_segments);
        let per_radian = (steps * 4) as f32 / TAU;
        let (first, last) = if to < from {
            ((from * per_radian).floor(), (to * per_radian).ceil())
        } else {
            ((from * per_radian).ceil(), (to * per_radian).floor())
        };
        let is_exact = |angle: f32, index: f32| (index / per_radian - angle).abs() < 1e-5;
        let reversed = to < from;
        let any_between = if reversed {
            first >= last
        } else {
            first <= last
        };

        if !any_between || !is_exact(from, first) {
            self.list
                .path
                .push(center + Vec2::from_angle(from) * radius);
        }
        if any_between {
            let step = step as i32;
            self.path_arc_samples(
                center,
                radius,
                first as i32 * step,
                last as i32 * step,
                step,
            );
        }
        if !any_between || !is_exact(to, last) {
            self.list.path.push(center + Vec2::from_angle(to) * radius);
        }
    }

    pub(super) fn path_elliptical_arc(
        &mut self,
        center: Vec2,
        radii: Vec2,
        rotation: f32,
        [from, to]: [f32; 2],
        segments: u32,
    ) {
        let segments = match segments {
            // A bit pessimistic where the ellipse is flat.
            0 => self.circle_segments(radii.x.max(radii.y)),
            n => n,
        };
        let (sin, cos) = rotation.sin_cos();
        for i in 0..=segments {
            let angle = from + (i as f32 / segments as f32) * (to - from);
            let point = (Vec2::from_angle(angle) * radii).rotate(cos, sin);
            self.list.path.push(center + point);
        }
    }

    pub(super) fn path_bezier_cubic(&mut self, points: [Vec2; 4], segments: u32) {
        if segments == 0 {
            let max_error = self.shared.curve_max_error * self.list.fringe;
            let path = &mut self.list.path;
            geometry::flatten_bezier_cubic(points, max_error, &mut |p| path.push(p));
        } else {
            self.list.path.extend(
                (1..=segments).map(|i| geometry::bezier_cubic(points, i as f32 / segments as f32)),
            );
        }
    }

    pub(super) fn path_bezier_quadratic(&mut self, points: [Vec2; 3], segments: u32) {
        if segments == 0 {
            let max_error = self.shared.curve_max_error * self.list.fringe;
            let path = &mut self.list.path;
            geometry::flatten_bezier_quadratic(points, max_error, &mut |p| path.push(p));
        } else {
            self.list.path.extend(
                (1..=segments)
                    .map(|i| geometry::bezier_quadratic(points, i as f32 / segments as f32)),
            );
        }
    }

    /// Clockwise from the upper left. The rounding has to fit the rectangle.
    pub(super) fn path_rounded_rect(&mut self, rect: Rect, rounding: f32, corners: Corners) {
        // The quarters of the lookup table: right, bottom, left, top.
        const QUARTER: i32 = ARC_SAMPLES as i32 / 4;
        let radius = |corner: Corners| {
            if corners.contains(corner) {
                rounding
            } else {
                0.0
            }
        };
        let [tl, tr, br, bl] = [
            Corners::TOP_LEFT,
            Corners::TOP_RIGHT,
            Corners::BOTTOM_RIGHT,
            Corners::BOTTOM_LEFT,
        ]
        .map(radius);
        let Rect { min, max } = rect;
        for (x, y, radius, quarter) in [
            (min.x + tl, min.y + tl, tl, 2),
            (max.x - tr, min.y + tr, tr, 3),
            (max.x - br, max.y - br, br, 0),
            (min.x + bl, max.y - bl, bl, 1),
        ] {
            self.path_arc_fast(
                Vec2::new(x, y),
                radius,
                quarter * QUARTER,
                (quarter + 1) * QUARTER,
            );
        }
    }

    /// Takes the path buffer out of the list, so its points can be used while drawing. To be
    /// returned with [`recycle_path`](Self::recycle_path).
    pub(super) fn take_path(&mut self) -> Vec<Vec2> {
        std::mem::take(&mut self.list.path)
    }

    pub(super) fn recycle_path(&mut self, mut path: Vec<Vec2>) {
        path.clear();
        self.list.path = path;
    }
}

/// An outline under construction, started with [`Painter::path`]. Finish it with
/// [`stroke`](Self::stroke) or [`fill`](Self::fill).
///
/// ```
/// # use ur_gui::draw::{DrawList, DrawShared, Painter};
/// # use ur_gui::math::Color;
/// # let mut shared = DrawShared::new();
/// # let mut list = DrawList::new(&shared, 1.0);
/// # let mut p = Painter::new(&mut list, &mut shared);
/// p.path().line_to([0.0, 0.0]).arc_to([50.0, 0.0], 20.0, 0.0, 1.5).stroke(Color::WHITE, 1.0);
///
/// let mut path = p.path();
/// for i in 0..10 {
///     path.line_to([i as f32 * 5.0, (i % 2) as f32 * 5.0]);
/// }
/// path.stroke(Color::WHITE, 1.0);
/// ```
#[must_use = "a path draws nothing until it is stroked or filled"]
#[derive(Debug)]
pub struct Path<'p, 'a> {
    painter: &'p mut Painter<'a>,
    options: StrokeOptions,
}

impl<'p, 'a> Path<'p, 'a> {
    pub(super) fn new(painter: &'p mut Painter<'a>) -> Self {
        painter.list.path.clear();
        Self {
            painter,
            options: StrokeOptions::default(),
        }
    }

    /// The points so far. Curves have already been split into segments.
    pub fn points(&self) -> &[Vec2] {
        &self.painter.list.path
    }

    pub fn line_to(&mut self, p: impl Into<Vec2>) -> &mut Self {
        self.painter.list.path.push(p.into());
        self
    }

    /// Adds an arc, connected to the last point by a line. Angles are in radians, with 0
    /// pointing right and growing clockwise.
    pub fn arc_to(
        &mut self,
        center: impl Into<Vec2>,
        radius: f32,
        from: f32,
        to: f32,
    ) -> &mut Self {
        self.painter.path_arc(center.into(), radius, from, to, 0);
        self
    }

    /// [`arc_to`](Self::arc_to) with a fixed number of segments.
    pub fn arc_to_n(
        &mut self,
        center: impl Into<Vec2>,
        radius: f32,
        from: f32,
        to: f32,
        segments: u32,
    ) -> &mut Self {
        self.painter
            .path_arc(center.into(), radius, from, to, segments);
        self
    }

    /// [`arc_to`](Self::arc_to) between two hours of a clock face, counted from the right:
    /// 0 is right, 3 is down, 6 is left, 9 is up. Faster, as it needs no trigonometry.
    pub fn arc_to_fast(
        &mut self,
        center: impl Into<Vec2>,
        radius: f32,
        from_of_12: i32,
        to_of_12: i32,
    ) -> &mut Self {
        const HOUR: i32 = ARC_SAMPLES as i32 / 12;
        self.painter
            .path_arc_fast(center.into(), radius, from_of_12 * HOUR, to_of_12 * HOUR);
        self
    }

    /// Adds an arc of an ellipse that is turned by `rotation`.
    pub fn elliptical_arc_to(
        &mut self,
        center: impl Into<Vec2>,
        radii: impl Into<Vec2>,
        rotation: f32,
        from: f32,
        to: f32,
    ) -> &mut Self {
        self.painter
            .path_elliptical_arc(center.into(), radii.into(), rotation, [from, to], 0);
        self
    }

    /// Adds a cubic Bézier curve from the last point to `end`.
    pub fn bezier_cubic_to(
        &mut self,
        control1: impl Into<Vec2>,
        control2: impl Into<Vec2>,
        end: impl Into<Vec2>,
    ) -> &mut Self {
        let end = end.into();
        let start = self.start_of_curve(end);
        let points = [start, control1.into(), control2.into(), end];
        self.painter.path_bezier_cubic(points, 0);
        self
    }

    /// Adds a quadratic Bézier curve from the last point to `end`.
    pub fn bezier_quadratic_to(
        &mut self,
        control: impl Into<Vec2>,
        end: impl Into<Vec2>,
    ) -> &mut Self {
        let end = end.into();
        let start = self.start_of_curve(end);
        self.painter
            .path_bezier_quadratic([start, control.into(), end], 0);
        self
    }

    /// Adds a rectangle, clockwise from its upper-left corner.
    pub fn rect(&mut self, rect: impl Into<Rect>, rounding: f32, corners: Corners) -> &mut Self {
        let rect = rect.into();
        let rounding = self.painter.fit_rounding(rect, rounding, corners);
        self.painter.path_rounded_rect(rect, rounding, corners);
        self
    }

    /// Connect the last point to the first when stroking.
    pub fn closed(&mut self) -> &mut Self {
        self.options.closed = true;
        self
    }

    /// Skip the check for corners too sharp to be mitered. Slightly faster, for paths known
    /// to have none sharper than 90 degrees.
    pub fn miter_joins(&mut self) -> &mut Self {
        self.options.miter = true;
        self
    }

    /// Extend the ends of the stroke by half its thickness.
    pub fn square_caps(&mut self) -> &mut Self {
        self.options.square_caps = true;
        self
    }

    /// Smooth the ends of the stroke, not just its sides.
    pub fn anti_aliased_ends(&mut self) -> &mut Self {
        self.options.anti_aliased_ends = true;
        self
    }

    /// Where the stroke lies relative to the path. The default is `Center`. The inside of
    /// an open path is on its right.
    pub fn position(&mut self, position: StrokePosition) -> &mut Self {
        self.options.position = Some(position);
        self
    }

    /// Draws the outline and clears the path.
    pub fn stroke(&mut self, color: impl Into<Color>, thickness: f32) {
        let points = self.painter.take_path();
        self.painter
            .add_polyline(&points, color.into(), thickness, self.options, f32::MAX);
        self.painter.recycle_path(points);
    }

    /// Fills the shape, which has to be convex, and clears the path.
    pub fn fill<'s>(&mut self, fill: impl Into<Fill<'s>>) {
        let points = self.painter.take_path();
        self.painter.fill_with(fill.into(), |painter, color| {
            painter.add_convex_filled(&points, color, false);
        });
        self.painter.recycle_path(points);
    }

    /// Fills the shape, which may be concave but must not have holes or intersect itself,
    /// and clears the path. Takes time quadratic in the number of points.
    pub fn fill_concave<'s>(&mut self, fill: impl Into<Fill<'s>>) {
        let points = self.painter.take_path();
        self.painter.fill_with(fill.into(), |painter, color| {
            painter.add_concave_filled(&points, color);
        });
        self.painter.recycle_path(points);
    }

    fn start_of_curve(&self, end: Vec2) -> Vec2 {
        let last = self.painter.list.path.last();
        debug_assert!(
            last.is_some(),
            "a curve starts at the path's last point, but it has none"
        );
        last.copied().unwrap_or(end)
    }
}
