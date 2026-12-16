//! The PE parser on arbitrary bytes (plan M1): header validation, layout,
//! relocation and the export, import and TLS directories must reject
//! anything malformed with a `PeError`, never panic or overflow; so must the
//! raw-file resource reader, the RT_MUI configuration and the
//! resource-update writer (M9 Task 41), and the PE32 mode of the WoW64
//! loader (M11, D1108).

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

/// The resource-update writer (M9 Task 41 slice 4) as kernel32 runs it:
/// the file's resources into a table, an update and a delete, then the
/// tree and the rebuilt image. Malformed input is refused or rebuilt,
/// never a panic or an out-of-bounds write.
fn update(data: &[u8]) {
    use pe::resource_write as rw;
    let mut view = data.to_vec();
    view.resize(data.len().div_ceil(0x1000).max(1) * 0x1000, 0);
    if rw::check_image(&view).is_err() {
        return;
    }
    let mut table = Vec::new();
    let put = |table: &mut Vec<u8>, t: &rw::Key<'_>, n: &rw::Key<'_>, l: u16, d: &[u8]| {
        if let Some(len) = rw::record_len(t, n, d.len()) {
            let at = table.len();
            table.resize(at + len, 0);
            rw::put_record(&mut table[at..], t, n, l, d);
        }
    };
    let _ = rw::existing(data, |t, n, l, d| put(&mut table, &t, &n, l, d));
    let name = [0x41, 0, 0x42, 0];
    put(&mut table, &rw::Key::Name(&name), &rw::Key::Id(1), 0x409, &data[..data.len().min(64)]);
    rw::kill(&mut table, &rw::Key::Id(10), &rw::Key::Id(1), 0x409);
    let _ = rw::emptied_name(&table);
    let mut order = vec![0u32; rw::live_count(&table)];
    rw::sort(&table, &mut order);
    let Some(len) = rw::tree_len(&table, &order) else { return };
    if len > MAX_FUZZ_IMAGE as usize {
        return;
    }
    let Ok(plan) = rw::plan(&view, len) else { return };
    if plan.out_len() > MAX_FUZZ_IMAGE as usize {
        return;
    }
    let mut out = vec![0u8; plan.out_len()];
    if rw::write_image(&view, &plan, &mut out).is_ok() {
        if rw::write_tree(&table, &order, plan.rva, &mut out[plan.raw as usize..]).is_some() {
            let _ = pe::resource_file::has_resources(&out);
        }
    }
}

fuzz_target!(|data: &[u8]| {
    update(data);
    let _ = pe::resource_file::version(data);
    let _ = pe::resource_file::has_resources(data);
    if let Ok(Some(cfg)) = pe::resource_file::named_resource(data, "MUI", 1) {
        mui(cfg);
    }
    mui(data);
    if let Ok(image) = pe::parse(data) {
        loaded(data, &image, (data.len() as u64) << 32);
    }
    // The WoW64 loader's PE32 mode (D1108): 4-byte thunks, HIGHLOW
    // relocations and the 32-bit TLS directory, below 4 GiB.
    if let Ok(image) = pe::parse_x86(data) {
        loaded(data, &image, (data.len() as u64) << 16);
    }
});

/// Everything the loaders do with a parsed image.
fn loaded(data: &[u8], image: &pe::Image, shift: u64) {
    let _ = pe::describe(image);
    if image.size_of_image > MAX_FUZZ_IMAGE {
        return;
    }
    let mut mapped = pe::map(data, image);
    let exports = pe::exports(&mapped, image);
    if let Ok(Some(e)) = &exports {
        assert!(e.names().is_sorted_by(|a, b| a.0 < b.0));
        assert!(e.names().all(|(n, i)| e.by_name(n) == e.targets().nth(i.into()).flatten()));
    }
    let imports = pe::imports(&mapped, image);
    let tls = pe::tls(&mapped, image, image.preferred_base);
    // The same directories read from the file (D1064).
    let read = |at: usize, buf: &mut [u8]| {
        buf.copy_from_slice(&data[at..at + buf.len()]);
        true
    };
    let file = pe::FileBytes::new(image, data.len(), read);
    assert_eq!(pe::exports(&file, image), exports);
    assert_eq!(pe::imports(&file, image), imports);
    assert_eq!(pe::tls(&file, image, image.preferred_base), tls);
    if let (Ok(dlls), false) = (&imports, image.pe32plus) {
        for e in dlls.iter().flat_map(|d| &d.entries) {
            let _ = pe::write_iat_slot32(&mut mapped, e.slot_rva, u64::from(e.slot_rva));
        }
    }
    // Move the image by a 64 KiB multiple derived from the input, so both
    // directions and large deltas get exercised.
    let base = image.preferred_base.wrapping_add(shift) & !0xFFFF;
    let base = if image.pe32plus { base } else { base & 0xFFFF_0000 };
    if pe::relocate(&mut mapped, image, base).is_ok() {
        let _ = pe::reloc_sites(&mapped, image);
        let _ = pe::tls(&mapped, image, base);
    }
}
