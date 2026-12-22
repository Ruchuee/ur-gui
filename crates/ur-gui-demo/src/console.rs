//! A console with commands, completion and history. Ported from `ShowExampleAppConsole`.

use ur_gui::math::{Color, Dir};
use ur_gui::{InputText, TextFilter, Ui, WindowFlags};

const COMMANDS: [&str; 5] = ["HELP", "HISTORY", "CLEAR", "CLASSIFY", "ECHO"];

#[derive(Debug)]
pub struct Console {
    lines: Vec<String>,
    input: String,
    history: Vec<String>,
    /// Where in the history the input is. Its length stands for a new line.
    at: usize,
    filter: TextFilter,
    follows: bool,
}

impl Default for Console {
    fn default() -> Self {
        Self {
            lines: vec!["Type HELP, press Tab to complete, and up or down for the history.".into()],
            input: String::new(),
            history: Vec::new(),
            at: 0,
            filter: TextFilter::default(),
            follows: true,
        }
    }
}

impl Console {
    pub fn show(&mut self, ui: &mut Ui, open: &mut bool) {
        ui.window("Console")
            .default_size([520.0, 400.0])
            .open(open)
            .show(|ui| self.content(ui));
    }

    fn content(&mut self, ui: &mut Ui) {
        if ui.small_button("Add a line") {
            self.lines.push("Some text".into());
        }
        ui.same_line();
        if ui.small_button("Add an error") {
            self.lines.push("[error] Something went wrong".into());
        }
        ui.same_line();
        if ui.small_button("Clear") {
            self.lines.clear();
        }
        ui.same_line();
        if ui.small_button("Copy") {
            ui.set_clipboard_text(&self.lines.join("\n"));
        }
        ui.separator();
        ui.checkbox("Follow new lines", &mut self.follows);
        ui.same_line();
        ui.with_item_width(160.0, |ui| self.filter.show(ui, "Filter"));
        ui.separator();

        // For the separator and the input.
        let style = ui.style();
        let below = style.item_spacing.y * 2.0 + style.separator_size + ui.frame_height();
        ui.child("lines")
            .size([0.0, -below])
            .window_flags(WindowFlags::HORIZONTAL_SCROLLBAR)
            .show(|ui| {
                ui.window_context_menu(|ui| {
                    if ui.menu_item("Clear") {
                        self.lines.clear();
                    }
                });
                let is_at_end = ui.scroll().y >= ui.max_scroll().y;
                for line in self.lines.iter().filter(|line| self.filter.passes(line)) {
                    if line.starts_with("[error]") {
                        ui.text_colored(Color::rgb(1.0, 0.4, 0.4), line);
                    } else if line.starts_with("# ") {
                        ui.text_colored(Color::rgb(1.0, 0.8, 0.6), line);
                    } else {
                        ui.text(line);
                    }
                }
                if self.follows && is_at_end {
                    ui.scroll_here_y(1.0);
                }
            });
        ui.separator();
        self.line(ui);
    }

    fn line(&mut self, ui: &mut Ui) {
        let mut found = Vec::new();
        let (history, at) = (&self.history, &mut self.at);
        let response = ui.with_item_width(-1.0, |ui| {
            InputText::new("##input", &mut self.input)
                .hint("Command")
                .on_tab(&mut |editor| {
                    let cursor = editor.cursor();
                    let before = &editor.text()[..cursor];
                    let start = before.rfind([' ', ',', ';']).map_or(0, |at| at + 1);
                    let word = before[start..].to_uppercase();
                    let matches = COMMANDS.iter().filter(|name| name.starts_with(&word));
                    let matches: Vec<_> = matches.copied().collect();
                    match matches[..] {
                        [only] => {
                            editor.replace(start..cursor, only);
                            editor.insert(" ");
                        }
                        // As far as they are the same.
                        [first, ..] => {
                            let is_common =
                                |end: &usize| matches.iter().all(|m| m.starts_with(&first[..*end]));
                            let end = (0..=first.len()).rev().find(is_common).unwrap_or(0);
                            editor.replace(start..cursor, &first[..end]);
                            found = matches;
                        }
                        [] => {}
                    }
                })
                .on_history(&mut |editor, dir| {
                    *at = match dir {
                        Dir::Up => at.saturating_sub(1),
                        _ => (*at + 1).min(history.len()),
                    };
                    editor.set_text(history.get(*at).map_or("", String::as_str));
                })
                .show(ui)
        });
        // The next one can be typed right away.
        if ui.is_window_appearing() || response.submitted {
            ui.focus_last_item();
            ui.activate_last_item();
        }
        if !found.is_empty() {
            self.lines.push(format!("Possible: {}", found.join(", ")));
        }
        if response.submitted {
            let command = std::mem::take(&mut self.input);
            let command = command.trim();
            if !command.is_empty() {
                self.run(command);
            }
        }
    }

    fn run(&mut self, command: &str) {
        self.lines.push(format!("# {command}"));
        // Each command is there once, where it was used last.
        self.history
            .retain(|old| !old.eq_ignore_ascii_case(command));
        self.history.push(command.to_owned());
        self.at = self.history.len();
        let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
        match name.to_uppercase().as_str() {
            "CLEAR" => self.lines.clear(),
            "HELP" => {
                self.lines.push("Commands:".into());
                self.lines.extend(COMMANDS.map(|name| format!("- {name}")));
            }
            "HISTORY" => {
                let first = self.history.len().saturating_sub(10);
                let history = self.history[first..].iter().enumerate();
                self.lines
                    .extend(history.map(|(i, line)| format!("{:3}: {line}", first + i)));
            }
            "ECHO" => self.lines.push(rest.to_owned()),
            "CLASSIFY" => self.lines.push(format!(
                "{} characters, {} words",
                rest.chars().count(),
                rest.split_whitespace().count()
            )),
            _ => self
                .lines
                .push(format!("[error] There is no command '{name}'")),
        }
    }
}
