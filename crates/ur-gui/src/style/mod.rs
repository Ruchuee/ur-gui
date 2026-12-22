//! Colors, sizes and spacing.
//!
//! Ported from `imgui.h` ("ImGuiStyle", `ImGuiCol_`, `ImGuiStyleVar_`) and `imgui.cpp`
//! ("USER FACING STRUCTURES", "STYLING"). Not carried over:
//!
//! - `FontScaleDpi`: sizes are logical pixels, and the viewport scale is applied for them.
//! - `ColumnsMinSpacing`: the legacy Columns API is not ported.
//! - `HoverFlagsForTooltip*`: they come with the hover flags they are made of.

pub mod presets;
mod theme;

use std::ops::{Index, IndexMut};

use crate::draw::{DrawFlags, DrawShared, Shadow};
use crate::math::{Color, Dir, PixelGrid, Vec2, vec2};
use crate::text::{Antialiasing, Weight};

macro_rules! colors {
    ($($(#[$doc:meta])* $name:ident,)*) => {
        /// Names an entry of [`Colors`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Col {
            $($(#[$doc])* $name,)*
        }

        impl Col {
            pub const ALL: &[Self] = &[$(Self::$name,)*];
            pub const COUNT: usize = Self::ALL.len();

            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$name => stringify!($name),)*
                }
            }
        }
    };
}

colors! {
    Text,
    TextDisabled,
    /// Background of normal windows.
    WindowBg,
    /// Background of child windows.
    ChildBg,
    /// Background of popups, menus and tooltips.
    PopupBg,
    Border,
    BorderShadow,
    /// Background of checkboxes, radio buttons, plots, sliders and text inputs.
    FrameBg,
    FrameBgHovered,
    FrameBgActive,
    TitleBg,
    /// Title bar of the focused window.
    TitleBgActive,
    /// Title bar of a collapsed window.
    TitleBgCollapsed,
    MenuBarBg,
    ScrollbarBg,
    ScrollbarGrab,
    ScrollbarGrabHovered,
    ScrollbarGrabActive,
    /// Checkbox tick and radio button circle.
    CheckMark,
    /// Background of a ticked checkbox; otherwise `FrameBg`.
    CheckboxSelectedBg,
    /// Background of the arrow at the right of a combo box.
    ComboArrowBg,
    SliderGrab,
    SliderGrabActive,
    Button,
    ButtonHovered,
    ButtonActive,
    /// The `Header*` colors are used by collapsing headers, tree nodes, selectables and menu
    /// items.
    Header,
    HeaderHovered,
    HeaderActive,
    /// Background of a collapsing header.
    CollapsingHeader,
    CollapsingHeaderHovered,
    CollapsingHeaderActive,
    Separator,
    SeparatorHovered,
    SeparatorActive,
    /// Resize grip in the lower corners of windows.
    ResizeGrip,
    ResizeGripHovered,
    ResizeGripActive,
    /// Text cursor of text inputs.
    InputTextCursor,
    /// Text of a tab that is neither selected nor hovered.
    TabText,
    /// Hovered tab.
    TabHovered,
    /// Unselected tab in a focused tab bar.
    Tab,
    /// Selected tab in a focused tab bar.
    TabSelected,
    /// Line on top of the selected tab in a focused tab bar.
    TabSelectedOverline,
    /// Unselected tab in an unfocused tab bar.
    TabDimmed,
    /// Selected tab in an unfocused tab bar.
    TabDimmedSelected,
    /// Line on top of the selected tab in an unfocused tab bar.
    TabDimmedSelectedOverline,
    /// Overlay showing where a window is about to be docked.
    DockingPreview,
    /// Background of a dock node with no window in it.
    DockingEmptyBg,
    PlotLines,
    PlotLinesHovered,
    PlotHistogram,
    PlotHistogramHovered,
    TableHeaderBg,
    /// Outer and header borders of tables. Best kept opaque.
    TableBorderStrong,
    /// Inner borders of tables. Best kept opaque.
    TableBorderLight,
    /// Even table rows.
    TableRowBg,
    /// Odd table rows.
    TableRowBgAlt,
    TextLink,
    /// Selected text in a text input.
    TextSelectedBg,
    /// Lines connecting tree nodes.
    TreeLines,
    /// Border around a drop target.
    DragDropTarget,
    /// Background of a drop target.
    DragDropTargetBg,
    /// Marker for unsaved documents in window titles and tabs.
    UnsavedMarker,
    /// Keyboard navigation cursor.
    NavCursor,
    /// Highlight of the window chosen with Ctrl+Tab.
    NavWindowingHighlight,
    /// Dims the screen behind the Ctrl+Tab window list.
    NavWindowingDimBg,
    /// Dims the screen behind a modal window.
    ModalWindowDimBg,
}

/// A color for every [`Col`].
#[derive(Clone, Debug, PartialEq)]
pub struct Colors(pub [Color; Col::COUNT]);

impl Index<Col> for Colors {
    type Output = Color;
    #[inline]
    fn index(&self, col: Col) -> &Color {
        &self.0[col as usize]
    }
}

impl IndexMut<Col> for Colors {
    #[inline]
    fn index_mut(&mut self, col: Col) -> &mut Color {
        &mut self.0[col as usize]
    }
}

/// How the lines connecting tree nodes are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TreeLines {
    #[default]
    None,
    /// The vertical line runs to the end of the node's content. Faster for large trees.
    Full,
    /// The vertical line ends at the last child node. Slower for large trees.
    ToNodes,
}

/// The look of the UI: all colors, sizes, spacing and a few timings.
///
/// Sizes are in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// Font size before `font_scale` is applied.
    pub font_size_base: f32,
    /// Global text scale, for the application or its user to set.
    pub font_scale: f32,

    /// Opacity of the whole UI.
    pub alpha: f32,
    /// Extra opacity factor for disabled items.
    pub disabled_alpha: f32,
    /// Space between a window's border and its content.
    pub window_padding: Vec2,
    pub window_rounding: f32,
    pub window_border_size: f32,
    /// How far around a window's border the mouse grabs it for resizing.
    pub window_border_hover_padding: f32,
    pub window_min_size: Vec2,
    /// Alignment of the title: `(0.0, 0.5)` is left and vertically centered.
    pub window_title_align: Vec2,
    /// How heavy titles are, or `None` for the same weight as other text.
    pub window_title_weight: Option<Weight>,
    /// Behind windows, except for docked ones.
    pub window_shadow: Shadow,
    /// Side of the title bar the collapse button is on, or `None` to hide it.
    pub window_menu_button_position: Option<Dir>,
    pub child_rounding: f32,
    pub child_border_size: f32,
    /// Tooltips use `window_rounding`.
    pub popup_rounding: f32,
    pub popup_border_size: f32,
    /// Behind popups, menus and tooltips.
    pub popup_shadow: Shadow,
    /// Space between the border and the content of a framed widget.
    pub frame_padding: Vec2,
    pub frame_rounding: f32,
    pub frame_border_size: f32,
    /// Space between widgets and between lines.
    pub item_spacing: Vec2,
    /// Space between the parts of a widget, such as a slider and its label.
    pub item_inner_spacing: Vec2,
    /// Padding in a table cell. `x` is fixed for a table, `y` may change between rows.
    pub cell_padding: Vec2,
    /// Grows the area widgets react to, for imprecise touch input. Widgets are not sorted,
    /// so where two overlap the first one wins.
    pub touch_extra_padding: Vec2,
    /// Indentation of a tree level, normally the font size plus twice `frame_padding.x`.
    pub indent_spacing: f32,
    pub scrollbar_size: f32,
    pub scrollbar_rounding: f32,
    pub scrollbar_padding: f32,
    /// Smallest length of a slider or scrollbar grab.
    pub grab_min_size: f32,
    pub grab_rounding: f32,
    /// Fill sliders from their start up to the value, instead of showing a grab.
    pub slider_filled: bool,
    /// Side of the box of checkboxes, radio buttons and switches, relative to the height of
    /// other widgets.
    pub toggle_size: f32,
    /// Size of the dot in a radio button, relative to the box.
    pub radio_mark_size: f32,
    /// Size of the dead zone around zero on logarithmic sliders that cross zero.
    pub log_slider_deadzone: f32,
    pub image_rounding: f32,
    pub image_border_size: f32,
    pub tab_rounding: f32,
    pub tab_border_size: f32,
    pub tab_min_width_base: f32,
    /// Smallest width tabs shrink to before the bar scrolls.
    pub tab_min_width_shrink: f32,
    /// When the selected tab shows its close button. Negative: always. 0: when hovered.
    /// Positive: when hovered and at least this wide. `f32::MAX`: always, without shrinking.
    pub tab_close_button_min_width_selected: f32,
    /// The same for the other tabs, except that `f32::MAX` never shows the button.
    pub tab_close_button_min_width_unselected: f32,
    pub tab_bar_border_size: f32,
    /// Thickness of the line at the selected tab.
    pub tab_bar_overline_size: f32,
    /// Put that line below the tab instead of on top of it.
    pub tab_underline: bool,
    /// In radians, up to 50 degrees either way.
    pub table_angled_headers_angle: f32,
    pub table_angled_headers_text_align: Vec2,
    pub tree_lines: TreeLines,
    pub tree_lines_size: f32,
    /// Radius of the bend where a tree line meets a child node.
    pub tree_lines_rounding: f32,
    pub menu_item_rounding: f32,
    /// Adjacent selected items only look right with 0.
    pub selectable_rounding: f32,
    /// Negative uses `frame_rounding`.
    pub drag_drop_target_rounding: f32,
    pub drag_drop_target_border_size: f32,
    /// How far the frame of a drop target extends past the item.
    pub drag_drop_target_padding: f32,
    /// Size of the red, green, blue and alpha markers of color inputs.
    pub color_marker_size: f32,
    /// Side of a color input the color button is on: left or right.
    pub color_button_position: Dir,
    pub button_text_align: Vec2,
    /// Best kept left-aligned, so that several selectables can share a line.
    pub selectable_text_align: Vec2,
    pub input_text_cursor_size: f32,
    pub separator_size: f32,
    pub separator_text_border_size: f32,
    pub separator_text_align: Vec2,
    pub separator_text_padding: Vec2,
    /// How much of a window stays visible when it is moved off the edge of the screen.
    pub display_window_padding: Vec2,
    /// Margin at the edge of the screen that windows and popups keep clear of.
    pub display_safe_area_padding: Vec2,
    pub docking_node_has_close_button: bool,
    pub docking_separator_size: f32,
    /// Scale of the mouse cursor when ur-gui draws it.
    pub mouse_cursor_scale: f32,

    /// Width and height of arrows relative to the space they get.
    pub symbol_arrow_size_factor: Vec2,
    /// Stroke width of arrows relative to the space they get, up to 0.5. 0 fills them.
    pub symbol_arrow_thickness_factor: f32,

    /// How the edges of letters are smoothed.
    pub text_antialiasing: Antialiasing,
    pub anti_aliased_lines: bool,
    /// Nicer for thick lines, but costs more vertices.
    pub anti_aliased_line_ends: bool,
    pub anti_aliased_fill: bool,
    /// How far a tessellated curve may be from the real one, in physical pixels.
    pub curve_tessellation_max_error: f32,
    /// The same for circles and rounded corners.
    pub circle_tessellation_max_error: f32,

    pub colors: Colors,

    /// How long widgets take to change their color when the mouse comes or goes, in seconds. 0 turns
    /// this animation off, and the same goes for the next ones.
    pub hover_duration: f32,
    /// How long check marks, switches and the like take to change.
    pub toggle_duration: f32,
    /// How long the content of tree nodes and collapsing headers takes to unfold.
    pub open_duration: f32,
    /// How long popups and windows take to appear.
    pub popup_duration: f32,

    /// How long the mouse has to rest before it counts as stationary, in seconds.
    pub hover_stationary_delay: f32,
    /// The short hover delay, in seconds.
    pub hover_delay_short: f32,
    /// The normal hover delay, in seconds.
    pub hover_delay_normal: f32,
}

impl Default for Style {
    /// [`dark`](Self::dark).
    fn default() -> Self {
        Self::dark()
    }
}

impl Style {
    /// The default look: neutral grays, where color only marks what is chosen or in use, and shadows
    /// lift what is in front of something else.
    pub fn dark() -> Self {
        theme::with_colors(theme::dark(theme::ACCENT_DARK), 0.5)
    }

    /// The same on a light background.
    pub fn light() -> Self {
        theme::with_colors(theme::light(theme::ACCENT_LIGHT), 0.22)
    }

    /// [`dark`](Self::dark) with another color in the place of blue. It has to be dark enough for
    /// white text on it.
    pub fn dark_with_accent(accent: Color) -> Self {
        Self {
            colors: theme::dark(accent),
            ..Self::dark()
        }
    }

    /// [`light`](Self::light) with another color in the place of blue. It has to be dark enough for
    /// white text on it.
    pub fn light_with_accent(accent: Color) -> Self {
        Self {
            colors: theme::light(accent),
            ..Self::light()
        }
    }

    /// The look of Dear ImGui.
    pub fn imgui_dark() -> Self {
        Self::imgui_with_colors(presets::dark())
    }

    /// The light look of Dear ImGui.
    pub fn imgui_light() -> Self {
        Self::imgui_with_colors(presets::light())
    }

    /// The look of early versions of Dear ImGui.
    pub fn imgui_classic() -> Self {
        Self::imgui_with_colors(presets::classic())
    }

    /// The sizes of Dear ImGui with the given colors, without shadows and animations. A theme that
    /// was made for it can be taken over from here.
    pub fn imgui_with_colors(colors: Colors) -> Self {
        Self {
            font_size_base: crate::text::DEFAULT_FONT_SIZE,
            font_scale: 1.0,

            alpha: 1.0,
            disabled_alpha: 0.6,
            window_padding: vec2(8.0, 8.0),
            window_rounding: 0.0,
            window_border_size: 1.0,
            window_border_hover_padding: 4.0,
            window_min_size: vec2(32.0, 32.0),
            window_title_align: vec2(0.0, 0.5),
            window_title_weight: None,
            window_shadow: Shadow::NONE,
            window_menu_button_position: Some(Dir::Left),
            child_rounding: 0.0,
            child_border_size: 1.0,
            popup_rounding: 0.0,
            popup_border_size: 1.0,
            popup_shadow: Shadow::NONE,
            frame_padding: vec2(4.0, 3.0),
            frame_rounding: 0.0,
            frame_border_size: 0.0,
            item_spacing: vec2(8.0, 4.0),
            item_inner_spacing: vec2(4.0, 4.0),
            cell_padding: vec2(4.0, 2.0),
            touch_extra_padding: Vec2::ZERO,
            indent_spacing: 21.0,
            scrollbar_size: 14.0,
            scrollbar_rounding: 9.0,
            scrollbar_padding: 2.0,
            grab_min_size: 12.0,
            grab_rounding: 0.0,
            slider_filled: false,
            toggle_size: 1.0,
            radio_mark_size: 0.67,
            log_slider_deadzone: 4.0,
            image_rounding: 0.0,
            image_border_size: 0.0,
            tab_rounding: 5.0,
            tab_border_size: 0.0,
            tab_min_width_base: 1.0,
            tab_min_width_shrink: 80.0,
            tab_close_button_min_width_selected: -1.0,
            tab_close_button_min_width_unselected: 0.0,
            tab_bar_border_size: 1.0,
            tab_bar_overline_size: 1.0,
            tab_underline: false,
            table_angled_headers_angle: 35.0_f32.to_radians(),
            table_angled_headers_text_align: vec2(0.5, 0.0),
            tree_lines: TreeLines::None,
            tree_lines_size: 1.0,
            tree_lines_rounding: 0.0,
            menu_item_rounding: 0.0,
            selectable_rounding: 0.0,
            drag_drop_target_rounding: 0.0,
            drag_drop_target_border_size: 2.0,
            drag_drop_target_padding: 3.0,
            color_marker_size: 3.0,
            color_button_position: Dir::Right,
            button_text_align: vec2(0.5, 0.5),
            selectable_text_align: Vec2::ZERO,
            input_text_cursor_size: 1.0,
            separator_size: 1.0,
            separator_text_border_size: 3.0,
            separator_text_align: vec2(0.0, 0.5),
            separator_text_padding: vec2(20.0, 3.0),
            display_window_padding: vec2(19.0, 19.0),
            display_safe_area_padding: vec2(3.0, 3.0),
            docking_node_has_close_button: true,
            docking_separator_size: 2.0,
            mouse_cursor_scale: 1.0,

            symbol_arrow_size_factor: vec2(0.72, 0.40),
            symbol_arrow_thickness_factor: 0.30,

            text_antialiasing: Antialiasing::Auto,
            anti_aliased_lines: true,
            anti_aliased_line_ends: false,
            anti_aliased_fill: true,
            curve_tessellation_max_error: 1.12,
            circle_tessellation_max_error: 0.30,

            colors,

            hover_duration: 0.0,
            toggle_duration: 0.0,
            open_duration: 0.0,
            popup_duration: 0.0,

            hover_stationary_delay: 0.15,
            hover_delay_short: 0.15,
            hover_delay_normal: 0.40,
        }
    }

    /// Scales all padding, spacing, rounding and thickness values, but not fonts. For
    /// letting the user enlarge the UI: the display's own scale is applied without it.
    ///
    /// Results are rounded down to whole pixels, so scaling twice is not the same as scaling
    /// once by the product. Start from a fresh style each time.
    pub fn scale_all_sizes(&mut self, factor: f32) {
        macro_rules! scale {
            ($($field:ident)*) => {
                $(self.$field = (self.$field * factor).trunc();)*
            };
        }
        scale! {
            window_padding window_rounding window_border_size window_border_hover_padding
            window_min_size child_rounding child_border_size popup_rounding popup_border_size
            frame_padding frame_rounding frame_border_size item_spacing item_inner_spacing
            cell_padding touch_extra_padding indent_spacing scrollbar_size scrollbar_rounding
            scrollbar_padding grab_min_size grab_rounding log_slider_deadzone image_rounding
            image_border_size tab_rounding tab_border_size tab_min_width_base
            tab_min_width_shrink tab_bar_border_size tab_bar_overline_size tree_lines_size
            tree_lines_rounding menu_item_rounding selectable_rounding drag_drop_target_rounding
            drag_drop_target_border_size drag_drop_target_padding color_marker_size
            input_text_cursor_size separator_size separator_text_border_size
            separator_text_padding display_window_padding display_safe_area_padding
            docking_separator_size mouse_cursor_scale
        }
        self.window_shadow = self.window_shadow.scaled(factor);
        self.popup_shadow = self.popup_shadow.scaled(factor);
        // Zero, negative values and `f32::MAX` have special meanings.
        for width in [
            &mut self.tab_close_button_min_width_selected,
            &mut self.tab_close_button_min_width_unselected,
        ] {
            if *width > 0.0 && *width != f32::MAX {
                *width = (*width * factor).trunc();
            }
        }
    }

    /// Rounds everything that is measured in pixels to whole physical ones, so that edges are
    /// sharp at any scale.
    pub(crate) fn snap(&mut self, grid: PixelGrid) {
        macro_rules! snap {
            ($($field:ident)*) => {
                $(self.$field = self.$field.snap(grid);)*
            };
        }
        snap! {
            window_padding window_rounding window_border_size window_border_hover_padding
            window_min_size child_rounding child_border_size popup_rounding popup_border_size
            frame_padding frame_rounding frame_border_size item_spacing item_inner_spacing
            cell_padding touch_extra_padding indent_spacing scrollbar_size scrollbar_rounding
            scrollbar_padding grab_min_size grab_rounding image_rounding image_border_size
            tab_rounding tab_border_size tab_bar_border_size tab_bar_overline_size
            tree_lines_size tree_lines_rounding menu_item_rounding selectable_rounding
            drag_drop_target_border_size drag_drop_target_padding color_marker_size
            input_text_cursor_size separator_size separator_text_border_size
            separator_text_padding display_window_padding display_safe_area_padding
            docking_separator_size
        }
    }

    /// Hands the drawing code the settings it takes from the style. They apply to draw lists
    /// from their next [`reset`](crate::draw::DrawList::reset) on.
    pub fn configure(&self, shared: &mut DrawShared) {
        let mut flags = shared.initial_flags();
        flags.set(DrawFlags::ANTI_ALIASED_LINES, self.anti_aliased_lines);
        flags.set(
            DrawFlags::ANTI_ALIASED_LINE_ENDS,
            self.anti_aliased_line_ends,
        );
        flags.set(DrawFlags::ANTI_ALIASED_FILL, self.anti_aliased_fill);
        shared.set_initial_flags(flags);
        shared.set_antialiasing(self.text_antialiasing);
        shared.set_curve_tessellation_max_error(self.curve_tessellation_max_error);
        shared.set_circle_tessellation_max_error(self.circle_tessellation_max_error);
    }
}

/// A length or a pair of them.
trait Length {
    fn snap(self, grid: PixelGrid) -> Self;
}

impl Length for f32 {
    fn snap(self, grid: PixelGrid) -> Self {
        grid.length(self)
    }
}

impl Length for Vec2 {
    fn snap(self, grid: PixelGrid) -> Self {
        vec2(grid.length(self.x), grid.length(self.y))
    }
}

/// `px` marks what is measured in pixels.
macro_rules! style_vars {
    ($($name:ident($ty:ty) => $field:ident $($px:ident)?,)*) => {
        /// A [`Style`] field that UI code may change for a scope, with its new value.
        ///
        /// Fields that only make sense for the whole UI are missing here; set them on the
        /// style itself.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum StyleVar {
            $($name($ty),)*
        }

        impl Style {
            /// Sets one variable and returns its previous value, ready to be set back.
            pub fn replace_var(&mut self, var: StyleVar) -> StyleVar {
                match var {
                    $(StyleVar::$name(value) => {
                        StyleVar::$name(std::mem::replace(&mut self.$field, value))
                    })*
                }
            }
        }

        impl StyleVar {
            /// See [`Style::snap`].
            pub(crate) fn snapped(self, grid: PixelGrid) -> Self {
                match self {
                    $(Self::$name(value) => Self::$name(style_vars!(@snap value grid $($px)?)),)*
                }
            }
        }
    };
    (@snap $value:ident $grid:ident px) => { $value.snap($grid) };
    (@snap $value:ident $grid:ident) => { $value };
}

style_vars! {
    Alpha(f32) => alpha,
    DisabledAlpha(f32) => disabled_alpha,
    WindowPadding(Vec2) => window_padding px,
    WindowRounding(f32) => window_rounding px,
    WindowBorderSize(f32) => window_border_size px,
    WindowMinSize(Vec2) => window_min_size px,
    WindowTitleAlign(Vec2) => window_title_align,
    WindowShadow(Shadow) => window_shadow,
    ChildRounding(f32) => child_rounding px,
    ChildBorderSize(f32) => child_border_size px,
    PopupRounding(f32) => popup_rounding px,
    PopupBorderSize(f32) => popup_border_size px,
    PopupShadow(Shadow) => popup_shadow,
    FramePadding(Vec2) => frame_padding px,
    FrameRounding(f32) => frame_rounding px,
    FrameBorderSize(f32) => frame_border_size px,
    ItemSpacing(Vec2) => item_spacing px,
    ItemInnerSpacing(Vec2) => item_inner_spacing px,
    IndentSpacing(f32) => indent_spacing px,
    CellPadding(Vec2) => cell_padding px,
    ScrollbarSize(f32) => scrollbar_size px,
    ScrollbarRounding(f32) => scrollbar_rounding px,
    ScrollbarPadding(f32) => scrollbar_padding px,
    GrabMinSize(f32) => grab_min_size px,
    GrabRounding(f32) => grab_rounding px,
    ImageRounding(f32) => image_rounding px,
    ImageBorderSize(f32) => image_border_size px,
    TabRounding(f32) => tab_rounding px,
    TabBorderSize(f32) => tab_border_size px,
    TabMinWidthBase(f32) => tab_min_width_base,
    TabMinWidthShrink(f32) => tab_min_width_shrink,
    TabBarBorderSize(f32) => tab_bar_border_size px,
    TabBarOverlineSize(f32) => tab_bar_overline_size px,
    TableAngledHeadersAngle(f32) => table_angled_headers_angle,
    TableAngledHeadersTextAlign(Vec2) => table_angled_headers_text_align,
    TreeLinesSize(f32) => tree_lines_size px,
    TreeLinesRounding(f32) => tree_lines_rounding px,
    MenuItemRounding(f32) => menu_item_rounding px,
    SelectableRounding(f32) => selectable_rounding px,
    DragDropTargetRounding(f32) => drag_drop_target_rounding,
    ButtonTextAlign(Vec2) => button_text_align,
    SelectableTextAlign(Vec2) => selectable_text_align,
    SeparatorSize(f32) => separator_size px,
    SeparatorTextBorderSize(f32) => separator_text_border_size px,
    SeparatorTextAlign(Vec2) => separator_text_align,
    SeparatorTextPadding(Vec2) => separator_text_padding px,
    DockingSeparatorSize(f32) => docking_separator_size px,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_a_var_returns_the_old_value() {
        let mut style = Style::imgui_dark();
        let before = style.clone();
        let old = style.replace_var(StyleVar::FramePadding(vec2(9.0, 9.0)));
        assert_eq!(old, StyleVar::FramePadding(vec2(4.0, 3.0)));
        assert_eq!(style.frame_padding, vec2(9.0, 9.0));
        style.replace_var(old);
        assert_eq!(style, before);
    }

    #[test]
    fn scaling_keeps_special_values() {
        let mut style = Style {
            tab_close_button_min_width_unselected: f32::MAX,
            ..Style::imgui_dark()
        };
        style.scale_all_sizes(1.5);
        assert_eq!(style.window_padding, vec2(12.0, 12.0));
        assert_eq!(style.window_border_size, 1.0);
        assert_eq!(style.tab_close_button_min_width_selected, -1.0);
        assert_eq!(style.tab_close_button_min_width_unselected, f32::MAX);
        assert_eq!(style.alpha, 1.0);
    }

    #[test]
    fn colors_are_indexed_by_name() {
        assert_eq!(Col::ALL.len(), Col::COUNT);
        for (i, col) in Col::ALL.iter().enumerate() {
            assert_eq!(*col as usize, i);
        }
        let dark = presets::dark();
        assert_eq!(dark[Col::Button], Color::rgba(0.26, 0.59, 0.98, 0.40));
        assert_eq!(dark[Col::Separator], dark[Col::Border]);
        assert_eq!(Col::ModalWindowDimBg.name(), "ModalWindowDimBg");
    }
}
