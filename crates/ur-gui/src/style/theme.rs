//! The default look of ur-gui, called "Graphite", dark and light.
//!
//! Surfaces are gray without a tint. The accent color marks what is chosen, switched on or in use,
//! and nothing else, so that it means something. Lines are only where something has an edge that
//! matters, and shadows only below what is in front of something else.

use super::{Col, Colors, Style};
use crate::draw::Shadow;
use crate::math::{Color, vec2};
use crate::text::Weight;

pub(super) const ACCENT_DARK: Color = Color::hex(0x4C8DFF);
pub(super) const ACCENT_LIGHT: Color = Color::hex(0x2468E0);

const CLEAR: Color = Color::TRANSPARENT;

const fn hex(rgb: u32) -> Color {
    Color::hex(rgb)
}

/// `shadow` is how dark the shadow of a window is. On a light background, the same shadow would look
/// much darker.
pub(super) fn with_colors(colors: Colors, shadow: f32) -> Style {
    let black = Color::BLACK;
    Style {
        window_padding: vec2(10.0, 10.0),
        window_rounding: 6.0,
        window_title_weight: Some(Weight::SEMI_BOLD),
        window_shadow: Shadow::new(black.with_alpha(shadow), 32.0).offset([0.0, 12.0]),
        child_rounding: 4.0,
        popup_rounding: 6.0,
        popup_shadow: Shadow::new(black.with_alpha(shadow), 22.0).offset([0.0, 8.0]),
        frame_padding: vec2(8.0, 4.0),
        frame_rounding: 4.0,
        frame_border_size: 1.0,
        item_spacing: vec2(8.0, 6.0),
        item_inner_spacing: vec2(6.0, 4.0),
        cell_padding: vec2(6.0, 3.0),
        indent_spacing: 22.0,
        scrollbar_size: 12.0,
        scrollbar_rounding: 6.0,
        scrollbar_padding: 3.0,
        grab_rounding: 3.0,
        slider_filled: true,
        toggle_size: 0.72,
        radio_mark_size: 0.42,
        tab_rounding: 4.0,
        tab_bar_overline_size: 2.0,
        tab_underline: true,
        menu_item_rounding: 4.0,
        selectable_rounding: 4.0,
        drag_drop_target_rounding: 4.0,
        separator_text_border_size: 1.0,
        hover_duration: 0.1,
        toggle_duration: 0.15,
        open_duration: 0.2,
        popup_duration: 0.15,
        ..Style::imgui_with_colors(colors)
    }
}

pub(super) fn dark(accent: Color) -> Colors {
    let window = hex(0x1B1C1F);
    // Behind white text, the accent has to be darker.
    let muted = |t: f32| accent.lerp(window, t);
    colors(|col| match col {
        Col::Text | Col::InputTextCursor | Col::UnsavedMarker => hex(0xE4E5E8),
        Col::TextDisabled | Col::TabText => hex(0x9A9CA3),
        Col::WindowBg | Col::TitleBg | Col::TitleBgCollapsed => window,
        Col::PopupBg => hex(0x222326),
        Col::Border | Col::Separator | Col::TreeLines | Col::TableBorderStrong => hex(0x33353B),
        Col::FrameBg => hex(0x121315),
        Col::FrameBgHovered => hex(0x18191C),
        Col::FrameBgActive => hex(0x1D1F23),
        Col::TitleBgActive => hex(0x222327),
        Col::MenuBarBg => hex(0x1F2023),
        Col::ScrollbarGrab => hex(0x3A3C42),
        Col::ScrollbarGrabHovered => hex(0x4A4D54),
        Col::ScrollbarGrabActive => hex(0x5B5E66),
        Col::CheckMark => Color::WHITE,
        Col::SliderGrab => muted(0.44),
        Col::SliderGrabActive => muted(0.37),
        Col::Button => hex(0x2C2E33),
        Col::ButtonHovered => hex(0x3A3D44),
        Col::ButtonActive => hex(0x464952),
        Col::Header => muted(0.58),
        Col::HeaderHovered => muted(0.5),
        Col::HeaderActive => muted(0.4),
        Col::CollapsingHeader => hex(0x27282C),
        Col::CollapsingHeaderHovered => hex(0x313338),
        Col::CollapsingHeaderActive => hex(0x3A3D43),
        Col::ResizeGrip => Color::WHITE.with_alpha(0.08),
        Col::TabHovered => hex(0x2B2D31),
        Col::TabDimmedSelectedOverline => hex(0x5B5E66),
        Col::DockingEmptyBg => hex(0x111214),
        Col::PlotLines | Col::PlotHistogram => muted(0.2),
        Col::PlotLinesHovered | Col::PlotHistogramHovered => hex(0xFFB454),
        Col::TableHeaderBg => hex(0x26272B),
        Col::TableBorderLight => hex(0x292B2F),
        Col::TableRowBgAlt => Color::WHITE.with_alpha(0.025),
        Col::TextLink => accent.lerp(Color::WHITE, 0.25),
        Col::NavWindowingHighlight => Color::WHITE.with_alpha(0.6),
        Col::NavWindowingDimBg => Color::BLACK.with_alpha(0.35),
        Col::ModalWindowDimBg => Color::BLACK.with_alpha(0.5),
        other => accented(other, accent),
    })
}

pub(super) fn light(accent: Color) -> Colors {
    let window = hex(0xFBFBFC);
    // Behind dark text, the accent has to be lighter.
    let muted = |t: f32| accent.lerp(Color::WHITE, t);
    colors(|col| match col {
        Col::Text | Col::InputTextCursor | Col::UnsavedMarker => hex(0x1D1E21),
        Col::TextDisabled | Col::TabText => hex(0x676A72),
        Col::WindowBg | Col::TitleBg | Col::TitleBgCollapsed => window,
        Col::PopupBg => Color::WHITE,
        Col::Border | Col::Separator | Col::TreeLines | Col::TableBorderStrong => hex(0xCBCED4),
        Col::FrameBg => Color::WHITE,
        Col::FrameBgHovered => hex(0xF5F7FA),
        Col::FrameBgActive => hex(0xECF0F7),
        Col::TitleBgActive => hex(0xEFF0F3),
        Col::MenuBarBg => hex(0xF4F5F7),
        Col::ScrollbarGrab => hex(0xC6C9CF),
        Col::ScrollbarGrabHovered => hex(0xA9ADB5),
        Col::ScrollbarGrabActive => hex(0x8F949D),
        Col::CheckMark => Color::WHITE,
        Col::SliderGrab => muted(0.6),
        Col::SliderGrabActive => muted(0.5),
        Col::Button => hex(0xE9EAED),
        Col::ButtonHovered => hex(0xDCDEE3),
        Col::ButtonActive => hex(0xCDD0D7),
        Col::Header => muted(0.8),
        Col::HeaderHovered => muted(0.74),
        Col::HeaderActive => muted(0.64),
        Col::CollapsingHeader => hex(0xEEEFF2),
        Col::CollapsingHeaderHovered => hex(0xE3E5E9),
        Col::CollapsingHeaderActive => hex(0xD8DAE0),
        Col::ResizeGrip => Color::BLACK.with_alpha(0.1),
        Col::TabHovered => hex(0xE6E8EC),
        Col::TabDimmedSelectedOverline => hex(0xA9ADB5),
        Col::DockingEmptyBg => hex(0xDFE1E5),
        Col::PlotLines | Col::PlotHistogram => muted(0.15),
        Col::PlotLinesHovered | Col::PlotHistogramHovered => hex(0xE07A10),
        Col::TableHeaderBg => hex(0xF0F1F4),
        Col::TableBorderLight => hex(0xE2E4E8),
        Col::TableRowBgAlt => Color::BLACK.with_alpha(0.025),
        Col::TextLink => accent,
        Col::NavWindowingHighlight => Color::BLACK.with_alpha(0.4),
        Col::NavWindowingDimBg => hex(0x101828).with_alpha(0.2),
        Col::ModalWindowDimBg => hex(0x101828).with_alpha(0.32),
        other => accented(other, accent),
    })
}

/// What both have in common.
fn accented(col: Col, accent: Color) -> Color {
    match col {
        Col::CheckboxSelectedBg
        | Col::SeparatorActive
        | Col::ResizeGripActive
        | Col::TabSelectedOverline
        | Col::DragDropTarget
        | Col::NavCursor => accent,
        Col::SeparatorHovered | Col::ResizeGripHovered => accent.with_alpha(0.65),
        Col::DockingPreview => accent.with_alpha(0.35),
        Col::TextSelectedBg => accent.with_alpha(0.35),
        Col::DragDropTargetBg => accent.with_alpha(0.12),
        // Whatever is not marked shows what is behind it.
        _ => CLEAR,
    }
}

fn colors(color: impl Fn(Col) -> Color) -> Colors {
    let mut colors = Colors([CLEAR; Col::COUNT]);
    for &col in Col::ALL {
        colors[col] = color(col);
    }
    colors
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How well two colors can be told apart, as defined by the W3C in WCAG 2.
    fn contrast(a: Color, b: Color) -> f32 {
        let luminance = |color: Color| {
            let linear = |c: f32| {
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
        };
        let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn text_can_be_read_on_everything() {
        for (name, colors) in [("dark", dark(ACCENT_DARK)), ("light", light(ACCENT_LIGHT))] {
            let window = colors[Col::WindowBg];
            let check = |text: Col, background: Col, least: f32| {
                let behind = window.blend(colors[background]);
                let contrast = contrast(colors[text], behind);
                let (text, background) = (text.name(), background.name());
                assert!(
                    contrast >= least,
                    "{name}: {text} on {background}: {contrast}"
                );
            };
            for background in [
                Col::WindowBg,
                Col::PopupBg,
                Col::FrameBg,
                Col::FrameBgActive,
                Col::TitleBgActive,
                Col::Button,
                Col::ButtonActive,
                Col::Header,
                Col::HeaderActive,
                Col::CollapsingHeaderActive,
                Col::SliderGrabActive,
                Col::TabHovered,
                Col::TableHeaderBg,
                Col::TextSelectedBg,
            ] {
                check(Col::Text, background, 4.5);
            }
            for background in [Col::WindowBg, Col::PopupBg, Col::TitleBgActive] {
                check(Col::TextDisabled, background, 4.5);
                check(Col::TabText, background, 4.5);
            }
            check(Col::TextLink, Col::WindowBg, 4.5);
            // Symbols need less.
            check(Col::CheckMark, Col::CheckboxSelectedBg, 3.0);
            check(Col::CheckboxSelectedBg, Col::WindowBg, 3.0);
            check(Col::NavCursor, Col::WindowBg, 3.0);
        }
    }
}
