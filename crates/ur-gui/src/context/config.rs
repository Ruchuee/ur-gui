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
    /// How long a button that repeats has to be held before it does, in seconds.
    pub repeat_delay: f32,
    /// The time between two repetitions, in seconds.
    pub repeat_interval: f32,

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

    /// How many seconds after a change the [`FrameOutput`](super::FrameOutput) asks to save the
    /// settings.
    pub settings_save_delay: f32,
    /// Free the buffers of windows that have not been shown for this many seconds.
    pub memory_compact_delay: f32,

    /// When several widgets under the mouse have the same ID, mark them and explain what to do
    /// about it. On by default in debug builds.
    pub highlight_id_conflicts: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            double_click_time: 0.30,
            double_click_distance: 6.0,
            drag_threshold: 6.0,
            repeat_delay: 0.275,
            repeat_interval: 0.050,
            smooth_scrolling: true,
            move_windows_from_anywhere: false,
            resize_windows_from_edges: true,
            scrollbar_scrolls_by_page: false,
            settings_save_delay: 5.0,
            memory_compact_delay: 60.0,
            highlight_id_conflicts: cfg!(debug_assertions),
        }
    }
}
