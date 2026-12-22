//! Which parts of a picture are not the same as in the frame before.
//!
//! New in ur-gui. There is no scene that could be compared, but there are the triangles of both frames.
//! Most of them are the same: those before and after what has changed, and as long as there are as many
//! as before, nearly all others too.

use std::ops::Range;

use super::data::DrawBuffers;
use super::list::{DrawCmd, Vertex};
use crate::math::{Rect, Vec2};

/// More areas are joined with those that are close.
const MOST_AREAS: usize = 4;

/// The parts of a picture that are not the same as before. See
/// [`DrawData::changes`](super::DrawData::changes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Changes {
    is_everything: bool,
    areas: [Rect; MOST_AREAS],
    count: usize,
}

impl Default for Changes {
    fn default() -> Self {
        Self::NOTHING
    }
}

impl Changes {
    pub const NOTHING: Self = Self {
        is_everything: false,
        areas: [Rect::NOTHING; MOST_AREAS],
        count: 0,
    };
    pub const EVERYTHING: Self = Self {
        is_everything: true,
        ..Self::NOTHING
    };

    /// The picture is the same as before.
    pub fn is_nothing(&self) -> bool {
        !self.is_everything && self.count == 0
    }

    /// All of it has to be drawn.
    pub fn is_everything(&self) -> bool {
        self.is_everything
    }

    /// What has changed, in logical pixels, unless it is [everything](Self::is_everything). These
    /// rectangles are on the edges of physical pixels and do not overlap, and there are only a few.
    /// [`DrawData::scissor`](super::DrawData::scissor) converts them.
    pub fn areas(&self) -> &[Rect] {
        &self.areas[..self.count]
    }

    /// Adds what has changed in another frame, for a picture that has not been drawn since.
    pub fn add(&mut self, other: &Self) {
        if self.is_everything || other.is_everything {
            *self = Self::EVERYTHING;
            return;
        }
        for &area in other.areas() {
            self.add_area(area);
        }
    }

    pub fn add_area(&mut self, area: Rect) {
        if self.is_everything || area.min.x >= area.max.x || area.min.y >= area.max.y {
            return;
        }
        let mut area = area;
        while let Some(other) = self.find_to_join(area) {
            area = join(area, self.areas[other]);
            self.count -= 1;
            self.areas[other] = self.areas[self.count];
        }
        self.areas[self.count] = area;
        self.count += 1;
    }
}

impl Changes {
    /// The area that another one should become one with, if there is any.
    fn find_to_join(&self, area: Rect) -> Option<usize> {
        let areas = self.areas();
        // Nothing should be drawn twice.
        if let Some(touching) = areas.iter().position(|other| other.overlaps(area)) {
            return Some(touching);
        }
        // How much would be drawn for nothing.
        let waste = |other: &Rect| join(area, *other).area() - area.area() - other.area();
        let wastes = areas.iter().map(waste).enumerate();
        let (best, waste) = wastes.min_by(|a, b| a.1.total_cmp(&b.1))?;
        let is_worth_it = waste <= join(area, areas[best]).area() * 0.25;
        (is_worth_it || self.count == MOST_AREAS).then_some(best)
    }
}

fn join(a: Rect, b: Rect) -> Rect {
    Rect {
        min: a.min.min(b.min),
        max: a.max.max(b.max),
    }
}

/// 0 if they are the same. Bit by bit, which is faster than comparing numbers, and does not mind that
/// there may be some that are none.
#[inline]
fn difference(a: &Vertex, b: &Vertex) -> u64 {
    let pair = |v: Vec2| u64::from(v.x.to_bits()) | u64::from(v.y.to_bits()) << 32;
    let color = |v: &Vertex| u64::from(u32::from_ne_bytes(v.color));
    (pair(a.pos) ^ pair(b.pos)) | (pair(a.uv) ^ pair(b.uv)) | (color(a) ^ color(b))
}

/// How many are the same at the start of both, looking at several at once.
fn same_at_start(a: &[Vertex], b: &[Vertex]) -> usize {
    const STEP: usize = 16;
    let len = a.len().min(b.len());
    let blocks = a.as_chunks::<STEP>().0.iter().zip(b.as_chunks::<STEP>().0);
    let is_same = |(a, b): &(&[Vertex; STEP], &[Vertex; STEP])| {
        let differences = (0..STEP).map(|i| difference(&a[i], &b[i]));
        differences.fold(0, |all, difference| all | difference) == 0
    };
    let start = blocks.take_while(is_same).count() * STEP;
    let rest = a[start..len].iter().zip(&b[start..len]);
    start + rest.take_while(|(a, b)| difference(a, b) == 0).count()
}

fn same_at_end(a: &[Vertex], b: &[Vertex]) -> usize {
    let pairs = a.iter().rev().zip(b.iter().rev());
    pairs.take_while(|(a, b)| difference(a, b) == 0).count()
}

/// Whether two commands do the same with their triangles, however many these are.
fn is_same_state(a: &DrawCmd, b: &DrawCmd) -> bool {
    a.header() == b.header() && a.callback.is_none() && b.callback.is_none()
}

fn indices_of(cmd: &DrawCmd) -> Range<usize> {
    cmd.first_index as usize..(cmd.first_index + cmd.index_count) as usize
}

/// What two lists have in common, seen from one of them.
struct Common<'a> {
    this: &'a DrawBuffers,
    other: &'a DrawBuffers,
    /// Of the vertices, at the start and at the end.
    vertices: [usize; 2],
    /// The same for the indices.
    indices: [usize; 2],
}

impl Common<'_> {
    /// Adds where the triangles are that the other list does not have.
    fn add_changes(&self, add: &mut impl FnMut(Rect)) {
        let (this, other) = (self.this, self.other);
        let has_same_length = this.vertices.len() == other.vertices.len();
        let end_of_start = self.vertices[0];
        let start_of_end = this.vertices.len() - self.vertices[1];
        let is_same_vertex =
            |i: usize| has_same_length && difference(&this.vertices[i], &other.vertices[i]) == 0;
        let start_of_last_indices = this.indices.len() - self.indices[1];
        for (cmd, other_cmd) in this.commands.iter().zip(&other.commands) {
            let others = indices_of(other_cmd);
            let vertex = |index: u16| cmd.base_vertex as usize + usize::from(index);
            let is_known = |at: usize, triangle: [usize; 3]| {
                if at + 3 <= self.indices[0] && others.contains(&at) {
                    let is_before = |i: usize| i < end_of_start;
                    return triangle.iter().all(|&i| is_before(i) || is_same_vertex(i));
                }
                // Those at the end are at another place in a list of another length.
                at >= start_of_last_indices
                    && others.contains(&(at + other.indices.len() - this.indices.len()))
                    && triangle
                        .iter()
                        .all(|&i| i >= start_of_end || is_same_vertex(i))
            };
            // Neighbors are added together, since most shapes have several triangles.
            let mut area = Rect::NOTHING;
            let range = indices_of(cmd);
            let triangles = this.indices[range.clone()].as_chunks::<3>().0;
            for (i, &triangle) in triangles.iter().enumerate() {
                let triangle = triangle.map(vertex);
                if is_known(range.start + i * 3, triangle) {
                    if area.min.x <= area.max.x {
                        add(area.intersect(cmd.clip_rect));
                        area = Rect::NOTHING;
                    }
                } else {
                    area = with_points(area, triangle.map(|i| this.vertices[i].pos));
                }
            }
            add(area.intersect(cmd.clip_rect));
        }
    }
}

#[inline]
fn with_points(area: Rect, points: [Vec2; 3]) -> Rect {
    points.into_iter().fold(area, |area, p| Rect {
        min: area.min.min(p),
        max: area.max.max(p),
    })
}

/// Where a command draws to.
fn bounds(list: &DrawBuffers, cmd: &DrawCmd) -> Rect {
    if cmd.callback.is_some() {
        return cmd.clip_rect;
    }
    let vertex = |&i: &u16| list.vertices[cmd.base_vertex as usize + usize::from(i)].pos;
    let points = list.indices[indices_of(cmd)].iter().map(vertex);
    let area = points.fold(Rect::NOTHING, |area, p| with_points(area, [p; 3]));
    area.intersect(cmd.clip_rect)
}

/// Adds everything that a list draws to.
pub(super) fn add_all(list: &DrawBuffers, add: &mut impl FnMut(Rect)) {
    for cmd in &list.commands {
        add(bounds(list, cmd));
    }
}

/// Adds what may look different each time although its triangles do not.
pub(super) fn add_unknown(
    list: &DrawBuffers,
    is_unknown: impl Fn(&DrawCmd) -> bool,
    add: &mut impl FnMut(Rect),
) {
    for cmd in list.commands.iter().filter(|cmd| is_unknown(cmd)) {
        add(bounds(list, cmd));
    }
}

/// Whether at least a third of the vertices are others, some of which are looked at to find out.
fn is_mostly_new(old: &[Vertex], new: &[Vertex], same_ends: usize) -> bool {
    const SAMPLES: usize = 64;
    let changed = new.len().max(old.len()) - same_ends.min(new.len());
    if changed * 3 < new.len() || new.len() < SAMPLES {
        return false;
    }
    if old.len() != new.len() {
        return true;
    }
    let step = new.len() / SAMPLES;
    let samples = old.iter().zip(new).step_by(step);
    samples.filter(|(a, b)| difference(a, b) != 0).count() * 3 > SAMPLES
}

/// The same as [`add_all`], but as one area, and only looking at the vertices.
fn add_roughly(list: &DrawBuffers, add: &mut impl FnMut(Rect)) {
    let points = list.vertices.iter().map(|vertex| vertex.pos);
    let area = points.fold(Rect::NOTHING, |area, p| with_points(area, [p; 3]));
    let clips = list.commands.iter().map(|cmd| cmd.clip_rect);
    add(area.intersect(clips.fold(Rect::NOTHING, join)));
}

/// Adds where two states of a list are different.
pub(super) fn compare(old: &DrawBuffers, new: &DrawBuffers, add: &mut impl FnMut(Rect)) {
    let is_same_len = old.vertices.len() == new.vertices.len();
    let start = same_at_start(&old.vertices, &new.vertices);
    let is_same = is_same_len && start == new.vertices.len() && old.indices == new.indices;
    let commands = || old.commands.iter().zip(&new.commands);
    let has_same_commands = old.commands.len() == new.commands.len()
        && commands().all(|(old, new)| is_same_state(old, new) || new.callback.is_some());
    if is_same && has_same_commands && commands().all(|(a, b)| indices_of(a) == indices_of(b)) {
        return;
    }
    // With several first vertices, the same index stands for another vertex.
    if !has_same_commands || new.commands.iter().any(|cmd| cmd.base_vertex != 0) {
        add_all(old, add);
        add_all(new, add);
        return;
    }

    let end = same_at_end(&old.vertices[start..], &new.vertices[start..]);
    if is_mostly_new(&old.vertices, &new.vertices, start + end) {
        // As when a window is scrolled. It is not worth it to find out what has stayed.
        add_roughly(old, add);
        add_roughly(new, add);
        return;
    }
    let same_indices = {
        let pairs = old.indices.iter().zip(&new.indices);
        pairs.take_while(|(old, new)| old == new).count()
    };
    let rest = old.indices.len().min(new.indices.len()) - same_indices;
    let shift = new.vertices.len().wrapping_sub(old.vertices.len()) as u16;
    let last_indices = {
        let pairs = old.indices.iter().rev().zip(new.indices.iter().rev());
        let is_shifted = |(old, new): &(&u16, &u16)| old.wrapping_add(shift) == **new;
        // Whole triangles.
        pairs.take(rest).take_while(is_shifted).count() / 3 * 3
    };
    for (this, other) in [(old, new), (new, old)] {
        let common = Common {
            this,
            other,
            vertices: [start, end],
            indices: [same_indices, last_indices],
        };
        common.add_changes(add);
    }
}
