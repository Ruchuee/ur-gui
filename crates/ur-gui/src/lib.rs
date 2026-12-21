//! ur-gui: an immediate-mode GUI library, ported from Dear ImGui to idiomatic Rust,
//! with text rendering and visual quality as first-class goals.
//!
//! This crate is the core. It knows nothing about windowing systems or GPUs: it turns
//! input events and your UI code into draw data, which a renderer backend
//! (`ur-gui-wgpu`, `ur-gui-ash`) draws and a platform backend (`ur-gui-winit`) feeds.
//!
//! So far there are the foundations, [`text`], the [`draw`] module and the [`input`] events;
//! widgets do not exist yet. The design lives in the repository's `docs/` directory; start with
//! `docs/architecture.md`.

#![forbid(unsafe_code)]

pub mod draw;
pub mod id;
pub mod input;
pub mod math;
pub mod style;
pub mod text;
pub mod texture;
