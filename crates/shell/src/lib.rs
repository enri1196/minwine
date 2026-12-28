//! Known folders and the shell path helpers' pure logic (M9 Task 22).
//!
//! `no_std`, no allocator, no `unsafe`: kernelbase, shlwapi and shell32
//! call it over guest strings through [`text::Text`], and the host tests it
//! with what the native probe runs printed
//! (`docs/m9-evidence/task22-shell-probe-r*-windows/`). The pieces:
//!
//! - [`text`]: a NUL-terminated string in a caller's buffer, by unit;
//! - [`legacy`]: shlwapi's `Path*` helpers (A and W), in place, with the
//!   writes Windows makes;
//! - [`cch`]: the `PathCch*` functions: roots, canonicalization, sized
//!   buffers and their HRESULTs;
//! - [`known`]: the known-folder table, CSIDLs and how a folder's path is
//!   made;
//! - [`indirect`]: the `@file,-id` indirect string form, for Task 41;
//! - [`argv`]: `CommandLineToArgvW`'s splitting (D435);
//! - [`drop`]: the `DROPFILES` block of an `HDROP` (D435);
//! - [`userenv`]: `GetUserProfileDirectoryW`'s buffer rule (D737);
//! - [`lnk`]: shell link files, [MS-SHLLINK] (D748);
//! - [`url`]: `UrlEscapeW`'s escaping (D962);
//! - [`urls`]: shlwapi's other URL functions (D1324);
//! - [`uskey`]: its user-specific registry keys (D1324);
//! - [`stgm`]: the flags of its streams over files (D1324);
//! - [`idlist`]: how long an item ID list is (D1324);
//! - [`dates`]: the pictures of `SHFormatDateTime` (D1324);
//! - [`nprintf`]: `wnsprintf`'s formats (D1467).

#![no_std]

pub mod argv;
pub mod assoc;
pub mod cch;
pub mod color;
pub mod dates;
pub mod drop;
pub mod execute;
pub mod fileop;
pub mod hr;
pub mod idlist;
pub mod indirect;
pub mod known;
pub mod legacy;
pub mod lnk;
pub mod matchspec;
pub mod nprintf;
pub mod paths;
pub mod printf;
pub mod regsvr;
pub mod sizes;
pub mod stgm;
pub mod strs;
pub mod text;
pub mod url;
pub mod urls;
pub mod userenv;
pub mod uskey;

#[cfg(test)]
mod tests;
