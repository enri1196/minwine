//! Host platform capabilities (M9 Task 02, D216–D218).
//!
//! `platform` is safe Rust. It calls the audited probes in `sys`, classifies
//! their results against the profiles of M9, and renders the `minwine doctor`
//! report. It depends on no runtime, NT or guest crate (plan §4 layering).
//!
//! - [`host`]: gathers facts from the running host (the only module that
//!   calls `sys`).
//! - [`capability`]: pure classification of those facts into checks and
//!   profiles. Unit tests drive it with synthetic facts.
//! - [`report`]: the JSON rendering used by `minwine doctor --json`.
//! - [`gpu`]: the host's graphics cards, read-only, for the display driver
//!   identity (D845, D847).
//! - [`vulkan`]: whether the host can have a hardware Vulkan driver, from
//!   files alone (D1087).

pub mod audio;
pub mod capability;
pub mod gamepad;
pub mod gpu;
pub mod host;
pub mod report;

pub mod service;

pub mod video;

pub mod vulkan;
