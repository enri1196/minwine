//! The C++ exception glue both vcruntime DLLs share (M8b Task 14, D165,
//! D168), as a crate they depend on (D682 item 5) instead of source each
//! compiled by `#[path]`.
//!
//! - [`eh`]: the frame handler's two phases, the catch callback's steps and
//!   the guarded caller's handler, generic over the DLL's [`Runtime`]: the
//!   thread exception block and `terminate` are vcruntime140's own, and
//!   vcruntime140_1 reaches them through vcruntime140's exports.
//! - [`eh32`]: the same for 32-bit code (D1132), whose exceptions work
//!   another way.
//! - `ptr`: the SEH assembly of the guarded caller and the consolidation
//!   callback. Each DLL emits its own copy with [`assembly!`], naming its
//!   runtime, so the assembly's handlers are that runtime's.

#![no_std]

#[cfg(not(target_arch = "x86"))]
pub mod eh;
#[cfg(target_arch = "x86")]
pub mod eh32;
mod ptr;

#[cfg(not(target_arch = "x86"))]
pub use ptr::guarded_call;
pub use ptr::{FAST_FAIL_FATAL_APP_EXIT, fast_fail};

/// What the glue needs from the DLL it is linked into.
pub trait Runtime: 'static {
    /// The calling thread's exception block (D168): the current exception
    /// record, its context, and the head of the catch-record chain.
    fn block() -> u64;
    /// `terminate()`.
    fn terminate() -> !;
    /// ntdll's `RtlUnwindEx`.
    #[cfg(not(target_arch = "x86"))]
    fn rtl_unwind_ex(frame: u64, target_ip: u64, record: u64, retval: u64, context: u64, history: u64);
    /// ntdll's `RtlPcToFileHeader`.
    #[cfg(not(target_arch = "x86"))]
    fn rtl_pc_to_file_header(pc: u64, base: u64) -> u64;
    /// ntdll's `RtlUnwind` to the registration `frame`, the frames inside it
    /// told of the exception `record`; it comes back to the caller.
    #[cfg(target_arch = "x86")]
    fn rtl_unwind(frame: u32, record: u32);
}

/// End the process on bad metadata (D165).
pub fn bad<T>(_: crt::cxxeh::Error) -> T {
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}
