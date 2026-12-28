//! JPEG files on arbitrary bytes (D1490): the headers and the pixels must be
//! refused or read, never panic, overflow or run past their bounds. Images
//! above a few megabytes are left out: they cost time and show nothing more.

#![no_main]

use automation::jpeg::Jpeg;
use libfuzzer_sys::fuzz_target;

const MOST: u64 = 1 << 22;

fuzz_target!(|data: &[u8]| {
    let Ok(jpeg) = Jpeg::parse(data) else { return };
    let size = jpeg.dib_size();
    if size <= MOST {
        let _ = jpeg.dib(&mut vec![0; size as usize]);
    }
});
