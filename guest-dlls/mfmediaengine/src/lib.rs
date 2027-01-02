//! Our mfmediaengine.dll (M11, D1660): Media Foundation's Media Engine,
//! `IMFMediaEngine` and `IMFMediaEngineEx` (Learn, "Media Engine API"), over
//! the source reader of mfreadwrite.dll, which decodes on the host with the
//! pinned FFmpeg (D945).
//!
//! It is the frame-server mode: the program asks at each of its frames whether
//! there is a new picture (`OnVideoStreamTick`) and has it copied into a
//! Direct3D 11 texture (`TransferVideoFrame`). Sound goes to the default
//! endpoint through WASAPI. Rendering into a window or a visual, protected
//! content, stereo video and effects are absent: what is not here answers
//! `E_NOTIMPL` and says so in the log.
//!
//! - [`factory`]: the class object and `IMFMediaEngineClassFactory`;
//! - [`engine`]: the engine as the program sees it;
//! - [`playback`]: its state, its two threads and the events;
//! - [`player`]: the thread that reads, plays and keeps time;
//! - [`queue`]: what waits its turn;
//! - [`sound`]: the audio client;
//! - [`picture`]: a picture into a texture;
//! - [`source`]: the files that addresses name;
//! - [`values`]: time ranges and errors.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod base;
mod engine;
mod factory;
mod imports;
mod picture;
mod playback;
mod player;
mod queue;
mod sound;
mod source;
mod values;

use guest_common::com::{Guid, IUnknown};
use guest_common::handle::{HModule, Handle};
use guest_common::object::code;
use guest_common::ptr::GuestPtr;
use mfcore::{engine as rules, hr};

guest_common::explicit_allocators_only!();
guest_common::dll_entry!();

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`.
#[unsafe(no_mangle)]
pub extern "system" fn DllGetClassObject(
    clsid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() || clsid.is_null() || iid.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    if clsid.read() != rules::CLSID_MFMEDIAENGINECLASSFACTORY {
        return hr::CLASS_E_CLASSNOTAVAILABLE;
    }
    code(factory::class_object(iid, out))
}

/// `HRESULT DllCanUnloadNow(void)`: S_FALSE, always, as nobody counts the
/// objects.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> u32 {
    hr::S_FALSE
}
