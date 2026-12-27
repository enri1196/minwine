//! winhttp.dll's and wininet.dll's shared code (D1352): what the two have in
//! common over `MinwineHttp`, the host's HTTP client.
//!
//! - [`host`]: the host's sessions and requests, and the operations on them;
//! - [`headers`]: the lines that a request sends, and the host's answer;
//! - [`url`]: `URL_COMPONENTS` and the URLs they point into;
//! - [`text`]: bytes and strings on the process heap.
//!
//! Each DLL links its own copy. Nothing here is `#[no_mangle]` (D11). What
//! differs between the two DLLs, their handles, their errors and the rest of
//! their functions' rules, is theirs.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

pub mod headers;
pub mod host;
mod imports;
pub mod text;
pub mod url;

pub use imports::ProcessHeap;

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
/// `ERROR_WINHTTP_INTERNAL_ERROR`, `ERROR_INTERNET_INTERNAL_ERROR`.
const ERROR_INTERNAL_ERROR: u32 = nt_types::http::error::INTERNAL_ERROR;
