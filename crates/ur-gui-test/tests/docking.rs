//! Windows that are docked, pulled out, closed and brought back.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use ur_gui::id::Id;
use ur_gui::input::{Key, Modifiers, MouseButton};
use ur_gui::math::{Dir, Rect, Vec2, vec2};
use ur_gui::{
    Cond, DockFlags, DockLayout, FocusedFlags, Repaint, TabFlags, Ui, WindowClass, WindowFlags,
};
use ur_gui_test::Harness;

const LEFT: MouseButton = MouseButton::Left;

/// The height of a title bar, and of tabs.
const BAR: f32 = 23.0;

fn harness() -> Harness {
    Harness::new([800.0, 600.0], 1.0)
}

/// The windows whose content was called for in the last frame.
#[derive(Default)]
struct Seen {
    windows: RefCell<BTreeMap<&'static str, Shown>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    rect: Rect,
    docked: bool,
    focused: bool,
    place: Option<Id>,
}

impl Shown {
    fn of(ui: &mut Ui) -> Self {
        ui.button("Button");
        Self {
            rect: ui.window_rect(),
            docked: ui.is_window_docked(),
            focused: ui.is_window_focused(),
            place: ui.window_dock_id(),
        }
    }
}

impl Seen {
    fn start(&self) {
        self.windows.borrow_mut().clear();
    }

    /// Shows a window, and notes how it is doing.
    fn window(&self, ui: &mut Ui, name: &'static str, pos: [f32; 2]) {
        self.window_with(ui, name, |window| {
            window.default_pos(pos).default_size([200.0, 150.0])
        });
    }

    fn window_with(
        &self,
        ui: &mut Ui,
        name: &'static str,
        options: impl for<'u, 'a> FnOnce(ur_gui::Window<'u, 'a>) -> ur_gui::Window<'u, 'a>,
    ) {
        let shown = options(ui.window(name)).show(Shown::of);
        if let Some(shown) = shown {
            self.windows.borrow_mut().insert(name, shown);
        }
    }

    fn get(&self, name: &str) -> Shown {
        let windows = self.windows.borrow();
        *windows
            .get(name)
            .unwrap_or_else(|| panic!("{name} is not visible, only {:?}", windows.keys()))
    }

    fn rect(&self, name: &str) -> Rect {
        self.get(name).rect
    }

    fn is_visible(&self, name: &str) -> bool {
        self.windows.borrow().contains_key(name)
    }

    fn names(&self) -> Vec<&'static str> {
        self.windows.borrow().keys().copied().collect()
    }
}

/// Moves something in small steps, as a hand does, and stays there without letting go.
fn drag_to(ui: &mut Harness, from: Vec2, to: Vec2, build: &dyn Fn(&mut Ui)) {
    ui.move_mouse(from);
    ui.settle(build);
    ui.press(LEFT);
    ui.frame(build);
    for step in 1..=8 {
        ui.move_mouse(from.lerp(to, step as f32 / 8.0));
        ui.frame(build);
    }
    ui.settle(build);
}

fn drag(ui: &mut Harness, from: Vec2, to: Vec2, build: &dyn Fn(&mut Ui)) {
    drag_to(ui, from, to, build);
    ui.release(LEFT);
    ui.settle(build);
}

/// A place in the title bar without buttons.
fn title(rect: Rect) -> Vec2 {
    vec2(rect.min.x + rect.width() * 0.6, rect.min.y + BAR * 0.5)
}

/// Where the first tab is.
fn first_tab(rect: Rect) -> Vec2 {
    vec2(rect.min.x + 40.0, rect.min.y + BAR * 0.5)
}

/// The middle of each tab, for windows with these names.
fn tabs<const N: usize>(
    ui: &mut Harness,
    rect: Rect,
    names: [&str; N],
    closable: bool,
) -> [Vec2; N] {
    let mut places = [Vec2::ZERO; N];
    ui.frame(|ui| {
        let style = ui.style();
        let (padding, gap) = (style.frame_padding.x, style.item_inner_spacing.x);
        let line_height = BAR - style.frame_padding.y * 2.0;
        let button = line_height + gap;
        let mut x = rect.min.x + style.window_border_size + padding + button;
        for (place, name) in places.iter_mut().zip(names) {
            let width = ui.text_size(name).x + padding * 2.0 + if closable { button } else { 1.0 };
            *place = vec2(
                x + (width - if closable { button } else { 0.0 }) * 0.5,
                rect.min.y + BAR * 0.5,
            );
            x += width + gap;
        }
    });
    places
}

/// The box in the middle of a window that docks on this side.
fn drop_box(rect: Rect, side: Option<Dir>) -> Vec2 {
    let distance = 50.0;
    rect.center()
        + match side {
            None => Vec2::ZERO,
            Some(Dir::Left) => vec2(-distance, 0.0),
            Some(Dir::Right) => vec2(distance, 0.0),
            Some(Dir::Up) => vec2(0.0, -distance),
            Some(Dir::Down) => vec2(0.0, distance),
        }
}

/// Three windows that do not overlap.
fn three(seen: &Seen, ui: &mut Ui) {
    seen.start();
    seen.window(ui, "One", [20.0, 20.0]);
    seen.window(ui, "Two", [300.0, 20.0]);
    seen.window(ui, "Three", [20.0, 300.0]);
}

#[test]
fn a_window_dropped_on_a_title_bar_becomes_a_tab() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| three(&seen, ui);
    let mut ui = harness();
    ui.settle(build);
    let (one, two) = (seen.rect("One"), seen.rect("Two"));
    assert!(!seen.get("One").docked);
    drag(&mut ui, title(two), title(one), &build);

    // The one that was dropped is in front, in the place of the other.
    assert_eq!(seen.names(), ["Three", "Two"]);
    assert_eq!(seen.rect("Two"), one);
    assert!(seen.get("Two").docked && seen.get("Two").focused);

    // The tabs are in the order in which they came.
    ui.click(first_tab(one), build);
    assert_eq!(seen.names(), ["One", "Three"]);
    assert!(seen.get("One").focused);
    assert_eq!(seen.rect("One"), one);

    // The group moves by the space next to the tabs, and by its own border it is resized.
    drag(
        &mut ui,
        title(one) + vec2(40.0, 0.0),
        title(one) + vec2(140.0, 30.0),
        &build,
    );
    let moved = one.translate([100.0, 30.0]);
    assert_eq!(seen.rect("One"), moved);
    drag(
        &mut ui,
        moved.max - vec2(3.0, 3.0),
        moved.max + vec2(47.0, 27.0),
        &build,
    );
    let larger = Rect::new(moved.min, moved.max + vec2(50.0, 30.0));
    assert_eq!(seen.rect("One"), larger);
}

#[test]
fn windows_can_lie_next_to_each_other() {
    for side in [Dir::Left, Dir::Right, Dir::Up, Dir::Down] {
        let seen = Seen::default();
        let build = |ui: &mut Ui| three(&seen, ui);
        let mut ui = harness();
        ui.settle(build);
        let one = seen.rect("One");
        drag(
            &mut ui,
            title(seen.rect("Two")),
            drop_box(one, Some(side)),
            &build,
        );
        assert_eq!(seen.names(), ["One", "Three", "Two"], "{side:?}");
        let (one_now, two) = (seen.rect("One"), seen.rect("Two"));
        assert_eq!(one_now.union(two), one, "{side:?}");
        assert!(!one_now.overlaps(two), "{side:?}");
        let is_there = match side {
            Dir::Left => two.max.x < one_now.min.x,
            Dir::Right => two.min.x > one_now.max.x,
            Dir::Up => two.max.y < one_now.min.y,
            Dir::Down => two.min.y > one_now.max.y,
        };
        assert!(is_there, "{side:?} {one_now:?} {two:?}");
    }
}

#[test]
fn nothing_happens_away_from_the_boxes() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        three(&seen, ui);
        // That is about values of the application, and not about windows.
        assert!(!ui.is_drag_drop_active());
    };
    let mut ui = harness();
    ui.settle(build);
    let one = seen.rect("One");
    drag(
        &mut ui,
        title(seen.rect("Two")),
        one.min + vec2(20.0, 130.0),
        &build,
    );
    assert!(!seen.get("One").docked && !seen.get("Two").docked);

    // Nor while Shift is held.
    ui.hold(Modifiers::SHIFT);
    drag(&mut ui, title(seen.rect("Two")), title(one), &build);
    assert!(!seen.get("Two").docked);
    ui.hold(Modifiers::empty());

    // Nor after Escape.
    drag_to(
        &mut ui,
        title(seen.rect("Two")),
        title(one) + vec2(5.0, 0.0),
        &build,
    );
    ui.key(Key::Escape);
    ui.settle(build);
    ui.release(LEFT);
    ui.settle(build);
    assert!(!seen.get("Two").docked);
}

#[test]
fn with_shift_a_window_can_be_dropped_anywhere() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| three(&seen, ui);
    let mut ui = harness();
    ui.ctx.config_mut().docking_with_shift = true;
    ui.settle(build);
    let one = seen.rect("One");
    drag(&mut ui, title(seen.rect("Two")), title(one), &build);
    assert!(!seen.get("Two").docked);
    ui.hold(Modifiers::SHIFT);
    drag(
        &mut ui,
        title(seen.rect("Two")),
        one.min + vec2(20.0, 130.0),
        &build,
    );
    assert_eq!(seen.names(), ["Three", "Two"]);
}

#[test]
fn a_tab_that_is_pulled_out_gets_its_size_back() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "One", [20.0, 20.0]);
        seen.window_with(ui, "Two", |window| {
            window
                .default_pos([400.0, 20.0])
                .default_size([150.0, 90.0])
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let one = seen.rect("One");
    drag(&mut ui, title(seen.rect("Two")), title(one), &build);
    assert_eq!(seen.rect("Two").size(), one.size());

    // Out by the tab.
    let second = first_tab(one) + vec2(50.0, 0.0);
    let to = vec2(500.0, 400.0);
    drag_to(&mut ui, second, to, &build);
    let two = seen.rect("Two");
    assert_eq!(two.size(), vec2(150.0, 90.0));
    assert!(two.contains(to) && to.y - two.min.y < BAR, "{two:?}");
    assert!(!seen.get("Two").docked);
    // The other one looks as if nothing had ever happened.
    assert!(!seen.get("One").docked);
    assert_eq!(seen.rect("One"), one);
    ui.release(LEFT);
    ui.settle(build);
    assert_eq!(seen.rect("Two"), two);
}

#[test]
fn dragging_a_tab_sideways_only_changes_the_order() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| three(&seen, ui);
    let mut ui = harness();
    ui.settle(build);
    let one = seen.rect("One");
    drag(&mut ui, title(seen.rect("Two")), title(one), &build);
    drag(&mut ui, title(seen.rect("Three")), title(one), &build);
    let [first, second, _] = tabs(&mut ui, one, ["One", "Two", "Three"], false);
    ui.settle(build);
    drag(&mut ui, first, second + vec2(8.0, 0.0), &build);
    assert_eq!(seen.names(), ["One"]);
    let [first, second, _] = tabs(&mut ui, one, ["Two", "One", "Three"], false);
    ui.settle(build);
    ui.click(first, build);
    assert_eq!(seen.names(), ["Two"]);
    ui.click(second, build);
    assert_eq!(seen.names(), ["One"]);
}

fn layout(dock: &mut DockLayout<'_>) {
    let left = dock.split(Dir::Left, 0.25);
    let bottom = dock.split(Dir::Down, 0.25);
    dock.add(left, "Files");
    dock.add(bottom, "Log");
    dock.add(bottom, "Console");
    dock.add(dock.center(), "Editor");
}

const NAMES: [&str; 4] = ["Files", "Log", "Console", "Editor"];

/// An application with a layout of its own.
fn editor(seen: &Seen, ui: &mut Ui, resets: bool) {
    seen.start();
    ui.main_dock_space()
        .default_layout(layout)
        .reset(resets)
        .show();
    for name in NAMES {
        seen.window_with(ui, name, |window| window.default_size([150.0, 100.0]));
    }
}

#[test]
fn the_layout_of_the_application() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| editor(&seen, ui, false);
    let mut ui = harness();
    let frames = ui.settle(build);
    assert!(frames < 8, "{frames}");
    // The first tab is in front.
    assert_eq!(seen.names(), ["Editor", "Files", "Log"]);
    let (files, log, center) = (seen.rect("Files"), seen.rect("Log"), seen.rect("Editor"));
    assert_eq!(files.min, vec2(0.0, 0.0));
    assert_eq!(files.height(), 600.0);
    assert!((files.width() - 200.0).abs() < 3.0, "{files:?}");
    assert!((log.height() - 150.0).abs() < 3.0, "{log:?}");
    assert_eq!(center.max.x, 800.0);

    // When there is more space, it goes to the center.
    ui.ctx.set_display([1000.0, 700.0], 1.0);
    ui.settle(build);
    assert_eq!(seen.rect("Files").width(), files.width());
    assert_eq!(seen.rect("Log").height(), log.height());
    assert_eq!(
        seen.rect("Editor").size(),
        center.size() + vec2(200.0, 100.0)
    );
}

#[test]
fn the_user_can_change_it_and_go_back() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| editor(&seen, ui, false);
    let mut ui = harness();
    ui.settle(build);
    let before = NAMES.map(|name| seen.is_visible(name).then(|| seen.rect(name)));
    let (files, log) = (seen.rect("Files"), seen.rect("Log"));

    // The line between two of them.
    let line = vec2(files.max.x + 1.0, 300.0);
    drag(&mut ui, line, line + vec2(60.0, 0.0), &build);
    assert_eq!(seen.rect("Files").width(), files.width() + 60.0);
    assert_eq!(seen.rect("Log").min.x, log.min.x + 60.0);

    // Out of the dock space, with the size that it would have had.
    drag(&mut ui, first_tab(files), vec2(500.0, 250.0), &build);
    assert!(!seen.get("Files").docked);
    assert_eq!(seen.rect("Files").size(), vec2(150.0, 100.0));
    assert_eq!(seen.rect("Log").min.x, 0.0);

    ui.frame(|ui| editor(&seen, ui, true));
    ui.settle(build);
    let after = NAMES.map(|name| seen.is_visible(name).then(|| seen.rect(name)));
    assert_eq!(before, after);
}

#[test]
fn a_group_is_pulled_out_as_a_whole() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| editor(&seen, ui, false);
    let mut ui = harness();
    ui.settle(build);
    let log = seen.rect("Log");
    // By the empty space next to the tabs.
    let empty = vec2(log.max.x - 60.0, log.min.y + BAR * 0.5);
    let to = vec2(500.0, 200.0);
    drag_to(&mut ui, empty, to, &build);
    let out = seen.rect("Log");
    assert!(out.contains(to) && to.y - out.min.y < BAR, "{out:?}");
    ui.release(LEFT);
    ui.settle(build);
    // Both tabs came along.
    assert!(seen.get("Log").docked);
    ui.click(first_tab(out) + vec2(50.0, 0.0), build);
    assert_eq!(seen.rect("Console"), out);
    assert_eq!(seen.rect("Editor").height(), 600.0);

    // And by the button at the left, from the center, which stays.
    let center = seen.rect("Editor");
    let button = center.min + vec2(13.0, BAR * 0.5);
    drag(&mut ui, button, button + vec2(200.0, 350.0), &build);
    assert!(!seen.get("Editor").docked);
    let files = seen.rect("Files");
    assert_eq!(
        files.max.x,
        center.min.x - 2.0,
        "the center is empty, but there"
    );
}

#[test]
fn the_button_of_a_group_closes_the_window_in_front() {
    let open = [const { Cell::new(true) }; 3];
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        for (i, (name, pos)) in [
            ("One", [20.0, 20.0]),
            ("Two", [340.0, 20.0]),
            ("Three", [20.0, 300.0]),
        ]
        .into_iter()
        .enumerate()
        {
            let mut is_open = open[i].get();
            let window = ui
                .window(name)
                .default_pos(pos)
                .default_size([300.0, 150.0]);
            let shown = window.open(&mut is_open).show(Shown::of);
            if let Some(shown) = shown {
                seen.windows.borrow_mut().insert(name, shown);
            }
            open[i].set(is_open);
        }
    };
    let mut ui = harness();
    ui.settle(build);
    let one = seen.rect("One");
    let target = title(one) + vec2(-20.0, 0.0);
    drag(&mut ui, title(seen.rect("Two")), target, &build);
    drag(&mut ui, title(seen.rect("Three")), target, &build);
    let tabs = tabs(&mut ui, one, ["One", "Two", "Three"], true);
    ui.settle(build);
    let tab = |i: usize| tabs[i];
    ui.click(tab(1), build);
    assert_eq!(seen.names(), ["Two"]);

    let button = vec2(one.max.x - 13.0, one.min.y + BAR * 0.5);
    ui.click(button, build);
    assert_eq!(open.each_ref().map(Cell::get), [true, false, true]);
    assert_eq!(seen.names().len(), 1);

    // When it is opened again, it is where it was.
    open[1].set(true);
    ui.settle(build);
    assert_eq!(seen.names(), ["Two"]);
    assert_eq!(seen.rect("Two"), one);
    ui.click(tab(2), build);
    assert_eq!(seen.names(), ["Three"]);

    // The middle mouse button closes a tab.
    ui.move_mouse(tab(0));
    ui.settle(build);
    ui.press(MouseButton::Middle);
    ui.release(MouseButton::Middle);
    ui.settle(build);
    assert_eq!(open.each_ref().map(Cell::get), [false, true, true]);
    assert_eq!(seen.names(), ["Three"]);
}

/// Everything that the user has arranged is the same after the application was started again.
#[test]
fn layouts_persist() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        editor(&seen, ui, false);
        seen.window(ui, "One", [300.0, 100.0]);
        seen.window(ui, "Two", [550.0, 100.0]);
        seen.window(ui, "Three", [300.0, 300.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    // A floating group with tabs and a split, and one of the windows to the right of all others.
    let one = seen.rect("One");
    drag(&mut ui, title(seen.rect("Two")), title(one), &build);
    drag(
        &mut ui,
        title(seen.rect("Three")),
        drop_box(one, Some(Dir::Down)),
        &build,
    );
    let files = seen.rect("Files");
    drag(&mut ui, first_tab(files), vec2(790.0, 300.0), &build);
    let log = seen.rect("Log");
    ui.click(first_tab(log) + vec2(50.0, 0.0), build);
    let line = vec2(files.max.x + 100.0, log.min.y - 1.0);
    drag(&mut ui, line, line - vec2(0.0, 40.0), &build);

    let place = |seen: &Seen| {
        let windows = seen.windows.borrow();
        let places = windows.iter().map(|(name, shown)| (*name, shown.rect));
        places.collect::<Vec<_>>()
    };
    let before = place(&seen);
    assert_eq!(before.len(), 5, "{before:?}");
    let settings = ui.ctx.save_settings();

    let mut again = harness();
    again.ctx.load_settings(&settings);
    assert_eq!(again.ctx.save_settings(), settings);
    again.settle(build);
    assert_eq!(place(&seen), before);
    assert_eq!(again.ctx.save_settings(), settings);

    // It can also be loaded while the application is running.
    let mut other = harness();
    other.settle(build);
    assert_ne!(place(&seen), before);
    other.ctx.load_settings(&settings);
    other.settle(build);
    assert_eq!(place(&seen), before);
}

#[test]
fn moving_a_window_is_a_reason_to_save() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| three(&seen, ui);
    let mut ui = harness();
    ui.settle(build);
    let one = seen.rect("One");
    let saves = |ui: &mut Harness| {
        ui.sleep(10.0);
        ui.frame(build).save_settings
    };
    assert!(!saves(&mut ui));
    drag(&mut ui, title(seen.rect("Two")), title(one), &build);
    assert!(saves(&mut ui));
    // The window around the group is not in the settings, but what is in it is.
    drag(
        &mut ui,
        title(one) + vec2(40.0, 0.0),
        title(one) + vec2(90.0, 30.0),
        &build,
    );
    assert!(saves(&mut ui));
    assert!(!saves(&mut ui));
}

#[test]
fn a_dock_space_in_a_window() {
    let seen = Seen::default();
    let (collapsed, place) = (Cell::new(false), Cell::new(None));
    let build = |ui: &mut Ui| {
        seen.start();
        ui.window("Around")
            .default_pos([50.0, 50.0])
            .default_size([400.0, 300.0])
            .collapsed_when(Cond::Always, collapsed.get())
            .show(|ui| {
                ui.text("Above");
                place.set(Some(ui.dock_space("space").show()));
            });
        let id = place.get();
        seen.window_with(ui, "Inside", |window| match id {
            Some(id) => window.default_dock(id),
            None => window,
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let inside = seen.get("Inside");
    assert!(inside.docked);
    assert_eq!(inside.place, place.get());
    let around = Rect::from_min_size([50.0, 50.0], [400.0, 300.0]);
    assert!(around.contains_rect(inside.rect), "{inside:?}");

    // It goes away with the window, and comes back.
    collapsed.set(true);
    ui.settle(build);
    assert!(!seen.is_visible("Inside"));
    ui.sleep(1.0);
    ui.settle(build);
    collapsed.set(false);
    ui.settle(build);
    assert_eq!(seen.get("Inside").rect, inside.rect);
    assert!(seen.get("Inside").docked);

    // It moves along.
    drag(&mut ui, vec2(300.0, 60.0), vec2(330.0, 100.0), &build);
    assert_eq!(seen.rect("Inside"), inside.rect.translate([30.0, 40.0]));
}

#[test]
fn a_dock_space_in_a_tab_can_be_kept() {
    let seen = Seen::default();
    let (tab, keeps) = (Cell::new(0), Cell::new(true));
    let build = |ui: &mut Ui| {
        seen.start();
        let id = Id::new("a space");
        ui.window("Around")
            .default_pos([50.0, 50.0])
            .default_size([400.0, 300.0])
            .show(|ui| {
                ui.tab_bar("tabs").show(|ui| {
                    let shown = ui
                        .tab("Space")
                        .select(tab.get() == 0)
                        .show(|ui| ui.dock_space("space").id(id).show());
                    if shown.is_none() && keeps.get() {
                        ui.dock_space("space").id(id).keep();
                    }
                    ui.tab("Other")
                        .select(tab.get() == 1)
                        .show(|ui| ui.text("Text"));
                });
            });
        seen.window_with(ui, "Inside", |window| window.default_dock(id));
    };
    let mut ui = harness();
    ui.settle(build);
    let inside = seen.get("Inside");
    assert!(inside.docked);
    tab.set(1);
    ui.settle(build);
    assert!(!seen.is_visible("Inside"));
    tab.set(0);
    ui.settle(build);
    assert_eq!(seen.get("Inside").rect, inside.rect);

    // Otherwise it would never be seen again.
    keeps.set(false);
    tab.set(1);
    ui.settle(build);
    assert!(!seen.get("Inside").docked);
}

#[test]
fn the_mouse_goes_through_an_empty_center() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        ui.main_dock_space()
            .pass_through_center()
            .default_layout(|dock| {
                let left = dock.split(Dir::Left, 0.25);
                dock.add(left, "Files");
            })
            .show();
        seen.window(ui, "Files", [0.0, 0.0]);
        seen.window(ui, "Tool", [500.0, 100.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    let wants_mouse = |ui: &mut Harness, pos: Vec2| {
        ui.move_mouse(pos);
        ui.settle(build);
        ui.ctx.output().wants_mouse
    };
    assert!(wants_mouse(&mut ui, vec2(100.0, 300.0)));
    assert!(!wants_mouse(&mut ui, vec2(400.0, 500.0)));
    // The line next to it can still be moved.
    assert!(wants_mouse(
        &mut ui,
        vec2(seen.rect("Files").max.x + 2.0, 300.0)
    ));
    // There is nothing drawn, only what is behind.
    let image = ui.image([1, 2, 3, 255]);
    assert_eq!(image.get(400, 500), [1, 2, 3, 255]);
    assert_ne!(image.get(100, 300), [1, 2, 3, 255]);

    // A window can be dropped there all the same.
    let center = vec2(500.0, 300.0);
    drag(&mut ui, title(seen.rect("Tool")), center, &build);
    assert!(seen.get("Tool").docked);
    assert!(wants_mouse(&mut ui, vec2(400.0, 500.0)));
}

#[test]
fn some_windows_do_not_go_together() {
    let seen = Seen::default();
    let document = WindowClass::new("document").exclusive();
    let tool = WindowClass::new("tool");
    let build = |ui: &mut Ui| {
        seen.start();
        for (name, pos, class) in [
            ("Document", [20.0, 20.0], document),
            ("Other document", [250.0, 20.0], document),
            ("Tool", [500.0, 20.0], tool),
            ("Plain", [20.0, 250.0], WindowClass::default()),
        ] {
            seen.window_with(ui, name, |window| {
                window
                    .class(class)
                    .default_pos(pos)
                    .default_size([200.0, 150.0])
            });
        }
        seen.window_with(ui, "Not at all", |window| {
            window
                .dockable(false)
                .default_pos([250.0, 250.0])
                .default_size([200.0, 150.0])
        });
    };
    let docks = |what: &str, on: &str| {
        let mut ui = harness();
        ui.settle(build);
        drag(
            &mut ui,
            title(seen.rect(what)),
            title(seen.rect(on)),
            &build,
        );
        seen.get(what).docked
    };
    assert!(docks("Other document", "Document"));
    assert!(!docks("Tool", "Document"));
    assert!(!docks("Plain", "Document"));
    assert!(docks("Plain", "Tool"));
    assert!(docks("Tool", "Plain"));
    assert!(!docks("Not at all", "Plain"));
    assert!(!docks("Plain", "Not at all"));
}

#[test]
fn a_dock_space_can_limit_what_is_done_with_it() {
    let seen = Seen::default();
    let flags = Cell::new(DockFlags::empty());
    let build = |ui: &mut Ui| {
        seen.start();
        ui.main_dock_space()
            .flags(flags.get())
            .default_layout(layout)
            .show();
        for name in NAMES {
            seen.window(ui, name, [0.0, 0.0]);
        }
        seen.window(ui, "Tool", [550.0, 450.0]);
    };
    let try_with = |new: DockFlags, act: &dyn Fn(&mut Harness)| {
        flags.set(new);
        let mut ui = harness();
        ui.settle(build);
        act(&mut ui);
    };
    let to_center = |ui: &mut Harness| {
        let center = seen.rect("Editor");
        drag(ui, title(seen.rect("Tool")), drop_box(center, None), &build);
        seen.get("Tool").docked
    };
    let to_side = |ui: &mut Harness| {
        let center = seen.rect("Editor");
        drag(
            ui,
            title(seen.rect("Tool")),
            drop_box(center, Some(Dir::Left)),
            &build,
        );
        seen.get("Tool").docked
    };
    try_with(DockFlags::empty(), &|ui| assert!(to_center(ui)));
    try_with(DockFlags::NO_DOCKING_OVER_CENTER, &|ui| {
        assert!(!to_center(ui))
    });
    try_with(DockFlags::NO_DOCKING_OVER_CENTER, &|ui| {
        assert!(to_side(ui))
    });
    try_with(DockFlags::NO_SPLIT, &|ui| assert!(!to_side(ui)));
    try_with(DockFlags::NO_SPLIT, &|ui| assert!(to_center(ui)));
    try_with(DockFlags::NO_RESIZE, &|ui| {
        let files = seen.rect("Files");
        let line = vec2(files.max.x + 1.0, 300.0);
        drag(ui, line, line + vec2(60.0, 0.0), &build);
        assert_eq!(seen.rect("Files"), files);
    });
    try_with(DockFlags::NO_UNDOCKING, &|ui| {
        let log = seen.rect("Log");
        drag(ui, first_tab(log), vec2(500.0, 200.0), &build);
        drag(
            ui,
            vec2(log.max.x - 60.0, log.min.y + 10.0),
            vec2(500.0, 200.0),
            &build,
        );
        assert_eq!(seen.rect("Log"), log);
    });
    try_with(DockFlags::NO_TAB_BAR, &|_| {
        assert_eq!(seen.names(), ["Editor", "Files", "Log", "Tool"]);
    });
}

#[test]
fn tabs_can_hide_while_there_is_only_one() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        ui.main_dock_space()
            .flags(DockFlags::AUTO_HIDE_TAB_BAR)
            .default_layout(layout)
            .show();
        for name in NAMES {
            seen.window(ui, name, [0.0, 0.0]);
        }
    };
    let content = Cell::new(Vec2::ZERO);
    let build = |ui: &mut Ui| {
        build(ui);
        ui.window("Files")
            .show(|ui| content.set(ui.cursor_start_pos()));
    };
    let mut ui = harness();
    ui.settle(build);
    let hidden = content.get().y;
    assert!(hidden < BAR, "{hidden}");
    // The triangle in the corner.
    ui.click([3.0, 3.0], build);
    assert!(
        (content.get().y - hidden - BAR).abs() < 2.0,
        "{}",
        content.get().y
    );
    // The menu hides them again.
    ui.click([13.0, 11.0], build);
    ui.click([40.0, 40.0], build);
    assert_eq!(content.get().y, hidden);
    // It is remembered.
    let settings = ui.ctx.save_settings();
    let mut again = harness();
    again.ctx.load_settings(&settings);
    again.settle(build);
    assert_eq!(again.ctx.save_settings(), settings);
}

#[test]
fn the_application_docks_and_undocks() {
    let seen = Seen::default();
    let dock = Cell::new(None);
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window(ui, "One", [20.0, 20.0]);
        let place = Id::new("anywhere");
        seen.window_with(ui, "Two", |window| match dock.get() {
            Some(true) => window.dock(place),
            Some(false) => window.dock_when(Cond::Always, None),
            None => window,
        });
        seen.window_with(ui, "Three", |window| match dock.get() {
            Some(true) => window.dock(place),
            _ => window,
        });
        // An application that moves a window does not want it to be docked.
        seen.window_with(ui, "Four", |window| {
            window.pos([500.0, 400.0]).size([100.0, 80.0]).dock(place)
        });
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(NAMES.iter().all(|name| !seen.is_visible(name)));
    assert!(!seen.get("Two").docked);
    dock.set(Some(true));
    ui.settle(build);
    assert_eq!(seen.names(), ["Four", "One", "Two"]);
    dock.set(Some(false));
    ui.settle(build);
    assert_eq!(seen.names(), ["Four", "One", "Three", "Two"]);
    assert!(!seen.get("Two").docked && !seen.get("Three").docked);
    assert_eq!(seen.rect("Four").min, vec2(500.0, 400.0));
}

#[test]
fn the_keyboard_goes_through_docked_windows() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| editor(&seen, ui, false);
    let mut ui = harness();
    ui.settle(build);
    let focused = |seen: &Seen| {
        let windows = seen.windows.borrow();
        let mut focused = windows.iter().filter(|(_, shown)| shown.focused);
        focused.next().map(|(name, _)| *name)
    };
    ui.click(seen.rect("Files").center(), build);
    ui.click(seen.rect("Editor").center(), build);
    assert_eq!(focused(&seen), Some("Editor"));
    ui.key(Modifiers::CTRL + Key::Tab);
    ui.settle(build);
    assert_eq!(focused(&seen), Some("Files"));

    // While Ctrl is held, the window that would be chosen can already be seen.
    ui.click(seen.rect("Log").center(), build);
    ui.click(first_tab(seen.rect("Log")) + vec2(50.0, 0.0), build);
    assert_eq!(focused(&seen), Some("Console"));
    ui.hold(Modifiers::CTRL);
    ui.press_key(Key::Tab, true);
    ui.press_key(Key::Tab, false);
    for _ in 0..30 {
        ui.frame(build);
    }
    assert!(seen.is_visible("Log") && !seen.is_visible("Console"));
    ui.hold(Modifiers::empty());
    ui.settle(build);
    assert_eq!(focused(&seen), Some("Log"));

    // Alt goes to the tabs, the arrow keys from there to the next one.
    ui.press_key(Key::LeftAlt, true);
    ui.press_key(Key::LeftAlt, false);
    ui.settle(build);
    assert_eq!(focused(&seen), None);
    ui.key(Key::RightArrow);
    ui.key(Key::Space);
    ui.settle(build);
    assert!(seen.is_visible("Console"), "{:?}", seen.names());
    assert_eq!(focused(&seen), Some("Console"));
}

#[test]
fn a_shortcut_of_the_window_around_works_in_docked_ones() {
    let (count, is_focused) = (Cell::new(0), Cell::new((false, false)));
    let build = |ui: &mut Ui| {
        let place = ui.window("Around").default_size([400.0, 300.0]).show(|ui| {
            if ui.shortcut(Modifiers::CTRL + Key::S) {
                count.set(count.get() + 1);
            }
            let children = FocusedFlags::CHILD_WINDOWS;
            is_focused.set((
                ui.window_focused(children),
                ui.window_focused(children | FocusedFlags::DOCK_HIERARCHY),
            ));
            ui.dock_space("space").show()
        });
        if let Some(place) = place {
            ui.window("Inside")
                .default_dock(place)
                .show(|ui| ui.button("Button"));
        }
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(is_focused.get(), (false, true));
    ui.key(Modifiers::CTRL + Key::S);
    ui.settle(build);
    assert_eq!(count.get(), 1);
}

#[test]
fn a_dock_space_after_its_windows_has_none() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        seen.start();
        seen.window_with(ui, "Early", |window| window.default_dock(Id::new("late")));
        ui.main_dock_space().id(Id::new("late")).show();
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(!seen.get("Early").docked);
}

#[test]
fn docking_can_be_turned_off() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| editor(&seen, ui, false);
    let mut ui = harness();
    ui.settle(build);
    ui.ctx.config_mut().docking = false;
    ui.settle(build);
    assert_eq!(seen.names().len(), 4);
    assert!(NAMES.iter().all(|name| !seen.get(name).docked));
    drag(
        &mut ui,
        title(seen.rect("Editor")),
        vec2(400.0, 300.0),
        &build,
    );
    assert!(!seen.get("Editor").docked);

    // No splits means that everything goes into the same place.
    let mut ui = harness();
    ui.settle(build);
    ui.ctx.config_mut().docking_splits = false;
    ui.settle(build);
    assert_eq!(seen.names().len(), 1);
    let name = seen.names()[0];
    assert_eq!(
        seen.rect(name),
        Rect::from_min_size([0.0, 0.0], [800.0, 600.0])
    );
}

#[test]
fn every_window_can_have_a_tab() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| three(&seen, ui);
    let mut ui = harness();
    ui.ctx.config_mut().docking_always_tab_bar = true;
    ui.settle(build);
    assert_eq!(seen.names().len(), 3);
    let one = seen.get("One");
    assert_eq!(one.rect, Rect::from_min_size([20.0, 20.0], [200.0, 150.0]));
    assert!(one.docked);
    // It is moved by its tab.
    let from = first_tab(one.rect);
    drag(&mut ui, from, from + vec2(100.0, 50.0), &build);
    assert_eq!(seen.rect("One").min, vec2(120.0, 70.0));
}

#[test]
fn a_second_dock_space_like_the_first() {
    let seen = Seen::default();
    let ids = Cell::new(None);
    let copies = Cell::new(false);
    let build = |ui: &mut Ui| {
        seen.start();
        if copies.take()
            && let Some((from, to)) = ids.get()
        {
            ui.copy_dock_space(from, to, &[("A", "C"), ("B", "D")]);
        }
        let mut space = |name: &str, pos: [f32; 2]| {
            let window = ui.window(name).default_pos(pos);
            window
                .default_size([380.0, 300.0])
                .dockable(false)
                .show(|ui| {
                    ui.dock_space("space")
                        .default_layout(|dock| {
                            if name == "First" {
                                let left = dock.split(Dir::Left, 0.3);
                                dock.add(left, "A");
                                dock.add(dock.center(), "B");
                            }
                        })
                        .show()
                })
        };
        let first = space("First", [0.0, 0.0]);
        let second = space("Second", [400.0, 0.0]);
        ids.set(first.zip(second));
        for name in ["A", "B", "C", "D"] {
            seen.window(ui, name, [100.0, 400.0]);
        }
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(!seen.get("C").docked);
    copies.set(true);
    ui.settle(build);
    for (old, new) in [("A", "C"), ("B", "D")] {
        assert_eq!(seen.rect(new), seen.rect(old).translate([400.0, 0.0]));
    }
}

#[test]
fn an_application_can_add_to_the_tabs() {
    let seen = Seen::default();
    let count = Cell::new(1);
    let button = Cell::new(Rect::default());
    let build = |ui: &mut Ui| {
        seen.start();
        let place = ui.main_dock_space().show();
        for name in ["1", "2", "3"].into_iter().take(count.get()) {
            seen.window_with(ui, name, |window| window.default_dock(place));
        }
        ui.dock_tab_bar(place, |ui| {
            if ui.tab_button_with("+", TabFlags::TRAILING) {
                count.set(count.get() + 1);
            }
            button.set(ui.item().rect());
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(button.get().center(), build);
    assert_eq!(count.get(), 2);
    assert_eq!(seen.names(), ["2"]);
    ui.click(button.get().center(), build);
    assert_eq!(seen.names(), ["3"]);
}

#[test]
fn unsaved_documents_ask_before_they_go() {
    let open = Cell::new(true);
    let asked = Cell::new(0);
    let build = |ui: &mut Ui| {
        let place = ui.main_dock_space().show();
        let mut is_open = true;
        if open.get() {
            ui.window("Document")
                .default_dock(place)
                .open(&mut is_open)
                .flags(WindowFlags::UNSAVED_DOCUMENT)
                .show(|ui| ui.text("Text"));
        }
        if !is_open {
            asked.set(asked.get() + 1);
        }
        ui.window("Other")
            .default_dock(place)
            .show(|ui| ui.text("Text"));
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse([60.0, 11.0]);
    ui.settle(build);
    ui.press(MouseButton::Middle);
    ui.release(MouseButton::Middle);
    ui.settle(build);
    assert_eq!(asked.get(), 1);
}

/// The tab stands for the title bar, for what the application asks about that.
#[test]
fn a_tab_can_have_a_context_menu() {
    let chosen = Cell::new(None);
    let entry = Cell::new(None);
    let build = |ui: &mut Ui| {
        let place = ui.main_dock_space().show();
        entry.set(None);
        for name in ["One", "Two", "Floating"] {
            let mut window = ui.window(name).default_pos([300.0, 300.0]);
            if name != "Floating" {
                window = window.default_dock(place);
            }
            window.show(|ui| {
                ui.item_context_menu(|ui| {
                    if ui.menu_item("Choose") {
                        chosen.set(Some(name));
                    }
                    entry.set(Some(ui.item().rect().center()));
                });
                ui.text("Text");
            });
        }
    };
    let mut ui = harness();
    ui.settle(build);
    for (pos, name) in [([40.0, 11.0], "One"), ([340.0, 311.0], "Floating")] {
        ui.move_mouse(pos);
        ui.settle(build);
        ui.press(MouseButton::Right);
        ui.settle(build);
        ui.release(MouseButton::Right);
        ui.settle(build);
        ui.click(entry.get().expect(name), build);
        assert_eq!(chosen.take(), Some(name));
    }
}

#[test]
fn the_application_chooses_the_window_in_front() {
    let seen = Seen::default();
    let wanted = Cell::new(None);
    let build = |ui: &mut Ui| {
        seen.start();
        let place = ui.main_dock_space().show();
        for name in ["One", "Two", "Three"] {
            seen.window_with(ui, name, |window| {
                let window = window.default_dock(place);
                if wanted.get() == Some(name) {
                    window.focus()
                } else {
                    window
                }
            });
        }
        wanted.set(None);
    };
    let mut ui = harness();
    ui.settle(build);
    for name in ["One", "Three", "Two"] {
        wanted.set(Some(name));
        ui.settle(build);
        assert_eq!(seen.names(), [name]);
        assert!(seen.get(name).focused);
    }
}

#[test]
fn what_the_application_docks_stays_there() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        ui.main_menu_bar(|ui| ui.menu("File").show(|_| ()));
        seen.start();
        let place = ui.main_dock_space().show();
        seen.window_with(ui, "One", |window| window.dock(place));
        seen.window(ui, "Two", [300.0, 200.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    let one = seen.rect("One");
    // It leaves space for the menu bar.
    assert_eq!(one, Rect::new([0.0, BAR], [800.0, 600.0]));
    drag(&mut ui, first_tab(one), vec2(400.0, 300.0), &build);
    drag(&mut ui, title(one), vec2(400.0, 300.0), &build);
    drag(
        &mut ui,
        one.min + vec2(13.0, 11.0),
        vec2(400.0, 300.0),
        &build,
    );
    assert_eq!(seen.rect("One"), one);
    // Nothing can be docked with a menu bar.
    drag(&mut ui, title(seen.rect("Two")), vec2(400.0, 8.0), &build);
    assert!(!seen.get("Two").docked);
}

#[test]
fn docked_windows_sleep() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| editor(&seen, ui, false);
    let mut ui = harness();
    ui.settle(build);
    ui.sleep(60.0);
    ui.settle(build);
    assert_eq!(ui.ctx.output().repaint, Repaint::Idle);
}

/// Somebody may have edited the file, or it comes from another version.
#[test]
fn broken_settings_do_no_harm() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| {
        editor(&seen, ui, false);
        seen.window(ui, "One", [300.0, 100.0]);
        seen.window(ui, "Two", [550.0, 100.0]);
    };
    let mut ui = harness();
    ui.settle(build);
    let one = seen.rect("One");
    drag(
        &mut ui,
        title(seen.rect("Two")),
        drop_box(one, Some(Dir::Left)),
        &build,
    );
    let good = ui.ctx.save_settings();
    let lines: Vec<&str> = good.lines().collect();

    let mut state = 0x1234_5678_u32;
    let mut random = |below: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % below
    };
    for _ in 0..300 {
        let mut bad = lines.clone();
        let mut words = Vec::new();
        for _ in 0..=random(4) {
            let at = random(bad.len());
            match random(4) {
                0 => {
                    bad.remove(at);
                }
                1 => bad.insert(at, lines[random(lines.len())]),
                2 => {
                    let other = random(bad.len());
                    bad.swap(at, other);
                }
                _ => words.push(random(200)),
            }
        }
        let text = bad.join("\n");
        let mut parts: Vec<&str> = text.split(' ').collect();
        for word in words {
            if word < parts.len() {
                parts.remove(word);
            }
        }
        let text = parts.join(" ");
        let mut ui = harness();
        ui.ctx.load_settings(&text);
        ui.settle(build);
        let saved = ui.ctx.save_settings();
        let mut again = harness();
        again.ctx.load_settings(&saved);
        assert_eq!(again.ctx.save_settings(), saved, "{text}");
    }
}

/// Everything that is around the docked windows is drawn below them, in the right order.
#[test]
fn a_docked_window_takes_few_draw_calls() {
    let seen = Seen::default();
    let build = |ui: &mut Ui| editor(&seen, ui, false);
    let mut ui = harness();
    ui.settle(build);
    let calls: usize = ui
        .ctx
        .output()
        .draw_data
        .lists()
        .iter()
        .map(|list| list.commands.len())
        .sum();
    assert!(calls <= 9, "{calls}");
}

/// Docks, pulls out, closes, opens and resizes for a long time. Debug assertions would notice if
/// the nodes did not fit together any more.
fn dock_at_random(seed: u32) {
    const WINDOWS: [&str; 7] = ["Files", "Log", "Console", "Editor", "One", "Two", "Inside"];
    let seen = Seen::default();
    let open = [const { Cell::new(true) }; WINDOWS.len()];
    let has_space = Cell::new(true);
    let is_collapsed = Cell::new(false);
    let build = |ui: &mut Ui| {
        seen.start();
        if has_space.get() {
            ui.main_dock_space().default_layout(layout).show();
        }
        let place = ui
            .window("Around")
            .default_pos([450.0, 350.0])
            .default_size([300.0, 220.0])
            .collapsed_when(Cond::Always, is_collapsed.get())
            .show(|ui| ui.dock_space("space").show());
        for (i, name) in WINDOWS.into_iter().enumerate() {
            let mut is_open = open[i].get();
            let mut window = ui
                .window(name)
                .default_pos([100.0 + i as f32 * 60.0, 60.0 + i as f32 * 40.0])
                .default_size([180.0, 130.0])
                .open(&mut is_open);
            if let Some(place) = place.filter(|_| name == "Inside") {
                window = window.default_dock(place);
            }
            let shown = window.show(Shown::of);
            if let Some(shown) = shown {
                seen.windows.borrow_mut().insert(name, shown);
            }
            open[i].set(is_open);
        }
    };
    let mut ui = harness();
    ui.settle(build);
    let mut state = 0x9e37_79b9 ^ seed;
    let mut random = move |below: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % below
    };
    for step in 0..60 {
        let shown: Vec<Rect> = seen
            .windows
            .borrow()
            .values()
            .map(|shown| shown.rect)
            .collect();
        let pick = |random: &mut dyn FnMut(usize) -> usize| {
            let count = shown.len().max(1);
            shown
                .get(random(count))
                .copied()
                .unwrap_or(Rect::from_min_size([0.0, 0.0], [800.0, 600.0]))
        };
        match random(12) {
            0..=5 => {
                let (from, to) = (pick(&mut random), pick(&mut random));
                let from = match random(4) {
                    0 | 1 => first_tab(from),
                    2 => title(from),
                    _ => from.min + vec2(13.0, 11.0),
                };
                let to = match random(8) {
                    0 => title(to),
                    1 => drop_box(to, None),
                    2 => drop_box(to, Some(Dir::Left)),
                    3 => drop_box(to, Some(Dir::Right)),
                    4 => drop_box(to, Some(Dir::Up)),
                    5 => drop_box(to, Some(Dir::Down)),
                    6 => [vec2(5.0, 300.0), vec2(795.0, 300.0), vec2(400.0, 595.0)][random(3)],
                    _ => vec2(random(800) as f32, random(600) as f32),
                };
                drag(&mut ui, from, to, &build);
            }
            6 => {
                // An edge, or the line between two.
                let rect = pick(&mut random);
                let from = vec2(rect.max.x + 1.0, rect.center().y);
                drag(
                    &mut ui,
                    from,
                    from + vec2(random(200) as f32 - 100.0, 0.0),
                    &build,
                );
            }
            7 => {
                let rect = pick(&mut random);
                ui.click(vec2(rect.max.x - 13.0, rect.min.y + 11.0), build);
            }
            8 | 9 => {
                let window = &open[random(WINDOWS.len())];
                window.set(true);
            }
            10 => match random(4) {
                0 => has_space.set(!has_space.get()),
                1 => is_collapsed.set(!is_collapsed.get()),
                2 => {
                    let settings = ui.ctx.save_settings();
                    ui.ctx.load_settings(&settings);
                }
                _ => {
                    let rect = pick(&mut random);
                    ui.click(rect.min + vec2(13.0, 11.0), build);
                }
            },
            _ => {
                ui.hold(Modifiers::CTRL);
                ui.press_key(Key::Tab, true);
                ui.press_key(Key::Tab, false);
                ui.settle(build);
                ui.hold(Modifiers::empty());
            }
        }
        ui.settle(build);
        // No window gets lost: those that cannot be seen are behind others, or in the window that
        // is collapsed.
        let settings = ui.ctx.save_settings();
        let mut again = harness();
        again.ctx.load_settings(&settings);
        assert_eq!(
            again.ctx.save_settings(),
            settings,
            "seed {seed}, step {step}"
        );
    }
    // A new start looks the same as before.
    is_collapsed.set(false);
    ui.settle(build);
    let place = |seen: &Seen| {
        let windows = seen.windows.borrow();
        let places = windows.iter().map(|(name, shown)| (*name, shown.rect));
        places.collect::<BTreeMap<_, _>>()
    };
    let before = place(&seen);
    let settings = ui.ctx.save_settings();
    let mut again = harness();
    again.ctx.load_settings(&settings);
    again.settle(build);
    assert_eq!(place(&seen), before, "seed {seed}\n{settings}");
}

#[test]
fn survives_random_docking() {
    for seed in 0..24 {
        dock_at_random(seed);
    }
}
