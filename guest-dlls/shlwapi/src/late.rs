//! Functions of DLLs that shlwapi loads at the first call which needs them,
//! as Windows' delay-loaded imports do (M11, D1324): a console program that
//! only wants a path split gets no user32.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::ptr::GuestFn;
use nt_types::{NtStatus, Ptr, SPtr};

use crate::imports as k;

/// The most characters of a DLL's name here, with its NUL.
const NAME: usize = 16;
/// `LOAD_LIBRARY_SEARCH_SYSTEM32`.
const SEARCH_SYSTEM32: u32 = 0x800;

/// The address of `function` (NUL-terminated) of `dll`, kept in `slot`. Both
/// are minwine's own, so a missing one is minwine's bug and ends the process.
fn find(slot: &AtomicU64, dll: &str, function: &str) -> u64 {
    let known = slot.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let mut name = [0u16; NAME];
    name.iter_mut().zip(dll.bytes()).for_each(|(u, b)| *u = u16::from(b));
    let module = k::LoadLibraryExW(name.as_ptr() as u64, 0, SEARCH_SYSTEM32);
    let at = if module == 0 { 0 } else { k::GetProcAddress(module, function.as_ptr() as u64) };
    if at == 0 {
        guest_common::rt::fail_fast(NtStatus::ENTRYPOINT_NOT_FOUND);
    }
    slot.store(at, Ordering::Relaxed);
    at
}

macro_rules! late {
    ($dll:literal; $( fn $name:ident($($arg:ident: $ty:tt),* $(,)?) -> $ret:tt; )*) => { $(
        pub fn $name($($arg: late!(@outer $ty)),*) -> late!(@outer $ret) {
            static AT: AtomicU64 = AtomicU64::new(0);
            let at = find(&AT, $dll, concat!(stringify!($name), "\0"));
            let r = GuestFn::<extern "system" fn($($ty),*) -> $ret>::new(at).call(($(late!(@inner $ty, $arg),)*));
            late!(@result $ret, r)
        }
    )* };
    (@outer Ptr) => { u64 };
    (@outer SPtr) => { u64 };
    (@outer $t:tt) => { $t };
    (@inner Ptr, $a:ident) => { nt_types::narrow($a) };
    (@inner SPtr, $a:ident) => { nt_types::narrow($a) };
    (@inner $t:tt, $a:ident) => { $a };
    (@result SPtr, $r:ident) => { nt_types::wide_s($r) };
    (@result Ptr, $r:ident) => { nt_types::wide($r) };
    (@result $t:tt, $r:ident) => { $r };
}

late! { "combase.dll";
    fn CoTaskMemAlloc(size: Ptr) -> Ptr;
    fn CoTaskMemFree(p: Ptr) -> ();
}

late! { "gdi32.dll";
    fn GetTextExtentPoint32W(dc: SPtr, text: Ptr, n: i32, size: Ptr) -> u32;
    fn SelectObject(dc: SPtr, object: SPtr) -> SPtr;
}

late! { "user32.dll";
    fn GetClientRect(window: SPtr, rect: Ptr) -> u32;
    fn GetDC(window: SPtr) -> SPtr;
    fn GetDlgItem(dialog: SPtr, id: i32) -> SPtr;
    fn ReleaseDC(window: SPtr, dc: SPtr) -> i32;
    fn SendMessageW(window: SPtr, message: u32, w: Ptr, l: Ptr) -> Ptr;
    fn SetWindowTextW(window: SPtr, text: Ptr) -> u32;
}
