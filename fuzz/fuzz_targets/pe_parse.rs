//! The PE parser on arbitrary bytes (plan M1): header validation, layout,
//! relocation and the export, import and TLS directories must reject
//! anything malformed with a `PeError`, never panic or overflow; so must the
//! raw-file resource reader and the RT_MUI configuration (M9 Task 41).

#![no_main]

use libfuzzer_sys::fuzz_target;

/// Bigger images are valid but only slow the fuzzer down.
const MAX_FUZZ_IMAGE: u32 = 16 << 20;

/// The RT_MUI configuration (M9 Task 41 slice 3): its parse and what
/// GetFileMUIInfo makes of it, for every query and buffer size.
fn mui(cfg: &[u8]) {
    let Some(c) = rtl::mui::Config::parse(cfg) else { return };
    for flags in [0, 1, 2, 4, 8, 0xF, 0x10] {
        for (buffer, cap) in [(false, 0), (true, 80), (true, 84), (true, 4096)] {
            let _ = rtl::mui::file_info(rtl::mui::InfoFile::Mui(c), flags, buffer, cap).writes().count();
        }
    }
    let _ = c.is_mui_type(rtl::mui::Key::Id(6));
    let _ = c.is_main_type(rtl::mui::Key::Name(&[0x4D, 0x55, 0x49]));
}

fuzz_target!(|data: &[u8]| {
    let _ = pe::resource_file::version(data);
    let _ = pe::resource_file::has_resources(data);
    if let Ok(Some(cfg)) = pe::resource_file::named_resource(data, "MUI", 1) {
        mui(cfg);
    }
    mui(data);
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
