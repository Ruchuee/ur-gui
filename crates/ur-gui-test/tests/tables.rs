//! Tables, used with the mouse and the keyboard.

mod common;

use std::cell::{Cell, RefCell};

use common::{Places, keys, right_click};
use ur_gui::input::{Key, Modifiers, MouseButton};
use ur_gui::math::{Vec2, vec2};
use ur_gui::{
    Column, MultiSelectFlags, Repaint, Selectable, SelectableFlags, Selection, SortDirection,
    Table, TableFlags, TableSizing, TreeNode, TreeNodeFlags, Ui, WindowFlags,
};
use ur_gui_test::Harness;

/// Between the text of a column and the line on its left are the line itself and the padding.
const BEFORE: f32 = 5.0;
/// The height of a row with one line of text.
const ROW: f32 = 21.0;

fn window(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.window("Window")
        .pos([0.0, 0.0])
        .size([416.0, 300.0])
        .title_bar(false)
        .show(content);
}

/// Shows rows of text and notes where each cell is, as "column,row".
fn cells(ui: &mut Ui, places: &Places, rows: usize) {
    for row in 0..rows {
        for column in 0..ui.table_column_count() {
            ui.next_column();
            if ui.is_skipping() {
                continue;
            }
            let name = format!("{column},{row}");
            ui.text(&name);
            places.note(ui, &name);
        }
    }
}

type Options = for<'u, 'a> fn(Table<'u, 'a>) -> Table<'u, 'a>;

/// A window with a table in it.
struct Setup {
    places: Places,
    columns: RefCell<Vec<Column<'static>>>,
    options: Options,
    rows: usize,
}

impl Setup {
    fn new(columns: &[Column<'static>], options: Options) -> Self {
        Self {
            places: Places::default(),
            columns: RefCell::new(columns.to_vec()),
            options,
            rows: 3,
        }
    }

    /// Three columns with names.
    fn abc(options: Options) -> Self {
        Self::new(&["Aa", "Bb", "Cc"].map(Column::new), options)
    }

    fn show(&self, ui: &mut Ui) {
        self.places.forget();
        window(ui, |ui| {
            let columns = self.columns.borrow();
            (self.options)(ui.table("table", &*columns)).show(|ui| {
                cells(ui, &self.places, self.rows);
            });
            ui.text("after");
            self.places.note(ui, "after");
        });
    }

    fn harness() -> Harness {
        Harness::new([500.0, 400.0], 1.0)
    }

    fn start(&self) -> Harness {
        let mut ui = Self::harness();
        ui.settle(|ui| self.show(ui));
        ui
    }

    /// Where the text of a column starts.
    fn x(&self, column: usize) -> f32 {
        self.places.rect(&format!("{column},0")).min.x
    }

    fn all_x<const N: usize>(&self) -> [f32; N] {
        std::array::from_fn(|column| self.x(column))
    }

    fn is_shown(&self, column: usize) -> bool {
        self.places.has(&format!("{column},0"))
    }

    /// The header of a column, which is above the first row.
    fn header(&self, column: usize) -> Vec2 {
        let rect = self.places.rect(&format!("{column},0"));
        vec2(rect.min.x + 3.0, rect.min.y - ROW + 5.0)
    }

    /// Drags the line on the left of a column.
    fn drag_line(&self, ui: &mut Harness, column: usize, by: f32) {
        let from = vec2(self.x(column) - BEFORE, self.places.rect("0,1").center().y);
        ui.drag(from, from + vec2(by, 0.0), |ui| self.show(ui));
    }
}

#[test]
fn columns_share_the_width() {
    let setup = Setup::new(&[Column::default(); 4], |table| table);
    setup.start();
    // The padding is only between the columns.
    let x: [f32; 4] = setup.all_x();
    assert_eq!(x, [8.0, 110.0, 212.0, 314.0]);
    let (cell, next) = (setup.places.rect("0,0"), setup.places.rect("0,1"));
    assert_eq!(next.min.y - cell.min.y, ROW);
    assert!(setup.places.rect("after").min.y > setup.places.rect("3,2").max.y);
}

#[test]
fn columns_have_the_width_they_ask_for() {
    let columns = [
        Column::new("Aa").fixed(100.0),
        Column::new("A long name").fit(),
        Column::new("Cc").stretch(1.0),
        Column::new("Dd").stretch(3.0),
    ];
    let widths = RefCell::new(Vec::new());
    let mut ui = Setup::harness();
    ui.settle(|ui| {
        widths.borrow_mut().clear();
        window(ui, |ui| {
            ui.table("table", &columns).borders().headers().show(|ui| {
                for _ in 0..4 {
                    ui.next_column();
                    widths.borrow_mut().push(ui.available_size().x);
                }
            });
        });
    });
    let [fixed, fit, one, three] = widths.borrow()[..] else {
        panic!("{widths:?}");
    };
    assert_eq!(fixed, 100.0);
    assert!(fit > 60.0 && fit < 90.0, "{fit}");
    assert!((three - one * 3.0).abs() <= 2.0, "{one} {three}");
    // All of the space is used: 4 times the padding, and 5 lines.
    assert_eq!(fixed + fit + one + three + 4.0 * 8.0 + 5.0, 400.0);
}

#[test]
fn stretched_columns_share_what_one_loses() {
    let setup = Setup::abc(|table| table.borders().resizable().headers());
    let mut ui = setup.start();
    let before: [f32; 3] = setup.all_x();
    setup.drag_line(&mut ui, 1, 40.0);
    assert_eq!(setup.all_x(), [before[0], before[1] + 40.0, before[2]]);
    // It stays that way.
    ui.settle(|ui| setup.show(ui));
    assert_eq!(setup.x(1), before[1] + 40.0);
    // The other one cannot vanish.
    setup.drag_line(&mut ui, 1, 300.0);
    assert!(setup.x(1) < before[2] && setup.x(1) > before[2] - 30.0);
    assert_eq!(setup.x(2), before[2]);
}

#[test]
fn fixed_columns_move_when_one_is_resized() {
    let columns = ["Aa", "Bb", "Cc"].map(|name| Column::new(name).fixed(60.0));
    let setup = Setup::new(&columns, |table| table.borders().resizable().headers());
    let mut ui = setup.start();
    let before: [f32; 3] = setup.all_x();
    assert_eq!(before[1] - before[0], 60.0 + 9.0);
    setup.drag_line(&mut ui, 1, 25.0);
    assert_eq!(
        setup.all_x(),
        [before[0], before[1] + 25.0, before[2] + 25.0]
    );
    setup.drag_line(&mut ui, 2, -200.0);
    assert_eq!(setup.x(1), before[1] + 25.0);
    assert_eq!(setup.x(2) - setup.x(1), 4.0 + 9.0);
}

#[test]
fn a_double_click_fits_the_content() {
    let columns = ["Aa", "Bb", "Cc"].map(|name| Column::new(name).fixed(90.0));
    let setup = Setup::new(&columns, |table| table.borders().resizable().headers());
    let mut ui = setup.start();
    let line = vec2(setup.x(1) - BEFORE, setup.places.rect("0,1").center().y);
    common::press_twice(&mut ui, line, |ui| setup.show(ui));
    let text = setup.places.rect("0,0").width();
    let width = setup.x(1) - setup.x(0) - 9.0;
    assert!(width >= text && width < text + 6.0, "{width} {text}");
    assert_eq!(setup.x(2) - setup.x(1), 99.0);
}

#[test]
fn a_header_can_be_dragged_to_another_place() {
    let setup = Setup::abc(|table| table.borders().reorderable().headers());
    let mut ui = setup.start();
    let x: [f32; 3] = setup.all_x();
    ui.drag(setup.header(0), setup.header(2) + vec2(30.0, 0.0), |ui| {
        setup.show(ui);
    });
    assert_eq!(setup.all_x(), [x[2], x[0], x[1]]);
    ui.drag(setup.header(0), setup.header(2), |ui| setup.show(ui));
    assert_eq!(setup.all_x(), [x[1], x[0], x[2]]);

    // One that must not move is in the way.
    let mut columns = ["Aa", "Bb", "Cc"].map(Column::new);
    columns[1] = columns[1].reorderable(false);
    let setup = Setup::new(&columns, |table| table.borders().reorderable().headers());
    let mut ui = setup.start();
    ui.drag(setup.header(0), setup.header(2) + vec2(30.0, 0.0), |ui| {
        setup.show(ui);
    });
    assert_eq!(setup.all_x(), x);
}

#[test]
fn columns_can_be_hidden_in_the_menu() {
    let mut columns = ["Aa", "Bb", "Cc"].map(Column::new).to_vec();
    columns.push(Column::new("Dd").hidden());
    let setup = Setup::new(&columns, |table| {
        table.borders().hideable().reorderable().headers()
    });
    let mut ui = setup.start();
    assert!(setup.is_shown(2) && !setup.is_shown(3));
    let build = |ui: &mut Ui| setup.show(ui);
    let popup = |ui: &mut Harness| ui.ctx.output().draw_data.lists().len();
    let closed = popup(&mut ui);
    right_click(&mut ui, setup.header(1), build);
    assert!(popup(&mut ui) > closed);

    // The entries are "Reset", a line, and the columns. The menu stays open.
    let menu = setup.header(1);
    let entry = |i: usize| menu + vec2(20.0, 8.0 + 10.0 + 9.0 + ROW * i as f32);
    let entry_at = |i: usize| entry(i + 1) + vec2(0.0, -2.0);
    ui.click(entry_at(1), build);
    assert!(setup.is_shown(0) && !setup.is_shown(1) && setup.is_shown(2));
    ui.click(entry_at(3), build);
    assert!(setup.is_shown(3));
    ui.click(entry_at(2), build);
    ui.click(entry_at(3), build);
    assert!(setup.is_shown(0) && !setup.is_shown(2) && !setup.is_shown(3));
    // The last one has to stay.
    ui.click(entry_at(0), build);
    assert!(setup.is_shown(0));
    keys(&mut ui, [Key::Escape], build);
    assert_eq!(popup(&mut ui), closed);
}

/// The column names in the order in which a table sorts by them.
fn sorted_by(ui: &mut Ui) -> Option<String> {
    let sort = ui.table_sort_changed()?.clone();
    let text = sort.columns().iter().map(|sort| {
        let direction = match sort.direction {
            SortDirection::Ascending => '+',
            SortDirection::Descending => '-',
        };
        format!("{direction}{}", ui.table_column_name(sort.column))
    });
    Some(text.collect())
}

#[test]
fn clicking_a_header_sorts() {
    let columns = [
        Column::new("Aa"),
        Column::new("Bb").default_sort(),
        Column::new("Cc").first_sort(SortDirection::Descending),
        Column::new("Dd").sortable(false),
    ];
    let (places, log) = (Places::default(), RefCell::new(Vec::new()));
    let flags = Cell::new(TableFlags::SORT_MULTI);
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            let table = ui.table("table", &columns).sortable().flags(flags.get());
            table.headers().show(|ui| {
                log.borrow_mut().extend(sorted_by(ui));
                cells(ui, &places, 1);
            });
        });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    let header = |i: usize| places.rect(&format!("{i},0")).min + vec2(3.0, -ROW + 5.0);
    let mut click = |i: usize, modifiers: Modifiers| {
        ui.hold(modifiers);
        ui.click(header(i), build);
        ui.hold(Modifiers::empty());
    };
    click(1, Modifiers::empty());
    click(1, Modifiers::empty());
    click(2, Modifiers::empty());
    click(3, Modifiers::empty());
    click(0, Modifiers::SHIFT);
    click(2, Modifiers::SHIFT);
    click(0, Modifiers::empty());
    assert_eq!(
        *log.borrow(),
        ["+Bb", "-Bb", "+Bb", "-Cc", "-Cc+Aa", "+Cc+Aa", "-Aa"]
    );
    // Without sorting by several columns, and with none being possible.
    log.borrow_mut().clear();
    flags.set(TableFlags::SORT_OPTIONAL);
    click(0, Modifiers::empty());
    click(0, Modifiers::SHIFT);
    click(2, Modifiers::SHIFT);
    assert_eq!(*log.borrow(), ["", "+Aa", "-Cc"]);
}

#[test]
fn the_header_stays_at_the_top() {
    let options: Options = |table| table.borders().scroll_y().size([0.0, 150.0]).headers();
    let mut setup = Setup::abc(options);
    setup.rows = 40;
    let mut ui = setup.start();
    let build = |ui: &mut Ui| setup.show(ui);
    let picture = |ui: &Harness| ui.image([0, 0, 0, 255]);
    let header_of = |image: &ur_gui_test::Image| {
        let pixels = (10..380).map(|x| image.get(x, 20));
        pixels.collect::<Vec<_>>()
    };
    let before = header_of(&picture(&ui));
    let first = setup.places.rect("0,0").min.y;
    ui.move_mouse([100.0, 100.0]);
    ui.wheel([0.0, -1.0]);
    ui.settle(build);
    let scrolled = first - setup.places.rect("0,0").min.y;
    assert!(scrolled > 50.0, "{scrolled}");
    assert_eq!(before, header_of(&picture(&ui)));
    // Rows below it cannot be used.
    let clip = Cell::new(0.0);
    ui.settle(|ui| {
        window(ui, |ui| {
            let table = (options)(ui.table("table", &["Aa", "Bb", "Cc"]));
            table.show(|ui| {
                cells(ui, &setup.places, setup.rows);
                clip.set(ui.clip_rect().min.y);
            });
        });
    });
    assert_eq!(clip.get(), first - 1.0);

    // Unless it is told not to.
    let mut setup = Setup::abc(|table| {
        let table = table.borders().scroll_y().size([0.0, 150.0]).headers();
        table.flags(TableFlags::NO_FREEZE_HEADERS)
    });
    setup.rows = 40;
    let mut ui = setup.start();
    ui.move_mouse([100.0, 100.0]);
    ui.wheel([0.0, -1.0]);
    ui.settle(|ui| setup.show(ui));
    assert_ne!(before, header_of(&picture(&ui)));
}

#[test]
fn the_first_columns_can_stay_as_well() {
    let columns = ["Aa", "Bb", "Cc", "Dd"].map(|name| Column::new(name).fixed(200.0));
    let mut setup = Setup::new(&columns, |table| {
        let table = table.borders().scroll_x().scroll_y().size([0.0, 150.0]);
        table.freeze_columns(1).freeze_rows(1).headers()
    });
    setup.rows = 30;
    let mut ui = setup.start();
    let build = |ui: &mut Ui| setup.show(ui);
    let before: [f32; 4] = setup.all_x();
    let (top, second) = (setup.places.rect("0,0"), setup.places.rect("0,1"));
    ui.move_mouse([300.0, 100.0]);
    ui.wheel([0.0, -1.0]);
    ui.settle(build);
    ui.wheel([-4.0, 0.0]);
    ui.settle(build);
    let after: [f32; 4] = setup.all_x();
    assert_eq!(after[0], before[0]);
    assert!(after[1] < before[1] - 50.0);
    assert_eq!(before[2] - after[2], before[1] - after[1]);
    // The first row is frozen, the others are not.
    assert_eq!(setup.places.rect("0,0").min.y, top.min.y);
    assert!(setup.places.rect("0,1").min.y < second.min.y - 50.0);
}

#[test]
fn a_long_table_only_has_the_rows_in_sight() {
    let (seen, places) = (RefCell::new(Vec::new()), Places::default());
    let stripes = RefCell::new(Vec::new());
    let build = |ui: &mut Ui| {
        seen.borrow_mut().clear();
        stripes.borrow_mut().clear();
        window(ui, |ui| {
            let table = ui.table("table", &["Aa"]).scroll_y().striped();
            table.size([0.0, 200.0]).headers().show(|ui| {
                let mut clipper = ui.clipper(1_000_000);
                while let Some(rows) = clipper.step(ui) {
                    for row in rows {
                        ui.next_column();
                        ui.text_fmt(format_args!("{row}"));
                        places.note(ui, &row.to_string());
                        seen.borrow_mut().push(row);
                        stripes.borrow_mut().extend(ui.row_index());
                    }
                }
            });
        });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    assert_eq!(seen.borrow()[0], 0);
    assert!(seen.borrow().len() < 15, "{seen:?}");
    let first = places.rect("0");

    ui.move_mouse([100.0, 100.0]);
    ui.wheel([0.0, -200.0]);
    ui.settle(build);
    {
        let seen = seen.borrow();
        // The first one is always there, to measure it.
        assert_eq!(seen[0], 0);
        assert!(seen[1] > 100 && seen.len() < 15, "{seen:?}");
        // Rows keep their number, which decides their color. The header is the first.
        let numbers: Vec<_> = seen.iter().map(|row| row + 1).collect();
        assert_eq!(*stripes.borrow(), numbers);
        // They are where they would be if all of them were there.
        let at = |row: usize| places.rect(&row.to_string()).min.y;
        let distance = (seen[2] - seen[1]) as f32;
        assert_eq!(at(seen[2]) - at(seen[1]), distance * ROW);
        let scrolled = at(0) - first.min.y;
        assert_eq!(at(seen[1]) - first.min.y, scrolled + seen[1] as f32 * ROW);
    }

    // Far down, where there are no fractions of pixels any more, it still comes to rest.
    for _ in 0..20 {
        ui.wheel([0.0, -777.0]);
        ui.settle(build);
        ui.wheel([0.0, 0.3]);
        ui.settle(build);
    }

    // To the very end.
    ui.wheel([0.0, -1_000_000.0]);
    ui.settle(build);
    let last = *seen.borrow().last().unwrap();
    assert_eq!(last, 999_999);
    let bottom = places.rect("999999").max.y;
    assert!(bottom <= 208.0 && bottom > 200.0, "{bottom}");
}

#[test]
fn frozen_rows_can_be_part_of_the_list() {
    let (seen, places) = (RefCell::new(Vec::new()), Places::default());
    let build = |ui: &mut Ui| {
        seen.borrow_mut().clear();
        window(ui, |ui| {
            let table = ui.table("table", 1).scroll_y().size([0.0, 200.0]);
            table.freeze_rows(2).show(|ui| {
                let mut clipper = ui.clipper(1000);
                while let Some(rows) = clipper.step(ui) {
                    for row in rows {
                        ui.next_column();
                        ui.text_fmt(format_args!("{row}"));
                        places.note(ui, &row.to_string());
                        seen.borrow_mut().push(row);
                    }
                }
            });
        });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    let (first, second) = (places.rect("0"), places.rect("1"));
    ui.move_mouse([100.0, 100.0]);
    ui.wheel([0.0, -20.0]);
    ui.settle(build);
    let seen = seen.borrow();
    assert_eq!(seen[..2], [0, 1]);
    assert!(seen[3] > 20 && seen.len() < 16, "{seen:?}");
    assert_eq!((places.rect("0"), places.rect("1")), (first, second));
    let (a, b) = (seen[4], seen[5]);
    let distance = places.rect(&b.to_string()).min.y - places.rect(&a.to_string()).min.y;
    assert_eq!(distance, ROW);
}

#[test]
fn what_the_user_has_changed_is_saved() {
    fn everything<'u, 'a>(table: Table<'u, 'a>) -> Table<'u, 'a> {
        let table = table.borders().resizable().reorderable().hideable();
        table.sortable().headers()
    }
    let columns = ["Aa", "Bb", "Cc", "Dd"].map(|name| Column::new(name).fixed(50.0));
    let setup = Setup::new(&columns, everything);
    let build = |ui: &mut Ui| setup.show(ui);
    let mut ui = setup.start();
    let untouched = ui.ctx.save_settings();
    assert!(!untouched.contains("Width"), "{untouched}");

    setup.drag_line(&mut ui, 1, 30.0);
    ui.drag(setup.header(0), setup.header(1) + vec2(20.0, 0.0), build);
    ui.click(setup.header(2), build);
    let x: [f32; 4] = setup.all_x();
    assert!(x[1] < x[0] && x[0] < x[2]);
    // The time to save them comes by itself.
    ui.sleep(10.0);
    assert!(ui.frame(build).save_settings);
    let text = ui.ctx.save_settings();
    assert!(text.contains("[Table]["), "{text}");

    let restart = |setup: &Setup, text: &str| {
        let mut ui = Setup::harness();
        ui.ctx.load_settings(text);
        ui.settle(|ui| setup.show(ui));
        ui
    };
    let mut ui = restart(&setup, &text);
    assert_eq!(setup.all_x(), x);
    let sorted = Cell::new(None);
    ui.settle(|ui| {
        window(ui, |ui| {
            everything(ui.table("table", &columns)).show(|ui| {
                sorted.set(ui.table_sort().map(|sort| sort.columns()[0].column));
                cells(ui, &setup.places, 1);
            });
        });
    });
    assert_eq!(sorted.get(), Some(2));
    // Nothing is lost if the table was not shown.
    let mut ui = Setup::harness();
    ui.ctx.load_settings(&text);
    ui.settle(|_| {});
    assert_eq!(ui.ctx.save_settings(), text);

    // Columns are recognized after others were added.
    let mut more = columns.to_vec();
    more.insert(0, Column::new("New").fixed(50.0));
    let setup = Setup::new(&more, everything);
    restart(&setup, &text);
    let after: [f32; 5] = setup.all_x();
    assert!(after[2] < after[1] && after[1] < after[3] && after[4] < after[0]);
    assert_eq!(after[3] - after[1], x[2] - x[0]);

    // With a larger font, everything is.
    let setup = Setup::new(&columns, everything);
    let mut ui = Setup::harness();
    ui.ctx.load_settings(&text);
    ui.ctx.style_mut().font_scale = 2.0;
    ui.settle(|ui| setup.show(ui));
    let widths = |x: [f32; 4]| (x[0] - x[1] - 9.0, x[2] - x[0] - 9.0);
    let ((a, b), (c, d)) = (widths(x), widths(setup.all_x()));
    assert_eq!((a * 2.0, b * 2.0), (c, d));
}

#[test]
fn columns_can_come_and_go() {
    let columns = ["Aa", "Bb", "Cc"].map(|name| Column::new(name).fixed(60.0));
    let setup = Setup::new(&columns, |table| table.borders().resizable().headers());
    let mut ui = setup.start();
    setup.drag_line(&mut ui, 1, 30.0);
    setup.drag_line(&mut ui, 2, -20.0);
    let widths = |setup: &Setup| (setup.x(1) - setup.x(0), setup.x(2) - setup.x(1));
    assert_eq!(widths(&setup), (99.0, 49.0));

    // The widths go with the names.
    setup
        .columns
        .borrow_mut()
        .insert(1, Column::new("New").fixed(60.0));
    ui.settle(|ui| setup.show(ui));
    let x: [f32; 4] = setup.all_x();
    assert_eq!([x[1] - x[0], x[2] - x[1], x[3] - x[2]], [99.0, 69.0, 49.0]);
    setup.columns.borrow_mut().remove(0);
    ui.settle(|ui| setup.show(ui));
    assert_eq!(widths(&setup), (69.0, 49.0));
    // One that is only called something else stays as it is.
    setup.columns.borrow_mut()[1].clone_from(&Column::new("Renamed").fixed(60.0));
    ui.settle(|ui| setup.show(ui));
    assert_eq!(widths(&setup), (69.0, 49.0));
}

#[test]
fn a_window_fits_its_table() {
    let (places, width, full) = (Places::default(), Cell::new(0.0), Cell::new(false));
    let build = |ui: &mut Ui| {
        ui.window("Fits")
            .pos([0.0, 0.0])
            .flags(WindowFlags::ALWAYS_AUTO_RESIZE)
            .show(|ui| {
                ui.table("table", 3).borders().show(|ui| {
                    for _ in 0..3 {
                        ui.next_column();
                        let long = "Some longer text than before";
                        ui.text(if full.get() { long } else { "Text" });
                        places.note(ui, "last");
                    }
                });
                width.set(ui.window_rect().max.x);
            });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    let right = places.rect("last").max.x;
    // The padding of the cell, a line, and the padding of the window.
    assert_eq!(width.get(), right.ceil() + 4.0 + 1.0 + 8.0);
    full.set(true);
    ui.settle(build);
    assert!(places.rect("last").max.x > right + 200.0);
    full.set(false);
    ui.settle(build);
    assert_eq!(places.rect("last").max.x, right);
    assert_eq!(width.get(), right.ceil() + 13.0);
}

#[test]
fn tables_can_be_next_to_each_other() {
    let places = Places::default();
    let mut ui = Setup::harness();
    ui.settle(|ui| {
        window(ui, |ui| {
            for name in ["left", "right"] {
                ui.table(name, 2)
                    .borders()
                    .sizing(TableSizing::FixedFit)
                    .flags(TableFlags::FIT_WIDTH)
                    .show(|ui| {
                        cells(ui, &places, 2);
                    });
                places.note(ui, name);
                ui.same_line();
            }
            ui.text("end");
            places.note(ui, "end");
        });
    });
    let (left, right) = (places.rect("left"), places.rect("right"));
    assert!(left.width() < 60.0);
    assert_eq!(left.size(), right.size());
    assert_eq!(right.min.x, left.max.x + 8.0);
    assert_eq!(right.min.y, left.min.y);
    assert_eq!(places.rect("end").min.x, right.max.x + 8.0);
}

#[test]
fn a_table_can_have_a_certain_height() {
    let heights = Cell::new([0.0; 3]);
    let mut ui = Setup::harness();
    ui.settle(|ui| {
        window(ui, |ui| {
            let mut show = |name: &str, flags| {
                let table = ui.table(name, 1).size([0.0, 50.0]).flags(flags);
                table.show(|ui| {
                    for _ in 0..4 {
                        ui.next_column();
                        ui.text("Text");
                    }
                });
                ui.item().rect().height()
            };
            heights.set([
                show("grows", TableFlags::empty()),
                show("exact", TableFlags::EXACT_HEIGHT),
                show("scrolls", TableFlags::SCROLL_Y),
            ]);
        });
    });
    assert_eq!(heights.get(), [4.0 * ROW, 50.0, 50.0]);
}

#[test]
fn text_goes_where_the_column_wants_it() {
    let columns = [
        Column::new("Aa").align_center(),
        Column::new("Bb").align_right(),
        Column::new("Cc").align_right().fit(),
    ];
    let places = Places::default();
    let mut ui = Setup::harness();
    ui.settle(|ui| {
        window(ui, |ui| {
            ui.table("table", &columns).borders().show(|ui| {
                cells(ui, &places, 1);
                ui.next_row();
                ui.set_column(1);
                ui.button("Button");
                places.note(ui, "button");
                ui.set_column(2);
                ui.text("wider than the others");
                places.note(ui, "wide");
                ui.set_column(0);
                let start = ui.cursor_pos().x;
                ui.text("a");
                ui.same_line();
                ui.text("b");
                places.note(ui, "b");
                let center = start + ui.available_size().x * 0.5;
                assert!((places.rect("0,0").center().x - center).abs() <= 1.0);
            });
        });
    });
    // The last column fits the widest text, and the others end where that does.
    let (wide, short) = (places.rect("wide"), places.rect("2,0"));
    assert_eq!(wide.max.x.ceil(), short.max.x.ceil());
    assert!(short.min.x > wide.min.x + 100.0);
    assert!((places.rect("1,0").max.x - (wide.min.x - 9.0)).abs() <= 1.0);
    // Other widgets are at the left.
    let button = places.rect("button");
    assert!(button.max.x < places.rect("1,0").min.x);
}

#[test]
fn an_item_can_span_a_row() {
    let (places, selected) = (Places::default(), Cell::new(9));
    let clicked = Cell::new(None);
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            ui.table("table", 3).borders().show(|ui| {
                for row in 0..3 {
                    ui.next_column();
                    let name = format!("Row {row}");
                    let pressed = Selectable::new(&name)
                        .selected(selected.get() == row)
                        .flags(SelectableFlags::SPAN_ALL_COLUMNS | SelectableFlags::ALLOW_OVERLAP)
                        .show(ui);
                    places.note(ui, &name);
                    if pressed {
                        selected.set(row);
                    }
                    ui.next_column();
                    ui.text("Text");
                    places.note(ui, &format!("text {row}"));
                    ui.next_column();
                    if ui.button(&format!("Button##{row}")) {
                        clicked.set(Some(row));
                    }
                    places.note(ui, &format!("button {row}"));
                }
            });
        });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    assert_eq!(places.rect("Row 1").width(), 398.0);
    ui.click(places.at("text 1"), build);
    assert_eq!((selected.get(), clicked.get()), (1, None));
    ui.click(places.at("button 2"), build);
    assert_eq!((selected.get(), clicked.get()), (1, Some(2)));
    // The highlight is behind the text of the other columns, in all of them.
    let image = ui.image([0, 0, 0, 255]);
    let row = places.rect("Row 1");
    let at = |x: f32| image.get(x as u32, row.min.y as u32 + 3);
    assert_eq!(at(20.0), at(390.0));
    assert_ne!(
        at(20.0),
        image.get(20, places.rect("Row 0").min.y as u32 + 3)
    );
    // One draw call for the window and one for all of its content, since nothing goes beyond its
    // column.
    let lists = ui.ctx.output().draw_data.lists();
    assert_eq!(lists.last().map(|list| list.commands.len()), Some(2));
}

#[test]
fn several_rows_can_be_selected() {
    let (places, selection) = (Places::default(), RefCell::new(Selection::new()));
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            let table = ui.table("table", &["Aa", "Bb"]).borders().scroll_y();
            table.size([0.0, 150.0]).headers().show(|ui| {
                let mut selection = selection.borrow_mut();
                ui.multi_select(50)
                    .flags(MultiSelectFlags::BOX_SELECT_1D)
                    .show(&mut *selection, |ui, selection| {
                        let mut clipper = ui.clipper(50);
                        while let Some(rows) = clipper.step(ui) {
                            for row in rows {
                                ui.next_column();
                                Selectable::new(&format!("Row {row}"))
                                    .selected(selection.contains(row))
                                    .selection_index(row)
                                    .flags(SelectableFlags::SPAN_ALL_COLUMNS)
                                    .show(ui);
                                places.note(ui, &row.to_string());
                                ui.next_column();
                                ui.text("Text");
                            }
                        }
                    });
            });
        });
    };
    let chosen = || {
        (0..50)
            .filter(|&i| selection.borrow().contains(i))
            .collect::<Vec<_>>()
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    let right = vec2(300.0, 0.0);
    ui.click(places.at("1") + right, build);
    assert_eq!(chosen(), [1]);
    ui.hold(Modifiers::SHIFT);
    ui.click(places.at("3") + right, build);
    ui.hold(Modifiers::empty());
    assert_eq!(chosen(), [1, 2, 3]);
    // With a box, starting on an item and ending in another column.
    ui.click(places.at("0"), build);
    ui.drag(places.at("4"), places.at("2") + right, build);
    assert_eq!(chosen(), [2, 3, 4]);
    // The keyboard goes on below what can be seen, and back up below the header.
    ui.click(places.at("0"), build);
    keys(&mut ui, [Key::DownArrow; 12], build);
    assert_eq!(chosen(), [12]);
    let bottom = 158.0;
    assert!(places.rect("12").max.y <= bottom);
    keys(&mut ui, [Key::UpArrow; 9], build);
    assert_eq!(chosen(), [3]);
    let header_end = 8.0 + 1.0 + ROW - 1.0;
    assert!(
        places.rect("3").min.y >= header_end,
        "{:?}",
        places.rect("3")
    );
}

#[test]
fn tables_with_the_same_name_share_their_columns() {
    let places = [Places::default(), Places::default()];
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            for (i, places) in places.iter().enumerate() {
                ui.table("table", &["Aa", "Bb"])
                    .borders()
                    .resizable()
                    .reorderable()
                    .sizing(TableSizing::FixedFit)
                    .headers()
                    .show(|ui| {
                        cells(ui, places, 2);
                        if i == 1 {
                            ui.next_column();
                            ui.text("This one is wide");
                        }
                    });
            }
        });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    let x = |table: usize| places[table].rect("1,0").min.x;
    // Both fit the content of both.
    assert_eq!(x(0), x(1));
    let before = x(0);
    assert!(before > 100.0);
    let line = vec2(before - BEFORE, places[1].rect("0,1").center().y);
    ui.drag(line, line + vec2(25.0, 0.0), build);
    assert_eq!((x(0), x(1)), (before + 25.0, before + 25.0));
    // Dragging a header does not move the other table's twice.
    let header = places[0].rect("0,0").min + vec2(3.0, -ROW + 5.0);
    ui.drag(header, vec2(x(0) + 10.0, header.y), build);
    assert!(x(0) < places[0].rect("0,0").min.x);
    assert_eq!(x(0), x(1));
}

#[test]
fn trees_have_rows() {
    let places = Places::default();
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            ui.table("table", 2).borders().show(|ui| {
                ui.next_column();
                let node = TreeNode::new("Node").flags(TreeNodeFlags::SPAN_ALL_COLUMNS);
                node.show(ui, |ui| {
                    for row in 0..2 {
                        ui.next_row();
                        ui.next_column();
                        ui.text("Child");
                        places.note(ui, &format!("child {row}"));
                        ui.next_column();
                        ui.text("Its value");
                        places.note(ui, &format!("value {row}"));
                    }
                });
                places.note(ui, "node");
                ui.next_row();
                ui.next_column();
                ui.text("Below");
                places.note(ui, "below");
                ui.next_column();
                ui.text("Its value");
                places.note(ui, "below value");
            });
        });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    let node = places.rect("node");
    // Anywhere in the row.
    ui.click(vec2(350.0, node.center().y), build);
    assert!(places.has("child 1"));
    // The first column is indented, the others are not.
    let x = |name: &str| places.rect(name).min.x;
    assert!(x("child 0") > x("below") + 10.0);
    assert_eq!(x("value 0"), x("below value"));
    let rows = places.rect("below").min.y - places.rect("child 0").min.y;
    assert_eq!(rows, 2.0 * ROW);
}

#[test]
fn the_keyboard_moves_between_cells_and_sorts() {
    let (places, focused) = (Places::default(), RefCell::new(String::new()));
    let sorted = RefCell::new(String::new());
    let build = |ui: &mut Ui| {
        focused.borrow_mut().clear();
        window(ui, |ui| {
            let table = ui.table("table", &["Aa", "Bb"]).sortable().headers();
            table.show(|ui| {
                if let Some(by) = sorted_by(ui) {
                    *sorted.borrow_mut() = by;
                }
                for row in 0..3 {
                    for column in 0..2 {
                        ui.next_column();
                        let name = format!("{column},{row}");
                        ui.button(&name);
                        places.note(ui, &name);
                        if ui.item().focused() {
                            *focused.borrow_mut() = name;
                        }
                    }
                }
            });
        });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    ui.click(places.at("0,1"), build);
    let mut after = |key: Key| {
        keys(&mut ui, [key], build);
        focused.borrow().clone()
    };
    assert_eq!(after(Key::RightArrow), "1,1");
    assert_eq!(after(Key::DownArrow), "1,2");
    assert_eq!(after(Key::LeftArrow), "0,2");
    assert_eq!(after(Key::UpArrow), "0,1");
    assert_eq!(after(Key::UpArrow), "0,0");
    // That is the header.
    assert_eq!(after(Key::UpArrow), "");
    after(Key::Enter);
    assert_eq!(*sorted.borrow(), "-Aa");
    after(Key::RightArrow);
    after(Key::Enter);
    assert_eq!(*sorted.borrow(), "+Bb");
}

#[test]
fn an_application_can_look_at_a_table_and_change_it() {
    let hovered = Cell::new((None, None));
    let hides = Cell::new(false);
    let setup = Setup::abc(|table| table);
    let build = |ui: &mut Ui| {
        setup.places.forget();
        window(ui, |ui| {
            let table = ui.table("table", &["Aa", "Bb", "Cc"]).hideable().sortable();
            table.headers().show(|ui| {
                assert_eq!(ui.table_column_name(2), "Cc");
                assert_eq!((ui.row_index(), ui.table_column_count()), (Some(0), 3));
                hovered.set((ui.hovered_table_column(), ui.hovered_table_row()));
                if hides.take() {
                    ui.set_table_column_enabled(1, false);
                    ui.set_table_sort(2, SortDirection::Descending);
                }
                let sorted = [0, 1, 2].map(|column| ui.table_column(column).sorted);
                assert!(sorted.iter().flatten().count() == 1);
                cells(ui, &setup.places, 3);
            });
        });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    ui.move_mouse(setup.places.at("1,2"));
    ui.settle(build);
    assert_eq!(hovered.get(), (Some(1), Some(3)));
    hides.set(true);
    ui.settle(build);
    assert!(setup.is_shown(0) && !setup.is_shown(1) && setup.is_shown(2));
    assert_eq!(hovered.get().0, Some(0));
}

#[test]
fn the_application_can_add_to_the_menu() {
    let (places, chosen) = (Places::default(), Cell::new(None));
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            let mut entries = |ui: &mut Ui, column: Option<usize>| {
                if ui.menu_item("Mine") {
                    chosen.set(column);
                }
                places.note(ui, "mine");
            };
            let table = ui.table("table", &["Aa", "Bb"]).headers();
            table.context_menu(&mut entries).show(|ui| {
                cells(ui, &places, 1);
            });
        });
    };
    let mut ui = Setup::harness();
    ui.settle(build);
    let header = places.rect("1,0").min + vec2(3.0, -ROW + 5.0);
    right_click(&mut ui, header, build);
    ui.click(places.at("mine"), build);
    assert_eq!(chosen.get(), Some(1));
}

#[test]
fn entries_of_the_menu_can_be_dragged() {
    let setup = Setup::abc(|table| table.borders().hideable().reorderable().headers());
    let build = |ui: &mut Ui| setup.show(ui);
    let mut ui = setup.start();
    let x: [f32; 3] = setup.all_x();
    let at = setup.header(0);
    right_click(&mut ui, at, build);
    let entry = |i: usize| at + vec2(20.0, 25.0 + ROW * (i + 1) as f32);
    ui.drag(entry(0), entry(2), build);
    // It was moved, and not hidden.
    assert_eq!(setup.all_x(), [x[2], x[0], x[1]]);
}

#[test]
fn a_table_as_text() {
    let mut ui = Setup::harness();
    let mut show = |wanted: bool| {
        let mut text = None;
        ui.frame(|ui| {
            window(ui, |ui| {
                (_, text) = ui.capture_text(wanted, |ui| {
                    ui.text("Before");
                    ui.table("table", &["Name", "Size"]).headers().show(|ui| {
                        for (name, size) in [("One", 1), ("Two", 22)] {
                            ui.next_column();
                            ui.text(name);
                            ui.next_column();
                            ui.text_fmt(format_args!("{size}"));
                            ui.same_line();
                            ui.button("Buy");
                        }
                    });
                    ui.text("After");
                });
            });
        });
        text
    };
    show(false);
    let expected = "Before\n\
                    | Name | Size |\n\
                    | One | 1 [Buy] |\n\
                    | Two | 22 [Buy] |\n\
                    After\n";
    assert_eq!(show(true).as_deref(), Some(expected));
}

#[test]
fn an_untouched_table_sleeps() {
    let mut setup = Setup::abc(|table| {
        let table = table.borders().resizable().reorderable().hideable();
        table.sortable().scroll_y().scroll_x().headers()
    });
    setup.rows = 30;
    let mut ui = setup.start();
    for _ in 0..3 {
        assert_eq!(ui.frame(|ui| setup.show(ui)).repaint, Repaint::Idle);
    }
    // The line lights up after a moment.
    let line = vec2(setup.x(1) - BEFORE, 100.0);
    ui.move_mouse(line);
    ui.settle(|ui| setup.show(ui));
    let Repaint::After(delay) = ui.ctx.output().repaint else {
        panic!("{:?}", ui.ctx.output().repaint);
    };
    let before = ui.image([0, 0, 0, 255]);
    ui.sleep(delay.as_secs_f32());
    ui.settle(|ui| setup.show(ui));
    assert_ne!(before, ui.image([0, 0, 0, 255]));
    // Also while it is held.
    ui.press(MouseButton::Left);
    ui.settle(|ui| setup.show(ui));
    ui.move_mouse(line - vec2(500.0, 0.0));
    ui.settle(|ui| setup.show(ui));
}

#[test]
fn nothing_to_show_is_no_problem() {
    let mut ui = Setup::harness();
    ui.settle(|ui| {
        window(ui, |ui| {
            let none: &[Column<'_>] = &[];
            assert_eq!(ui.table("no columns", none).show(|_| ()), None);
            ui.table("no rows", 3).borders().headers().show(|_| {});
            let hidden = ["Aa", "Bb"].map(|name| Column::new(name).enabled(false));
            ui.table("hidden", &hidden).borders().headers().show(|ui| {
                assert!(!ui.next_column());
                ui.text("Not there");
            });
            let table = ui.table("scrolls", 2).scroll_y().scroll_x();
            table.size([0.0, 60.0]).show(|_| {});
        });
    });
}
