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

mod about;
mod console;
mod docking;
mod drawing;
mod examples;
mod inputs;
mod layout;
mod lists;
mod looks;
mod more_layout;
mod more_lists;
mod more_widgets;
mod popups;
mod states;
mod style_editor;
mod tables;
mod values;
mod widgets;
mod windows;

pub use about::user_guide;
pub use style_editor::StyleEditor;
use ur_gui::draw::{Shadow, Subpixels};
use ur_gui::math::Color;
use ur_gui::style::{Col, Style};
use ur_gui::text::Antialiasing;
use ur_gui::{Config, Context, NavCursor, Slider, Ui, ViewportId, WindowFlags};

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
    /// That of the theme, as far as nobody has changed it.
    style: Style,
    style_editor: StyleEditor,
    has_shadows: bool,
    is_animated: bool,
    antialiasing: Antialiasing,
    config: Config,
    /// What the context had last. The debug window changes some of it.
    applied: Config,
    flags: WindowFlags,
    show_main_menu: bool,
    show_debug: bool,
    show_style: bool,
    show_about: bool,
    show_console: bool,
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
    console: console::Console,
    drawing: drawing::Drawing,
    examples: examples::Examples,
    inputs: inputs::Inputs,
    more_layout: more_layout::MoreLayout,
    more_lists: more_lists::MoreLists,
    more_widgets: more_widgets::More,
    states: states::States,
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

impl Demo {
    pub fn new() -> Self {
        let style = Theme::Dark.style();
        Self {
            theme: Theme::Dark,
            accent: None,
            style_editor: StyleEditor::new(&style),
            style,
            has_shadows: true,
            is_animated: true,
            antialiasing: Antialiasing::Auto,
            config: Config::default(),
            applied: Config::default(),
            flags: WindowFlags::empty(),
            show_main_menu: false,
            show_debug: false,
            show_style: false,
            show_about: false,
            show_console: false,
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
            console: Default::default(),
            drawing: Default::default(),
            examples: Default::default(),
            inputs: Default::default(),
            more_layout: Default::default(),
            more_lists: Default::default(),
            more_widgets: Default::default(),
            states: Default::default(),
        }
    }

    /// Applies the style and the configuration that were chosen in the demo window. Call it
    /// before each frame.
    pub fn configure(&mut self, ctx: &mut Context) {
        let mut style = self.style.clone();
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
        *ctx.style_mut() = style;

        // What was changed elsewhere stays: what the user has chosen for color inputs, and the
        // options of the debug window.
        let (now, last, config) = (ctx.config(), &self.applied, &mut self.config);
        if now.color_edit != last.color_edit {
            config.color_edit = now.color_edit;
        }
        if now.highlight_id_conflicts != last.highlight_id_conflicts {
            config.highlight_id_conflicts = now.highlight_id_conflicts;
        }
        if now.ignore_focus_loss != last.ignore_focus_loss {
            config.ignore_focus_loss = now.ignore_focus_loss;
        }
        if now.draw_mouse_cursor != last.draw_mouse_cursor {
            config.draw_mouse_cursor = now.draw_mouse_cursor;
        }
        ctx.config_mut().clone_from(&self.config);
        self.applied.clone_from(&self.config);
    }

    /// Starts over with the style of the theme.
    fn reset_style(&mut self) {
        let scale = self.style.font_scale;
        self.style = match (self.theme, self.accent) {
            (Theme::Dark, Some(accent)) => Style::dark_with_accent(accent),
            (Theme::Light, Some(accent)) => Style::light_with_accent(accent),
            (theme, _) => theme.style(),
        };
        self.style.font_scale = scale;
        self.style_editor = StyleEditor::new(&self.style);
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
        self.examples.show(ui);
        if self.show_console {
            self.console.show(ui, &mut self.show_console);
        }
        if self.show_about {
            about::window(ui, &mut self.show_about);
        }
        if self.show_style {
            ui.window("Style editor")
                .default_size([460.0, 480.0])
                .open(&mut self.show_style)
                .show(|ui| self.style_editor.show(ui, &mut self.style));
        }
        ui.debug_window(&mut self.show_debug);
    }

    /// The names of the headers in the demo window.
    pub const SECTIONS: [&'static str; 10] = [
        "Help",
        "Configuration",
        "Basic widgets",
        "Numbers, text and colors",
        "Lists, trees and tabs",
        "Tables",
        "Popups and tooltips",
        "Drawing and animation",
        "Layout and scrolling",
        "Mouse, keyboard and focus",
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

    /// Opens the window that shows the state of ur-gui.
    pub fn open_debug_window(&mut self) {
        self.show_debug = true;
    }

    /// Opens the window for changing the style.
    pub fn open_style_editor(&mut self) {
        self.show_style = true;
    }

    /// Opens the examples of what an application could look like, apart from those that cover
    /// everything.
    pub fn open_examples(&mut self) {
        self.show_console = true;
        self.show_about = true;
        self.examples.open();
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
                ui.separator();
                ui.menu_item_toggle("Console", &mut self.show_console);
                self.examples.menu(ui);
                ui.menu_item_toggle("Dock space", &mut self.docking.show_space);
                ui.menu_item_toggle("Documents", &mut self.docking.show_documents);
                ui.separator();
                ui.menu_item_toggle("Main menu bar", &mut self.show_main_menu);
                self.copies_text |= ui.menu_item("Copy this window as text");
            });
            ui.menu("Tools").show(|ui| {
                ui.menu_item_toggle("Debug window", &mut self.show_debug);
                if ui.menu_item("Pick a widget") {
                    self.show_debug = true;
                    ui.pick_item();
                }
                ui.menu_item_toggle("Style editor", &mut self.show_style);
                ui.menu_item_toggle("About ur-gui", &mut self.show_about);
            });
        });
        ui.text("ur-gui says hello!");
        ui.spacing();

        if let Some(name) = self.section.take() {
            ui.set_tree_node_open(name, true);
        }
        let [
            help,
            configuration,
            widgets,
            values,
            lists,
            tables,
            popups,
            looks,
            layout,
            inputs,
        ] = Self::SECTIONS;
        ui.collapsing_header(help, |ui| {
            ui.separator_text("For users");
            user_guide(ui);
            ui.separator_text("For programmers");
            ui.bullet_text("This window is made by the crate ur-gui-demo. Its code shows how to use all of it.");
            ui.bullet_text("Tools > Pick a widget finds the line that makes a widget.");
            ui.bullet_text("Tools > Debug window shows what goes on inside.");
        });
        ui.collapsing_header(configuration, |ui| self.configuration(ui));
        ui.collapsing_header(widgets, |ui| {
            self.widgets.show(ui);
            ui.separator_text("More");
            self.more_widgets.show(ui);
            self.states.show(ui);
        });
        ui.collapsing_header(values, |ui| self.values.show(ui));
        ui.collapsing_header(lists, |ui| {
            self.lists.show(ui);
            ui.separator_text("More");
            self.more_lists.show(ui);
        });
        ui.collapsing_header(tables, |ui| {
            ui.with_id("tables", |ui| {
                if let Some(name) = self.table.take() {
                    ui.set_tree_node_open(name, true);
                }
                self.tables.show(ui);
            });
        });
        ui.collapsing_header(popups, |ui| self.popups.show(ui));
        ui.collapsing_header(looks, |ui| {
            self.looks.show(ui);
            ui.separator_text("Drawing");
            self.drawing.show(ui);
        });
        ui.collapsing_header(layout, |ui| {
            self.layout.show(ui);
            ui.separator_text("More");
            self.more_layout.show(ui);
        });
        ui.collapsing_header(inputs, |ui| self.inputs.show(ui));
    }

    fn configuration(&mut self, ui: &mut Ui) {
        ui.separator_text("Style");
        let theme = Theme::ALL.iter().find(|(_, theme)| *theme == self.theme);
        let mut chosen = self.theme;
        ui.combo("Theme", theme.map_or("", |(name, _)| name))
            .show(|ui| {
                for (name, theme) in Theme::ALL {
                    ui.selectable_value(name, &mut chosen, theme);
                }
            });
        if chosen != self.theme {
            self.theme = chosen;
            self.reset_style();
        }
        if matches!(self.theme, Theme::Dark | Theme::Light) {
            let mut accent = self
                .accent
                .unwrap_or(self.theme.style().colors[Col::CheckboxSelectedBg]);
            if ui.color_edit("Accent", &mut accent) {
                self.accent = Some(accent);
                self.reset_style();
            }
        }
        ui.checkbox("Shadows", &mut self.has_shadows);
        ui.same_line();
        ui.checkbox("Animations", &mut self.is_animated);
        ui.same_line();
        if ui.button("Change more...") {
            self.show_style = true;
        }
        let mut percent = (self.style.font_scale * 100.0).round() as i32;
        let slider = Slider::new("Font scale", &mut percent, 50..=200);
        if slider.format("%d %%").show(ui) {
            self.style.font_scale = percent as f32 / 100.0;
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
        ui.checkbox(
            "Blinking cursor in text",
            &mut config.input_text_cursor_blink,
        );
        ui.checkbox(
            "Go on typing after Enter",
            &mut config.input_text_enter_keeps_active,
        );
        ui.checkbox(
            "Ctrl+C copies a window as text",
            &mut config.copy_windows_as_text,
        );
        ui.checkbox("Draw the mouse cursor", &mut config.draw_mouse_cursor);

        ui.separator_text("Keyboard navigation");
        ui.disabled(!config.keyboard_navigation, |ui| {
            ui.checkbox(
                "It keeps the keyboard for itself",
                &mut config.navigation_captures_keyboard,
            );
            ui.checkbox(
                "It moves the mouse, too",
                &mut config.navigation_moves_mouse,
            );
            ui.checkbox(
                "Escape takes the focus from the item",
                &mut config.escape_clears_item_focus,
            );
            ui.checkbox(
                "Escape takes the focus from the window",
                &mut config.escape_clears_window_focus,
            );
            ui.text("The focus is marked");
            for (name, mode) in [
                ("While it is used", NavCursor::Auto),
                ("Always", NavCursor::Always),
                ("Never", NavCursor::Manual),
            ] {
                ui.same_line();
                ui.radio_value(name, &mut config.nav_cursor, mode);
            }
        });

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
