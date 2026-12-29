//! Our wmadmod.dll (M11, D1602): Windows' Windows Media Audio decoder
//! (`CWMADecMediaObject`) as a Media Foundation transform. The FAudio in
//! xaudio2_9.dll decodes xWMA with it, as it does on Windows.
//!
//! It takes WMA 7, 8 and 9 (`MFAudioFormat_WMAudioV8`) and WMA Professional
//! (`MFAudioFormat_WMAudioV9`), a packet or more at a time, and gives float or
//! 16-bit samples at the stream's own rate and channels. The host decodes, with
//! the media extension (`crates/media`). WMA Lossless and the class's other
//! interfaces, `IMediaObject` among them, are absent, and so are its settings
//! (dynamic range, high resolution output).
//!
//! - [`class`]: the class object;
//! - [`decoder`]: the transform;
//! - [`types`]: the media types it takes and gives;
//! - [`host`]: the host's decoder.

#![no_std]
#![allow(non_snake_case)]

mod class;
mod decoder;
mod host;
mod imports;
mod types;

use guest_common::com::{Guid, IUnknown};
use guest_common::object::code;
use guest_common::ptr::GuestPtr;
use mfcore::{hr, ids};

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
    if clsid.read() != ids::CLSID_CWMADECMEDIAOBJECT {
        return hr::CLASS_E_CLASSNOTAVAILABLE;
    }
    code(class::factory(iid, out))
}

/// `HRESULT DllCanUnloadNow(void)`: S_FALSE, always, as nobody counts the
/// objects.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> u32 {
    hr::S_FALSE
}
