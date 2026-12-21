//! Test support for ur-gui.
//!
//! - [`SoftwareRenderer`] draws [`DrawData`](ur_gui::draw::DrawData) on the CPU, exactly as
//!   `docs/rendering.md` specifies. It is the executable form of the contract that renderer
//!   backends are compared with, so it favors being obviously right over being fast.
//! - [`Image`] is what it draws into, and [`assert_golden`] compares one with a stored
//!   reference, [`check_same`] with another image.
//! - [`conformance`] has the tests that every renderer backend must pass.
//! - [`Scene`]s show every drawing primitive.
//! - [`Harness`] runs a user interface without a window and acts like its user.
//! - [`fonts`] are the same on every machine.

#![forbid(unsafe_code)]

pub mod conformance;
pub mod fonts;
mod golden;
mod harness;
mod image;
mod renderer;
mod scenes;

pub use golden::{Tolerance, assert_golden, check_same};
pub use harness::Harness;
pub use image::Image;
pub use renderer::SoftwareRenderer;
pub use scenes::Scene;
