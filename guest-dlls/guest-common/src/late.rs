//! Functions of DLLs that a DLL loads at the first call which needs them, as
//! Windows' delay-loaded imports do (M11, D1324).

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::NtStatus;

/// The most characters of a DLL's name here, with its NUL.
const NAME: usize = 16;
/// `LOAD_LIBRARY_SEARCH_SYSTEM32`.
const SEARCH_SYSTEM32: u32 = 0x800;

/// The address of `function` (NUL-terminated) of `dll`, kept in `slot`, by the
/// caller's own `LoadLibraryExW` and `GetProcAddress`. Both names are
/// minwine's, so a missing one is minwine's bug and ends the process.
pub fn find(
    slot: &AtomicU64,
    dll: &str,
    function: &str,
    load: fn(u64, u64, u32) -> u64,
    get: fn(u64, u64) -> u64,
) -> u64 {
    let known = slot.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let mut name = [0u16; NAME];
    name[..NAME - 1].iter_mut().zip(dll.bytes()).for_each(|(u, b)| *u = u16::from(b));
    let module = load(name.as_ptr() as u64, 0, SEARCH_SYSTEM32);
    let at = if module == 0 { 0 } else { get(module, function.as_ptr() as u64) };
    if at == 0 {
        crate::rt::fail_fast(NtStatus::ENTRYPOINT_NOT_FOUND);
    }
    slot.store(at, Ordering::Relaxed);
    at
}

/// Declare functions of a DLL that is loaded at the first call:
/// `late! { "user32.dll"; fn GetDC(window: SPtr) -> SPtr; }`. The wrappers take
/// and return `u64` for `Ptr` and `SPtr`. The DLL that declares them has
/// `LoadLibraryExW` and `GetProcAddress` in its `imports`.
// The declaring DLL's own `imports`, so `crate` is what is meant.
#[allow(clippy::crate_in_macro_def)]
#[macro_export]
macro_rules! late {
    ($dll:literal; $( fn $name:ident($($arg:ident: $ty:tt),* $(,)?) -> $ret:tt; )*) => { $(
        // A type of more than one token is in parentheses.
        #[allow(unused_parens)]
        pub fn $name($($arg: $crate::late!(@outer $ty)),*) -> $crate::late!(@outer $ret) {
            #[allow(unused_imports)]
            use ::nt_types::{Ptr, SPtr};
            static AT: ::core::sync::atomic::AtomicU64 = ::core::sync::atomic::AtomicU64::new(0);
            let function = concat!(stringify!($name), "\0");
            let at = $crate::late::find(
                &AT, $dll, function, crate::imports::LoadLibraryExW, crate::imports::GetProcAddress,
            );
            let r = $crate::ptr::GuestFn::<extern "system" fn($($ty),*) -> $ret>::new(at)
                .call(($($crate::late!(@inner $ty, $arg),)*));
            $crate::late!(@result $ret, r)
        }
    )* };
    (@outer Ptr) => { u64 };
    (@outer SPtr) => { u64 };
    (@outer $t:tt) => { $t };
    (@inner Ptr, $a:ident) => { ::nt_types::narrow($a) };
    (@inner SPtr, $a:ident) => { ::nt_types::narrow($a) };
    (@inner $t:tt, $a:ident) => { $a };
    (@result SPtr, $r:ident) => { ::nt_types::wide_s($r) };
    (@result Ptr, $r:ident) => { ::nt_types::wide($r) };
    (@result $t:tt, $r:ident) => { $r };
}
