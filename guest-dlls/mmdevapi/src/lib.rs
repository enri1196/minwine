//! Our mmdevapi.dll (M9 Task 32, D477 to D494): MMDeviceEnumerator, its
//! devices and WASAPI's shared mode over window-bridge operation 114
//! (`docs/abi.md`, "M9 audio service").
//!
//! - [`factory`]: the class factory and DllGetClassObject (D479);
//! - [`enumerator`], [`collection`], [`dev`], [`store`]: IMMDeviceEnumerator,
//!   IMMDeviceCollection, IMMDevice/IMMEndpoint and the read-only
//!   IPropertyStore (D480);
//! - [`notify`]: the notification clients and their worker (D481);
//! - [`client`], [`service`]: IAudioClient, IAudioClient2 and
//!   IAudioClient3 on operation 114's streams, and their services:
//!   IAudioRenderClient, IAudioCaptureClient, IAudioClock/IAudioClock2 and
//!   IAudioStreamVolume (D483 to D486, D488);
//! - [`session`], [`sessobj`]: the session table, the session events and
//!   their delivery, and the session objects: IAudioSessionControl/2,
//!   ISimpleAudioVolume, IChannelAudioVolume and the session managers
//!   (D489, D490);
//! - [`activate`]: ActivateAudioInterfaceAsync, its operation and its
//!   completion threads, and the following clients it makes from the
//!   default device interfaces (D493, D494);
//! - [`table`]: one consistent read of the endpoint table;
//! - [`base`]: the heap, vtables, counts, operation 114 and the HRESULT
//!   map (D482).
//!
//! The logic that can be tested on the host is in `crates/wasapi`.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

use guest_common::com::{IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler, IUnknown};
use nt_types::Ptr;
use nt_types::abi::PropVariant;
use wasapi::guid::Guid;

use crate::ptr::GuestPtr;

/// The `IUnknown` of any object.
type Unknown = GuestPtr<IUnknown>;

guest_common::explicit_allocators_only!();

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

pub mod activate;
/// `f!(function)`: a function's guest address, for a vtable or a thread.
pub(crate) use guest_common::fn_addr as f;

pub mod base;
pub mod client;
pub mod collection;
pub mod dev;
pub mod enumerator;
pub mod factory;
mod imports;
pub mod notify;
pub mod ptr;
pub mod service;
pub mod session;
pub mod sessobj;
pub mod store;
pub mod table;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The vtables, built once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    let ok = factory::init()
        && enumerator::init()
        && collection::init()
        && dev::init()
        && store::init()
        && client::init()
        && service::init()
        && session::init()
        && sessobj::init()
        && activate::init();
    u32::from(ok)
}

guest_common::dll_entry!(dll_main);

// Export `name` at its `exports.def` ordinal, Windows' (native runs r1 and
// r2 `exports-mmdevapi`, D507): an assembly label that jumps to the Rust
// function, which guest-build's `-export:name,@N` directive exports, as
// dinput8's (D460).
guest_common::own_entry! { ActivateAudioInterfaceAsync, DllCanUnloadNow, DllGetClassObject }

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`:
/// CLSID_MMDeviceEnumerator.
pub extern "system" fn DllGetClassObject(clsid: GuestPtr<Guid>, iid: GuestPtr<Guid>, out: GuestPtr<Unknown>) -> u32 {
    factory::get_class_object(clsid, iid, out)
}

/// `HRESULT ActivateAudioInterfaceAsync(LPCWSTR deviceInterfacePath,
/// REFIID riid, PROPVARIANT *activationParams,
/// IActivateAudioInterfaceCompletionHandler *completionHandler,
/// IActivateAudioInterfaceAsyncOperation **activationOperation)` (D493).
pub extern "system" fn ActivateAudioInterfaceAsync(
    path: GuestPtr<u16>,
    iid: GuestPtr<Guid>,
    params: GuestPtr<PropVariant>,
    handler: GuestPtr<IActivateAudioInterfaceCompletionHandler>,
    out: GuestPtr<GuestPtr<IActivateAudioInterfaceAsyncOperation>>,
) -> u32 {
    activate::call(path, iid, params, handler, out)
}

/// `HRESULT DllCanUnloadNow(void)`.
pub extern "system" fn DllCanUnloadNow() -> u32 {
    base::can_unload_now()
}
