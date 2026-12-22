//! The window that shows the state of ur-gui.
//!
//! Ported from `ShowMetricsWindow`, `ShowDebugLogWindow` and `ShowIDStackToolWindow` in `imgui.cpp`.

use std::collections::VecDeque;

use super::{Entry, HIGHLIGHT, LogEvents, shown_flags, shown_id, shown_rect, shown_vec};
use crate::Ui;
use crate::draw::DrawData;
use crate::input::Modifiers;
use crate::math::{Color, Rect, Vec2, vec2};
use crate::nav::NavLayer;
use crate::style::Col;
use crate::tables::TableRect;
use crate::viewport::ViewportId;
use crate::window::WindowRect;
use crate::{Column, InputText, InputTextFlags, Plot, TableFlags, WindowFlags};

/// How many frames are remembered.
const HISTORY: usize = 120;

const WINDOW: &str = "ur-gui debug";
const ITEM_TAB: &str = "Item###ur-gui debug item";

type ShowTab = fn(&mut Ui);

/// Each is a window of its own, which is docked in the first one until somebody pulls it out.
const TABS: [(&str, ShowTab); 9] = [
    ("Overview###ur-gui debug overview", Ui::debug_overview),
    (ITEM_TAB, Ui::debug_item),
    ("Windows###ur-gui debug windows", Ui::debug_windows),
    ("State###ur-gui debug state", Ui::debug_state),
    ("Input###ur-gui debug input", Ui::debug_input),
    ("Drawing###ur-gui debug drawing", Ui::debug_drawing),
    ("Text###ur-gui debug text", Ui::debug_text),
    ("Settings###ur-gui debug settings", Ui::debug_settings),
    ("Log###ur-gui debug log", Ui::debug_log),
];

/// What was chosen in the window.
#[derive(Debug, Default)]
pub(crate) struct View {
    pub(super) shows_mesh: bool,
    pub(super) hides_bounds: bool,
    pub(super) inspected_text: String,
    pub(super) shown_size: usize,
    shows_order: bool,
    window_rects: Option<WindowRect>,
    table_rects: Option<TableRect>,
    shows_dock_nodes: bool,
    settings: Option<String>,
    build_times: VecDeque<f32>,
    /// A group that was finished in this frame, while they should be shown.
    pub(super) shows_groups: bool,
    pub(super) groups: Vec<(ViewportId, Rect)>,
}

impl Ui {
    /// A window for finding out what is going on in the user interface: which windows and widgets
    /// there are, where in the source code a widget comes from, what is drawn, what the mouse and
    /// the keyboard do, and a log of what has happened. It is shown while `open` is true, and closing
    /// it sets that to false.
    ///
    /// ```
    /// # let mut ctx = ur_gui::Context::new();
    /// # let mut shows_debug = true;
    /// use ur_gui::input::Key;
    ///
    /// ctx.frame(|ui| {
    ///     if ui.input().is_key_pressed(Key::F12) {
    ///         shows_debug = !shows_debug;
    ///     }
    ///     ui.debug_window(&mut shows_debug);
    /// });
    /// ```
    ///
    /// It has a tab for each topic. They are docked windows, so each can be pulled out.
    pub fn debug_window(&mut self, open: &mut bool) {
        if !*open {
            return;
        }
        let docks = self.config.docking;
        self.window(WINDOW)
            .default_size([680.0, 520.0])
            .flags(WindowFlags::NO_DOCKING)
            .open(open)
            .show(|ui| {
                if docks {
                    let mut names = TABS.iter().map(|(name, _)| name);
                    ui.dock_space("tabs")
                        .default_layout(|layout| {
                            names.by_ref().for_each(|name| {
                                layout.add(layout.center(), name);
                            });
                        })
                        .show();
                } else {
                    ui.tab_bar("tabs").show(|ui| {
                        for (name, show) in TABS {
                            ui.tab(name).show(show);
                        }
                    });
                }
            });
        if docks {
            for (name, show) in TABS {
                self.window(name).default_size([480.0, 360.0]).show(show);
            }
        }
        self.draw_debug_overlays();
    }

    fn debug_overview(&mut self) {
        self.debug.snapshot.wants_counts = true;
        let counts = self.debug.snapshot.counts;
        let times = &mut self.debug.view.build_times;
        if times.len() == HISTORY {
            times.pop_front();
        }
        times.push_back(counts.build_time);
        let times: Vec<f32> = times.iter().copied().collect();
        let average = times.iter().sum::<f32>() / times.len().max(1) as f32;
        let shown = self.windows.iter().filter(|window| window.was_active);
        let shown = shown.count();

        self.text_fmt(format_args!("ur-gui {}", crate::VERSION));
        self.text_fmt(format_args!(
            "{:.2} ms to build a frame, {average:.2} ms on average",
            counts.build_time
        ));
        self.text_fmt(format_args!(
            "{:.1} ms since the last frame",
            self.delta_time * 1000.0
        ));
        Plot::lines("##times", &times)
            .size([-1.0, 48.0])
            .range(0.0..=times.iter().copied().fold(1.0, f32::max))
            .show(self);
        self.text_fmt(format_args!(
            "{} vertices, {} triangles, {} draw calls, {shown} windows",
            counts.vertices,
            counts.indices / 3,
            counts.commands
        ));
        self.text_fmt(format_args!(
            "{} texture updates, {} bytes",
            counts.uploads, counts.uploaded_bytes
        ));
        self.item_tooltip("New glyphs, icons and images that were sent to the graphics card.");

        self.separator_text("Look for");
        if self.button("Pick a widget") {
            self.pick_item();
            self.focus_window(ITEM_TAB);
        }
        self.item_tooltip(
            "The next click chooses a widget, and shows where in the code it is made.",
        );

        self.separator_text("Draw over all windows");
        let mut view = std::mem::take(&mut self.debug.view);
        self.checkbox("The order of windows", &mut view.shows_order);
        self.choose_rect(
            "Rectangles of windows",
            &mut view.window_rects,
            &WindowRect::ALL,
        );
        self.choose_rect(
            "Rectangles of tables",
            &mut view.table_rects,
            &TableRect::ALL,
        );
        self.checkbox("Rectangles of groups", &mut view.shows_groups);
        self.checkbox(
            "The dock node under the mouse, with Ctrl",
            &mut view.shows_dock_nodes,
        );
        self.debug.view = view;

        self.separator_text("Behavior");
        let mut config = std::mem::take(&mut self.config);
        self.checkbox(
            "Explain widgets with the same ID",
            &mut config.highlight_id_conflicts,
        );
        self.checkbox(
            "Ignore that the focus was lost",
            &mut config.ignore_focus_loss,
        );
        self.item_tooltip("Keys stay down while the application is stopped in a debugger.");
        self.checkbox("Draw the mouse cursor", &mut config.draw_mouse_cursor);
        self.config = config;
    }

    fn choose_rect<T: Copy + Default + PartialEq>(
        &mut self,
        label: &str,
        chosen: &mut Option<T>,
        all: &[(&str, T)],
    ) {
        let mut is_on = chosen.is_some();
        if self.checkbox(label, &mut is_on) {
            *chosen = is_on.then(T::default);
        }
        let Some(chosen) = chosen else {
            return;
        };
        self.same_line();
        self.with_id(label, |ui| {
            let name = all.iter().find(|(_, kind)| kind == chosen);
            let name = name.map_or("", |(name, _)| name);
            ui.with_item_width(-1.0, |ui| {
                ui.combo("##kind", name).show(|ui| {
                    for &(name, kind) in all {
                        ui.selectable_value(name, chosen, kind);
                    }
                });
            });
        });
    }

    /// What is known about one widget: how its ID was made, and where it comes from.
    fn debug_item(&mut self) {
        self.debug.ids.want();
        if self.button(if self.debug.picker.is_on {
            "Click a widget..."
        } else {
            "Pick a widget"
        }) {
            self.pick_item();
        }
        if self.debug.picker.picked.is_some() {
            self.same_line();
            if self.button("Forget it") {
                self.debug.picker.picked = None;
            }
        }
        let picked = self.debug.picker.picked.clone();
        let hovered = self.items.hovered_previous.or(self.items.active);
        let Some(id) = picked.as_ref().map(|picked| picked.id).or(hovered) else {
            self.text_wrapped(
                "Point at a widget to see how its ID is made. Pick one to see where in the code it \
                 comes from.",
            );
            return;
        };

        self.separator_text("ID");
        self.text_with_id(&shown_id(Some(id)));
        let path = self.id_path(id);
        self.table(
            "path",
            &[Column::new("ID").fit(), Column::new("Made of").stretch(1.0)],
        )
        .flags(TableFlags::BORDERS)
        .show(|ui| {
            ui.table_headers_row();
            for step in &path {
                ui.next_column();
                ui.text(&shown_id(Some(step.id)));
                ui.next_column();
                ui.text(step.name.as_deref().unwrap_or("(not known)"));
            }
        });
        if self.small_button("Copy the path") {
            let names = path.iter().map(|step| step.name.as_deref().unwrap_or("?"));
            let text = names.collect::<Vec<_>>().join(" / ");
            self.set_clipboard_text(&text);
        }

        let Some(picked) = picked else {
            return;
        };
        self.separator_text("Where it comes from");
        self.text_fmt(format_args!(
            "In the window {:?}, at {}",
            picked.window,
            shown_rect(picked.rect)
        ));
        match picked.callers.as_deref() {
            None => self.text_disabled("It has not been shown again since."),
            Some([]) => self.text_wrapped(
                "The call stack has no names. They are only there if the program was built with \
                 debug information.",
            ),
            Some(callers) => {
                let mut text = String::new();
                for (i, caller) in callers.iter().enumerate() {
                    let place = caller.place.as_deref().unwrap_or("no file is known");
                    text += &format!("{place}  {}\n", caller.function);
                    // The first one is what most people are looking for.
                    let color = self.color(if i == 0 { Col::Text } else { Col::TextDisabled });
                    self.text_colored(color, place);
                    self.item_tooltip(&caller.function);
                }
                if self.small_button("Copy the places") {
                    self.set_clipboard_text(&text);
                }
            }
        }
    }

    fn debug_windows(&mut self) {
        let mut entries = self.windows.describe_all();
        let mut others = Entry::default();
        others.group("Viewports", self.describe_viewports());
        let monitors = self.viewports.monitors.iter().enumerate();
        let monitors = monitors.map(|(i, monitor)| {
            let mut entry = Entry::new(format!(
                "{i}: {}, {} pixels per unit",
                shown_rect(monitor.rect),
                monitor.scale
            ));
            entry.line(format!("For windows: {}", shown_rect(monitor.work_rect)));
            entry.line(format!("Stripes: {:?}", monitor.subpixels));
            entry
        });
        others.group("Monitors", monitors);
        entries.extend(others.into_children());
        self.show_entries(&entries, false);
        self.separator_text("Map");
        self.debug_map();
    }

    /// All monitors, viewports and windows, much smaller.
    ///
    /// Ported from `RenderViewportsThumbnails`.
    fn debug_map(&mut self) {
        let monitors = self.viewports.monitors.iter();
        let monitors: Vec<_> = monitors.map(|monitor| monitor.rect).collect();
        let viewports: Vec<_> = self.viewports.iter().map(|v| v.rect()).collect();
        let all = monitors.iter().chain(&viewports).copied();
        let Some(bounds) = all.reduce(|a, b| a.union(b)) else {
            return;
        };
        let scale = (self.available_size().x / bounds.width().max(1.0)).min(0.2);
        let origin = self.cursor_pos();
        let place = |rect: Rect| {
            Rect::from_min_size(
                origin + (rect.min - bounds.min) * scale,
                rect.size() * scale,
            )
        };
        let monitors: Vec<_> = monitors.into_iter().map(place).collect();
        let viewports: Vec<_> = viewports.into_iter().map(place).collect();
        let windows: Vec<_> = self
            .windows
            .iter()
            .filter(|window| window.was_active && !window.is_child && window.parent.is_none())
            .map(|window| {
                let title = place(window.title_bar_rect());
                (place(window.rect()), title, window.name.clone())
            })
            .collect();
        let color = |ui: &Self, col| ui.color(col);
        let (border, back, title, text) = (
            color(self, Col::Border),
            color(self, Col::WindowBg).multiply_alpha(0.6),
            color(self, Col::TitleBgActive),
            color(self, Col::Text),
        );
        let size = (self.font.size * 0.6).max(6.0);
        let mut p = self.draw_list();
        for rect in monitors {
            p.rect(rect).stroke(border, 1.0);
        }
        for rect in viewports {
            p.rect(rect).stroke(text, 1.0);
            p.with_clip_rect(rect, |p| {
                for (rect, bar, name) in &windows {
                    p.rect(*rect).fill(back);
                    p.rect(*bar).fill(title);
                    p.rect(*rect).stroke(border, 1.0);
                    p.text(rect.min + vec2(2.0, 0.0), crate::id::visible_label(name))
                        .size(size)
                        .clip_rect(*rect)
                        .fill(text);
                }
            });
        }
        self.dummy(bounds.size() * scale);
    }

    fn describe_viewports(&self) -> Vec<Entry> {
        let describe = |viewport: &crate::viewport::ViewportState| {
            let window = viewport.window.map(|idx| self.windows[idx].name.as_str());
            let mut entry = Entry::new(format!(
                "{:?}{}",
                viewport.id,
                window.map_or_else(String::new, |name| format!(" for {name:?}"))
            ))
            .area(Some(viewport.id), viewport.rect().expand(vec2(-2.0, -2.0)));
            entry.line(format!("At {}", shown_rect(viewport.rect())));
            entry.line(format!(
                "On monitor {:?}, {} pixels per unit, stripes: {:?}",
                viewport.monitor,
                viewport.grid.density(),
                viewport.subpixels
            ));
            entry.line(format!("Flags: {}", shown_flags(viewport.flags)));
            entry.line(format!("Belongs to {:?}", viewport.parent));
            entry
        };
        self.viewports.iter().map(describe).collect()
    }

    fn debug_state(&mut self) {
        let mut entries = vec![
            self.windows.describe_state(),
            self.describe_items(),
            self.describe_nav(),
            self.describe_popups(),
            self.drag_drop.describe(),
            self.multi_select.describe(),
            self.text_edit.describe(),
        ];
        let frame = self.frame_count;
        let mut lists = Entry::default();
        lists.group("Tables", self.tables.describe(&self.windows, frame));
        let bars = self.tab_bars.iter();
        lists.group("Tab bars", bars.map(|(id, bar)| bar.describe(id, frame)));
        lists.group("Dock nodes", self.dock.describe(&self.windows, frame));
        entries.extend(lists.into_children());
        self.show_entries(&entries, false);
    }

    fn describe_items(&self) -> Entry {
        let items = &self.items;
        let mut entry = Entry::new("Items");
        let window = items
            .active_window
            .map(|idx| self.windows[idx].name.as_str());
        entry.line(format!(
            "In use: {}, in the window {window:?}",
            shown_id(items.active)
        ));
        let uses = [
            (items.active_uses_keyboard, "takes the whole keyboard"),
            (items.active_by_keyboard, "started with the keyboard"),
            (items.active_allows_overlap, "others can be hovered"),
            (items.active_was_edited, "changed"),
        ];
        let uses: Vec<_> = uses.iter().filter(|u| u.0).map(|u| u.1).collect();
        if !uses.is_empty() {
            entry.line(uses.join(", "));
        }
        entry.line(format!(
            "Under the mouse: {}, for {:.2} s",
            shown_id(items.hovered_previous),
            items.hovered_time
        ));
        entry.line(format!("With the focus: {}", shown_id(items.focused)));
        entry
    }

    fn describe_nav(&self) -> Entry {
        let nav = &self.nav;
        let mut entry = Entry::new("Keyboard navigation");
        entry.line(format!(
            "In the {} of the focused window, scope {}",
            match nav.layer {
                NavLayer::Main => "content",
                NavLayer::Menu => "menu bar",
            },
            shown_id(nav.scope)
        ));
        entry.line(format!(
            "The focus is {}marked, and {} what is hovered",
            if nav.cursor_visible { "" } else { "not " },
            if nav.overrides_mouse {
                "decides"
            } else {
                "does not decide"
            }
        ));
        entry.line(format!(
            "Pressed: {}, how: {}",
            shown_id(nav.activate),
            shown_flags(nav.activate_flags)
        ));
        entry.line(format!("Last selected item: {:?}", nav.last_selection));
        let target = nav.windowing.target;
        let target = target.map(|idx| self.windows[idx].name.as_str());
        entry.line(format!("Chosen with Ctrl+Tab: {target:?}"));
        entry
    }

    fn debug_input(&mut self) {
        let mut entries = self.input.describe();
        entries.push(self.router.describe());
        self.show_entries(&entries, true);
        self.separator_text("Keys");
        self.debug_keyboard();
    }

    fn debug_settings(&mut self) {
        if self.button("Look at the settings") {
            self.debug.view.settings = Some(self.save_settings());
        }
        self.item_tooltip("As they would be saved now.");
        self.same_line();
        if self.button("Forget all") {
            self.load_settings("");
            self.settings.windows.clear();
            self.settings.tables.clear();
            self.mark_settings_dirty();
        }
        self.item_tooltip("Windows stay where they are, until the application starts again.");
        self.text(&match self.settings.save_in {
            Some(rest) => format!("Changed, will be saved in {rest:.1} s"),
            None => "Nothing has changed since they were saved".to_owned(),
        });
        let mut entries = Entry::default();
        let windows = self.settings.windows.iter().map(|(id, window)| {
            Entry::new(format!(
                "{:?} {}, at {}, size {}{}",
                window.name,
                shown_id(Some(id)),
                window.pos.map_or_else(|| "?".into(), shown_vec),
                window.size.map_or_else(|| "?".into(), shown_vec),
                window.dock_id.map_or_else(String::new, |id| {
                    format!(", docked in {}", shown_id(Some(id)))
                })
            ))
        });
        entries.group("Windows", windows);
        let tables = self.settings.tables.iter();
        let tables = tables
            .map(|(id, table)| Entry::new(format!("{:?} {}", table.name, shown_id(Some(id)))));
        entries.group("Tables", tables);
        let handlers = self.settings.handlers.iter();
        let handlers = handlers.map(|handler| Entry::new(handler.section()));
        entries.group("Of the application", handlers);
        self.show_entries(&entries.into_children(), false);
        if let Some(mut settings) = self.debug.view.settings.take() {
            InputText::new("##settings", &mut settings)
                .multiline([-1.0, -1.0])
                .flags(InputTextFlags::READ_ONLY)
                .show(self);
            self.debug.view.settings = Some(settings);
        }
    }

    fn debug_log(&mut self) {
        let mut events = self.debug.log.events;
        let mut all = events.contains(LogEvents::USUAL);
        if self.checkbox("All", &mut all) {
            events.set(LogEvents::USUAL, all);
        }
        self.item_tooltip("Except for those that fill the log in every frame.");
        for (name, event) in LogEvents::all().iter_names() {
            let label = name[..1].to_owned() + &name[1..].to_lowercase();
            // As many in a line as there is room for.
            let width = self.frame_height() + self.style.item_inner_spacing.x;
            let width = width + self.text_size(&label).x;
            let used = self.items.last.rect.max.x + self.style.item_spacing.x;
            let right = self.windows[self.current_window()].work_rect.max.x;
            if used + width < right {
                self.same_line();
            }
            self.checkbox_flags(&label, &mut events, event);
        }
        self.debug.log.events = events;
        if self.small_button("Clear") {
            self.debug.log.clear();
        }
        self.same_line();
        if self.small_button("Copy") {
            let lines: Vec<_> = self.debug.log.lines().iter().map(String::as_str).collect();
            let text = lines.join("\n");
            self.set_clipboard_text(&text);
        }
        self.same_line();
        let mut to_stderr = self.debug.log.to_stderr;
        self.checkbox("Also write to the terminal", &mut to_stderr);
        self.debug.log.to_stderr = to_stderr;

        self.child("lines")
            .border()
            .window_flags(WindowFlags::HORIZONTAL_SCROLLBAR)
            .show(|ui| {
                // Looking at the log should not add to it.
                let events = std::mem::replace(&mut ui.debug.log.events, LogEvents::empty());
                let is_at_end = ui.scroll().y >= ui.max_scroll().y;
                let count = ui.debug.log.lines().len();
                let mut clipper = ui.clipper(count);
                while let Some(range) = clipper.step(ui) {
                    for i in range {
                        let line = ui.debug.log.lines().get(i).cloned();
                        ui.text_with_id(&line.unwrap_or_default());
                    }
                }
                if is_at_end {
                    ui.scroll_here_y(1.0);
                }
                ui.debug.log.events = events;
            });
    }

    fn draw_debug_overlays(&mut self) {
        let view = &self.debug.view;
        let red = Color::rgb(1.0, 0.0, 0.5);
        let mut rects: Vec<(ViewportId, Rect)> = Vec::new();
        let shown = || self.windows.iter().filter(|window| window.was_active);
        if let Some(kind) = view.window_rects {
            rects.extend(
                shown().filter_map(|window| Some((window.viewport?, window.rect_of_kind(kind)))),
            );
        }
        if let Some(kind) = view.table_rects {
            rects.extend(self.tables.all_rects(kind, &self.windows, self.frame_count));
        }
        rects.extend(&view.groups);
        let mut orders: Vec<(ViewportId, Vec2, String)> = Vec::new();
        if view.shows_order {
            let shown = shown().filter(|window| !window.is_child);
            orders.extend(shown.filter_map(|window| {
                Some((window.viewport?, window.pos, window.begin_order.to_string()))
            }));
        }
        let modifiers = self.input.modifiers();
        let node = (view.shows_dock_nodes && modifiers.contains(Modifiers::CTRL))
            .then(|| {
                let viewport = self.viewports.mouse;
                let pos = self.input.mouse_pos()?;
                let found = self
                    .dock
                    .node_at(pos, viewport, &self.windows, self.frame_count)?;
                Some((viewport, found))
            })
            .flatten();
        self.debug.view.groups.clear();

        for (viewport, rect) in rects {
            if self.viewports.get(viewport).is_some() {
                self.foreground_of(viewport).rect(rect).stroke(red, 1.0);
            }
        }
        for (viewport, pos, order) in orders {
            self.draw_debug_label(viewport, pos, &order, red);
        }
        if let Some((viewport, (id, rect, depth))) = node {
            let rect = rect.expand(Vec2::splat(-3.0 * depth as f32));
            self.foreground_of(viewport)
                .rect(rect)
                .stroke(HIGHLIGHT, 2.0);
            let text = format!(
                "{}\nDepth {depth}\n{}",
                shown_id(Some(id)),
                shown_rect(rect)
            );
            self.draw_debug_label(viewport, rect.min, &text, Color::rgb(0.1, 0.4, 0.1));
        }
    }

    fn draw_debug_label(&mut self, viewport: ViewportId, pos: Vec2, text: &str, back: Color) {
        let font = self.font;
        let mut p = self.foreground_of(viewport);
        let size = p.text(pos, text).font(font.id).size(font.size).measure();
        let padding = vec2(3.0, 1.0);
        p.rect(Rect::from_min_size(pos, size + padding * 2.0))
            .fill(back);
        p.text(pos + padding, text)
            .font(font.id)
            .size(font.size)
            .fill(Color::WHITE);
    }

    /// The last frame, for looking at it while the next one is made.
    pub(super) fn last_drawing(&mut self) -> Vec<(ViewportId, DrawData)> {
        self.debug.snapshot.wants_drawing = true;
        std::mem::take(&mut self.debug.snapshot.drawing)
    }
}
