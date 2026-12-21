//! ur-gui: an immediate-mode GUI library, ported from Dear ImGui to idiomatic Rust,
//! with text rendering and visual quality as first-class goals.
//!
//! This crate is the core. It knows nothing about windowing systems or GPUs: it turns
//! input events and your UI code into draw data, which a renderer backend
//! (`ur-gui-wgpu`, `ur-gui-ash`) draws and a platform backend (`ur-gui-winit`) feeds.
//!
//! Start with [`Context`], which lives as long as the application, and [`Ui`], which has the
//! widgets. The design lives in the repository's `docs/` directory; start with
//! `docs/architecture.md`.

#![forbid(unsafe_code)]

mod anim;
mod context;
pub mod draw;
pub mod id;
pub mod input;
mod item;
mod layout;
pub mod math;
mod scopes;
pub mod style;
pub mod text;
pub mod texture;
mod widgets;
mod window;

pub use context::{
    Config, Context, FrameOutput, MouseCursor, Repaint, RepaintHandle, SettingsHandler,
    SettingsWriter, Ui,
};
pub use item::{HoveredFlags, Item, ItemFlags};
pub use widgets::{Button, ButtonFlags, ButtonResponse, Image, ImageButton, ProgressBar};
pub use window::{Child, ChildFlags, Cond, FocusedFlags, Window, WindowFlags};
