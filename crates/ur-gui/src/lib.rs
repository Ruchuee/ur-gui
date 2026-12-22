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
mod debug;
mod docking;
mod dragdrop;
pub mod draw;
pub mod id;
pub mod input;
mod item;
mod layout;
pub mod math;
mod multiselect;
mod nav;
mod popup;
mod scopes;
pub mod style;
mod tables;
pub mod text;
pub mod texture;
mod viewport;
mod widgets;
mod window;

/// The version of ur-gui.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use anim::{Easing, Transition};
pub use context::{
    Clipboard, Config, Context, FrameOutput, Messages, MouseCursor, Repaint, RepaintHandle,
    SettingsHandler, SettingsWriter, TextInputArea, Ui,
};
pub use debug::LogEvents;
pub use docking::{DockArea, DockFlags, DockLayout, DockSpace, WindowClass};
pub use dragdrop::DragDropFlags;
pub use item::{HoveredFlags, Item, ItemFlags};
pub use multiselect::{MultiSelect, MultiSelectFlags, Selection, SelectionStorage};
pub use nav::NavCursor;
pub use popup::{Popup, PopupFlags};
pub use tables::{
    Column, ColumnFlags, ColumnStatus, Columns, SortColumn, SortDirection, Table, TableFlags,
    TableSizing, TableSort,
};
pub use viewport::{Monitor, Viewport, ViewportEvent, ViewportFlags, ViewportId, ViewportOutput};
pub use widgets::{
    Button, ButtonFlags, ButtonResponse, Clipper, ColorButton, ColorEdit, ColorEditFlags,
    ColorPicker, ColorValue, Combo, ComboHeight, Drag, Image, ImageButton, InputNumber, InputText,
    InputTextFlags, InputTextResponse, ListBox, Menu, MenuItem, Plot, ProgressBar, Scalar,
    ScalarValue, Selectable, SelectableFlags, Slider, SliderFlags, Tab, TabBar, TabBarFlags,
    TabFlags, TextEditor, TextFilter, TreeNode, TreeNodeFlags,
};
pub use window::{Child, ChildFlags, Cond, FocusedFlags, Window, WindowFlags};
