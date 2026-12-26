//! Which parts of a picture count as changed, and what is left out because nobody can see it.

use std::cell::{Cell, RefCell};

use ur_gui::draw::{Changes, DrawData, Shadow};
use ur_gui::input::{Key, MouseButton};
use ur_gui::math::{Color, Rect, Vec2};
use ur_gui::texture::TextureId;
use ur_gui::{Drag, Slider, Ui, WindowFlags};
use ur_gui_test::Harness;

fn harness() -> Harness {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    ui.ctx.config_mut().track_changes = true;
    ui
}

fn changes(ui: &Harness) -> &Changes {
    ui.ctx.output().draw_data.changes()
}

/// The part of the picture that has to be drawn.
fn drawn(changes: &Changes) -> f32 {
    changes.areas().iter().map(Rect::area).sum::<f32>() / (800.0 * 600.0)
}

#[test]
fn nothing_is_known_unless_asked_for() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    ui.settle(|ui| ui.text("Text"));
    assert!(changes(&ui).is_everything() && !ui.ctx.output().is_unchanged);
}

#[test]
fn only_what_is_different_has_changed() {
    let (button, text) = (Cell::new(Rect::NOTHING), Cell::new("One"));
    let build = |ui: &mut Ui| {
        ui.window("w").size([400.0, 400.0]).show(|ui| {
            for i in 0..5 {
                ui.text_fmt(format_args!("Line {i}"));
            }
            ui.button("Button");
            button.set(ui.item().rect());
            ui.text(text.get());
            ui.text("Below");
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.frame(build);
    assert!(changes(&ui).is_nothing() && ui.ctx.output().is_unchanged);

    // The mouse moves where there is nothing.
    ui.move_mouse([700.0, 500.0]);
    ui.frame(build);
    assert!(ui.ctx.output().is_unchanged);

    ui.move_mouse(button.get().center());
    ui.frame(build);
    let [area] = changes(&ui).areas() else {
        panic!("{:?}", changes(&ui));
    };
    assert_eq!(*area, button.get());
    assert!(!ui.ctx.output().is_unchanged);
    ui.settle(build);

    // Other glyphs, and another number of them. Once they are known, only their place is drawn.
    for next in ["Two!", "One", "Two!"] {
        text.set(next);
        ui.frame(build);
    }
    let changes = changes(&ui);
    assert!(
        !changes.is_nothing() && drawn(changes) < 0.01,
        "{changes:?}"
    );
}

#[test]
fn changes_far_apart_are_separate_areas() {
    let on = Cell::new(false);
    let build = |ui: &mut Ui| {
        for (name, x) in [("left", 10.0), ("right", 600.0)] {
            ui.window(name).pos([x, 10.0]).show(|ui| {
                ui.progress_bar(if on.get() { 0.8 } else { 0.2 });
            });
        }
    };
    let mut ui = harness();
    ui.settle(build);
    // The first time, there are new glyphs.
    for shown in [true, false, true] {
        on.set(shown);
        ui.frame(build);
    }
    assert_eq!(changes(&ui).areas().len(), 2, "{:?}", changes(&ui));
}

#[test]
fn windows_that_come_go_or_change_places_are_changes() {
    let shows_second = Cell::new(true);
    let build = |ui: &mut Ui| {
        let window = ui.window("first").pos([10.0, 10.0]);
        window.size([200.0, 150.0]).show(|_| {});
        if shows_second.get() {
            let window = ui.window("second").pos([100.0, 80.0]);
            window.size([200.0, 150.0]).show(|_| {});
        }
    };
    let covers = |ui: &Harness, rect: Rect| {
        let areas = changes(ui).areas();
        assert!(
            areas.iter().any(|area| area.contains_rect(rect)),
            "{areas:?}"
        );
        assert!(drawn(changes(ui)) < 0.4, "{areas:?}");
    };
    let first = Rect::from_min_size([10.0, 10.0], [200.0, 150.0]);
    let second = Rect::from_min_size([100.0, 80.0], [200.0, 150.0]);
    let mut ui = harness();
    ui.settle(build);
    shows_second.set(false);
    ui.frame(build);
    covers(&ui, second);
    ui.settle(build);
    shows_second.set(true);
    ui.frame(build);
    ui.frame(build);
    ui.settle(build);

    // To the front.
    ui.move_mouse([20.0, 100.0]);
    ui.settle(build);
    ui.press(MouseButton::Left);
    ui.frame(build);
    ui.release(MouseButton::Left);
    let mut all = *changes(&ui);
    ui.frame(build);
    all.add(changes(&ui));
    let both = first.intersect(second);
    assert!(
        all.areas().iter().any(|area| area.contains_rect(both)),
        "{all:?}"
    );
}

#[test]
fn everything_can_be_asked_for() {
    let build = |ui: &mut Ui| ui.text("Text");
    let mut ui = harness();
    ui.settle(build);
    ui.frame(build);
    assert!(ui.ctx.output().is_unchanged);
    ui.ctx.draw_everything();
    ui.frame(build);
    assert!(changes(&ui).is_everything());
    ui.frame(build);
    assert!(ui.ctx.output().is_unchanged);
    // Another size is another picture.
    ui.ctx.set_display([700.0, 600.0], 1.0);
    ui.frame(build);
    assert!(changes(&ui).is_everything());
}

#[test]
fn textures_of_the_application_change_unless_they_are_still() {
    let id = TextureId::User(1);
    let place = Rect::new([300.0, 200.0], [400.0, 260.0]);
    let build = |ui: &mut Ui| {
        ui.text("Text");
        ui.background_draw_list().image(id, place).draw();
    };
    let mut ui = harness();
    // There is no such texture, so only the data is looked at.
    for _ in 0..5 {
        ui.ctx.frame(build);
    }
    assert_eq!(changes(&ui).areas(), [place]);
    ui.ctx.set_texture_still(id, true);
    ui.ctx.frame(build);
    assert!(ui.ctx.output().is_unchanged);
    ui.ctx.set_texture_still(id, false);
    ui.ctx.frame(build);
    assert_eq!(changes(&ui).areas(), [place]);
}

#[test]
fn areas_are_joined_but_never_overlap() {
    // A simple generator, so that every run is the same.
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = move |below: u32| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        ((state >> 33) as u32 % below) as f32
    };
    for _ in 0..300 {
        let mut changes = Changes::NOTHING;
        let mut added = Vec::new();
        for _ in 0..12 {
            let min = Vec2::new(random(500), random(500));
            let area = Rect::from_min_size(min, [1.0 + random(60), 1.0 + random(60)]);
            changes.add_area(area);
            added.push(area);
            let areas = changes.areas();
            for area in &added {
                assert!(areas.iter().any(|other| other.contains_rect(*area)));
            }
            for (i, area) in areas.iter().enumerate() {
                assert!(
                    !areas[..i].iter().any(|other| other.overlaps(*area)),
                    "{areas:?}"
                );
            }
        }
    }
    let mut changes = Changes::NOTHING;
    changes.add_area(Rect::new([5.0, 5.0], [5.0, 50.0]));
    assert!(changes.is_nothing(), "an area without a size");
    changes.add(&Changes::EVERYTHING);
    assert!(changes.is_everything());
    assert!(DrawData::default().changes().is_nothing());
}

/// Groups of numbers that are out of sight are not submitted, but take the same space, and the
/// keyboard gets there.
#[test]
fn numbers_out_of_sight_are_still_there() {
    let sizes = RefCell::new(Vec::new());
    let build = |ui: &mut Ui, height: f32| {
        let flags = WindowFlags::NO_SAVED_SETTINGS;
        let window = ui.window("w").flags(flags).pos([0.0, 0.0]);
        window.size([500.0, height]).show(|ui| {
            for i in 0..40 {
                ui.with_id(i, |ui| {
                    Drag::new("Drag", &mut [i as f32, 2.0, 3.0]).show(ui);
                    ui.same_line();
                    ui.text("next to it");
                    Slider::new("##none", &mut [0.1_f32, 0.2], 0.0..=1.0).show(ui);
                });
            }
            ui.group(|ui| ui.drag("Last", &mut [1, 2]));
            let end = ui.item().rect().max - ui.cursor_start_pos();
            sizes.borrow_mut().push((end, ui.max_scroll()));
        });
    };
    let mut ui = Harness::new([800.0, 3000.0], 1.0);
    ui.settle(|ui| build(ui, 2900.0));
    let all_seen = sizes.borrow_mut().pop().unwrap();
    assert_eq!(all_seen.1.y, 0.0);
    ui.settle(|ui| build(ui, 200.0));
    let few_seen = sizes.borrow_mut().pop().unwrap();
    assert_eq!(all_seen.0, few_seen.0);
    assert!(few_seen.1.y > 1000.0);

    // Tab goes from one to the next, and back from the first to the last.
    let scroll = Cell::new(0.0);
    let show = |ui: &mut Ui| {
        build(ui, 200.0);
        ui.window("w").show(|ui| scroll.set(ui.scroll().y));
    };
    for _ in 0..40 {
        ui.key(Key::Tab);
        ui.settle(show);
    }
    assert!(scroll.get() > 200.0, "{}", scroll.get());
}

#[test]
fn more_shapes_than_can_be_kept_are_no_changes() {
    let build = |ui: &mut Ui| {
        for i in 0..200 {
            let at = Vec2::new((i % 20) as f32, (i / 20) as f32) * 35.0 + Vec2::splat(10.3);
            let size = Vec2::splat(14.0 + i as f32 * 0.05);
            let mut p = ui.background_draw_list();
            let shape = p.rect(Rect::from_min_size(at, size));
            shape.rounding(7.0).shadow(Shadow::new(Color::BLACK, 3.0));
        }
    };
    let mut ui = Harness::new([800.0, 600.0], 1.25);
    ui.ctx.config_mut().track_changes = true;
    ui.settle_for(5, build);
    for _ in 0..20 {
        ui.frame(build);
        assert!(ui.ctx.output().is_unchanged);
    }
}
