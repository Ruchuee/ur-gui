//! The ur-gui demo window: every widget and feature in one place, ported from Dear
//! ImGui's `imgui_demo.cpp`. It doubles as living documentation and as a test surface.
//!
//! ```
//! let mut ctx = ur_gui::Context::new();
//! let mut demo = ur_gui_demo::Demo::new();
//!
//! // Each frame:
//! demo.configure(&mut ctx);
//! ctx.frame(|ui| demo.show(ui));
//! ```

#![forbid(unsafe_code)]

mod layout;
mod widgets;
mod windows;

use ur_gui::style::Style;
use ur_gui::{Config, Context, Ui, WindowFlags};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Theme {
    Dark,
    Light,
    Classic,
}

/// The demo window and the ones that can be opened from it, along with everything that can be
/// changed in them.
#[derive(Debug)]
pub struct Demo {
    theme: Theme,
    rounded: bool,
    borders: bool,
    font_scale: f32,
    config: Config,
    flags: WindowFlags,
    widgets: widgets::Widgets,
    layout: layout::Layout,
    windows: windows::Windows,
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

impl Demo {
    pub fn new() -> Self {
        Self {
            theme: Theme::Dark,
            rounded: false,
            borders: false,
            font_scale: 1.0,
            config: Config::default(),
            flags: WindowFlags::empty(),
            widgets: Default::default(),
            layout: Default::default(),
            windows: Default::default(),
        }
    }

    /// Applies the style and the configuration that were chosen in the demo window. Call it
    /// before each frame.
    pub fn configure(&self, ctx: &mut Context) {
        let mut style = match self.theme {
            Theme::Dark => Style::dark(),
            Theme::Light => Style::light(),
            Theme::Classic => Style::classic(),
        };
        if self.rounded {
            style.window_rounding = 8.0;
            style.child_rounding = 5.0;
            style.frame_rounding = 4.0;
        }
        if self.borders {
            style.frame_border_size = 1.0;
        }
        style.font_scale = self.font_scale;
        *ctx.style_mut() = style;
        ctx.config_mut().clone_from(&self.config);
    }

    pub fn show(&mut self, ui: &mut Ui) {
        ui.window("ur-gui demo")
            .default_pos([40.0, 20.0])
            .default_size([420.0, 640.0])
            .flags(self.flags)
            .show(|ui| self.content(ui));
        self.windows.show(ui);
    }

    fn content(&mut self, ui: &mut Ui) {
        ui.text("ur-gui says hello!");

        ui.separator_text("Windows");
        self.windows.menu(ui);

        ui.separator_text("Style");
        ui.radio_value("Dark", &mut self.theme, Theme::Dark);
        ui.same_line();
        ui.radio_value("Light", &mut self.theme, Theme::Light);
        ui.same_line();
        ui.radio_value("Classic", &mut self.theme, Theme::Classic);
        ui.checkbox("Rounded", &mut self.rounded);
        ui.same_line();
        ui.checkbox("Borders", &mut self.borders);
        ui.align_text_to_frame();
        ui.text("Font scale");
        ui.same_line();
        if ui.button("-") {
            self.font_scale = (self.font_scale - 0.1).max(0.5);
        }
        ui.same_line();
        ui.text_fmt(format_args!("{:.0} %", self.font_scale * 100.0));
        ui.same_line();
        if ui.button("+") {
            self.font_scale = (self.font_scale + 0.1).min(2.0);
        }

        ui.separator_text("Configuration");
        let config = &mut self.config;
        ui.checkbox("Smooth scrolling", &mut config.smooth_scrolling);
        ui.checkbox(
            "Move windows from anywhere",
            &mut config.move_windows_from_anywhere,
        );
        ui.checkbox(
            "Resize windows from edges",
            &mut config.resize_windows_from_edges,
        );
        ui.checkbox(
            "Scrollbars scroll by page",
            &mut config.scrollbar_scrolls_by_page,
        );

        ui.separator_text("This window");
        for (label, flag) in [
            ("No title bar", WindowFlags::NO_TITLE_BAR),
            ("No scrollbar", WindowFlags::NO_SCROLLBAR),
            ("No move", WindowFlags::NO_MOVE),
            ("No resize", WindowFlags::NO_RESIZE),
            ("No collapse", WindowFlags::NO_COLLAPSE),
            ("No background", WindowFlags::NO_BACKGROUND),
            ("Unsaved document", WindowFlags::UNSAVED_DOCUMENT),
        ] {
            ui.checkbox_flags(label, &mut self.flags, flag);
        }

        self.widgets.show(ui);
        self.layout.show(ui);
    }
}
