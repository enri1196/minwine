//! The built-in controls' pure logic (M9 Task 26).
//!
//! `no_std`, no allocator, no `unsafe`: user32's control procedures call it
//! over the guest's text through [`edit::Store`] and the DC's font through
//! [`edit::Measure`], and the host tests it with what native run r3 of
//! `m9_focus_probe` printed (`docs/m9-evidence/task26-focus-probe-r3-windows/`).
//!
//! - [`edit`]: the Edit control (D394): lines and word wrapping, positions
//!   and hit testing, words, selection, single-level undo, the text limit
//!   and scrolling.

#![no_std]

pub mod edit;

#[cfg(test)]
mod tests;
