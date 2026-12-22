use std::borrow::Cow;

use crate::draw::Subpixels;
use crate::{ColorEditFlags, HoveredFlags, NavCursor};

/// Text that ur-gui itself shows.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Messages {
    /// In the list of windows of Ctrl+Tab, for one without a title.
    pub untitled_window: Cow<'static, str>,
    /// In the list of windows of Ctrl+Tab, for a popup.
    pub popup: Cow<'static, str>,
    /// In the list of windows of Ctrl+Tab.
    pub main_menu_bar: Cow<'static, str>,
    /// In the context menu of a link.
    pub copy_link: Cow<'static, str>,
    /// In the context menu of a color.
    pub copy_as: Cow<'static, str>,
    /// In a color picker, above the color.
    pub current_color: Cow<'static, str>,
    /// In a color picker, above the color that it had before.
    pub original_color: Cow<'static, str>,
    /// In the context menu of a color picker.
    pub alpha_bar: Cow<'static, str>,
    /// Next to the button at the left of the tabs of docked windows.
    pub dock_drag_group: Cow<'static, str>,
    /// In the menu of a docked window that has no others next to it.
    pub dock_hide_tab_bar: Cow<'static, str>,
    /// Next to a window that is moved, if [`Config::docking_with_shift`] is on.
    pub dock_hold_shift: Cow<'static, str>,
    /// In the menu of a table: makes one column as wide as its content.
    pub size_column: Cow<'static, str>,
    /// In the menu of a table: makes all columns as wide as their content.
    pub size_all_columns: Cow<'static, str>,
    /// In the menu of a table: the same if some columns share the space that is left.
    pub reset_all_columns: Cow<'static, str>,
    /// In the menu of a table: opens the menu with the next three.
    pub reset: Cow<'static, str>,
    /// In the menu of a table.
    pub reset_order: Cow<'static, str>,
    /// In the menu of a table.
    pub reset_visibility: Cow<'static, str>,
    /// In the menu of a table.
    pub reset_sizes: Cow<'static, str>,
    /// In the menu of a table.
    pub unnamed_column: Cow<'static, str>,
}

impl Default for Messages {
    fn default() -> Self {
        Self {
            untitled_window: Cow::Borrowed("(Untitled)"),
            popup: Cow::Borrowed("(Popup)"),
            main_menu_bar: Cow::Borrowed("(Main menu bar)"),
            copy_link: Cow::Borrowed("Copy link"),
            copy_as: Cow::Borrowed("Copy as..."),
            current_color: Cow::Borrowed("Current"),
            original_color: Cow::Borrowed("Original"),
            alpha_bar: Cow::Borrowed("Alpha bar"),
            dock_drag_group: Cow::Borrowed("Drag to move the whole group"),
            dock_hide_tab_bar: Cow::Borrowed("Hide tab bar"),
            dock_hold_shift: Cow::Borrowed("Hold Shift to dock the window"),
            size_column: Cow::Borrowed("Size column to fit"),
            size_all_columns: Cow::Borrowed("Size all columns to fit"),
            reset_all_columns: Cow::Borrowed("Size all columns to default"),
            reset: Cow::Borrowed("Reset"),
            reset_order: Cow::Borrowed("Order"),
            reset_visibility: Cow::Borrowed("Visibility"),
            reset_sizes: Cow::Borrowed("Sizes"),
            unnamed_column: Cow::Borrowed("(Unnamed)"),
        }
    }
}

/// How the user interface behaves, as opposed to how it looks, which is up to the
/// [`Style`](crate::style::Style).
///
/// Ported from the `Config*` fields of `ImGuiIO`.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Two clicks within this many seconds are a double click.
    pub double_click_time: f32,
    /// Two clicks no further apart than this are a double click, in logical pixels.
    pub double_click_distance: f32,
    /// How far the mouse has to move with a button held before that is dragging, in logical
    /// pixels.
    pub drag_threshold: f32,
    /// How long to wait after a click whether there is another one, in seconds. For
    /// [`Ui::delayed_click_count`](crate::Ui::delayed_click_count).
    pub single_click_delay: f32,
    /// How long a button that repeats has to be held before it does, in seconds.
    pub repeat_delay: f32,
    /// The time between two repetitions, in seconds.
    pub repeat_interval: f32,

    /// Tab and the arrow keys move between widgets, Space and Enter press them, Alt goes to the menu
    /// bar and Ctrl+Tab chooses a window, while a window has the focus. Turn it off if the
    /// application has other uses for these keys. Tab still goes from one text input to the next
    /// then.
    pub keyboard_navigation: bool,
    /// While a window has the focus, the keyboard is for ur-gui, and
    /// [`FrameOutput::wants_keyboard`](crate::FrameOutput::wants_keyboard) says so. Turn it off for
    /// an application that uses the keyboard as well, and is fine with both reacting to a key.
    pub navigation_captures_keyboard: bool,
    /// When the item is marked that the keyboard is used with.
    pub nav_cursor: NavCursor,
    /// If there is nothing else that Escape could end, it takes the focus from the item.
    pub escape_clears_item_focus: bool,
    /// The same, and also from the window, so that the keyboard is for the application again.
    pub escape_clears_window_focus: bool,
    /// Moving the focus with the keyboard also moves the mouse there. Only works if the platform
    /// allows it.
    pub navigation_moves_mouse: bool,
    /// When to show tooltips for the item under the mouse. See
    /// [`HoveredFlags::FOR_TOOLTIP`](crate::HoveredFlags::FOR_TOOLTIP).
    pub tooltip_flags_mouse: HoveredFlags,
    /// When to show tooltips for the item with the focus, while the keyboard is used.
    pub tooltip_flags_keyboard: HoveredFlags,
    /// A click on a slider or a drag that does not move the mouse lets the user type the value.
    pub drag_click_to_input_text: bool,
    /// Enter in a text input takes over the text, but does not stop typing into it.
    pub input_text_enter_keeps_active: bool,
    /// Let the cursor in text inputs blink.
    pub input_text_cursor_blink: bool,
    /// What [`ColorEdit`](crate::ColorEdit)s look like, unless they say otherwise. The user can
    /// change that by clicking them with the right mouse button.
    pub color_edit: ColorEditFlags,
    /// Text that ur-gui itself shows, for translating it.
    pub messages: Messages,

    /// Let the content glide when the mouse wheel is turned. Touchpads always move it exactly
    /// as far as the fingers.
    pub smooth_scrolling: bool,
    /// Move windows by any empty spot in them, not only by their title bar. Windows without a
    /// title bar can always be moved that way.
    pub move_windows_from_anywhere: bool,
    /// Resize windows by all of their edges and the lower left corner, not only by the lower
    /// right one.
    pub resize_windows_from_edges: bool,
    /// Clicking next to the grab of a scrollbar scrolls by a page instead of to the clicked
    /// position. Shift does the respective other.
    pub scrollbar_scrolls_by_page: bool,
    /// Ctrl+C copies what is written in the focused window, unless something in it is in use.
    pub copy_windows_as_text: bool,
    /// Draw the mouse cursor, for a platform that has none, or for a recording. That of the system
    /// is hidden while the mouse is over a window of ur-gui. See
    /// [`Style::mouse_cursor_scale`](crate::style::Style::mouse_cursor_scale).
    pub draw_mouse_cursor: bool,

    /// Windows can be docked: dropped on others to share their place, or to lie next to them. A
    /// single window can be excluded with [`Window::dockable`](crate::Window::dockable).
    pub docking: bool,
    /// Windows can be put next to each other, and not only into the same place as tabs.
    pub docking_splits: bool,
    /// Windows can be put into the same place as tabs, and not only next to each other.
    pub docking_tabs: bool,
    /// Windows are only docked while Shift is held. Then they can be dropped anywhere on another
    /// one. Otherwise Shift keeps them from being docked.
    pub docking_with_shift: bool,
    /// Every window has a tab, even if it is not docked with others.
    pub docking_always_tab_bar: bool,
    /// Make a window transparent while it is over a place where it can be docked. Not outside of
    /// the application's window.
    pub docking_transparent_window: bool,

    /// Windows can leave the application's window, and get one of their own from the system. This
    /// only has an effect if the platform and the application support it, see
    /// [`Context::set_viewports_supported`](super::Context::set_viewports_supported).
    pub viewports: bool,
    /// A window that is inside of the application's window becomes a part of that. Otherwise all
    /// have a window of the system of their own. See also
    /// [`WindowClass::own_viewport`](crate::WindowClass::own_viewport).
    pub viewports_merge: bool,
    /// Windows outside of the application's window are listed in the task bar.
    pub viewports_task_bar_icon: bool,
    /// Windows outside of the application's window have the title bar and the border of the system
    /// in addition to their own.
    pub viewports_decoration: bool,
    /// Windows outside of the application's window stay in front of it. Not possible on all
    /// platforms.
    pub viewports_default_parent: bool,
    /// When the system gives the focus to a window, as with Alt+Tab, what is in it gets the focus,
    /// too.
    pub viewports_focus_windows: bool,

    /// How the pixels of all screens are made up, for text that makes use of it. `None` goes by what
    /// the platform says.
    ///
    /// This is for a setting that lets users try what looks best. Many systems do not know their
    /// screen, and then text is smoothed without using the color stripes of its pixels.
    pub subpixels: Option<Subpixels>,

    /// How many seconds after a change the [`FrameOutput`](super::FrameOutput) asks to save the
    /// settings.
    pub settings_save_delay: f32,
    /// Forget the places of windows and tables that have not been shown for this many days. For an
    /// application whose windows have the names of files, for example. It has to be set before
    /// [`load_settings`](super::Context::load_settings).
    pub settings_kept_days: Option<u32>,
    /// Free the buffers of windows that have not been shown for this many seconds.
    pub memory_compact_delay: f32,

    /// When several widgets under the mouse have the same ID, mark them and explain what to do
    /// about it. On by default in debug builds.
    pub highlight_id_conflicts: bool,
    /// Go on as if the window had the focus after it has lost it. Otherwise all keys and buttons are
    /// released then, which is in the way when stepping through the application in a debugger.
    pub ignore_focus_loss: bool,
    /// Find out which parts of the picture are different from the last one, for
    /// [`DrawData::changes`](crate::draw::DrawData::changes). An application that looks at that does not
    /// have to draw frames in which nothing has changed, as most are while the mouse moves around. It
    /// takes a few microseconds, and there is no use for it where everything is drawn all the time, as
    /// in a game.
    pub track_changes: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            double_click_time: 0.30,
            double_click_distance: 6.0,
            drag_threshold: 6.0,
            single_click_delay: 0.60,
            repeat_delay: 0.275,
            repeat_interval: 0.050,
            keyboard_navigation: true,
            navigation_captures_keyboard: true,
            nav_cursor: NavCursor::Auto,
            escape_clears_item_focus: true,
            escape_clears_window_focus: false,
            navigation_moves_mouse: false,
            tooltip_flags_mouse: HoveredFlags::STATIONARY
                | HoveredFlags::DELAY_SHORT
                | HoveredFlags::WHEN_DISABLED,
            tooltip_flags_keyboard: HoveredFlags::NO_SHARED_DELAY
                | HoveredFlags::DELAY_NORMAL
                | HoveredFlags::WHEN_DISABLED,
            drag_click_to_input_text: false,
            input_text_enter_keeps_active: false,
            input_text_cursor_blink: true,
            color_edit: ColorEditFlags::DEFAULT_OPTIONS,
            messages: Messages::default(),
            smooth_scrolling: true,
            move_windows_from_anywhere: false,
            resize_windows_from_edges: true,
            scrollbar_scrolls_by_page: false,
            copy_windows_as_text: false,
            draw_mouse_cursor: false,
            docking: true,
            docking_splits: true,
            docking_tabs: true,
            docking_with_shift: false,
            docking_always_tab_bar: false,
            docking_transparent_window: false,
            viewports: true,
            viewports_merge: true,
            viewports_task_bar_icon: true,
            viewports_decoration: false,
            viewports_default_parent: false,
            viewports_focus_windows: true,
            subpixels: None,
            settings_save_delay: 5.0,
            settings_kept_days: None,
            memory_compact_delay: 60.0,
            highlight_id_conflicts: cfg!(debug_assertions),
            ignore_focus_loss: false,
            track_changes: false,
        }
    }
}
