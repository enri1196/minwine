use std::alloc::System;
use std::string::String;

use super::*;

fn packed(guid: &str) -> Option<String> {
    let mut out = Vec::new_in(System);
    pack(guid, &mut out).then(|| String::from_utf8(out.to_vec()).unwrap())
}

#[test]
fn guids_pack_as_the_native_run_shows() {
    // Run 49606840429: the product, an upgrade code and a component.
    assert_eq!(packed("{4D696E77-696E-4500-8000-000000000001}").as_deref(), Some("77E696D4E69600540800000000000010"));
    assert_eq!(packed("{4D696E77-696E-4500-8000-0000000000FF}").as_deref(), Some("77E696D4E696005408000000000000FF"));
    assert_eq!(packed("{4d696e77-696e-4500-8000-0000000000c1}").as_deref(), Some("77E696D4E6960054080000000000001C"));
    for bad in [
        "",
        "4D696E77-696E-4500-8000-000000000001",
        "{4D696E77-696E-4500-8000-00000000000G}",
        "{4D696E77-696E-4500-8000-0000000000011}",
    ] {
        assert_eq!(packed(bad), None, "{bad}");
    }
}

#[test]
fn packed_guids_unpack() {
    let mut out = Vec::new_in(System);
    assert!(unpack("77E696D4E6960054080000000000001C", &mut out));
    assert_eq!(out.as_slice(), b"{4D696E77-696E-4500-8000-0000000000C1}");
    assert!(!unpack("77E696D4", &mut Vec::new_in(System)));
}

#[test]
fn product_versions_pack_into_a_dword() {
    assert_eq!(version_dword("1.2.3"), Some(16_908_291));
    assert_eq!(version_dword("14.52.37025.0"), Some(14 << 24 | 52 << 16 | 37025));
    assert_eq!(version_dword("2"), Some(2 << 24));
    assert_eq!(version_dword("256.0.0"), None);
    assert_eq!(version_dword("1.x"), None);
}

#[test]
fn only_a_product_code_names_a_product_to_remove() {
    assert!(names_a_product("{4D696E77-696E-4500-8000-000000000001}"));
    assert!(names_a_product("0;{4D696E77-696E-4500-8000-000000000001}"));
    // The Visual C++ 2005 redistributable's Property table sets "0".
    for none in ["", "0", ";", "{4D696E77}"] {
        assert!(!names_a_product(none), "{none}");
    }
}
