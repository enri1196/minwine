//! The C++ exception glue both vcruntime DLLs share (M8b Task 14, D165,
//! D168), as a crate they depend on (D682 item 5) instead of source each
//! compiled by `#[path]`.
//!
//! - [`eh`]: the frame handler's two phases, the catch callback's steps and
//!   the guarded caller's handler, generic over the DLL's [`Runtime`]: the
//!   thread exception block and `terminate` are vcruntime140's own, and
//!   vcruntime140_1 reaches them through vcruntime140's exports.
//! - [`eh32`]: the same for 32-bit code (D1150), whose exceptions work
//!   another way.
//! - [`rtti`]: `dynamic_cast` and `typeid`.
//! - `ptr`: the SEH assembly of the guarded caller and the consolidation
//!   callback. Each DLL emits its own copy with [`assembly!`], naming its
//!   runtime, so the assembly's handlers are that runtime's.

#![no_std]

#[cfg(not(target_arch = "x86"))]
pub mod eh;
#[cfg(target_arch = "x86")]
pub mod eh32;
mod ptr;
pub mod rtti;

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
    /// A `throw;` with nothing to throw again goes on to the next frame, unhandled in
    /// the end, instead of to `terminate` (msvcrt; native run 52106714478, D1418).
    const EMPTY_THROW_PASSES: bool = false;
    /// The calling thread's `_set_se_translator` function, 0 for none: only
    /// ucrtbase exports it (D1271).
    fn se_translator() -> u64 {
        0
    }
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

/// Call the thread's `_set_se_translator` function, if there is one, for the
/// structured exception `record` with code `code` that reached a function
/// with `try` blocks compiled with `/EHa` (D1271, Learn
/// "_set_se_translator"). What it throws is a new exception, dispatched from
/// here, which the same `try` blocks may catch; it does not come back then.
/// A breakpoint is a debugger's and is not translated (inferred).
fn translate<R: Runtime>(code: u32, record: u64, context: u64) {
    const BREAKPOINT: u32 = 0x8000_0003;
    let function = R::se_translator();
    if function != 0 && code != BREAKPOINT {
        // `EXCEPTION_POINTERS`.
        let mut pointers = [nt_types::narrow(record), nt_types::narrow(context)];
        guest_common::ptr::cdecl::call2(function, code.into(), guest_common::ptr::addr_of(&mut pointers));
    }
}

/// `_is_exception_typeof`'s test (D1271): whether a handler of type `td`
/// could catch what the exception `record` throws; `None` for a `throw;` and
/// for what is no C++ exception (D1402).
pub fn is_type_of(record: u64, td: u64) -> Option<bool> {
    #[cfg(target_arch = "x86")]
    return eh32::is_type_of(record as u32, td as u32);
    #[cfg(not(target_arch = "x86"))]
    eh::is_type_of(record, td)
}

/// End the process on bad metadata (D165).
pub fn bad<T>(_: crt::cxxeh::Error) -> T {
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}
