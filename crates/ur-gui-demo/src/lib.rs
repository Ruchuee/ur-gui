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

mod docking;
mod layout;
mod lists;
mod looks;
mod popups;
mod tables;
mod values;
mod widgets;
mod windows;

use ur_gui::draw::{Shadow, Subpixels};
use ur_gui::math::Color;
use ur_gui::style::{Col, Style};
use ur_gui::text::Antialiasing;
use ur_gui::{Config, Context, Slider, Ui, ViewportId, WindowFlags};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Theme {
    Dark,
    Light,
    ImGuiDark,
    ImGuiLight,
    ImGuiClassic,
}

impl Theme {
    const ALL: [(&'static str, Self); 5] = [
        ("Dark", Self::Dark),
        ("Light", Self::Light),
        ("Dear ImGui, dark", Self::ImGuiDark),
        ("Dear ImGui, light", Self::ImGuiLight),
        ("Dear ImGui, classic", Self::ImGuiClassic),
    ];

    fn style(self) -> Style {
        match self {
            Self::Dark => Style::dark(),
            Self::Light => Style::light(),
            Self::ImGuiDark => Style::imgui_dark(),
            Self::ImGuiLight => Style::imgui_light(),
            Self::ImGuiClassic => Style::imgui_classic(),
        }
    }
}

/// The demo window and the ones that can be opened from it, along with everything that can be
/// changed in them.
#[derive(Debug)]
pub struct Demo {
    theme: Theme,
    /// Instead of blue, for the themes that have one color.
    accent: Option<Color>,
    has_shadows: bool,
    is_animated: bool,
    antialiasing: Antialiasing,
    font_scale: f32,
    config: Config,
    flags: WindowFlags,
    show_main_menu: bool,
    copies_text: bool,
    /// The header to open next.
    section: Option<&'static str>,
    /// The table to open next.
    table: Option<&'static str>,
    widgets: widgets::Widgets,
    values: values::Values,
    lists: lists::Lists,
    tables: tables::Tables,
    popups: popups::Popups,
    looks: looks::Looks,
    layout: layout::Layout,
    windows: windows::Windows,
    docking: docking::Docking,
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
            accent: None,
            has_shadows: true,
            is_animated: true,
            antialiasing: Antialiasing::Auto,
            font_scale: 1.0,
            config: Config::default(),
            flags: WindowFlags::empty(),
            show_main_menu: false,
            copies_text: false,
            section: None,
            table: None,
            widgets: Default::default(),
            values: Default::default(),
            lists: Default::default(),
            tables: Default::default(),
            popups: Default::default(),
            looks: Default::default(),
            layout: Default::default(),
            windows: Default::default(),
            docking: Default::default(),
        }
    }

    /// Applies the style and the configuration that were chosen in the demo window. Call it
    /// before each frame.
    pub fn configure(&self, ctx: &mut Context) {
        let mut style = match (self.theme, self.accent) {
            (Theme::Dark, Some(accent)) => Style::dark_with_accent(accent),
            (Theme::Light, Some(accent)) => Style::light_with_accent(accent),
            (theme, _) => theme.style(),
        };
        if !self.has_shadows {
            style.window_shadow = Shadow::NONE;
            style.popup_shadow = Shadow::NONE;
        }
        if !self.is_animated {
            style.hover_duration = 0.0;
            style.toggle_duration = 0.0;
            style.open_duration = 0.0;
            style.popup_duration = 0.0;
        }
        style.text_antialiasing = self.antialiasing;
        style.font_scale = self.font_scale;
        *ctx.style_mut() = style;
        // What the user has chosen for color inputs stays.
        let color_edit = ctx.config().color_edit;
        ctx.config_mut().clone_from(&self.config);
        ctx.config_mut().color_edit = color_edit;
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if self.show_main_menu {
            ui.main_menu_bar(|ui| self.popups.file_menu(ui));
        }
        self.docking.show(ui);
        ui.window("ur-gui demo")
            .default_pos([40.0, 20.0])
            .default_size([420.0, 640.0])
            .flags(self.flags)
            .menu_bar()
            .show(|ui| {
                let copies = std::mem::take(&mut self.copies_text);
                let (_, text) = ui.capture_text(copies, |ui| self.content(ui));
                if let Some(text) = text {
                    ui.set_clipboard_text(&text);
                }
            });
        self.windows.show(ui);
    }

    /// The names of the headers in the demo window.
    pub const SECTIONS: [&'static str; 8] = [
        "Configuration",
        "Basic widgets",
        "Numbers, text and colors",
        "Lists, trees and tabs",
        "Tables",
        "Popups and tooltips",
        "Drawing and animation",
        "Layout and scrolling",
    ];

    /// Opens one of the [`SECTIONS`](Self::SECTIONS), as a click on it would.
    pub fn open_section(&mut self, name: &'static str) {
        self.section = Some(name);
    }

    /// The names of what is in the section "Tables".
    pub const TABLES: [&'static str; tables::PARTS.len()] = tables::PARTS;

    /// Opens one of the [`TABLES`](Self::TABLES), along with the section.
    pub fn open_table(&mut self, name: &'static str) {
        self.section = Some("Tables");
        self.table = Some(name);
    }

    /// Opens the example of a dock space, either in a window or behind all others.
    pub fn open_dock_space(&mut self, fills_screen: bool) {
        self.docking.show_space = true;
        self.docking.fills_screen = fills_screen;
    }

    /// Opens the example of documents that are docked in a window.
    pub fn open_documents(&mut self) {
        self.docking.show_documents = true;
    }

    /// Whether "Quit" was chosen in a menu.
    pub fn quits(&self) -> bool {
        self.popups.quits
    }

    fn content(&mut self, ui: &mut Ui) {
        ui.menu_bar(|ui| {
            self.popups.file_menu(ui);
            ui.menu("Windows").show(|ui| {
                self.windows.menu(ui);
                ui.menu_item_toggle("Dock space", &mut self.docking.show_space);
                ui.menu_item_toggle("Documents", &mut self.docking.show_documents);
                ui.separator();
                ui.menu_item_toggle("Main menu bar", &mut self.show_main_menu);
                self.copies_text |= ui.menu_item("Copy this window as text");
            });
        });
        ui.text("ur-gui says hello!");
        ui.spacing();

        if let Some(name) = self.section.take() {
            ui.set_tree_node_open(name, true);
        }
        let [
            configuration,
            widgets,
            values,
            lists,
            tables,
            popups,
            looks,
            layout,
        ] = Self::SECTIONS;
        ui.collapsing_header(configuration, |ui| self.configuration(ui));
        ui.collapsing_header(widgets, |ui| self.widgets.show(ui));
        ui.collapsing_header(values, |ui| self.values.show(ui));
        ui.collapsing_header(lists, |ui| self.lists.show(ui));
        ui.collapsing_header(tables, |ui| {
            ui.with_id("tables", |ui| {
                if let Some(name) = self.table.take() {
                    ui.set_tree_node_open(name, true);
                }
                self.tables.show(ui);
            });
        });
        ui.collapsing_header(popups, |ui| self.popups.show(ui));
        ui.collapsing_header(looks, |ui| self.looks.show(ui));
        ui.collapsing_header(layout, |ui| self.layout.show(ui));
    }

    fn configuration(&mut self, ui: &mut Ui) {
        ui.separator_text("Style");
        let theme = Theme::ALL.iter().find(|(_, theme)| *theme == self.theme);
        ui.combo("Theme", theme.map_or("", |(name, _)| name))
            .show(|ui| {
                for (name, theme) in Theme::ALL {
                    ui.selectable_value(name, &mut self.theme, theme);
                }
            });
        if matches!(self.theme, Theme::Dark | Theme::Light) {
            let mut accent = self
                .accent
                .unwrap_or(self.theme.style().colors[Col::CheckboxSelectedBg]);
            if ui.color_edit("Accent", &mut accent) {
                self.accent = Some(accent);
            }
        }
        ui.checkbox("Shadows", &mut self.has_shadows);
        ui.same_line();
        ui.checkbox("Animations", &mut self.is_animated);
        let mut percent = (self.font_scale * 100.0).round() as i32;
        let slider = Slider::new("Font scale", &mut percent, 50..=200);
        if slider.format("%d %%").show(ui) {
            self.font_scale = percent as f32 / 100.0;
        }

        ui.separator_text("Text");
        for (name, antialiasing) in [
            ("Smooth", Antialiasing::Auto),
            ("Gray only", Antialiasing::Greyscale),
            ("Sharp", Antialiasing::None),
        ] {
            ui.radio_value(name, &mut self.antialiasing, antialiasing);
            ui.same_line();
        }
        ui.new_line();
        let orders = [
            ("As the system says", None),
            ("Red, green, blue", Some(Subpixels::Rgb)),
            ("Blue, green, red", Some(Subpixels::Bgr)),
            ("Not known", Some(Subpixels::Unknown)),
        ];
        let order = &mut self.config.subpixels;
        let current = orders.iter().find(|(_, other)| other == order);
        ui.combo("Stripes", current.map_or("", |(name, _)| name))
            .show(|ui| {
                for (name, option) in orders {
                    ui.selectable_value(name, order, option);
                }
            });
        ui.item_tooltip(
            "How the pixels of the screen are made up. If that is known, smooth text can make use \
             of it, which makes it sharper.",
        );

        let uses_stripes = ui.viewport().subpixels != Subpixels::Unknown;
        ui.text(if uses_stripes && self.antialiasing == Antialiasing::Auto {
            "Text is smoothed for the color stripes of the screen."
        } else {
            "Text does not make use of the color stripes of the screen."
        });

        ui.separator_text("Behavior");
        let config = &mut self.config;
        ui.checkbox("Keyboard navigation", &mut config.keyboard_navigation);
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
        ui.checkbox(
            "Click a drag to type a value",
            &mut config.drag_click_to_input_text,
        );

        ui.separator_text("Docking");
        ui.checkbox("Docking", &mut config.docking);
        ui.disabled(!config.docking, |ui| {
            ui.checkbox("Next to each other", &mut config.docking_splits);
            ui.checkbox("As tabs", &mut config.docking_tabs);
            ui.checkbox("Only with Shift", &mut config.docking_with_shift);
            ui.checkbox("Always show tabs", &mut config.docking_always_tab_bar);
            ui.checkbox(
                "Transparent while dragged",
                &mut config.docking_transparent_window,
            );
        });

        ui.separator_text("Windows outside of the main window");
        ui.checkbox("Let windows leave", &mut config.viewports);
        ui.disabled(!config.viewports, |ui| {
            ui.checkbox("Merge into the main window", &mut config.viewports_merge);
            ui.checkbox("Show in the task bar", &mut config.viewports_task_bar_icon);
            ui.checkbox(
                "With a frame of the system",
                &mut config.viewports_decoration,
            );
            ui.checkbox(
                "In front of the main window",
                &mut config.viewports_default_parent,
            );
            ui.item_tooltip("Only on Windows.");
            ui.checkbox(
                "Take over the focus from the system",
                &mut config.viewports_focus_windows,
            );
        });
        let current = ui.viewport();
        ui.text_fmt(format_args!(
            "This one is in {}, at a scale of {}.",
            if current.id == ViewportId::MAIN {
                "the main window"
            } else {
                "a window of its own"
            },
            current.scale
        ));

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
    }
}
