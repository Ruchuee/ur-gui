//! Where monitors and windows are on the desktop, and how that relates to the coordinates of
//! ur-gui, which count from the application's window and are in logical pixels.
//!
//! What the desktop is measured in depends on the system. On Windows and X11, it is physical
//! pixels, even if monitors have different scales. A logical coordinate only makes sense along with
//! the monitor that it is on then, and there are gaps between the logical places of the monitors.
//! macOS has logical coordinates itself.

use ur_gui::Monitor;
use ur_gui::draw::Subpixels;
use ur_gui::math::{Rect, Vec2, vec2};
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize, Position, Size};
use winit::window::Window;

/// Whether the desktop is measured in logical pixels.
const IS_LOGICAL: bool = cfg!(target_os = "macos");

/// Two positions no further apart than this are the same.
const TOLERANCE: f32 = 0.6;

/// How many units of the desktop a logical pixel is, on a monitor with this scale.
fn units(scale: f32) -> f32 {
    if IS_LOGICAL { 1.0 } else { scale }
}

/// Converts to units of the desktop.
fn to_desktop(position: PhysicalPosition<f64>, scale: f64) -> Vec2 {
    let scale = if IS_LOGICAL { scale } else { 1.0 };
    vec2((position.x / scale) as f32, (position.y / scale) as f32)
}

/// Where the content of a window is on the desktop. `None` if the platform does not tell.
pub(crate) fn content_pos(window: &Window) -> Option<Vec2> {
    let position = window.inner_position().ok()?;
    Some(to_desktop(position.cast(), window.scale_factor()))
}

/// Moves a window so that its content is at a position on the desktop.
pub(crate) fn move_content(window: &Window, pos: Vec2) {
    let frame = match (window.inner_position(), window.outer_position()) {
        (Ok(inner), Ok(outer)) => {
            let scale = window.scale_factor();
            to_desktop(inner.cast(), scale) - to_desktop(outer.cast(), scale)
        }
        _ => Vec2::ZERO,
    };
    window.set_outer_position(position_of(pos - frame));
}

pub(crate) fn position_of(pos: Vec2) -> Position {
    if IS_LOGICAL {
        LogicalPosition::new(f64::from(pos.x), f64::from(pos.y)).into()
    } else {
        PhysicalPosition::new(pos.x as i32, pos.y as i32).into()
    }
}

/// `physical` is a size in pixels.
pub(crate) fn size_of(physical: PhysicalSize<u32>, scale: f32) -> Size {
    if IS_LOGICAL {
        LogicalSize::new(
            f64::from(physical.width) / f64::from(scale),
            f64::from(physical.height) / f64::from(scale),
        )
        .into()
    } else {
        physical.into()
    }
}

/// How much of the desktop a window takes up.
pub(crate) fn extent(size: PhysicalSize<u32>, scale: f64) -> Vec2 {
    let size = PhysicalPosition::new(f64::from(size.width), f64::from(size.height));
    to_desktop(size, scale)
}

pub(crate) fn is_same_pos(a: Vec2, b: Vec2) -> bool {
    let distance = a - b;
    distance.x.abs() < TOLERANCE && distance.y.abs() < TOLERANCE
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    /// On the desktop.
    rect: Rect,
    /// The part that the system leaves to applications.
    work_rect: Rect,
    scale: f32,
    subpixels: Subpixels,
    /// Units of the desktop per logical pixel.
    units: f32,
    /// Where the upper left corner would be if all of the desktop was measured in logical pixels.
    logical_pos: Vec2,
}

/// The monitors, and where the application's window is.
#[derive(Clone, Debug, Default)]
pub(crate) struct Desktop {
    screens: Vec<Screen>,
    /// The content of the application's window.
    main: Rect,
    /// Units of the desktop per logical pixel, for the application's window.
    main_units: f32,
    /// Where that is in terms of `logical_pos`.
    origin: Vec2,
}

impl Desktop {
    /// Asks the system for the monitors. `work_rect` narrows them down, and `subpixels` tells how
    /// their pixels are made up.
    pub fn update_screens(
        &mut self,
        window: &Window,
        mut work_rect: impl FnMut(&winit::monitor::MonitorHandle, Rect) -> Rect,
        mut subpixels: impl FnMut(&winit::monitor::MonitorHandle) -> Subpixels,
    ) {
        let screens = window.available_monitors().filter_map(|monitor| {
            let (scale, size) = (monitor.scale_factor(), monitor.size());
            if size.width == 0 || size.height == 0 {
                return None;
            }
            let min = to_desktop(monitor.position().cast(), scale);
            let rect = Rect::from_min_size(min, extent(size, scale));
            let work_rect = work_rect(&monitor, rect);
            Some((rect, work_rect, scale as f32, subpixels(&monitor)))
        });
        let screens: Vec<_> = screens.collect();
        self.set_screens(&screens, units);
    }

    fn set_screens(
        &mut self,
        screens: &[(Rect, Rect, f32, Subpixels)],
        units: impl Fn(f32) -> f32,
    ) {
        // With the smallest scale, nothing overlaps: the others are smaller in logical pixels than
        // the place that they have then.
        let all_units = screens.iter().map(|(_, _, scale, _)| units(*scale));
        let smallest = all_units.fold(f32::INFINITY, f32::min);
        self.screens.clear();
        let screens = screens.iter();
        self.screens
            .extend(screens.map(|&(rect, work_rect, scale, subpixels)| Screen {
                rect,
                work_rect,
                scale,
                subpixels,
                units: units(scale),
                logical_pos: rect.min / smallest,
            }));
    }

    /// Notes where the content of the application's window is. Returns how far that was moved, in
    /// logical pixels.
    pub fn set_main(&mut self, pos: Vec2, size: Vec2, scale: f32) -> Vec2 {
        self.set_main_with(pos, size, units(scale))
    }

    fn set_main_with(&mut self, pos: Vec2, size: Vec2, units: f32) -> Vec2 {
        self.main = Rect::from_min_size(pos, size * units);
        self.main_units = units;
        let logical = match self.nearest(pos).map(|index| self.screens[index]) {
            Some(screen) => screen.logical_pos + (pos - screen.rect.min) / screen.units,
            None => pos / units,
        };
        logical - std::mem::replace(&mut self.origin, logical)
    }

    pub fn monitors(&self) -> impl Iterator<Item = Monitor> {
        self.screens.iter().map(|screen| {
            let place = |rect: Rect| {
                let offset = (rect.min - screen.rect.min) / screen.units;
                let min = screen.logical_pos + offset - self.origin;
                Rect::from_min_size(min, rect.size() / screen.units)
            };
            Monitor {
                rect: place(screen.rect),
                work_rect: place(screen.work_rect),
                scale: screen.scale,
                subpixels: screen.subpixels,
            }
        })
    }

    /// The monitor that a position is on, or the closest one.
    pub fn nearest(&self, pos: Vec2) -> Option<usize> {
        let distance = |screen: &Screen| {
            let inside = pos.max(screen.rect.min).min(screen.rect.max);
            (pos - inside).length_sq()
        };
        // Where one ends, the next one begins.
        let contains = |screen: &Screen| screen.rect.contains(pos);
        self.screens.iter().position(contains).or_else(|| {
            let screens = self.screens.iter().map(distance).enumerate();
            let nearest = screens.min_by(|(_, a), (_, b)| a.total_cmp(b));
            nearest.map(|(index, _)| index)
        })
    }

    /// Converts a position on the desktop, seen from a monitor.
    pub fn to_ui(&self, pos: Vec2, monitor: Option<usize>) -> Vec2 {
        match monitor.and_then(|index| self.screens.get(index)) {
            Some(screen) => {
                screen.logical_pos + (pos - screen.rect.min) / screen.units - self.origin
            }
            None => (pos - self.main.min) / self.main_units,
        }
    }

    /// The opposite of [`to_ui`](Self::to_ui), as a whole number of pixels.
    pub fn ui_to_desktop(&self, pos: Vec2, monitor: Option<usize>) -> Vec2 {
        let pos = match monitor.and_then(|index| self.screens.get(index)) {
            Some(screen) => {
                screen.rect.min + (pos + self.origin - screen.logical_pos) * screen.units
            }
            None => self.main.min + pos * self.main_units,
        };
        // Fractions do not matter where a pixel is less than one unit.
        if IS_LOGICAL { pos } else { pos.round() }
    }

    /// Whether a logical position is in the application's window.
    pub fn is_in_main(&self, pos: Vec2) -> bool {
        self.main.contains(self.main_to_desktop(pos))
    }

    pub fn main_to_desktop(&self, pos: Vec2) -> Vec2 {
        self.main.min + pos * self.main_units
    }

    /// Where something is that is this many pixels from the upper left corner of a window's
    /// content.
    pub fn window_to_desktop(&self, window: Vec2, inside: Vec2, scale: f32) -> Vec2 {
        window + inside * (units(scale) / scale)
    }

    /// Where the mouse is for ur-gui. Over the application's window, that is what is below it.
    pub fn mouse_to_ui(&self, pos: Vec2) -> Vec2 {
        if self.main.contains(pos) {
            (pos - self.main.min) / self.main_units
        } else {
            self.to_ui(pos, self.nearest(pos))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_min_size([x, y], [width, height])
    }

    fn desktop(screens: &[(Rect, f32)], main: [f32; 2], scale: f32) -> Desktop {
        let mut desktop = Desktop::default();
        let screens = screens.iter();
        let screens: Vec<_> = screens
            .map(|&(r, scale)| (r, r, scale, Subpixels::Unknown))
            .collect();
        desktop.set_screens(&screens, |scale| scale);
        desktop.set_main_with(main.into(), vec2(400.0, 300.0), scale);
        desktop
    }

    #[test]
    fn positions_count_from_the_main_window() {
        let screens = [(rect(0.0, 0.0, 1920.0, 1080.0), 1.0)];
        let mut desktop = desktop(&screens, [100.0, 50.0], 1.0);
        assert_eq!(desktop.to_ui(vec2(100.0, 50.0), Some(0)), Vec2::ZERO);
        assert_eq!(
            desktop.ui_to_desktop(vec2(-20.0, 5.0), Some(0)),
            vec2(80.0, 55.0)
        );
        let monitor = desktop.monitors().next().expect("there is one");
        assert_eq!(monitor.rect, rect(-100.0, -50.0, 1920.0, 1080.0));
        let moved = desktop.set_main_with(vec2(130.0, 40.0), vec2(400.0, 300.0), 1.0);
        assert_eq!(moved, vec2(30.0, -10.0));
        assert_eq!(desktop.to_ui(vec2(130.0, 40.0), Some(0)), Vec2::ZERO);
    }

    #[test]
    fn monitors_with_different_scales_do_not_overlap() {
        for scales in [[1.0, 2.0], [2.0, 1.0], [1.5, 1.25]] {
            let screens = [
                (rect(0.0, 0.0, 1920.0, 1080.0), scales[0]),
                (rect(1920.0, 0.0, 3840.0, 2160.0), scales[1]),
            ];
            let desktop = desktop(&screens, [500.0, 200.0], scales[0]);
            let monitors: Vec<_> = desktop.monitors().collect();
            assert!(monitors[0].rect.max.x <= monitors[1].rect.min.x + 0.01);
            for (index, (screen, _)) in screens.iter().enumerate() {
                for at in [screen.min, screen.center(), screen.max] {
                    let there = desktop.to_ui(at, Some(index));
                    assert_eq!(desktop.ui_to_desktop(there, Some(index)), at);
                    let monitor = monitors[index].rect;
                    assert!(monitor.expand([0.01, 0.01]).contains(there));
                }
            }
            // The size of a pixel is that of the monitor.
            let step = desktop.to_ui(vec2(2920.0, 0.0), Some(1));
            let step = step - desktop.to_ui(vec2(1920.0, 0.0), Some(1));
            assert!((step.x - 1000.0 / scales[1]).abs() < 0.01);
        }
    }

    #[test]
    fn a_window_that_is_dragged_stays_below_the_mouse() {
        // The mouse goes from one monitor to another with twice the scale. The window is grabbed
        // 50 logical pixels from its corner.
        let screens = [
            (rect(0.0, 0.0, 1920.0, 1080.0), 1.0),
            (rect(1920.0, 0.0, 3840.0, 2160.0), 2.0),
        ];
        let desktop = desktop(&screens, [100.0, 100.0], 1.0);
        for x in [1000.0, 1900.0, 1919.0, 1921.0, 1930.0, 2500.0] {
            let mouse = vec2(x, 300.0);
            let monitor = desktop.nearest(mouse);
            let window = desktop.mouse_to_ui(mouse) - vec2(50.0, 10.0);
            let window = desktop.ui_to_desktop(window, monitor);
            let scale = screens[monitor.expect("there are some")].1;
            assert_eq!(mouse - window, vec2(50.0, 10.0) * scale, "{x}");
        }
    }

    #[test]
    fn the_mouse_over_the_main_window_is_where_it_is_drawn() {
        let screens = [
            (rect(0.0, 0.0, 1920.0, 1080.0), 1.0),
            (rect(1920.0, 0.0, 3840.0, 2160.0), 2.0),
        ];
        // Half of it is on the other monitor.
        let desktop = desktop(&screens, [1720.0, 100.0], 1.0);
        assert_eq!(desktop.mouse_to_ui(vec2(2100.0, 120.0)), vec2(380.0, 20.0));
    }

    #[test]
    fn without_monitors_everything_has_the_scale_of_the_main_window() {
        let desktop = desktop(&[], [100.0, 100.0], 2.0);
        assert_eq!(desktop.nearest(Vec2::ZERO), None);
        assert_eq!(desktop.to_ui(vec2(120.0, 90.0), None), vec2(10.0, -5.0));
        assert_eq!(
            desktop.ui_to_desktop(vec2(10.0, -5.0), None),
            vec2(120.0, 90.0)
        );
    }
}
