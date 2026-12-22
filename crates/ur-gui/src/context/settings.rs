//! What the user has arranged, as text in the style of an INI file.
//!
//! Ported from `imgui.cpp`, "SETTINGS". The IDs of child windows are written out, because a name
//! would not be enough to find them again.

use std::fmt::Write;
use std::time::{SystemTime, UNIX_EPOCH};

use super::Ui;
use crate::docking::parse_dock_id;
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
    /// The dock node that it is in.
    pub dock_id: Option<Id>,
    /// Which one of the tabs it is.
    pub dock_order: Option<u16>,
    /// The day when it was shown the last time, if that is known and not today.
    pub last_used: Option<u32>,
}

/// Days since 1970.
fn today() -> u32 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| (since.as_secs() / 86_400) as u32)
}

/// The line that says when something was used, for [`Config::settings_kept_days`].
pub(crate) fn write_last_used(out: &mut SettingsWriter<'_>, day: Option<u32>) {
    // Writing to a string does not fail.
    let _ = writeln!(out, "LastUsed={}", day.unwrap_or_else(today));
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

    pub(crate) fn load_settings(&mut self, text: &str) {
        let save_in = self.settings.save_in;
        self.forget_docking();
        let mut nodes = Vec::new();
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
                        if !self.is_forgotten(settings.last_used) {
                            self.settings.tables.insert(id, settings);
                        }
                    }
                }
                "Docking" if name == "Data" => nodes = Self::read_dock_settings(&mut body),
                _ => {
                    let mut handlers = self.settings.handlers.iter_mut();
                    if let Some(handler) = handlers.find(|h| h.section() == section) {
                        handler.read(name, &mut body);
                    }
                }
            }
        }
        self.tables.reload_settings();
        self.apply_dock_settings(nodes);
        self.settings.save_in = save_in;
    }

    /// Whether something was used so long ago that nobody will miss its settings.
    fn is_forgotten(&self, last_used: Option<u32>) -> bool {
        match (self.config.settings_kept_days, last_used) {
            (Some(days), Some(last_used)) => last_used.saturating_add(days) < today(),
            _ => false,
        }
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
                Some(("LastUsed", value)) => settings.last_used = value.parse().ok(),
                Some(("DockId", value)) => {
                    let dock = parse_dock_id(value);
                    settings.dock_id = dock.map(|(id, _)| id);
                    settings.dock_order = dock.and_then(|(_, order)| order);
                }
                _ => {}
            }
        }
        if self.is_forgotten(settings.last_used) {
            return;
        }
        self.windows.apply_settings(id, &settings, self.grid);
        self.settings.windows.insert(id, settings);
    }

    pub(crate) fn save_settings(&mut self) -> String {
        self.settings.save_in = None;
        self.windows.store_settings(&mut self.settings.windows);
        self.tables.store_settings(&mut self.settings.tables);

        let mut windows = self.settings.windows.clone();
        let mut docking = String::new();
        self.write_dock_settings(&mut windows, &mut docking);

        let mut text = String::new();
        // By name, so that two versions of a file can be compared.
        let mut entries: Vec<_> = windows.iter().collect();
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
            match (window.dock_id, window.dock_order) {
                (Some(id), Some(order)) => {
                    let _ = writeln!(out, "DockId=0x{:08X},{order}", id.raw());
                }
                (Some(id), None) => {
                    let _ = writeln!(out, "DockId=0x{:08X}", id.raw());
                }
                (None, _) => {}
            }
            if self.config.settings_kept_days.is_some() {
                write_last_used(&mut out, window.last_used);
            }
        }
        let mut tables: Vec<_> = self.settings.tables.iter().collect();
        tables.sort_by(|(_, a), (_, b)| a.name.cmp(&b.name));
        for (id, table) in tables {
            let is_dated = self.config.settings_kept_days.is_some();
            table.write(id, is_dated, &mut SettingsWriter::new("Table", &mut text));
        }
        if !docking.is_empty() {
            // An empty line between the entries.
            text.push('\n');
            text.push_str(&docking);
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

pub(crate) fn parse_pair(text: &str) -> Option<Vec2> {
    let (x, y) = text.split_once(',')?;
    let (x, y): (f32, f32) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
    (x.is_finite() && y.is_finite()).then(|| vec2(x, y))
}
