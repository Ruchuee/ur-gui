//! Combo boxes, lists, trees, tabs and drag and drop, as someone uses them.

mod common;

use std::cell::{Cell, RefCell};

use common::{Places, keys, press_twice};
use ur_gui::input::{Key, Modifiers, MouseButton};
use ur_gui::math::vec2;
use ur_gui::{
    ComboHeight, MultiSelectFlags, Repaint, Selectable, Selection, TabBarFlags, TabFlags,
    TextFilter, TreeNode, TreeNodeFlags, Ui,
};
use ur_gui_test::Harness;

const FRUITS: [&str; 6] = ["Apple", "Banana", "Blueberry", "Cherry", "Grape", "Kiwi"];

fn harness() -> Harness {
    Harness::new([800.0, 600.0], 1.0)
}

fn window(ui: &mut Ui, show: impl FnOnce(&mut Ui)) {
    ui.window("w")
        .pos([20.0, 20.0])
        .size([400.0, 400.0])
        .show(show);
}

#[test]
fn a_combo_box_offers_values() {
    let (value, places) = (Cell::new("Apple"), Places::default());
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            let mut v = value.get();
            let preview = v;
            ui.combo("Fruit", preview).show(|ui| {
                for name in FRUITS {
                    ui.selectable_value(name, &mut v, name);
                    places.note(ui, name);
                }
            });
            places.note(ui, "combo");
            value.set(v);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("combo"), build);
    // The list is below, as wide as the box.
    let (combo, first) = (places.rect("combo"), places.rect("Apple"));
    assert!(first.min.y > combo.max.y - 1.0 && first.min.y < combo.max.y + 12.0);
    ui.click(places.at("Cherry"), build);
    assert_eq!(value.get(), "Cherry");
    assert!(!places.has("Cherry"));
    // A click on the box closes it again.
    press_twice(&mut ui, places.at("combo"), build);
    assert!(!places.has("Cherry"));

    // With the keyboard, starting from what is chosen.
    keys(&mut ui, [Key::DownArrow, Key::Enter], build);
    assert!(places.has("Cherry"));
    keys(&mut ui, [Key::DownArrow, Key::Enter], build);
    assert_eq!(value.get(), "Grape");
    keys(&mut ui, [Key::Enter, Key::Escape], build);
    assert_eq!(value.get(), "Grape");
    assert!(!places.has("Cherry"));
}

#[test]
fn a_combo_box_at_the_bottom_opens_upwards() {
    let (index, places) = (Cell::new(0), Places::default());
    let build = |ui: &mut Ui| {
        ui.window("w")
            .pos([20.0, 480.0])
            .size([300.0, 110.0])
            .show(|ui| {
                ui.dummy([1.0, 30.0]);
                ui.combo("##c", FRUITS[index.get()])
                    .height(ComboHeight::Large)
                    .show(|ui| {
                        for (i, name) in FRUITS.iter().enumerate() {
                            if ui.selectable(name, i == index.get()) {
                                index.set(i);
                            }
                            places.note(ui, name);
                        }
                    });
                places.note(ui, "combo");
            });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.click(places.at("combo"), build);
    assert!(places.rect("Kiwi").max.y <= places.rect("combo").min.y);
    ui.click(places.at("Kiwi"), build);
    assert_eq!(index.get(), 5);
}

#[test]
fn choosing_by_index() {
    let (combo, list, places) = (Cell::new(0), Cell::new(4), Places::default());
    let changes = Cell::new(0);
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            let (mut c, mut l) = (combo.get(), list.get());
            let mut changed = ui.combo_index("Combo", &mut c, &FRUITS);
            places.note(ui, "combo");
            changed |= ui.list_box_index("List", &mut l, &FRUITS, 3);
            places.note(ui, "list");
            combo.set(c);
            list.set(l);
            changes.set(changes.get() + usize::from(changed));
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let row = |i: f32| {
        let rect = places.rect("list");
        rect.min + vec2(20.0, 4.0 + 17.0 * 0.5 + i * 21.0)
    };
    ui.click(row(1.0), build);
    let first = list.get();
    assert!(first < 6 && first != 4, "{first}");
    assert_eq!(changes.get(), 1);
    // The same one again is no change.
    ui.click(row(1.0), build);
    assert_eq!((list.get(), changes.get()), (first, 1));
    ui.click(places.at("combo"), build);
    keys(&mut ui, [Key::DownArrow, Key::Enter], build);
    assert_eq!((combo.get(), changes.get()), (1, 2));
}

#[test]
fn a_tree_opens_and_closes() {
    let (places, selected) = (Places::default(), Cell::new(false));
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            ui.tree_node("Root", |ui| {
                ui.text("Text");
                places.note(ui, "Text");
                TreeNode::new("Arrow")
                    .selected(selected.get())
                    .flags(TreeNodeFlags::OPEN_ON_ARROW | TreeNodeFlags::OPEN_ON_DOUBLE_CLICK)
                    .show(ui, |ui| {
                        ui.text("Deep");
                        places.note(ui, "Deep");
                    });
                places.note(ui, "Arrow");
                let item = ui.item();
                if item.clicked(MouseButton::Left) && !item.toggled_open() {
                    selected.set(true);
                }
            });
            places.note(ui, "Root");
            ui.collapsing_header("Header", |ui| {
                ui.text("Below");
                places.note(ui, "Below");
            });
            places.note(ui, "Header");
        });
    };
    let mut ui = harness();
    ui.settle(build);
    assert!(!places.has("Text"));
    ui.click(places.rect("Root").center(), build);
    assert!(places.rect("Text").min.x > places.rect("Root").min.x);
    // The label selects, and only the arrow opens.
    let arrow = places.rect("Arrow");
    let label = vec2(arrow.min.x + 40.0, arrow.center().y);
    ui.click(label, build);
    assert!(selected.get() && !places.has("Deep"));
    ui.sleep(1.0);
    ui.click(places.at("Arrow"), build);
    assert!(places.has("Deep"));
    ui.sleep(1.0);
    press_twice(&mut ui, label, build);
    assert!(!places.has("Deep"));
    ui.click(places.rect("Header").center(), build);
    assert!(places.has("Below"));
    ui.click(places.at("Root"), build);
    assert!(!places.has("Text"));
}

#[test]
fn a_tree_with_the_keyboard() {
    let places = Places::default();
    let build = |ui: &mut Ui| {
        places.forget();
        window(ui, |ui| {
            for name in ["A", "B"] {
                ui.tree_node(name, |ui| {
                    ui.with_id(name, |ui| {
                        TreeNode::new("Child").show(ui, |ui| {
                            ui.text("Deep");
                            places.note(ui, "Deep");
                        });
                    });
                    places.note(ui, "Child");
                });
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    // Right opens and then goes in, left goes back out and then closes.
    keys(&mut ui, [Key::DownArrow, Key::RightArrow], build);
    assert!(places.has("Child"));
    keys(&mut ui, [Key::DownArrow, Key::RightArrow], build);
    assert!(places.has("Deep"));
    keys(&mut ui, [Key::LeftArrow], build);
    assert!(places.has("Child") && !places.has("Deep"));
    keys(&mut ui, [Key::LeftArrow, Key::LeftArrow], build);
    assert!(!places.has("Child"));
}

#[test]
fn a_header_can_be_closed_for_good() {
    let (visible, places) = (Cell::new(true), Places::default());
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            let mut v = visible.get();
            TreeNode::header("Header").closable(&mut v).show(ui, |ui| {
                ui.text("Below");
            });
            if v {
                places.note(ui, "Header");
            }
            visible.set(v);
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let rect = places.rect("Header");
    ui.click([rect.max.x - 11.0, rect.center().y], build);
    assert!(!visible.get());
    ui.settle(build);
}

/// Tabs that can be closed and moved.
struct Tabs {
    open: RefCell<Vec<(&'static str, bool)>>,
    unsaved: Cell<bool>,
    shown: Cell<&'static str>,
    select: Cell<Option<&'static str>>,
    width: Cell<f32>,
    places: Places,
}

impl Tabs {
    fn new(names: &[&'static str]) -> Self {
        Self {
            open: RefCell::new(names.iter().map(|name| (*name, true)).collect()),
            unsaved: Cell::new(false),
            shown: Cell::new(""),
            select: Cell::new(None),
            width: Cell::new(400.0),
            places: Places::default(),
        }
    }

    fn show(&self, ui: &mut Ui) {
        self.shown.set("");
        self.places.forget();
        let select = self.select.take();
        ui.window("w")
            .pos([20.0, 20.0])
            .size([self.width.get(), 200.0])
            .show(|ui| {
                let flags = TabBarFlags::REORDERABLE | TabBarFlags::AUTO_SELECT_NEW_TABS;
                ui.tab_bar("tabs").flags(flags).show(|ui| {
                    for (name, open) in self.open.borrow_mut().iter_mut() {
                        ui.tab(name)
                            .open(open)
                            .unsaved(self.unsaved.get())
                            .select(select == Some(*name))
                            .show(|ui| {
                                ui.text(name);
                                self.shown.set(name);
                            });
                        self.places.note(ui, name);
                    }
                    if ui.tab_button_with("+", TabFlags::TRAILING) {
                        self.shown.set("+");
                    }
                    self.places.note(ui, "+");
                });
            });
        self.open.borrow_mut().retain(|(_, open)| *open);
    }

    fn names(&self) -> Vec<&'static str> {
        self.open.borrow().iter().map(|(name, _)| *name).collect()
    }

    /// The names in the order in which they are seen.
    fn order(&self) -> Vec<&'static str> {
        let mut names = self.names();
        names.sort_by(|a, b| {
            let x = |name: &str| self.places.rect(name).min.x;
            x(a).total_cmp(&x(b))
        });
        names
    }
}

#[test]
fn a_click_chooses_a_tab() {
    let tabs = Tabs::new(&["One", "Two", "Three"]);
    let build = |ui: &mut Ui| tabs.show(ui);
    let mut ui = harness();
    ui.settle(build);
    let first = tabs.shown.get();
    for name in ["Two", "Three", "One"] {
        ui.click(tabs.places.at(name), build);
        assert_eq!(tabs.shown.get(), name);
        assert_eq!(ui.frame(build).repaint, Repaint::Idle);
    }
    assert!(["One", "Three"].contains(&first));
    tabs.select.set(Some("Two"));
    ui.settle(build);
    assert_eq!(tabs.shown.get(), "Two");
    // A button in the bar is not a tab.
    let clicked = Cell::new(false);
    ui.click(tabs.places.at("+"), |ui: &mut Ui| {
        tabs.show(ui);
        clicked.set(clicked.get() | (tabs.shown.get() == "+"));
    });
    ui.settle(build);
    assert!(clicked.get());
    assert_eq!(tabs.shown.get(), "Two");
}

#[test]
fn tabs_can_be_closed() {
    let tabs = Tabs::new(&["One", "Two", "Three"]);
    let build = |ui: &mut Ui| tabs.show(ui);
    let mut ui = harness();
    ui.settle(build);
    ui.click(tabs.places.at("Two"), build);
    // The button at its right end.
    let close = |name| {
        let rect = tabs.places.rect(name);
        vec2(rect.max.x - 11.0, rect.center().y)
    };
    ui.click(close("Two"), build);
    assert_eq!(tabs.names(), ["One", "Three"]);
    // Another one takes its place.
    assert!(tabs.names().contains(&tabs.shown.get()));
    // The middle button works anywhere on a tab.
    ui.move_mouse(tabs.places.at("Three"));
    ui.settle(build);
    ui.press(MouseButton::Middle);
    ui.release(MouseButton::Middle);
    ui.settle(build);
    assert_eq!(tabs.names(), ["One"]);
    assert_eq!(tabs.shown.get(), "One");
    ui.click(close("One"), build);
    assert!(tabs.names().is_empty());
    assert_eq!(tabs.shown.get(), "");
}

#[test]
fn tabs_can_be_moved() {
    let tabs = Tabs::new(&["One", "Two", "Three"]);
    let build = |ui: &mut Ui| tabs.show(ui);
    let mut ui = harness();
    ui.settle(build);
    let (one, two) = (tabs.places.at("One"), tabs.places.rect("Two"));
    ui.drag(one, [two.max.x - 2.0, one.y], build);
    assert_eq!(tabs.order(), ["Two", "One", "Three"]);
    let (three, two) = (tabs.places.at("Three"), tabs.places.rect("Two"));
    ui.drag(three, [two.min.x + 2.0, one.y], build);
    assert_eq!(tabs.order(), ["Three", "Two", "One"]);
    // What stays at the end does.
    let plus = tabs.places.rect("+").min.x;
    assert!(plus > tabs.places.rect("One").min.x);
}

#[test]
fn many_tabs_can_be_scrolled() {
    const NAMES: [&str; 12] = [
        "Tab 1", "Tab 2", "Tab 3", "Tab 4", "Tab 5", "Tab 6", "Tab 7", "Tab 8", "Tab 9", "Tab 10",
        "Tab 11", "Tab 12",
    ];
    let tabs = Tabs::new(&NAMES);
    let build = |ui: &mut Ui| tabs.show(ui);
    let mut ui = harness();
    ui.settle(build);
    // One that is chosen comes into view.
    for name in ["Tab 12", "Tab 1"] {
        tabs.select.set(Some(name));
        ui.settle(build);
        assert_eq!(tabs.shown.get(), name);
        let rect = tabs.places.rect(name);
        assert!(
            rect.min.x >= 20.0 && rect.max.x <= 420.0,
            "{name}: {rect:?}"
        );
    }
}

/// A list of which several items can be chosen.
struct List {
    selection: RefCell<Selection>,
    flags: Cell<MultiSelectFlags>,
    places: Places,
    focus: Cell<Option<usize>>,
}

const NUMBERS: [&str; 20] = [
    "00", "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14", "15",
    "16", "17", "18", "19",
];

impl List {
    fn new(flags: MultiSelectFlags) -> Self {
        Self {
            selection: RefCell::new(Selection::new()),
            flags: Cell::new(flags),
            places: Places::default(),
            focus: Cell::new(None),
        }
    }

    fn show(&self, ui: &mut Ui) {
        self.places.forget();
        window(ui, |ui| {
            let mut selection = self.selection.borrow_mut();
            ui.multi_select(NUMBERS.len()).flags(self.flags.get()).show(
                &mut *selection,
                |ui, selection| {
                    let found = ui.typing_select(NUMBERS.len(), |i| NUMBERS[i]);
                    let mut clipper = ui.clipper(NUMBERS.len());
                    if let Some(focus) = ui.selection_focus() {
                        clipper.include(focus..focus + 1);
                    }
                    if let Some(found) = found {
                        clipper.include(found..found + 1);
                    }
                    while let Some(range) = clipper.step(ui) {
                        for i in range {
                            Selectable::new(NUMBERS[i])
                                .selected(selection.contains(i))
                                .selection_index(i)
                                .show(ui);
                            self.places.note(ui, NUMBERS[i]);
                            if found == Some(i) {
                                ui.focus_last_item();
                            }
                        }
                    }
                    self.focus.set(ui.selection_focus());
                },
            );
        });
    }

    fn selected(&self) -> Vec<usize> {
        self.selection.borrow().iter().collect()
    }
}

#[test]
fn clicks_with_ctrl_and_shift_select() {
    let list = List::new(MultiSelectFlags::empty());
    let build = |ui: &mut Ui| list.show(ui);
    let mut ui = harness();
    ui.settle(build);
    let click = |ui: &mut Harness, name: &str, modifiers| {
        ui.hold(modifiers);
        ui.click(list.places.rect(name).center(), build);
        ui.hold(Modifiers::empty());
        ui.settle(build);
        list.selected()
    };
    let (none, ctrl, shift) = (Modifiers::empty(), Modifiers::COMMAND, Modifiers::SHIFT);
    assert_eq!(click(&mut ui, "02", none), [2]);
    assert_eq!(click(&mut ui, "05", none), [5]);
    assert_eq!(click(&mut ui, "07", ctrl), [5, 7]);
    assert_eq!(click(&mut ui, "05", ctrl), [7]);
    assert_eq!(click(&mut ui, "07", none), [7]);
    assert_eq!(click(&mut ui, "10", shift), [7, 8, 9, 10]);
    // The start of the range stays the same.
    assert_eq!(click(&mut ui, "05", shift), [5, 6, 7]);
    assert_eq!(click(&mut ui, "00", ctrl), [0, 5, 6, 7]);
    assert_eq!(click(&mut ui, "02", ctrl | shift), [0, 1, 2, 5, 6, 7]);
}

#[test]
fn the_keyboard_selects() {
    let list = List::new(MultiSelectFlags::CLEAR_ON_ESCAPE);
    let build = |ui: &mut Ui| list.show(ui);
    let mut ui = harness();
    ui.settle(build);
    ui.click(list.places.rect("03").center(), build);
    let press = |ui: &mut Harness, chord: ur_gui::input::KeyChord| {
        keys(ui, [chord], build);
        list.selected()
    };
    assert_eq!(press(&mut ui, Key::DownArrow.into()), [4]);
    assert_eq!(press(&mut ui, Modifiers::SHIFT + Key::DownArrow), [4, 5]);
    assert_eq!(press(&mut ui, Modifiers::SHIFT + Key::DownArrow), [4, 5, 6]);
    assert_eq!(press(&mut ui, Modifiers::SHIFT + Key::UpArrow), [4, 5]);
    // With Ctrl only the focus moves, and Space selects.
    assert_eq!(press(&mut ui, Modifiers::CTRL + Key::DownArrow), [4, 5]);
    assert_eq!(press(&mut ui, Modifiers::CTRL + Key::DownArrow), [4, 5]);
    assert_eq!(press(&mut ui, Modifiers::CTRL + Key::Space), [4, 5, 7]);
    assert_eq!(press(&mut ui, Modifiers::COMMAND + Key::A).len(), 20);
    assert!(press(&mut ui, Key::Escape.into()).is_empty());
    // Items that are not shown can be reached.
    assert_eq!(press(&mut ui, Key::End.into()), [19]);
    assert_eq!(press(&mut ui, Modifiers::SHIFT + Key::Home).len(), 20);
    // Typing goes to an item.
    ui.type_text("12");
    ui.settle(build);
    ui.settle(build);
    assert_eq!(list.focus.get(), Some(12));
}

#[test]
fn a_box_selects() {
    let list = List::new(MultiSelectFlags::BOX_SELECT_1D | MultiSelectFlags::CLEAR_ON_CLICK_VOID);
    let build = |ui: &mut Ui| list.show(ui);
    let mut ui = harness();
    ui.settle(build);
    let (from, to) = (
        list.places.rect("03").center(),
        list.places.rect("06").center(),
    );
    ui.drag(from, to, build);
    assert_eq!(list.selected(), [3, 4, 5, 6]);
    // With Shift it adds.
    ui.hold(Modifiers::SHIFT);
    let (from, to) = (
        list.places.rect("09").center(),
        list.places.rect("10").center(),
    );
    ui.drag(from, to, build);
    ui.hold(Modifiers::empty());
    ui.settle(build);
    let selected = list.selected();
    assert!(
        selected.contains(&9) && selected.contains(&10),
        "{selected:?}"
    );
    assert_eq!(ui.frame(build).repaint, Repaint::Idle);
}

#[test]
fn only_one_can_be_selected() {
    let list = List::new(MultiSelectFlags::SINGLE_SELECT);
    let build = |ui: &mut Ui| list.show(ui);
    let mut ui = harness();
    ui.settle(build);
    ui.click(list.places.rect("03").center(), build);
    ui.hold(Modifiers::SHIFT);
    ui.click(list.places.rect("05").center(), build);
    ui.hold(Modifiers::COMMAND);
    ui.click(list.places.rect("06").center(), build);
    ui.hold(Modifiers::empty());
    keys(&mut ui, [Modifiers::COMMAND + Key::A], build);
    assert_eq!(list.selected().len(), 1);
}

/// What is dragged.
#[derive(Debug, PartialEq)]
struct Fruit(&'static str);

#[test]
fn things_are_dragged_from_one_place_to_another() {
    let (places, dropped) = (Places::default(), RefCell::new(None));
    let (preview, over) = (Cell::new(false), Cell::new(false));
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            preview.set(false);
            for name in FRUITS {
                ui.button(name);
                places.note(ui, name);
                ui.drag_source(|ui| {
                    ui.text(name);
                    preview.set(true);
                    Fruit(name)
                });
            }
            ui.button("Wrong");
            places.note(ui, "Wrong");
            assert!(ui.drop_target::<u32>().is_none());
            ui.button("Basket");
            places.note(ui, "Basket");
            over.set(ui.drop_preview::<Fruit>().is_some());
            if let Some(fruit) = ui.drop_target::<Fruit>() {
                *dropped.borrow_mut() = Some(fruit);
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    let (from, to) = (places.at("Banana"), places.rect("Basket").center());
    ui.move_mouse(from);
    ui.settle(build);
    ui.press(MouseButton::Left);
    ui.settle(build);
    assert!(!preview.get());
    ui.move_mouse(from + vec2(20.0, 0.0));
    ui.settle(build);
    assert!(preview.get());
    ui.move_mouse(to);
    ui.settle(build);
    assert_eq!(*dropped.borrow(), None);
    ui.release(MouseButton::Left);
    ui.settle(build);
    assert_eq!(dropped.take(), Some(Fruit("Banana")));
    assert!(!preview.get());

    // Something else is not taken, and Escape puts it back.
    ui.drag(from, places.rect("Wrong").center(), build);
    assert_eq!(dropped.take(), None);
    ui.move_mouse(from);
    ui.settle(build);
    ui.press(MouseButton::Left);
    ui.frame(build);
    ui.move_mouse(to);
    ui.settle(build);
    keys(&mut ui, [Key::Escape], build);
    ui.release(MouseButton::Left);
    ui.settle(build);
    assert_eq!(dropped.take(), None);
    assert_eq!(ui.frame(build).repaint, Repaint::Idle);
}

#[test]
fn only_the_lines_that_are_seen_are_shown() {
    let (shown, wheel) = (RefCell::new(Vec::new()), Cell::new(None));
    let build = |ui: &mut Ui| {
        shown.borrow_mut().clear();
        window(ui, |ui| {
            if let Some(scroll) = wheel.take() {
                ui.set_scroll_y(scroll);
            }
            let mut clipper = ui.clipper(1_000_000);
            while let Some(range) = clipper.step(ui) {
                for i in range {
                    ui.text_fmt(format_args!("Line {i}"));
                    shown.borrow_mut().push(i);
                }
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(shown.borrow()[0], 0);
    assert!(shown.borrow().len() < 40, "{}", shown.borrow().len());
    wheel.set(Some(21.0 * 500_000.0));
    ui.settle(build);
    let near = |i: usize, at: usize| i.abs_diff(at) < 40;
    assert!(shown.borrow().iter().any(|&i| near(i, 500_000)));
    assert!(shown.borrow().len() < 40);
    wheel.set(Some(f32::MAX));
    ui.settle(build);
    assert_eq!(shown.borrow().last(), Some(&999_999));
}

#[test]
fn a_filter_leaves_lines_out() {
    let (filter, places) = (RefCell::new(TextFilter::default()), Places::default());
    let shown = RefCell::new(Vec::new());
    let build = |ui: &mut Ui| {
        shown.borrow_mut().clear();
        window(ui, |ui| {
            let mut filter = filter.borrow_mut();
            filter.show(ui, "Filter");
            places.note(ui, "Filter");
            for name in FRUITS {
                if filter.passes(name) {
                    ui.text(name);
                    shown.borrow_mut().push(name);
                }
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    assert_eq!(shown.borrow().len(), 6);
    ui.click(places.at("Filter"), build);
    ui.type_text("BERRY, an, -blue");
    ui.settle(build);
    assert_eq!(*shown.borrow(), ["Banana"]);
}

#[test]
fn the_end_of_a_very_long_list_can_be_reached() {
    let (last, bottom) = (Cell::new(0), Cell::new(0.0));
    let build = |ui: &mut Ui| {
        window(ui, |ui| {
            let mut clipper = ui.clipper(1_000_000);
            while let Some(range) = clipper.step(ui) {
                for i in range {
                    // Two lines each, so that its height does not follow from that of a line.
                    ui.text_fmt(format_args!("Item {i}"));
                    ui.text("More about it");
                    last.set(i);
                    bottom.set(ui.item().rect().max.y);
                }
            }
        });
    };
    let mut ui = harness();
    ui.settle(build);
    ui.move_mouse([100.0, 100.0]);
    for _ in 0..3 {
        ui.wheel([0.0, -10_000_000.0]);
        ui.settle(build);
    }
    assert_eq!(last.get(), 999_999);
    assert!((bottom.get() - 412.0).abs() <= 4.0, "{}", bottom.get());
}
