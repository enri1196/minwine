//! PE resource code shared by the host (`crates/pe`, `crates/runtime`) and
//! the guest DLLs (kernelbase, kernel32), as one crate instead of source
//! each compiled by `#[path]` (D673 item 5).
//!
//! - [`resource_file`]: bounded resource extraction from a PE32+ file
//!   (D181; the RT_MUI configuration, M9 Task 41, D667 item 6).
//! - [`resource_write`]: the resource-update writer (M9 Task 41 slice 4,
//!   D672).
//!
//! No allocation, std, guest pointers or unsafe: every offset is a checked
//! slice, so the code is the same on both sides.

#![cfg_attr(not(test), no_std)]

pub mod resource_file;
pub mod resource_write;
