//! The Windows Runtime as minwine has it (D1640): no class of it is there, and an
//! error's text goes to the thread's error object.

use com::hr;
use guest_common::com::{Guid, IUnknown};
use guest_common::field;
use guest_common::log::log;

use crate::apt;
use crate::bstr::Bstr;
use crate::errorinfo;
use crate::ptr::{GuestPtr, GuestSlice};

/// What an `HSTRING` points to: the layout that Microsoft's C++/WinRT headers
/// build strings in. An empty string is NULL.
#[repr(C)]
pub struct HStringData {
    flags: u32,
    length: u32,
    _padding: [u32; 2],
    text: GuestPtr<u16>,
}

fn text(s: GuestPtr<HStringData>) -> GuestSlice<u16> {
    if s.is_null() {
        return GuestSlice::new(GuestPtr::null(), 0);
    }
    GuestSlice::new(field!(s, HStringData.text).read(), field!(s, HStringData.length).read() as usize)
}

/// `HRESULT RoGetActivationFactory(HSTRING activatableClassId, REFIID iid,
/// void **factory)`: minwine has no Windows Runtime class, so each is
/// `REGDB_E_CLASSNOTREG`, Windows' answer for one that is not registered, and
/// `CO_E_NOTINITIALIZED` comes first (Learn). The name goes to the log.
#[unsafe(no_mangle)]
pub extern "system" fn RoGetActivationFactory(
    class: GuestPtr<HStringData>,
    _iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    if apt::current().is_none() {
        return hr::CO_E_NOTINITIALIZED;
    }
    let (mut name, class) = ([0u8; 128], text(class));
    for (to, c) in name.iter_mut().zip(class.iter()) {
        *to = u8::try_from(c).unwrap_or(b'?');
    }
    log(&[b"combase: no Windows Runtime class ", &name[..class.len().min(name.len())], b" (D1640)"]);
    hr::REGDB_E_CLASSNOTREG
}

/// `BOOL RoOriginateLanguageException(HRESULT error, HSTRING message, IUnknown
/// *languageException)`: the message becomes the description of the thread's
/// error object, for `GetErrorInfo`. FALSE when `error` is a success
/// (Learn) or there is no memory. The object has no `IRestrictedErrorInfo`, and
/// the language's own exception is not kept.
#[unsafe(no_mangle)]
pub extern "system" fn RoOriginateLanguageException(
    error: u32,
    message: GuestPtr<HStringData>,
    _exception: GuestPtr<IUnknown>,
) -> u32 {
    if error & 0x8000_0000 == 0 {
        return 0;
    }
    let message = text(message);
    let description = u32::try_from(message.byte_len()).ok().and_then(|len| Bstr::new(message.ptr(), len));
    description.is_some_and(|d| errorinfo::originate(d).is_ok()).into()
}
