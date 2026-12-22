//! The [`Context`], which lives as long as the application, and the [`Ui`], which exists while
//! a frame is built.
//!
//! Ported from `imgui.cpp`, "MAIN CODE" (`NewFrame`, `EndFrame`, `Render`) and "SETTINGS".

mod clipboard;
mod config;
mod frame;
mod output;
mod repaint;
mod settings;

use std::any::Any;
use std::time::{Duration, Instant};

pub(crate) use clipboard::AnyClipboard;
pub use clipboard::Clipboard;
pub use config::{Config, Messages};
pub use output::{FrameOutput, MouseCursor, TextInputArea};
pub(crate) use repaint::RepaintRequests;
pub use repaint::{Repaint, RepaintHandle};
pub(crate) use settings::write_last_used;
pub(crate) use settings::{Settings, WindowSettings, parse_pair};
pub use settings::{SettingsHandler, SettingsWriter};

use crate::anim::Animations;
use crate::debug::{Capture, Debug, LogEvents, log};
use crate::docking::Docking;
use crate::dragdrop::DragDrop;
use crate::draw::{DrawShared, RendererCapabilities, Subpixels, TextGamma};
use crate::id::{Id, Storage};
use crate::input::{Event, Input, Router};
use crate::item::Items;
use crate::math::{PixelGrid, Vec2};
use crate::multiselect::MultiSelectState;
use crate::nav::Nav;
use crate::popup::Popups;
use crate::style::Style;
use crate::tables::Tables;
use crate::text::{Atlas, FontId, Fonts, TextStyle};
use crate::texture::TextureId;
use crate::viewport::{Monitor, ViewportEvent, ViewportId, Viewports};
use crate::widgets::{ColorEditState, Lines, NumberEdit, TabBarState, TextEdit};
use crate::window::{WindowIdx, Windows};

/// Everything a user interface consists of: its windows, fonts, style and input. Applications
/// normally have one.
///
/// ```
/// use ur_gui::Context;
/// use ur_gui::input::Event;
/// use ur_gui::math::vec2;
///
/// let mut ctx = Context::new();
///
/// // Whenever something happens. `ur-gui-winit` does that for windows of winit.
/// ctx.push_event(Event::MouseMove { pos: vec2(10.0, 20.0) });
///
/// // Once per frame:
/// ctx.set_display([800.0, 600.0], 1.0);
/// let output = ctx.frame(|ui| {
///     ui.window("Hello").show(|ui| {
///         ui.text("Hello, world!");
///     });
/// });
/// // Hand `output` to the backends.
/// # let _ = output;
/// ```
#[derive(Debug)]
pub struct Context {
    ui: Ui,
    base_style: Style,
    clock: Clock,
    in_frame: bool,
    output: FrameOutput,
    repaint_handle: RepaintHandle,
}

#[derive(Debug)]
enum Clock {
    /// Counts from here.
    System(Instant),
    /// In seconds.
    Manual(f64),
}

impl Default for Context {
    fn default() -> Self {
        Self::new()
    }
}

impl Context {
    pub fn new() -> Self {
        let shared = DrawShared::new();
        Self {
            ui: Ui {
                viewports: Viewports::new(&shared),
                dim_ratio: 0.0,
                shared,
                style: Style::default(),
                config: Config::default(),
                grid: PixelGrid::new(1.0),
                display_size: Vec2::ZERO,
                font: CurrentFont::default(),
                input: Input::new(),
                router: Router::default(),
                items: Items::default(),
                windows: Windows::default(),
                dock: Docking::default(),
                main_menu_bar: (0, 0.0),
                animations: Animations::default(),
                nav: Nav::default(),
                popups: Popups::default(),
                drag_drop: DragDrop::default(),
                multi_select: MultiSelectState::default(),
                text_edit: TextEdit::default(),
                other_lines: Lines::default(),
                number_edit: NumberEdit::default(),
                color_edit: ColorEditState::default(),
                tree_open: Storage::new(),
                debug: Box::default(),
                state: Storage::new(),
                forced_wants_mouse: None,
                forced_wants_keyboard: None,
                tables: Tables::default(),
                tab_bars: Storage::new(),
                still_textures: Vec::new(),
                tab_bar_stack: Vec::new(),
                menus_shown: Vec::new(),
                clipboard: AnyClipboard::default(),
                text_input_area: None,
                open_url: None,
                settings: Settings::default(),
                repaint: RepaintRequests::default(),
                cursor: MouseCursor::Arrow,
                mouse_available: true,
                scratch: String::new(),
                capture: None,
                shortened: String::new(),
                number_text: String::new(),
                input_text_buffer: String::new(),
                shortcut_text: String::new(),
                width_buffer: Vec::new(),
                alpha_before_disabled: 1.0,
                frame_count: 0,
                time: 0.0,
                delta_time: 0.0,
                animation_time: 0.0,
            },
            base_style: Style::default(),
            clock: Clock::System(Instant::now()),
            in_frame: false,
            output: FrameOutput::default(),
            repaint_handle: RepaintHandle::default(),
        }
    }

    /// Builds a frame. Everything in the result has to be passed on to the backends, even if
    /// the frame is not shown in the end: textures that are not updated now are not updated
    /// later either.
    pub fn frame(&mut self, build: impl FnOnce(&mut Ui)) -> &FrameOutput {
        build(self.begin_frame());
        self.end_frame()
    }

    /// Starts a frame, for applications that cannot build it in a single closure. End it with
    /// [`end_frame`](Self::end_frame).
    pub fn begin_frame(&mut self) -> &mut Ui {
        let time = match self.clock {
            Clock::System(start) => start.elapsed().as_secs_f64(),
            Clock::Manual(seconds) => seconds,
        };
        self.repaint_handle.clear();
        self.ui.style.clone_from(&self.base_style);
        let was_active = self.output.repaint == Repaint::Now;
        self.ui.begin_frame(time, was_active);
        self.in_frame = true;
        &mut self.ui
    }

    /// The frame that is being built.
    ///
    /// # Panics
    ///
    /// Unless between [`begin_frame`](Self::begin_frame) and [`end_frame`](Self::end_frame).
    pub fn ui(&mut self) -> &mut Ui {
        assert!(self.in_frame, "there is no frame: call begin_frame first");
        &mut self.ui
    }

    /// Ends the frame started by [`begin_frame`](Self::begin_frame). See
    /// [`frame`](Self::frame) for what to do with the result.
    ///
    /// # Panics
    ///
    /// If there is no frame.
    pub fn end_frame(&mut self) -> &FrameOutput {
        assert!(self.in_frame, "there is no frame: call begin_frame first");
        self.in_frame = false;
        self.ui.end_frame(&mut self.output);
        // What has changed since the frame began may not be part of it.
        if self.repaint_handle.is_requested() {
            self.output.repaint = Repaint::Now;
        }
        &self.output
    }

    /// The result of the last frame.
    pub fn output(&self) -> &FrameOutput {
        &self.output
    }

    /// Tells the size of what is drawn to in logical pixels, and how many physical pixels there
    /// are per logical one. Call it before a frame if they may have changed.
    ///
    /// # Panics
    ///
    /// Unless `scale` is positive.
    pub fn set_display(&mut self, size: impl Into<Vec2>, scale: f32) {
        assert!(scale > 0.0, "the scale must be positive");
        self.ui.display_size = size.into().max(Vec2::ZERO);
        self.ui.grid = PixelGrid::new(scale);
    }

    /// Lets windows leave the application's window. Platform backends call this if they can show
    /// more than one, and if the application lets them.
    ///
    /// From then on, everything in [`FrameOutput::viewports`] has to be shown, and
    /// [`set_monitors`](Self::set_monitors) has to be called at least once. Without that, no window
    /// can leave, because nobody knows whether there is any place for it.
    pub fn set_viewports_supported(&mut self, supported: bool) {
        self.ui.viewports.is_supported = supported;
    }

    /// Tells where the monitors are. Since that is counted from the application's window, call it
    /// before each frame if that may have moved.
    ///
    /// # Panics
    ///
    /// Unless all scales are positive.
    pub fn set_monitors(&mut self, monitors: impl IntoIterator<Item = Monitor>) {
        let known = &mut self.ui.viewports.monitors;
        known.clear();
        known.extend(monitors);
        assert!(
            known.iter().all(|monitor| monitor.scale > 0.0),
            "the scale must be positive"
        );
    }

    /// Tells how far the application's window was moved on the desktop since the last frame. Windows
    /// outside of it have not moved along, so they are somewhere else now as seen from there.
    pub fn move_main_viewport(&mut self, by: impl Into<Vec2>) {
        self.ui.viewports.main_moved_by += by.into();
    }

    /// Reports what has happened to a window. It has an effect in the next frame.
    pub fn push_viewport_event(&mut self, id: ViewportId, event: ViewportEvent) {
        self.ui.viewports.events.push((id, event));
    }

    /// Reports an event. It has an effect in the next frame, or in a later one if there are
    /// many.
    pub fn push_event(&mut self, event: Event) {
        log!(self.ui, INPUT, "{event:?}");
        self.ui.input.push(event);
    }

    /// Sets the time since any fixed point, for applications with their own clock, and for
    /// tests. Until the first call the system's clock is used.
    pub fn set_time(&mut self, time: Duration) {
        self.clock = Clock::Manual(time.as_secs_f64());
    }

    /// Tells what the renderer can do. Without it, nothing is asked of it that only some can.
    pub fn set_renderer(&mut self, capabilities: RendererCapabilities) {
        self.ui.shared.set_renderer(capabilities);
    }

    /// Tells how the pixels of the screen are made up that the application's window is on, which can
    /// make text sharper. Platform backends do this. See also
    /// [`Config::subpixels`], which has the last word.
    pub fn set_subpixels(&mut self, subpixels: Subpixels) {
        self.ui.viewports.main_subpixels = subpixels;
    }

    /// Tells whether what is drawn goes to the screen as it is, which is assumed unless this is
    /// called. If not, because the window is transparent or because an application draws to a
    /// texture that it uses for something, text cannot make use of the color stripes of pixels.
    pub fn set_opaque(&mut self, is_opaque: bool) {
        self.ui.viewports.is_main_opaque = is_opaque;
    }

    /// Lets everything count as [changed](crate::draw::DrawData::changes) in the next frame. For when the
    /// last one was not drawn, or a window has lost what it showed. Only matters with
    /// [`Config::track_changes`].
    pub fn draw_everything(&mut self) {
        let others = self.output.viewports.iter_mut();
        let others = others.map(|viewport| &mut viewport.draw_data);
        for data in std::iter::once(&mut self.output.draw_data).chain(others) {
            data.forget_last();
        }
    }

    /// Tells that a texture of the application is an image that stays as it is, or that it does not any
    /// more. Otherwise, each frame could show something else there, so that it is always among the
    /// [changes](crate::draw::DrawData::changes). Only matters with [`Config::track_changes`].
    pub fn set_texture_still(&mut self, id: TextureId, is_still: bool) {
        self.ui.still_textures.retain(|&other| other != id);
        if is_still {
            self.ui.still_textures.push(id);
        }
    }

    /// How text is adjusted to its color.
    pub fn set_text_gamma(&mut self, gamma: TextGamma) {
        self.output.draw_data.text_gamma = gamma;
    }

    /// The style each frame starts out with.
    pub fn style(&self) -> &Style {
        &self.base_style
    }

    /// Changes take effect with the next frame.
    pub fn style_mut(&mut self) -> &mut Style {
        &mut self.base_style
    }

    pub fn config(&self) -> &Config {
        &self.ui.config
    }

    pub fn config_mut(&mut self) -> &mut Config {
        &mut self.ui.config
    }

    /// For loading fonts, and for choosing the one of the user interface:
    ///
    /// ```no_run
    /// # use ur_gui::text::{Font, FontError, FontId};
    /// # fn main() -> Result<(), FontError> {
    /// # let mut ctx = ur_gui::Context::new();
    /// let families = ctx.fonts().load_file("assets/MyFont.ttf")?;
    /// ctx.fonts().set(FontId::DEFAULT, Font::new(families));
    /// # Ok(())
    /// # }
    /// ```
    pub fn fonts(&mut self) -> &mut Fonts {
        self.ui.shared.fonts_mut()
    }

    /// For adding images of coverage that are drawn along with shapes and text.
    pub fn atlas(&mut self) -> &mut Atlas {
        self.ui.shared.atlas_mut()
    }

    /// Sets what text is copied to and pasted from. Platform backends provide one.
    pub fn set_clipboard(&mut self, clipboard: impl Clipboard + 'static) {
        self.ui.clipboard = AnyClipboard(Box::new(clipboard));
    }

    /// Requests frames from other threads.
    pub fn repaint_handle(&self) -> RepaintHandle {
        self.repaint_handle.clone()
    }

    /// Sets what wakes the application when a frame is requested through a [`RepaintHandle`].
    /// It is called on the thread that requests it. Platform backends provide one.
    pub fn set_waker(&mut self, waker: impl Fn() + Send + Sync + 'static) {
        self.repaint_handle.set_waker(std::sync::Arc::new(waker));
        // It may already be late.
        if self.repaint_handle.is_requested() {
            self.output.repaint = Repaint::Now;
        }
    }

    /// Restores window positions and whatever else was saved by
    /// [`save_settings`](Self::save_settings). What cannot be understood is skipped.
    ///
    /// Call it before the first frame. Windows that already exist are changed as well.
    pub fn load_settings(&mut self, text: &str) {
        self.ui.load_settings(text);
    }

    /// Window positions and sizes and other things that the user can change, as text. Call it
    /// when [`FrameOutput::save_settings`] says so, and before the application ends.
    pub fn save_settings(&mut self) -> String {
        self.ui.save_settings()
    }

    /// Chooses what is written to the log, which the [`debug_window`](Ui::debug_window) shows. If
    /// `to_stderr`, it also goes to the terminal, which is of use when the application stops
    /// responding or disappears.
    pub fn set_log(&mut self, events: LogEvents, to_stderr: bool) {
        self.ui.debug.log.events = events;
        self.ui.debug.log.to_stderr = to_stderr;
    }

    /// The lines of the log, oldest first.
    pub fn log(&self) -> impl Iterator<Item = &str> {
        self.ui.debug.log.lines().iter().map(String::as_str)
    }

    /// Adds a section to the settings. Do it before [`load_settings`](Self::load_settings).
    pub fn add_settings_handler(&mut self, handler: impl SettingsHandler + 'static) {
        self.ui.settings.handlers.push(Box::new(handler));
    }
}

/// What a frame is built with. All widgets are methods of it, or have a `show` method that
/// takes it. See [`Context::frame`].
///
/// Outside of a window, widgets go to a default one titled "Debug".
#[derive(Debug)]
pub struct Ui {
    pub(crate) shared: DrawShared,
    pub(crate) viewports: Viewports,
    /// How far what is behind a modal window has been darkened.
    pub(crate) dim_ratio: f32,
    /// As changed by the scopes we are in, with everything on the pixel grid.
    pub(crate) style: Style,
    pub(crate) config: Config,
    /// Of the viewport that is being added to.
    pub(crate) grid: PixelGrid,
    /// Of the main viewport.
    pub(crate) display_size: Vec2,
    pub(crate) font: CurrentFont,
    pub(crate) input: Input,
    pub(crate) router: Router,
    pub(crate) items: Items,
    pub(crate) windows: Windows,
    pub(crate) dock: Docking,
    /// The frame in which the main menu bar was shown the last time, and its height.
    pub(crate) main_menu_bar: (u64, f32),
    pub(crate) animations: Animations,
    pub(crate) nav: Nav,
    pub(crate) popups: Popups,
    pub(crate) drag_drop: DragDrop,
    pub(crate) multi_select: MultiSelectState,
    pub(crate) text_edit: TextEdit,
    /// Of a text with several lines that is not being edited.
    pub(crate) other_lines: Lines,
    pub(crate) number_edit: NumberEdit,
    pub(crate) color_edit: ColorEditState,
    /// Which tree nodes and headers are open, as far as anyone has changed that.
    pub(crate) tree_open: Storage<bool>,
    pub(crate) debug: Box<Debug>,
    /// For [`state`](Self::state).
    pub(crate) state: Storage<Box<dyn Any + Send>>,
    /// What the frame says about who the mouse and the keyboard are for.
    pub(crate) forced_wants_mouse: Option<bool>,
    pub(crate) forced_wants_keyboard: Option<bool>,
    pub(crate) tables: Tables,
    pub(crate) tab_bars: Storage<TabBarState>,
    /// Those of the application that always have the same content.
    pub(crate) still_textures: Vec<TextureId>,
    /// The ones that are being added to.
    pub(crate) tab_bar_stack: Vec<Id>,
    /// Menus that were shown in this frame, in case more is added to one of them.
    pub(crate) menus_shown: Vec<Id>,
    pub(crate) clipboard: AnyClipboard,
    /// Where text is being typed.
    pub(crate) text_input_area: Option<TextInputArea>,
    pub(crate) open_url: Option<String>,
    pub(crate) settings: Settings,
    pub(crate) repaint: RepaintRequests,
    pub(crate) cursor: MouseCursor,
    /// The mouse is not being used for something outside of all windows.
    pub(crate) mouse_available: bool,
    /// For formatting text without allocating.
    pub(crate) scratch: String,
    /// Set while the content is wanted as text.
    pub(crate) capture: Option<Capture>,
    /// For text that ends with an ellipsis.
    pub(crate) shortened: String,
    /// For rounding numbers.
    pub(crate) number_text: String,
    /// For text inputs whose text does not belong to the application.
    pub(crate) input_text_buffer: String,
    pub(crate) shortcut_text: String,
    /// For widths that have to be shared.
    pub(crate) width_buffer: Vec<f32>,
    /// The opacity outside of [`disabled`](Self::disabled).
    pub(crate) alpha_before_disabled: f32,
    pub(crate) frame_count: u64,
    /// In seconds.
    pub(crate) time: f64,
    pub(crate) delta_time: f32,
    /// The time to advance animations by, which does not include the time spent asleep.
    pub(crate) animation_time: f32,
}

/// The font text has unless told otherwise, and its metrics.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CurrentFont {
    pub id: FontId,
    pub style: TextStyle,
    /// The size asked for, before the global scale.
    pub base_size: f32,
    /// The em size in logical pixels.
    pub size: f32,
    pub ascent: f32,
    pub descent: f32,
    /// Upstream calls this the font size.
    pub line_height: f32,
}

impl Ui {
    pub(crate) fn set_font(&mut self, id: FontId, base_size: f32) {
        let size = base_size * self.style.font_scale;
        let density = self.grid.density();
        let metrics = self.shared.fonts_mut().metrics(id, size, density);
        self.set_current_font(CurrentFont {
            id,
            style: self.font.style,
            base_size,
            size,
            ascent: metrics.ascent,
            descent: metrics.descent,
            line_height: metrics.line_height,
        });
    }

    pub(crate) fn set_current_font(&mut self, font: CurrentFont) {
        self.font = font;
        self.shared.set_default_text(font.id, font.size);
        self.shared.set_default_style(font.style);
    }

    pub(crate) fn set_font_style(&mut self, style: TextStyle) {
        self.font.style = style;
        self.shared.set_default_style(style);
    }

    /// The window that widgets are being added to.
    pub(crate) fn current_window(&self) -> WindowIdx {
        self.windows.current()
    }
}
