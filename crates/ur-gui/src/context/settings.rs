//! What the user has arranged, as text in the style of an INI file.
//!
//! Ported from `imgui.cpp`, "SETTINGS". Not carried over: discarding entries that have not been
//! used for months. The IDs of child windows are written out, because a name would not
//! be enough to find them again.

use std::fmt::Write;

use super::Ui;
use crate::id::Id;
use crate::math::{Vec2, vec2};
use crate::tables::TableSettings;

/// Saves and restores settings of the application along with those of ur-gui. See
/// [`Context::add_settings_handler`](super::Context::add_settings_handler).
///
/// Settings consist of entries with a section, a name and any number of lines:
///
/// ```text
/// [Editor][main.rs]
/// Zoom=1.5
/// ```
pub trait SettingsHandler: Send {
    /// The first part of the header of the entries this handler takes care of.
    fn section(&self) -> &str;

    /// Restores an entry.
    fn read(&mut self, name: &str, lines: &mut dyn Iterator<Item = &str>);

    /// Writes all entries.
    fn write(&self, out: &mut SettingsWriter<'_>);
}

/// Receives the entries of a [`SettingsHandler`]. After the header, lines are written with
/// [`writeln!`].
#[derive(Debug)]
pub struct SettingsWriter<'a> {
    section: &'a str,
    text: &'a mut String,
}

impl<'a> SettingsWriter<'a> {
    pub(crate) fn new(section: &'a str, text: &'a mut String) -> Self {
        Self { section, text }
    }

    /// Starts an entry. The name must not contain a line break.
    pub fn entry(&mut self, name: &str) -> &mut Self {
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        // Writing to a string does not fail.
        let _ = writeln!(self.text, "[{}][{name}]", self.section);
        self
    }
}

impl Write for SettingsWriter<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.text.write_str(s)
    }
}

/// What is saved of a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct WindowSettings {
    pub name: String,
    pub is_child: bool,
    pub pos: Option<Vec2>,
    pub size: Option<Vec2>,
    pub collapsed: bool,
}

#[derive(Default)]
pub(crate) struct Settings {
    pub handlers: Vec<Box<dyn SettingsHandler>>,
    /// What has been loaded, for windows that do not exist yet and for those that will not be
    /// opened this time. A window's own state is newer.
    pub windows: crate::id::Storage<WindowSettings>,
    /// The same for tables.
    pub tables: crate::id::Storage<TableSettings>,
    /// Time until the settings should be saved. `None` when nothing has changed.
    pub save_in: Option<f32>,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("windows", &self.windows)
            .field("save_in", &self.save_in)
            .finish_non_exhaustive()
    }
}

impl Ui {
    pub(crate) fn mark_settings_dirty(&mut self) {
        self.settings
            .save_in
            .get_or_insert(self.config.settings_save_delay);
    }

    /// Returns whether it is time to save.
    pub(super) fn update_settings(&mut self) -> bool {
        let Some(save_in) = &mut self.settings.save_in else {
            return false;
        };
        *save_in -= self.delta_time;
        if *save_in > 0.0 {
            let save_in = *save_in;
            self.repaint.after(save_in);
            return false;
        }
        self.settings.save_in = None;
        true
    }

    pub(super) fn load_settings(&mut self, text: &str) {
        let mut lines = text.lines().map(str::trim_end).peekable();
        while let Some(line) = lines.next() {
            let Some((section, name)) = parse_header(line) else {
                continue;
            };
            let mut body =
                std::iter::from_fn(|| lines.next_if(|line| parse_header(line).is_none()))
                    .filter(|line| !line.is_empty() && !line.starts_with(';'));
            match section {
                "Window" => self.load_window(Id::new(name), name, false, &mut body),
                "Child" => {
                    if let Some((id, name)) = parse_id(name) {
                        self.load_window(id, name, true, &mut body);
                    }
                }
                "Table" => {
                    if let Some((id, name)) = parse_id(name) {
                        let settings = TableSettings::read(name, &mut body);
                        self.settings.tables.insert(id, settings);
                    }
                }
                _ => {
                    let mut handlers = self.settings.handlers.iter_mut();
                    if let Some(handler) = handlers.find(|h| h.section() == section) {
                        handler.read(name, &mut body);
                    }
                }
            }
        }
        self.tables.reload_settings();
    }

    fn load_window(
        &mut self,
        id: Id,
        name: &str,
        is_child: bool,
        lines: &mut dyn Iterator<Item = &str>,
    ) {
        let mut settings = WindowSettings {
            name: name.to_owned(),
            is_child,
            ..WindowSettings::default()
        };
        for line in lines {
            match line.split_once('=') {
                Some(("Pos", value)) => settings.pos = parse_pair(value),
                Some(("Size", value)) => {
                    settings.size = parse_pair(value).filter(|size| size.x > 0.0 && size.y > 0.0);
                }
                Some(("Collapsed", value)) => settings.collapsed = value == "1",
                _ => {}
            }
        }
        self.windows.apply_settings(id, &settings, self.grid);
        self.settings.windows.insert(id, settings);
    }

    pub(super) fn save_settings(&mut self) -> String {
        self.settings.save_in = None;
        self.windows.store_settings(&mut self.settings.windows);
        self.tables.store_settings(&mut self.settings.tables);

        let mut text = String::new();
        // By name, so that two versions of a file can be compared.
        let mut entries: Vec<_> = self.settings.windows.iter().collect();
        entries.sort_by(|(_, a), (_, b)| (a.is_child, &a.name).cmp(&(b.is_child, &b.name)));
        for (id, window) in entries {
            let section = if window.is_child { "Child" } else { "Window" };
            let mut out = SettingsWriter::new(section, &mut text);
            if window.is_child {
                out.entry(&format!("{:08X} {}", id.raw(), window.name));
            } else {
                out.entry(&window.name);
            }
            // Writing to a string does not fail.
            if let Some(pos) = window.pos {
                let _ = writeln!(out, "Pos={},{}", pos.x, pos.y);
            }
            if let Some(size) = window.size {
                let _ = writeln!(out, "Size={},{}", size.x, size.y);
            }
            if window.collapsed {
                let _ = writeln!(out, "Collapsed=1");
            }
        }
        let mut tables: Vec<_> = self.settings.tables.iter().collect();
        tables.sort_by(|(_, a), (_, b)| a.name.cmp(&b.name));
        for (id, table) in tables {
            table.write(id, &mut SettingsWriter::new("Table", &mut text));
        }
        for handler in &self.settings.handlers {
            handler.write(&mut SettingsWriter::new(handler.section(), &mut text));
        }
        text
    }
}

/// Splits `[section][name]`.
fn parse_header(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix('[')?.strip_suffix(']')?.split_once("][")
}

/// Splits the name of an entry whose ID does not follow from it.
fn parse_id(text: &str) -> Option<(Id, &str)> {
    let (id, name) = text.split_once(' ')?;
    let id = u32::from_str_radix(id, 16).ok().and_then(Id::from_raw)?;
    Some((id, name))
}

fn parse_pair(text: &str) -> Option<Vec2> {
    let (x, y) = text.split_once(',')?;
    let (x, y): (f32, f32) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
    (x.is_finite() && y.is_finite()).then(|| vec2(x, y))
}
