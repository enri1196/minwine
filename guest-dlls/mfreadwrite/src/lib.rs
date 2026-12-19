//! Our mfreadwrite.dll (M11, D945, D1002). Until the host media crate
//! reads containers (D945's next slice), MFCreateSourceReaderFromByteStream
//! answers that it cannot read the stream, logged once: a visible failure,
//! never a reader that pretends to play.

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicBool, Ordering};

use guest_common::ptr;
use mfcore::hr;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

guest_common::dll_entry!();

static NOTED: AtomicBool = AtomicBool::new(false);

/// `HRESULT MFCreateSourceReaderFromByteStream(IMFByteStream *pByteStream,
/// IMFAttributes *pAttributes, IMFSourceReader **ppSourceReader)`:
/// MF_E_UNSUPPORTED_BYTESTREAM_TYPE, as Windows answers for a stream no
/// installed source reads.
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateSourceReaderFromByteStream(stream: u64, _attributes: u64, out: u64) -> u32 {
    if stream == 0 || out == 0 {
        return hr::E_POINTER;
    }
    ptr::write_u64(out, 0);
    if !NOTED.swap(true, Ordering::AcqRel) {
        guest_common::log::log(&[
            b"mfreadwrite: MFCreateSourceReaderFromByteStream: no media source reads containers yet (D945, D1002); MF_E_UNSUPPORTED_BYTESTREAM_TYPE",
        ]);
    }
    hr::MF_E_UNSUPPORTED_BYTESTREAM_TYPE
}
