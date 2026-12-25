//! What the cores import from kernelbase.dll themselves (D1329): both DLLs
//! that link this crate import it, through the library guest-build generates
//! from its `exports.def`.

#![allow(non_snake_case)]

guest_common::imports! { "minwine_kernelbase", raw_kernelbase;
    fn GetSystemTimeAsFileTime(time: Ptr) -> ();
    fn GetLocalTime(time: Ptr) -> ();
    fn SetLocalTime(time: Ptr) -> u32;
    fn GetTimeZoneInformation(tzi: Ptr) -> u32;
    fn GetLastError() -> u32;
    fn WideCharToMultiByte(cp: u32, flags: u32, src: Ptr, n: i32, dst: Ptr, size: i32, default: Ptr, used: Ptr) -> i32;
}
