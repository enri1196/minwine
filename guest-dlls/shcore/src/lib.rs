//! Original shcore (M9 Task 25, D339, D340): the DPI functions of the shell's
//! scaling API; `CommandLineToArgvW` (D435), which shell32 forwards here. DPI
//! awareness and monitors are the host's, behind the private window bridge
//! (`nt_types::window`); this DLL marshals the arguments and writes the outputs, so
//! a bad output pointer faults in guest code as on Windows (run r2:
//! GetScaleFactorForMonitor with a NULL output raises an access violation). The
//! shell's registry, stream, thread and string helpers, which shlwapi forwards
//! here, are in [`reg`], [`stream`], [`thread`] and [`text`] (D1324). All of it is
//! typed (D1466).
#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod argv;
mod file;
mod handle;
mod imports;
mod late;
mod memory;
mod nokey;
mod ptr;
mod reg;
mod scale;
mod stream;
mod text;
mod thread;
mod value;

use nt_types::Ptr;

guest_common::explicit_allocators_only!();

/// `widths! { /// doc  fn NameA/NameW(text: GuestPtr<T>, …) -> … { … } … }`: the two
/// exports of a function that takes texts, with `T` as the unit of each.
macro_rules! widths {
    ($(
        $(#[$doc:meta])*
        fn $a:ident/$w:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty $body:block
    )*) => { $(
        const _: () = {
            type T = u8;
            $(#[$doc])*
            #[unsafe(no_mangle)]
            pub extern "system" fn $a($($arg: $ty),*) -> $ret $body
        };
        const _: () = {
            type T = u16;
            $(#[$doc])*
            #[unsafe(no_mangle)]
            pub extern "system" fn $w($($arg: $ty),*) -> $ret $body
        };
    )* };
}
use widths;

const DLL_PROCESS_DETACH: u32 = 0;

/// What is left when the DLL goes and the process stays (`FreeLibrary`).
extern "system" fn dll_main(_module: Ptr, reason: u32, process_ends: Ptr) -> u32 {
    if reason == DLL_PROCESS_DETACH && process_ends == 0 {
        thread::unloaded();
    }
    1
}

guest_common::dll_entry!(dll_main);
