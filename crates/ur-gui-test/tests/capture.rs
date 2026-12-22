//! The user interface as text.

use std::cell::RefCell;

use ur_gui::{MenuItem, TreeNode, Ui};
use ur_gui_test::Harness;

#[test]
fn everything_becomes_text() {
    let mut ui = Harness::new([800.0, 600.0], 1.0);
    let texts = RefCell::new(Vec::new());
    let build = |wanted: bool| {
        let texts = &texts;
        move |ui: &mut Ui| {
            ui.window("w").size([300.0, 120.0]).show(|ui| {
                let (_, text) = ui.capture_text(wanted, content);
                texts.borrow_mut().push(text);
            });
        }
    };
    ui.settle(build(false));
    let before = ui.image([0; 4]);
    ui.frame(build(true));
    let text = texts.borrow().last().cloned().flatten().unwrap();
    let expected = "\
Two
lines
[OK] [Cancel]
[x] Checked
[~] Mixed
(x) One ( ) Two
{0.500} Slider
{Name} Text
{***} Password
--- Section ---
- Point
> Node
    > Deeper
        Inside
        > Closed
### Header ###
--------------------------------
Line 0
Line 1
Line 2
{a
b} Lines
Undo (Ctrl+Z)
In a child
";
    let expected = if cfg!(target_os = "macos") {
        expected.replace("Ctrl+", "Cmd+")
    } else {
        expected.to_owned()
    };
    assert_eq!(text, expected);
    // What was opened for this is closed again.
    ui.settle(build(false));
    assert!(ui.image([0; 4]) == before);
    assert_eq!(texts.borrow().last().unwrap(), &None);
}

fn content(ui: &mut Ui) {
    ui.text("Two\nlines");
    ui.button("OK");
    ui.same_line();
    ui.button("Cancel##2");
    ui.checkbox("Checked", &mut true);
    ui.checkbox_flags("Mixed", &mut 1_u32, 3);
    ui.radio_button("One", true);
    ui.same_line();
    ui.radio_button("Two", false);
    ui.slider("Slider", &mut 0.5_f32, 0.0..=1.0);
    ui.input_text("Text", &mut "Name".into());
    ur_gui::InputText::new("Password", &mut "secret".into())
        .password()
        .show(ui);
    ui.separator_text("Section");
    ui.bullet_text("Point");
    ui.tree_node("Node", |ui| {
        ui.tree_node("Deeper", |ui| {
            ui.text("Inside");
            ui.tree_node("Closed", |ui| ui.text("Not seen"));
        });
    });
    TreeNode::header("Header").show(ui, |ui| ui.text("Not seen"));
    ui.separator();
    let mut clipper = ui.clipper(3);
    while let Some(range) = clipper.step(ui) {
        for i in range {
            ui.text_fmt(format_args!("Line {i}"));
        }
    }
    ur_gui::InputText::new("Lines", &mut "a\nb".into())
        .multiline([200.0, 50.0])
        .show(ui);
    let undo = ur_gui::input::Modifiers::COMMAND + ur_gui::input::Key::Z;
    MenuItem::new("Undo").shortcut(undo).show(ui);
    ui.child("out of sight")
        .size([0.0, 50.0])
        .show(|ui| ui.text("In a child"));
}
