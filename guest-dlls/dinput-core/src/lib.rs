//! dinput8.dll's and dinput.dll's shared code (M9 Task 30, D460 to D463):
//! the DirectInput COM objects as thin shells over window-bridge operation
//! 113 (`nt_types::window::DINPUT`, `docs/abi.md` "M9 DirectInput").
//!
//! - [`obj`]: the objects' shape: a W and an A interface pointer on one
//!   object, one reference count, QueryInterface within one generation;
//! - [`di`]: IDirectInput8 and the legacy IDirectInput, 2 and 7;
//! - [`device`]: IDirectInputDevice8 and the legacy device;
//! - [`factory`]: the class factories, DllGetClassObject and the creation
//!   functions the two DLLs export;
//! - [`base`]: the heap, the operation, the creation checks, the counts
//!   DllCanUnloadNow answers from.
//!
//! Each DLL links its own copy: its statics (vtables, counts) are its own.
//! Nothing here is `#[no_mangle]` (D11): each DLL exports its functions at
//! Windows' ordinals itself.

#![no_std]
#![allow(non_snake_case)]

/// `f!(function)`: a function's guest address, for a vtable or a thread.
pub(crate) use guest_common::fn_addr as f;

pub mod base;
pub mod device;
pub mod di;
pub mod factory;
pub mod guid;
mod imports;
pub mod obj;
pub mod ptr;

pub use obj::Kind;

/// The vtables, built once at the DLL's process attach; false without
/// memory.
pub fn init() -> bool {
    let m8 = di::methods8();
    let m7 = di::methods7();
    let d = device::methods();
    let tables: [(Kind, &[u64]); 4] = [(Kind::Di8, &m8), (Kind::Di, &m7), (Kind::Dev8, &d), (Kind::Dev, &d[..29])];
    for (kind, fns) in tables {
        obj::set_vtables(kind, base::vtable(fns), base::vtable(fns));
    }
    obj::ready() && factory::init()
}
