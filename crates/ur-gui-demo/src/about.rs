//! What this is, and how to use it. Ported from `ShowAboutWindow` and `ShowUserGuide`.

use ur_gui::Ui;

const GUIDE: [&str; 13] = [
    "Double-click a title bar to collapse the window.",
    "Drag the lower corners or the edges to resize it. Double-click a corner to fit the content.",
    "Hold Ctrl and click a slider or a drag to type a value.",
    "Tab and Shift+Tab go through the widgets.",
    "Ctrl+Tab goes through the windows.",
    "In a text input, hold Shift or use the mouse to select.",
    "Ctrl with the left and right arrow keys goes from word to word.",
    "Ctrl+A or a double click selects everything.",
    "Ctrl+X, Ctrl+C and Ctrl+V use the clipboard.",
    "Ctrl+Z undoes, and Ctrl+Y does it again.",
    "Escape puts back what the text was before.",
    "The arrow keys go to other widgets, Space uses one, and Enter types into it.",
    "Alt goes to the menu bar of a window.",
];

/// How to use widgets, for people who have not seen them before.
pub fn user_guide(ui: &mut Ui) {
    for line in GUIDE {
        ui.bullet_text(line);
    }
}

/// A window with the versions and the settings that matter for a bug report.
pub fn window(ui: &mut Ui, open: &mut bool) {
    ui.window("About ur-gui")
        .open(open)
        .auto_resize()
        .show(|ui| {
            ui.text_fmt(format_args!("ur-gui {}", ur_gui::VERSION));
            ui.text("A port of Dear ImGui 1.93.1 to Rust.");
            ui.text_link_url("Dear ImGui", "https://github.com/ocornut/imgui");
            ui.text(
                "Dear ImGui is by Omar Cornut and all its contributors, under the MIT license.",
            );
            ui.separator_text("For bug reports");
            let copies = ui.button("Copy");
            let ((), text) = ui.capture_text(copies, build_info);
            if let Some(text) = text {
                ui.set_clipboard_text(&text);
            }
        });
}

fn build_info(ui: &mut Ui) {
    let viewport = ui.viewport();
    ui.text_fmt(format_args!("ur-gui {}", ur_gui::VERSION));
    ui.text_fmt(format_args!(
        "{} on {}{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        if cfg!(debug_assertions) {
            ", debug build"
        } else {
            ""
        }
    ));
    ui.text_fmt(format_args!(
        "Display {} x {}, {} pixels per unit, stripes: {:?}",
        ui.display_size().x,
        ui.display_size().y,
        viewport.scale,
        viewport.subpixels
    ));
    ui.text_fmt(format_args!("{} viewports", ui.viewports().count()));
    let (padding, rounding) = (ui.style().window_padding, ui.style().window_rounding);
    ui.text_fmt(format_args!(
        "Font size {}, style of windows: padding {} x {}, rounding {rounding}",
        ui.font_size(),
        padding.x,
        padding.y
    ));
}
