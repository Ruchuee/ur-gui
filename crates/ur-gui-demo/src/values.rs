//! Numbers, text and colors. Ported from `DemoWindowWidgets*`.

use ur_gui::math::{Color, Dir};
use ur_gui::{
    ColorButton, ColorEdit, ColorEditFlags, ColorPicker, Drag, InputNumber, InputText,
    InputTextFlags, Plot, Slider, SliderFlags, TreeNode, Ui,
};

#[derive(Debug)]
pub struct Values {
    float: f32,
    logarithmic: f32,
    int: i32,
    huge: u64,
    angle: f32,
    vector: [f32; 3],
    drag: f32,
    percent: i32,
    wrapped: i32,
    range: [f32; 2],
    equalizer: [f32; 7],
    port: u16,
    precise: f64,
    flags: u32,

    name: String,
    password: String,
    path: String,
    query: String,
    submitted: Option<String>,
    history: Vec<String>,
    history_at: usize,
    code: String,
    wrap: bool,
    read_only: bool,

    color: Color,
    opaque: [f32; 3],
    picked: Color,
    wheel: bool,
    alpha_bar: bool,
    waves: Vec<f32>,
    animate: bool,
    phase: f32,
}

impl Default for Values {
    fn default() -> Self {
        Self {
            float: 0.123,
            logarithmic: 10.0,
            int: 3,
            huge: u64::MAX / 2,
            angle: 0.0,
            vector: [0.1, 0.2, 0.3],
            drag: 1.0,
            percent: 42,
            wrapped: 90,
            range: [10.0, 90.0],
            equalizer: [0.0, 0.6, 0.35, 0.9, 0.7, 0.2, 0.0],
            port: 8080,
            precise: 999_999.000_000_01,
            flags: 0xF0,

            name: "Jane Doe".into(),
            password: "password123".into(),
            path: "/usr/share/applications/some/rather/long/path/to/a/file.txt".into(),
            query: String::new(),
            submitted: None,
            history: Vec::new(),
            history_at: 0,
            code: "fn main() {\n    // Several lines of text, some of which are longer than others.\n    \
                   println!(\"Grüße, 日本語!\");\n}\n"
                .into(),
            wrap: false,
            read_only: false,

            color: Color::rgba(0.40, 0.70, 0.0, 0.5),
            opaque: [1.0, 0.0, 0.2],
            picked: Color::rgba(0.45, 0.56, 0.60, 0.8),
            wheel: false,
            alpha_bar: true,
            waves: vec![0.0; 90],
            animate: false,
            phase: 0.0,
        }
    }
}

impl Values {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.tree_node("Sliders", |ui| self.sliders(ui));
        ui.tree_node("Drags", |ui| self.drags(ui));
        ui.tree_node("Number inputs", |ui| self.numbers(ui));
        ui.tree_node("Text inputs", |ui| self.text(ui));
        ui.tree_node("Colors", |ui| self.colors(ui));
        ui.tree_node("Plots", |ui| self.plots(ui));
    }

    fn sliders(&mut self, ui: &mut Ui) {
        ui.text_disabled("Ctrl+click to type a value.");
        ui.slider("Float", &mut self.float, 0.0..=1.0);
        Slider::new("Logarithmic", &mut self.logarithmic, 0.0..=1000.0)
            .format("%.2f Hz")
            .logarithmic()
            .show(ui);
        ui.slider("Int", &mut self.int, -1..=8);
        ui.slider("64 bits", &mut self.huge, 0..=u64::MAX);
        ui.slider_angle("Angle", &mut self.angle, -180.0..=180.0);
        ui.slider("Three", &mut self.vector, 0.0..=1.0);
        for (i, value) in self.equalizer.iter_mut().enumerate() {
            if i > 0 {
                ui.same_line();
            }
            let hue = i as f32 / 7.0;
            ui.with_id(i, |ui| {
                let color = Color::hsv(hue, 0.9, 0.9);
                ui.with_color(ur_gui::style::Col::SliderGrab, color, |ui| {
                    Slider::new("##v", value, 0.0..=1.0)
                        .vertical([18.0, 120.0])
                        .format("")
                        .show(ui)
                });
                ui.item_tooltip(&format!("{value:.3}"));
            });
        }
    }

    fn drags(&mut self, ui: &mut Ui) {
        ui.text_disabled("Double-click to type a value. Shift is faster, Alt slower.");
        Drag::new("Float", &mut self.drag).speed(0.005).show(ui);
        Drag::new("Percent", &mut self.percent)
            .range(0..=100)
            .format("%d%%")
            .flags(SliderFlags::CLAMP_ON_INPUT)
            .show(ui);
        Drag::new("Wraps around", &mut self.wrapped)
            .range(0..=359)
            .format("%d deg")
            .flags(SliderFlags::WRAP_AROUND)
            .show(ui);
        let [start, end] = &mut self.range;
        ui.drag_range("Range", start, end, 0.25, 0.0..=100.0);
        Drag::new("Vector", &mut self.vector).speed(0.01).show(ui);
    }

    fn numbers(&mut self, ui: &mut Ui) {
        ui.input_number("Int", &mut self.int);
        InputNumber::new("Port", &mut self.port).show(ui);
        InputNumber::new("Precise", &mut self.precise)
            .steps(0.01, 1.0)
            .format("%.8f")
            .show(ui);
        InputNumber::new("Hexadecimal", &mut self.flags)
            .format("%08X")
            .show(ui);
        ui.input_number("Vector", &mut self.vector);
    }

    fn text(&mut self, ui: &mut Ui) {
        ui.input_text("Name", &mut self.name);
        InputText::new("Password", &mut self.password)
            .password()
            .show(ui);
        InputText::new("Path", &mut self.path)
            .flags(InputTextFlags::ELIDE_LEFT)
            .show(ui);

        let (history, at) = (&self.history, &mut self.history_at);
        let response = InputText::new("Search", &mut self.query)
            .hint("Enter searches, up and down go back")
            .on_history(&mut |editor, dir| {
                match dir {
                    Dir::Up => *at = at.saturating_sub(1),
                    _ => *at = (*at + 1).min(history.len()),
                }
                editor.set_text(history.get(*at).map_or("", String::as_str));
            })
            .show(ui);
        if response.submitted && !self.query.is_empty() {
            self.history.push(self.query.clone());
            self.history_at = self.history.len();
            self.submitted = Some(std::mem::take(&mut self.query));
        }
        if let Some(query) = &self.submitted {
            ui.text_fmt(format_args!("Searched for \"{query}\"."));
        }

        ui.checkbox("Wrap", &mut self.wrap);
        ui.same_line();
        ui.checkbox("Read only", &mut self.read_only);
        let mut input = InputText::new("##code", &mut self.code)
            .multiline([-1.0, ui.text_line_height() * 9.0])
            .flags(InputTextFlags::ALLOW_TAB)
            .read_only(self.read_only);
        if self.wrap {
            input = input.word_wrap();
        }
        input.show(ui);
    }

    fn colors(&mut self, ui: &mut Ui) {
        ui.text_disabled("Click a square for a picker, right-click for options, or drag it.");
        ui.color_edit("With opacity", &mut self.color);
        ui.color_edit("Without", &mut self.opaque);
        ColorEdit::new("Hexadecimal", &mut self.color)
            .flags(ColorEditFlags::DISPLAY_HEX)
            .show(ui);
        for i in 0..8 {
            if i > 0 {
                ui.same_line_with_spacing(2.0);
            }
            let color = Color::hsv(i as f32 / 8.0, 0.8, 0.8);
            let pressed = ui.with_id(i, |ui| {
                ColorButton::new("##palette", color)
                    .flags(ColorEditFlags::NO_TOOLTIP)
                    .show(ui)
            });
            if pressed {
                self.picked = color;
            }
        }
        ui.checkbox("Wheel", &mut self.wheel);
        ui.same_line();
        ui.checkbox("Opacity bar", &mut self.alpha_bar);
        let mut flags = if self.wheel {
            ColorEditFlags::PICKER_HUE_WHEEL
        } else {
            ColorEditFlags::PICKER_HUE_BAR
        };
        flags.set(ColorEditFlags::ALPHA_BAR, self.alpha_bar);
        ui.with_item_width(220.0, |ui| {
            ColorPicker::new("##picker", &mut self.picked)
                .flags(flags | ColorEditFlags::NO_OPTIONS | ColorEditFlags::ALPHA_PREVIEW_HALF)
                .show(ui)
        });
    }

    fn plots(&mut self, ui: &mut Ui) {
        ui.checkbox("Animate", &mut self.animate);
        if self.animate {
            self.phase += ui.delta_time() * 4.0;
            ui.request_repaint();
        }
        for (i, value) in self.waves.iter_mut().enumerate() {
            *value = (self.phase + i as f32 * 0.12).sin();
        }
        Plot::lines("Lines", &self.waves)
            .overlay("a sine")
            .range(-1.0..=1.0)
            .size([0.0, 80.0])
            .show(ui);
        Plot::histogram("Histogram", &self.equalizer)
            .range(0.0..=1.0)
            .size([0.0, 80.0])
            .show(ui);
        TreeNode::new("Why there is so little here")
            .leaf()
            .show(ui, |ui| {
                ui.text_wrapped("For real charts, draw them with the draw list.");
            });
    }
}
