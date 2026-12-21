use alloc::string::String;

use super::*;

fn card(vendor: u16, driver: &'static str, version: Option<&'static str>) -> Card<'static> {
    Card {
        vendor,
        device: 0x7A11,
        subsys_vendor: 0x1002,
        subsys_device: 0x0B36,
        revision: 0xC1,
        class: 0x03_0000,
        bus: 3,
        slot: 0,
        function: 0,
        kernel_driver: driver,
        vram: Some(12_868_124_672),
        name: Some("AMD Radeon Test GPU"),
        nvidia_version: version,
    }
}

fn text(f: impl FnOnce(&mut String) -> core::fmt::Result) -> String {
    let mut s = String::new();
    f(&mut s).unwrap();
    s
}

#[test]
fn nvidia_versions_map_to_their_windows_forms() {
    use nvidia::*;
    assert_eq!(version_of_linux("565.77"), Some(56577));
    assert_eq!(version_of_linux("580.82.07\n"), Some(58082));
    assert_eq!(version_of_linux("570.124.04"), Some(57099), "a three-digit minor is 99");
    assert_eq!(version_of_linux("575.5"), Some(57505));
    for bad in ["", "565", "565.", "x.77", "565.7a", "0.1", "99999.1"] {
        assert_eq!(version_of_linux(bad), None, "{bad:?}");
    }
    assert_eq!(text(|s| windows_version(56577, s)), "32.0.15.6577");
    assert_eq!(text(|s| windows_version(58082, s)), "32.0.15.8082");
    assert_eq!(text(|s| windows_version(60001, s)), "32.0.16.0001");
    assert_eq!(version_of_windows("32.0.15.6577"), Some(56577));
    assert_eq!(version_of_windows("32.0.16.0001"), Some(60001));
    for bad in ["", "32.0.15", "32.0.15.657", "32.0.x.6577", "6577"] {
        assert_eq!(version_of_windows(bad), None, "{bad:?}");
    }
    assert_eq!(text(|s| branch(56577, s)), "r565_00");
}

#[test]
fn hardware_ids_and_locations_round_trip() {
    let id = HardwareId { vendor: 0x1002, device: 0x7A11, subsys: 0x0B36_1002, revision: 0xC1 };
    let s = text(|s| id.write(s));
    assert_eq!(s, r"PCI\VEN_1002&DEV_7A11&SUBSYS_0B361002&REV_C1");
    assert_eq!(parse_hardware_id(&s), Some(id));
    assert_eq!(
        parse_hardware_id(r"pci\ven_10de&dev_2704"),
        Some(HardwareId { vendor: 0x10DE, device: 0x2704, subsys: 0, revision: 0 })
    );
    for bad in ["", r"USB\VID_1234", r"PCI\DEV_7A11", r"PCI\VEN_&DEV_7A11"] {
        assert_eq!(parse_hardware_id(bad), None, "{bad:?}");
    }
    let l = text(|s| write_location(3, 0, 1, s));
    assert_eq!(l, "PCI bus 3, device 0, function 1");
    assert_eq!(parse_location(&l), Some((3, 0, 1)));
    for bad in [
        "",
        "PCI bus 3",
        "PCI bus 3, device 0",
        "PCI bus x, device 0, function 0",
        "PCI bus 1, device 2, function 3, x",
    ] {
        assert_eq!(parse_location(bad), None, "{bad:?}");
    }
    assert_eq!(text(|s| class_key(1, s)), r"Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0001");
    assert_eq!(text(|s| override_name(0x10DE, s)), "VEN_10DE");
}

#[test]
fn an_amd_card_has_the_chosen_release() {
    let v = class_values(&card(AMD, "amdgpu", None));
    let get = |n: &str| v.iter().find(|(k, _)| *k == n).map(|(_, d)| d.clone());
    assert_eq!(get(names::DRIVER_DESC), Some(Data::Sz("AMD Radeon Test GPU".into())));
    assert_eq!(get(names::PROVIDER_NAME), Some(Data::Sz("Advanced Micro Devices, Inc.".into())));
    assert_eq!(get(names::DRIVER_VERSION), Some(Data::Sz("32.0.32029.2010".into())));
    assert_eq!(get(names::MATCHING_DEVICE_ID), Some(Data::Sz(r"pci\ven_1002&dev_7a11".into())));
    assert_eq!(get(names::MEMORY_SIZE), Some(Data::Qword(12_868_124_672)));
    assert_eq!(get(names::RADEON_SOFTWARE_VERSION), Some(Data::Sz("26.11.2".into())));
    assert_eq!(get(names::RELEASE_VERSION), Some(Data::Sz("26.20.29.02".into())));
    assert_eq!(get(names::LOCATION), Some(Data::Sz("PCI bus 3, device 0, function 0".into())));
    let Some(Data::MultiSz(ids)) = get(names::HARDWARE_ID) else { panic!() };
    assert_eq!(
        ids,
        [
            r"PCI\VEN_1002&DEV_7A11&SUBSYS_0B361002&REV_C1",
            r"PCI\VEN_1002&DEV_7A11&SUBSYS_0B361002",
            r"PCI\VEN_1002&DEV_7A11&CC_030000",
            r"PCI\VEN_1002&DEV_7A11&CC_0300",
        ]
    );
    // No name: the generic one; no memory size: no value.
    let mut c = card(AMD, "amdgpu", None);
    c.name = None;
    c.vram = None;
    let v = class_values(&c);
    assert!(v.iter().any(|(k, d)| *k == names::DRIVER_DESC && *d == Data::Sz("AMD Radeon(TM) Graphics".into())));
    assert!(!v.iter().any(|(k, _)| *k == names::MEMORY_SIZE));
}

#[test]
fn an_nvidia_card_needs_nvidias_driver() {
    let c = card(NVIDIA, "nvidia", Some("565.77"));
    let v = class_values(&c);
    assert!(v.iter().any(|(k, d)| *k == names::DRIVER_VERSION && *d == Data::Sz("32.0.15.6577".into())));
    assert!(v.iter().any(|(k, d)| *k == names::PROVIDER_NAME && *d == Data::Sz("NVIDIA".into())));
    assert!(!v.iter().any(|(k, _)| *k == names::RADEON_SOFTWARE_VERSION));
    assert!(class_values(&card(NVIDIA, "nouveau", None)).is_empty());
    assert!(class_values(&card(NVIDIA, "nvidia", None)).is_empty(), "no version");
    assert!(class_values(&card(0x8086, "i915", None)).is_empty());
}

#[test]
fn each_vendor_dll_is_present_only_with_its_driver() {
    let amd = card(AMD, "amdgpu", None);
    let nv = card(NVIDIA, "nvidia", Some("565.77"));
    let nouveau = card(NVIDIA, "nouveau", None);
    let intel = card(0x8086, "i915", None);
    let present = |cards: &[Card<'_>]| driver_files(cards.iter()).collect::<alloc::vec::Vec<_>>();
    let hidden = |cards: &[Card<'_>]| hidden_files(cards.iter()).collect::<alloc::vec::Vec<_>>();
    // D1022: AMD's FSR 4 provider, when installed, only beside AMD's driver.
    assert_eq!(present(&[amd]), ["atiadlxx.dll", "amdxc64.dll", "amdxcffx64.dll"]);
    assert_eq!(hidden(&[amd]), ["nvapi64.dll"]);
    assert_eq!(present(&[intel, nv]), ["nvapi64.dll"]);
    assert_eq!(hidden(&[nouveau]), ["atiadlxx.dll", "amdxc64.dll", "amdxcffx64.dll", "nvapi64.dll"]);
    assert_eq!(present(&[amd, nv]), ["atiadlxx.dll", "amdxc64.dll", "amdxcffx64.dll", "nvapi64.dll"]);
    assert!(present(&[]).is_empty());
}

/// D857: only AMD's D3D12 user-mode driver is minwine's; DX9 to DX11 and
/// the other vendors' are not.
#[test]
fn the_umd_files_are_amds_d3d12_one_only() {
    assert_eq!(umd_file(AMD, UMD_VERSION_DX12), Some("amdxc64.dll"));
    for version in [0, 1, 2, 4, u32::MAX] {
        assert_eq!(umd_file(AMD, version), None, "version {version}");
    }
    assert_eq!(umd_file(NVIDIA, UMD_VERSION_DX12), None);
    assert_eq!(umd_file(0x8086, UMD_VERSION_DX12), None);
}

#[test]
fn value_bytes_are_windows_encodings() {
    assert_eq!(Data::Sz("A".into()).bytes(), [0x41, 0, 0, 0]);
    assert_eq!(Data::BinaryText("A".into()).bytes(), [0x41, 0]);
    assert_eq!(Data::MultiSz(alloc::vec!["A".into()]).bytes(), [0x41, 0, 0, 0, 0, 0]);
    assert_eq!(Data::Qword(1).bytes(), [1, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!([Data::Sz(String::new()).reg_type(), Data::BinaryText(String::new()).reg_type()], [1, 3]);
    assert_eq!([Data::MultiSz(alloc::vec![]).reg_type(), Data::Qword(0).reg_type()], [7, 11]);
    let mut t = Text::<4>::default();
    assert!(write!(t, "abcde").is_err());
    assert_eq!(t.as_str(), "");
    write!(t, "ab").unwrap();
    assert_eq!(t.as_bytes(), b"ab");
}
