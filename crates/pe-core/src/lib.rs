//! PE code shared by the host (`crates/pe`, `crates/runtime`, `crt`,
//! `rtl`) and the guest DLLs (kernelbase, kernel32, ntdll, vcruntime-eh,
//! through guest-common), as one crate instead of source each compiled by
//! `#[path]` (D682 item 5).
//!
//! - [`image`]: the PE image headers as `#[repr(C)]` types and the one view
//!   that reads them, over guest memory or a byte buffer (D688 rule 5).
//! - [`resource_file`]: bounded resource extraction from a PE32+ file
//!   (D181; the RT_MUI configuration, M9 Task 41, D667 item 6).
//! - [`resource_write`]: the resource-update writer (M9 Task 41 slice 4,
//!   D672).
//! - [`certificates`]: the attribute certificate table of a PE file,
//!   imagehlp's certificate functions (M11, D884).
//! - [`clr`]: the CLR header and the v-table slots of managed images with
//!   native code (M11, D1621).
//!
//! No allocation, std, guest pointers or unsafe: every offset is a checked
//! slice or a read through the caller's [`image::Reader`], so the code is
//! the same on both sides.

#![cfg_attr(not(test), no_std)]

pub mod certificates;
pub mod clr;
pub mod image;
pub mod resource_file;
pub mod resource_write;
