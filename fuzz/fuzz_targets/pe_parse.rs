//! The PE parser on arbitrary bytes (plan M1): header validation, layout,
//! relocation and the export, import and TLS directories must reject
//! anything malformed with a `PeError`, never panic or overflow.

#![no_main]

use libfuzzer_sys::fuzz_target;

/// Bigger images are valid but only slow the fuzzer down.
const MAX_FUZZ_IMAGE: u32 = 16 << 20;

fuzz_target!(|data: &[u8]| {
    let _ = pe::resource_file::version(data);
    let Ok(image) = pe::parse(data) else { return };
    let _ = pe::describe(&image);
    if image.size_of_image > MAX_FUZZ_IMAGE {
        return;
    }
    let mut mapped = pe::map(data, &image);
    let _ = pe::exports(&mapped, &image);
    let _ = pe::imports(&mapped, &image);
    let _ = pe::tls(&mapped, &image, image.preferred_base);
    // Move the image by a 64 KiB multiple derived from the input, so both
    // directions and large deltas get exercised.
    let base = image.preferred_base.wrapping_add((data.len() as u64) << 32) & !0xFFFF;
    if pe::relocate(&mut mapped, &image, base).is_ok() {
        let _ = pe::reloc_sites(&mapped, &image);
        let _ = pe::tls(&mapped, &image, base);
    }
});
