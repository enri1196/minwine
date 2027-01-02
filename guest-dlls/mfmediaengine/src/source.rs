//! The byte stream of a file that an address names.

use guest_common::com::{Com, IMFByteStream, IStream, received};
use guest_common::ptr;
use mfcore::{engine as rules, hr};

use crate::GuestPtr;
use crate::base::{function, say};
use crate::imports as k;

type StreamOnFile = extern "system" fn(
    name: GuestPtr<u16>,
    mode: u32,
    attributes: u32,
    make: u32,
    template: GuestPtr<IStream>,
    out: GuestPtr<GuestPtr<IStream>>,
) -> u32;

/// `STGM_READ | STGM_SHARE_DENY_NONE`.
const TO_READ: u32 = 0x40;
const MAX_PATH_UNITS: usize = 1024;

/// A stream over the file `url` names.
pub fn open(url: &[u16]) -> Result<Com<IMFByteStream>, u32> {
    let mut path = [0u16; MAX_PATH_UNITS];
    match rules::path_of(url, &mut path) {
        rules::Source::File(_) => {}
        rules::Source::Other => {
            say(format_args!("limit a source's address that names no file is not opened (D1660)"));
            return Err(hr::MF_E_UNSUPPORTED_BYTESTREAM_TYPE);
        }
        rules::Source::Malformed => return Err(hr::E_INVALIDARG),
    }
    let open = function::<StreamOnFile>("shcore.dll", c"SHCreateStreamOnFileEx").ok_or(hr::E_FAIL)?;
    let file = received(|out| open.call((ptr::start_of(&path), TO_READ, 0, 0, GuestPtr::null(), out)))?;
    received(|out| k::MFCreateMFByteStreamOnStream(file.ptr(), out))
}
