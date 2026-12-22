//! How well an item answers to an arrow key.
//!
//! Ported from `NavScoreItem`, which is based on <https://gist.github.com/rygorous/6981057>.

use super::{NavItem, NavLayer};
use crate::Ui;
use crate::math::{Dir, Rect};

/// How far two intervals are apart. Negative if the first one comes first, 0 if they overlap.
fn gap(cand: (f32, f32), from: (f32, f32)) -> f32 {
    if cand.1 < from.0 {
        cand.1 - from.0
    } else if from.1 < cand.0 {
        cand.0 - from.1
    } else {
        0.0
    }
}

fn direction(dx: f32, dy: f32) -> Dir {
    if dx.abs() > dy.abs() {
        if dx > 0.0 { Dir::Right } else { Dir::Left }
    } else if dy > 0.0 {
        Dir::Down
    } else {
        Dir::Up
    }
}

/// Without the outer fifths, so that lines that touch each other do not overlap.
fn core_of(rect: Rect) -> (f32, f32) {
    let fifth = rect.height() * 0.2;
    (rect.min.y + fifth, rect.max.y - fifth)
}

/// Compares an item with the best one so far. `is_before` says whether it was submitted before
/// the focused item, for when both are in the same place.
pub(super) fn is_better(
    best: &mut NavItem,
    cand: Rect,
    from: Rect,
    dir: Dir,
    is_before: bool,
    axial: bool,
) -> bool {
    let mut box_x = gap((cand.min.x, cand.max.x), (from.min.x, from.max.x));
    let box_y = gap(core_of(cand), core_of(from));
    if box_x != 0.0 && box_y != 0.0 {
        // How far it is to the side hardly matters, so the closest line comes first. In that line,
        // what is straight ahead is best.
        box_x = box_x / 1000.0 + box_x.signum();
    }
    let dist_box = box_x.abs() + box_y.abs();

    let center_x = (cand.min.x + cand.max.x) - (from.min.x + from.max.x);
    let center_y = (cand.min.y + cand.max.y) - (from.min.y + from.max.y);
    let dist_center = center_x.abs() + center_y.abs();

    let (axial_x, axial_y, dist_axial, quadrant) = if box_x != 0.0 || box_y != 0.0 {
        (box_x, box_y, dist_box, direction(box_x, box_y))
    } else if center_x != 0.0 || center_y != 0.0 {
        let quadrant = direction(center_x, center_y);
        (center_x, center_y, dist_center, quadrant)
    } else {
        // Two items in the very same place.
        let quadrant = if is_before { Dir::Left } else { Dir::Right };
        (0.0, 0.0, 0.0, quadrant)
    };

    if quadrant == dir {
        if dist_box < best.dist_box {
            best.dist_box = dist_box;
            best.dist_center = dist_center;
            return true;
        }
        if dist_box == best.dist_box {
            if dist_center < best.dist_center {
                best.dist_center = dist_center;
                return true;
            }
            if dist_center == best.dist_center {
                // Later items count as a tiny bit further right and down. By that rule, every
                // item can be reached.
                let distance = match dir {
                    Dir::Up | Dir::Down => box_y,
                    Dir::Left | Dir::Right => box_x,
                };
                if distance < 0.0 {
                    return true;
                }
            }
        }
    }

    // In a menu bar anything that is roughly in this direction is better than nothing.
    if axial && best.dist_box == f32::MAX && dist_axial < best.dist_axial {
        let is_there = match dir {
            Dir::Left => axial_x < 0.0,
            Dir::Right => axial_x > 0.0,
            Dir::Up => axial_y < 0.0,
            Dir::Down => axial_y > 0.0,
        };
        if is_there {
            best.dist_axial = dist_axial;
            return true;
        }
    }
    false
}

impl Ui {
    /// Whether the last item is better than `best`, for the direction that was asked for.
    pub(super) fn nav_score_item(&self, best: &mut NavItem, rect: Rect) -> bool {
        let current = self.current_window();
        let window = &self.windows[current];
        let (Some(dir), Some(focused)) = (self.nav.move_dir, self.windows.focused) else {
            return false;
        };
        if self.nav.layer != window.layout.nav_layer {
            return false;
        }
        let mut cand = rect;
        // When entering a flattened child window, only what can be seen of it counts.
        if window.parent == Some(focused) {
            if !window.clip_rect.overlaps(cand) {
                return false;
            }
            cand = cand.clamped_to(window.clip_rect);
        }
        let axial = self.nav.layer == NavLayer::Menu && !self.windows[focused].role.is_menu();
        let is_before = !self.nav.is_alive;
        is_better(best, cand, self.nav.scoring_rect, dir, is_before, axial)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The index of the item that a key leads to.
    fn target(items: &[[f32; 4]], from: usize, dir: Dir) -> Option<usize> {
        let rect = |[x, y, w, h]: [f32; 4]| Rect::from_min_size([x, y], [w, h]);
        let mut best = NavItem::default();
        let mut found = None;
        for (i, item) in items.iter().enumerate() {
            if i != from
                && is_better(
                    &mut best,
                    rect(*item),
                    rect(items[from]),
                    dir,
                    i < from,
                    false,
                )
            {
                found = Some(i);
            }
        }
        found
    }

    #[test]
    fn a_grid_is_walked_along_rows_and_columns() {
        let grid: Vec<_> = (0..9)
            .map(|i| [(i % 3) as f32 * 50.0, (i / 3) as f32 * 20.0, 40.0, 20.0])
            .collect();
        assert_eq!(target(&grid, 4, Dir::Left), Some(3));
        assert_eq!(target(&grid, 4, Dir::Right), Some(5));
        assert_eq!(target(&grid, 4, Dir::Up), Some(1));
        assert_eq!(target(&grid, 4, Dir::Down), Some(7));
        assert_eq!(target(&grid, 3, Dir::Left), None);
        assert_eq!(target(&grid, 0, Dir::Up), None);
    }

    #[test]
    fn the_closest_line_comes_first_and_then_what_is_straight_ahead() {
        let items = [
            [0.0, 0.0, 40.0, 20.0],
            [60.0, 25.0, 40.0, 20.0],
            [0.0, 60.0, 40.0, 20.0],
            [0.0, 25.0, 40.0, 20.0],
        ];
        assert_eq!(target(&items, 0, Dir::Down), Some(3));
        assert_eq!(target(&items[..3], 0, Dir::Down), Some(1));
    }

    #[test]
    fn items_in_the_same_place_can_be_told_apart() {
        let items = [[0.0, 0.0, 10.0, 10.0]; 2];
        assert_eq!(target(&items, 0, Dir::Right), Some(1));
        assert_eq!(target(&items, 1, Dir::Left), Some(0));
    }
}
