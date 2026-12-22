//! The colors of Dear ImGui: dark, light and classic. What it has no color for is like something
//! that has one.
//!
//! Ported from `imgui_draw.cpp`, "Style functions".

use super::{Col, Colors};
use crate::math::Color;

const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color::rgba(r, g, b, a)
}

/// Dear ImGui's default look.
pub fn dark() -> Colors {
    let mut c = Colors([Color::TRANSPARENT; Col::COUNT]);
    c[Col::Text] = rgba(1.00, 1.00, 1.00, 1.00);
    c[Col::TextDisabled] = rgba(0.58, 0.58, 0.58, 1.00);
    c[Col::WindowBg] = rgba(0.15, 0.15, 0.15, 1.00);
    c[Col::ChildBg] = rgba(0.17, 0.17, 0.17, 0.00);
    c[Col::PopupBg] = rgba(0.14, 0.14, 0.14, 0.94);
    c[Col::Border] = rgba(0.43, 0.43, 0.50, 0.50);
    c[Col::BorderShadow] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::FrameBg] = rgba(0.10, 0.10, 0.10, 1.00);
    c[Col::FrameBgHovered] = rgba(0.19, 0.25, 0.31, 1.00);
    c[Col::FrameBgActive] = rgba(0.21, 0.33, 0.47, 1.00);
    c[Col::TitleBg] = rgba(0.04, 0.04, 0.04, 1.00);
    c[Col::TitleBgActive] = rgba(0.16, 0.29, 0.48, 1.00);
    c[Col::TitleBgCollapsed] = rgba(0.00, 0.00, 0.00, 0.51);
    c[Col::MenuBarBg] = rgba(0.14, 0.14, 0.14, 1.00);
    c[Col::ScrollbarBg] = rgba(0.02, 0.02, 0.02, 0.53);
    c[Col::ScrollbarGrab] = rgba(0.31, 0.31, 0.31, 1.00);
    c[Col::ScrollbarGrabHovered] = rgba(0.41, 0.41, 0.41, 1.00);
    c[Col::ScrollbarGrabActive] = rgba(0.51, 0.51, 0.51, 1.00);
    c[Col::CheckMark] = rgba(0.26, 0.59, 0.98, 1.00);
    c[Col::CheckboxSelectedBg] = c[Col::FrameBg].lerp(c[Col::FrameBgHovered], 0.65);
    c[Col::SliderGrab] = rgba(0.24, 0.52, 0.88, 1.00);
    c[Col::SliderGrabActive] = rgba(0.26, 0.59, 0.98, 1.00);
    c[Col::Button] = rgba(0.26, 0.59, 0.98, 0.40);
    c[Col::ButtonHovered] = rgba(0.26, 0.59, 0.98, 1.00);
    c[Col::ButtonActive] = rgba(0.06, 0.53, 0.98, 1.00);
    c[Col::Header] = rgba(0.26, 0.59, 0.98, 0.31);
    c[Col::HeaderHovered] = rgba(0.26, 0.59, 0.98, 0.80);
    c[Col::HeaderActive] = rgba(0.26, 0.59, 0.98, 1.00);
    for (own, other) in [
        (Col::CollapsingHeader, Col::Header),
        (Col::CollapsingHeaderHovered, Col::HeaderHovered),
        (Col::CollapsingHeaderActive, Col::HeaderActive),
        (Col::ComboArrowBg, Col::Button),
        (Col::TabText, Col::Text),
    ] {
        c[own] = c[other];
    }
    c[Col::Separator] = c[Col::Border];
    c[Col::SeparatorHovered] = rgba(0.10, 0.40, 0.75, 0.78);
    c[Col::SeparatorActive] = rgba(0.10, 0.40, 0.75, 1.00);
    c[Col::ResizeGrip] = rgba(0.26, 0.59, 0.98, 0.20);
    c[Col::ResizeGripHovered] = rgba(0.26, 0.59, 0.98, 0.67);
    c[Col::ResizeGripActive] = rgba(0.26, 0.59, 0.98, 0.95);
    c[Col::InputTextCursor] = c[Col::Text];
    c[Col::TabHovered] = c[Col::HeaderHovered];
    c[Col::Tab] = c[Col::Header].lerp(c[Col::TitleBgActive], 0.80);
    c[Col::TabSelected] = c[Col::HeaderActive].lerp(c[Col::TitleBgActive], 0.60);
    c[Col::TabSelectedOverline] = c[Col::HeaderActive];
    c[Col::TabDimmed] = c[Col::Tab].lerp(c[Col::TitleBg], 0.80);
    c[Col::TabDimmedSelected] = c[Col::TabSelected].lerp(c[Col::TitleBg], 0.40);
    c[Col::TabDimmedSelectedOverline] = rgba(0.50, 0.50, 0.50, 0.00);
    c[Col::DockingPreview] = c[Col::HeaderActive].multiply_alpha(0.7);
    c[Col::DockingEmptyBg] = rgba(0.10, 0.10, 0.10, 1.00);
    c[Col::PlotLines] = rgba(0.61, 0.61, 0.61, 1.00);
    c[Col::PlotLinesHovered] = rgba(1.00, 0.43, 0.35, 1.00);
    c[Col::PlotHistogram] = rgba(0.90, 0.70, 0.00, 1.00);
    c[Col::PlotHistogramHovered] = rgba(1.00, 0.60, 0.00, 1.00);
    c[Col::TableHeaderBg] = rgba(0.28, 0.28, 0.29, 1.00);
    c[Col::TableBorderStrong] = rgba(0.40, 0.40, 0.45, 1.00);
    c[Col::TableBorderLight] = rgba(0.32, 0.32, 0.34, 1.00);
    c[Col::TableRowBg] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::TableRowBgAlt] = rgba(1.00, 1.00, 1.00, 0.06);
    c[Col::TextLink] = c[Col::HeaderActive];
    c[Col::TextSelectedBg] = rgba(0.26, 0.59, 0.98, 0.35);
    c[Col::TreeLines] = c[Col::Border];
    c[Col::DragDropTarget] = rgba(1.00, 1.00, 0.00, 0.90);
    c[Col::DragDropTargetBg] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::UnsavedMarker] = rgba(1.00, 1.00, 1.00, 1.00);
    c[Col::NavCursor] = rgba(0.26, 0.59, 0.98, 1.00);
    c[Col::NavWindowingHighlight] = rgba(1.00, 1.00, 1.00, 0.70);
    c[Col::NavWindowingDimBg] = rgba(0.80, 0.80, 0.80, 0.20);
    c[Col::ModalWindowDimBg] = rgba(0.80, 0.80, 0.80, 0.35);
    c
}

/// The look of early Dear ImGui versions.
pub fn classic() -> Colors {
    let mut c = Colors([Color::TRANSPARENT; Col::COUNT]);
    c[Col::Text] = rgba(0.90, 0.90, 0.90, 1.00);
    c[Col::TextDisabled] = rgba(0.60, 0.60, 0.60, 1.00);
    c[Col::WindowBg] = rgba(0.00, 0.00, 0.00, 0.85);
    c[Col::ChildBg] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::PopupBg] = rgba(0.11, 0.11, 0.14, 0.92);
    c[Col::Border] = rgba(0.50, 0.50, 0.50, 0.50);
    c[Col::BorderShadow] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::FrameBg] = rgba(0.43, 0.43, 0.43, 0.39);
    c[Col::FrameBgHovered] = rgba(0.47, 0.47, 0.69, 0.40);
    c[Col::FrameBgActive] = rgba(0.42, 0.41, 0.64, 0.69);
    c[Col::TitleBg] = rgba(0.27, 0.27, 0.54, 0.83);
    c[Col::TitleBgActive] = rgba(0.32, 0.32, 0.63, 0.87);
    c[Col::TitleBgCollapsed] = rgba(0.40, 0.40, 0.80, 0.20);
    c[Col::MenuBarBg] = rgba(0.40, 0.40, 0.55, 0.80);
    c[Col::ScrollbarBg] = rgba(0.20, 0.25, 0.30, 0.60);
    c[Col::ScrollbarGrab] = rgba(0.40, 0.40, 0.80, 0.30);
    c[Col::ScrollbarGrabHovered] = rgba(0.40, 0.40, 0.80, 0.40);
    c[Col::ScrollbarGrabActive] = rgba(0.41, 0.39, 0.80, 0.60);
    c[Col::CheckMark] = rgba(0.90, 0.90, 0.90, 0.50);
    c[Col::CheckboxSelectedBg] = c[Col::FrameBg].lerp(c[Col::FrameBgActive], 0.65);
    c[Col::SliderGrab] = rgba(1.00, 1.00, 1.00, 0.30);
    c[Col::SliderGrabActive] = rgba(0.41, 0.39, 0.80, 0.60);
    c[Col::Button] = rgba(0.35, 0.40, 0.61, 0.62);
    c[Col::ButtonHovered] = rgba(0.40, 0.48, 0.71, 0.79);
    c[Col::ButtonActive] = rgba(0.46, 0.54, 0.80, 1.00);
    c[Col::Header] = rgba(0.40, 0.40, 0.90, 0.45);
    c[Col::HeaderHovered] = rgba(0.45, 0.45, 0.90, 0.80);
    c[Col::HeaderActive] = rgba(0.53, 0.53, 0.87, 0.80);
    for (own, other) in [
        (Col::CollapsingHeader, Col::Header),
        (Col::CollapsingHeaderHovered, Col::HeaderHovered),
        (Col::CollapsingHeaderActive, Col::HeaderActive),
        (Col::ComboArrowBg, Col::Button),
        (Col::TabText, Col::Text),
    ] {
        c[own] = c[other];
    }
    c[Col::Separator] = rgba(0.50, 0.50, 0.50, 0.60);
    c[Col::SeparatorHovered] = rgba(0.60, 0.60, 0.70, 1.00);
    c[Col::SeparatorActive] = rgba(0.70, 0.70, 0.90, 1.00);
    c[Col::ResizeGrip] = rgba(1.00, 1.00, 1.00, 0.10);
    c[Col::ResizeGripHovered] = rgba(0.78, 0.82, 1.00, 0.60);
    c[Col::ResizeGripActive] = rgba(0.78, 0.82, 1.00, 0.90);
    c[Col::InputTextCursor] = c[Col::Text];
    c[Col::TabHovered] = c[Col::HeaderHovered];
    c[Col::Tab] = c[Col::Header].lerp(c[Col::TitleBgActive], 0.80);
    c[Col::TabSelected] = c[Col::HeaderActive].lerp(c[Col::TitleBgActive], 0.60);
    c[Col::TabSelectedOverline] = c[Col::HeaderActive];
    c[Col::TabDimmed] = c[Col::Tab].lerp(c[Col::TitleBg], 0.80);
    c[Col::TabDimmedSelected] = c[Col::TabSelected].lerp(c[Col::TitleBg], 0.40);
    c[Col::TabDimmedSelectedOverline] = rgba(0.53, 0.53, 0.87, 0.00);
    c[Col::DockingPreview] = c[Col::Header].multiply_alpha(0.7);
    c[Col::DockingEmptyBg] = rgba(0.20, 0.20, 0.20, 1.00);
    c[Col::PlotLines] = rgba(1.00, 1.00, 1.00, 1.00);
    c[Col::PlotLinesHovered] = rgba(0.90, 0.70, 0.00, 1.00);
    c[Col::PlotHistogram] = rgba(0.90, 0.70, 0.00, 1.00);
    c[Col::PlotHistogramHovered] = rgba(1.00, 0.60, 0.00, 1.00);
    c[Col::TableHeaderBg] = rgba(0.27, 0.27, 0.38, 1.00);
    c[Col::TableBorderStrong] = rgba(0.31, 0.31, 0.45, 1.00);
    c[Col::TableBorderLight] = rgba(0.26, 0.26, 0.28, 1.00);
    c[Col::TableRowBg] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::TableRowBgAlt] = rgba(1.00, 1.00, 1.00, 0.07);
    c[Col::TextLink] = c[Col::HeaderActive];
    c[Col::TextSelectedBg] = rgba(0.00, 0.00, 1.00, 0.35);
    c[Col::TreeLines] = c[Col::Border];
    c[Col::DragDropTarget] = rgba(1.00, 1.00, 0.00, 0.90);
    c[Col::DragDropTargetBg] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::UnsavedMarker] = rgba(0.90, 0.90, 0.90, 1.00);
    c[Col::NavCursor] = c[Col::HeaderHovered];
    c[Col::NavWindowingHighlight] = rgba(1.00, 1.00, 1.00, 0.70);
    c[Col::NavWindowingDimBg] = rgba(0.80, 0.80, 0.80, 0.20);
    c[Col::ModalWindowDimBg] = rgba(0.20, 0.20, 0.20, 0.35);
    c
}

/// Best used with borders and a custom, thicker font.
pub fn light() -> Colors {
    let mut c = Colors([Color::TRANSPARENT; Col::COUNT]);
    c[Col::Text] = rgba(0.00, 0.00, 0.00, 1.00);
    c[Col::TextDisabled] = rgba(0.60, 0.60, 0.60, 1.00);
    c[Col::WindowBg] = rgba(0.94, 0.94, 0.94, 1.00);
    c[Col::ChildBg] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::PopupBg] = rgba(1.00, 1.00, 1.00, 0.98);
    c[Col::Border] = rgba(0.00, 0.00, 0.00, 0.30);
    c[Col::BorderShadow] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::FrameBg] = rgba(1.00, 1.00, 1.00, 1.00);
    c[Col::FrameBgHovered] = rgba(0.26, 0.59, 0.98, 0.40);
    c[Col::FrameBgActive] = rgba(0.26, 0.59, 0.98, 0.67);
    c[Col::TitleBg] = rgba(0.82, 0.82, 0.82, 1.00);
    c[Col::TitleBgActive] = rgba(1.00, 1.00, 1.00, 1.00);
    c[Col::TitleBgCollapsed] = rgba(1.00, 1.00, 1.00, 0.43);
    c[Col::MenuBarBg] = rgba(0.86, 0.86, 0.86, 1.00);
    c[Col::ScrollbarBg] = rgba(0.98, 0.98, 0.98, 0.53);
    c[Col::ScrollbarGrab] = rgba(0.69, 0.69, 0.69, 0.80);
    c[Col::ScrollbarGrabHovered] = rgba(0.49, 0.49, 0.49, 0.80);
    c[Col::ScrollbarGrabActive] = rgba(0.49, 0.49, 0.49, 1.00);
    c[Col::CheckMark] = rgba(0.26, 0.59, 0.98, 1.00);
    c[Col::CheckboxSelectedBg] = rgba(0.95, 0.97, 1.00, 1.00);
    c[Col::SliderGrab] = rgba(0.26, 0.59, 0.98, 0.78);
    c[Col::SliderGrabActive] = rgba(0.46, 0.54, 0.80, 0.60);
    c[Col::Button] = rgba(0.26, 0.59, 0.98, 0.40);
    c[Col::ButtonHovered] = rgba(0.26, 0.59, 0.98, 1.00);
    c[Col::ButtonActive] = rgba(0.06, 0.53, 0.98, 1.00);
    c[Col::Header] = rgba(0.26, 0.59, 0.98, 0.31);
    c[Col::HeaderHovered] = rgba(0.26, 0.59, 0.98, 0.80);
    c[Col::HeaderActive] = rgba(0.26, 0.59, 0.98, 1.00);
    for (own, other) in [
        (Col::CollapsingHeader, Col::Header),
        (Col::CollapsingHeaderHovered, Col::HeaderHovered),
        (Col::CollapsingHeaderActive, Col::HeaderActive),
        (Col::ComboArrowBg, Col::Button),
        (Col::TabText, Col::Text),
    ] {
        c[own] = c[other];
    }
    c[Col::Separator] = rgba(0.39, 0.39, 0.39, 0.62);
    c[Col::SeparatorHovered] = rgba(0.14, 0.44, 0.80, 0.78);
    c[Col::SeparatorActive] = rgba(0.14, 0.44, 0.80, 1.00);
    c[Col::ResizeGrip] = rgba(0.35, 0.35, 0.35, 0.17);
    c[Col::ResizeGripHovered] = rgba(0.26, 0.59, 0.98, 0.67);
    c[Col::ResizeGripActive] = rgba(0.26, 0.59, 0.98, 0.95);
    c[Col::InputTextCursor] = c[Col::Text];
    c[Col::TabHovered] = c[Col::HeaderHovered];
    c[Col::Tab] = c[Col::Header].lerp(c[Col::TitleBgActive], 0.90);
    c[Col::TabSelected] = c[Col::HeaderActive].lerp(c[Col::TitleBgActive], 0.60);
    c[Col::TabSelectedOverline] = c[Col::HeaderActive];
    c[Col::TabDimmed] = c[Col::Tab].lerp(c[Col::TitleBg], 0.80);
    c[Col::TabDimmedSelected] = c[Col::TabSelected].lerp(c[Col::TitleBg], 0.40);
    c[Col::TabDimmedSelectedOverline] = rgba(0.26, 0.59, 1.00, 0.00);
    c[Col::DockingPreview] = c[Col::Header].multiply_alpha(0.7);
    c[Col::DockingEmptyBg] = rgba(0.68, 0.69, 0.73, 1.00);
    c[Col::PlotLines] = rgba(0.39, 0.39, 0.39, 1.00);
    c[Col::PlotLinesHovered] = rgba(1.00, 0.43, 0.35, 1.00);
    c[Col::PlotHistogram] = rgba(0.90, 0.70, 0.00, 1.00);
    c[Col::PlotHistogramHovered] = rgba(1.00, 0.45, 0.00, 1.00);
    c[Col::TableHeaderBg] = rgba(0.78, 0.87, 0.98, 1.00);
    c[Col::TableBorderStrong] = rgba(0.57, 0.57, 0.64, 1.00);
    c[Col::TableBorderLight] = rgba(0.68, 0.68, 0.74, 1.00);
    c[Col::TableRowBg] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::TableRowBgAlt] = rgba(0.30, 0.30, 0.30, 0.09);
    c[Col::TextLink] = c[Col::HeaderActive];
    c[Col::TextSelectedBg] = rgba(0.26, 0.59, 0.98, 0.35);
    c[Col::TreeLines] = c[Col::Border];
    c[Col::DragDropTarget] = rgba(0.26, 0.59, 0.98, 0.95);
    c[Col::DragDropTargetBg] = rgba(0.00, 0.00, 0.00, 0.00);
    c[Col::UnsavedMarker] = rgba(0.00, 0.00, 0.00, 1.00);
    c[Col::NavCursor] = c[Col::HeaderHovered];
    c[Col::NavWindowingHighlight] = rgba(0.70, 0.70, 0.70, 0.70);
    c[Col::NavWindowingDimBg] = rgba(0.20, 0.20, 0.20, 0.20);
    c[Col::ModalWindowDimBg] = rgba(0.20, 0.20, 0.20, 0.35);
    c
}
