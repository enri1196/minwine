use alloc::vec::Vec;

use super::*;

/// The DualSense's descriptor over Bluetooth, as Linux's hidraw gives it
/// (`report_descriptor`; descriptor bytes only).
const DUALSENSE_BT: &[u8] = include_bytes!("../tests/data/dualsense-bt.bin");

/// Two top-level collections: a keyboard (report 1: modifiers, a reserved
/// byte, six keys; LEDs out) and consumer controls (report 2).
const KEYBOARD: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, 0x01, //
    0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, //
    0x95, 0x01, 0x75, 0x08, 0x81, 0x01, //
    0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x95, 0x05, 0x75, 0x01, 0x91, 0x02, 0x95, 0x01, 0x75, 0x03, 0x91, 0x01, //
    0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x25, 0x65, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x81, 0x00, 0xC0, //
    0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x02, 0x15, 0x00, 0x26, 0xFF, 0x03, 0x19, 0x00, 0x2A, 0xFF, 0x03, //
    0x75, 0x10, 0x95, 0x01, 0x81, 0x00, 0xC0,
];

/// No report IDs: a joystick with eight buttons and X, Y in a physical
/// collection.
const JOYSTICK: &[u8] = &[
    0x05, 0x01, 0x09, 0x04, 0xA1, 0x01, 0xA1, 0x00, //
    0x05, 0x09, 0x19, 0x01, 0x29, 0x08, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, //
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x02, 0x81, 0x02, //
    0xC0, 0xC0,
];

fn usages(p: &Preparsed<'_>, kind: u32, page: u16, report: &[u8]) -> Result<Vec<(u16, u16)>, u32> {
    let mut v = Vec::new();
    p.usages(kind, page, 0, report, |pg, u| v.push((pg, u))).map(|()| v)
}

#[test]
fn the_dualsense_over_bluetooth_is_one_gamepad_with_its_reports() {
    let c = parse(DUALSENSE_BT).unwrap();
    assert_eq!(c.len(), 1);
    let c = &c[0];
    assert_eq!((c.usage_page, c.usage), (1, 5));
    assert!(c.numbered);
    // Input 0x31 is 77 bytes; output 0x39 and feature 0xF6 are 546.
    assert_eq!(c.lengths, [78, 547, 547]);
    assert_eq!(c.report_ids[INPUT as usize], [0x01, 0x31]);
    assert!(c.has_report(FEATURE, 0x05) && c.has_report(FEATURE, 0xF7) && !c.has_report(FEATURE, 0x31));
    // Each report's own length: input 1 is 9 bytes, feature 5 is 40.
    assert_eq!((c.report_length(INPUT, 1), c.report_length(FEATURE, 5)), (Some(10), Some(41)));
    assert_eq!(c.report_length(OUTPUT, 0x31), Some(78));
    assert_eq!(c.report_length(INPUT, 2), None);
    // Buttons 1 to 14; X, Y, Z, Rz, the hat, Rx, Ry and report 0x31's
    // vendor bytes.
    let buttons: Vec<&Cap> = c.caps.iter().filter(|x| x.kind == INPUT && x.button).collect();
    assert_eq!(buttons.len(), 1);
    assert!(buttons[0].is_range && buttons[0].usage_min == 1 && buttons[0].usage_max == 14);
    assert_eq!((buttons[0].report_count, buttons[0].start_bit), (14, 36));
    let values: Vec<(u16, u16, u16, u32)> = c
        .caps
        .iter()
        .filter(|x| x.kind == INPUT && !x.button)
        .map(|x| (x.usage_page, x.usage_min, x.report_count, x.start_bit))
        .collect();
    assert_eq!(
        values,
        [
            (1, 0x30, 1, 0),
            (1, 0x31, 1, 8),
            (1, 0x32, 1, 16),
            (1, 0x35, 1, 24),
            (1, 0x39, 1, 32),
            (1, 0x33, 1, 56),
            (1, 0x34, 1, 64),
            (0xFF00, 0x3B, 77, 0)
        ]
    );
    let hat = c.caps.iter().find(|x| x.usage_min == 0x39).unwrap();
    assert!(hat.has_null && hat.physical_max == 315 && hat.bit_size == 4 && hat.logical_max == 7);
    // Data indices: the button range takes 14, each value one.
    assert_eq!(c.data_indices[INPUT as usize], 14 + 8);
    assert_eq!(c.nodes.len(), 1);
}

#[test]
fn the_caps_structure_counts_everything_in_windows_layout() {
    let c = &parse(DUALSENSE_BT).unwrap()[0];
    let s = c.caps_struct();
    let w = |at: usize| u16::from_le_bytes([s[at], s[at + 1]]);
    assert_eq!((w(0), w(2), w(4), w(6), w(8)), (5, 1, 78, 547, 547));
    assert_eq!(w(44), 1, "link collection nodes");
    assert_eq!((w(46), w(48), w(50)), (1, 8, 22));
    assert_eq!(w(52), 0, "no output buttons");
    assert_eq!(w(54), c.count(OUTPUT, false));
    assert!(s[10..44].iter().all(|&b| b == 0), "Reserved");
}

#[test]
fn several_top_level_collections_are_split_with_their_report_ids() {
    let c = parse(KEYBOARD).unwrap();
    assert_eq!(c.len(), 2);
    let (k, cc) = (&c[0], &c[1]);
    assert_eq!((k.usage_page, k.usage, cc.usage_page, cc.usage), (1, 6, 0x0C, 1));
    assert_eq!(k.lengths, [9, 2, 0]);
    assert_eq!(cc.lengths, [3, 0, 0]);
    assert!(k.has_report(INPUT, 1) && !k.has_report(INPUT, 2) && cc.has_report(INPUT, 2));
    // Modifiers (a variable range), the keys (an array range); the LEDs.
    assert_eq!(k.count(INPUT, true), 2);
    assert_eq!(k.count(OUTPUT, true), 1);
    let keys = k.caps.iter().find(|x| x.array).unwrap();
    assert_eq!((keys.usage_min, keys.usage_max, keys.report_count, keys.bit_size, keys.start_bit), (0, 0x65, 6, 8, 16));
    let cons = &cc.caps[0];
    assert!(cons.array && cons.button && cons.is_range && cons.usage_max == 0x3FF && cons.bit_size == 16);
}

#[test]
fn an_unnumbered_collection_counts_a_zero_report_id_byte_and_nests_its_nodes() {
    let c = &parse(JOYSTICK).unwrap()[0];
    assert!(!c.numbered);
    assert_eq!(c.lengths, [4, 0, 0]);
    assert_eq!(c.report_ids[INPUT as usize], [0]);
    assert_eq!(c.nodes.len(), 2);
    assert_eq!((c.nodes[0].children, c.nodes[0].first_child, c.nodes[1].parent), (1, 1, 0));
    assert_eq!((c.nodes[1].collection_type, c.nodes[0].collection_type), (0, 1));
    // Every cap is in the physical collection, which names no usage.
    assert!(c.caps.iter().all(|x| x.link_collection == 1 && x.link_usage == 0 && x.link_usage_page == 1));
    let x = c.caps.iter().find(|x| x.usage_min == 0x30).unwrap();
    assert_eq!((x.logical_min, x.logical_max), (-127, 127));
}

#[test]
fn the_blob_reads_back_and_refuses_what_is_not_one() {
    let c = &parse(JOYSTICK).unwrap()[0];
    let b = c.preparsed();
    let p = Preparsed::new(&b).unwrap();
    assert_eq!(p.caps(), &c.caps_struct()[..]);
    assert_eq!((p.node_count(), p.cap_count()), (2, c.caps.len()));
    assert_eq!(p.cap(0).windows(), &c.caps[0].windows()[..]);
    assert_eq!(Preparsed::size_of(&b[..HEADER_SIZE]), Some(b.len()));
    let mut bad = b.clone();
    bad[0] ^= 1;
    assert!(Preparsed::new(&bad).is_none());
    assert!(Preparsed::new(&b[..b.len() - 1]).is_none());
    let mut v2 = b.clone();
    v2[8] = 2;
    assert!(Preparsed::new(&v2).is_none());
}

#[test]
fn report_functions_read_buttons_and_values() {
    let c = &parse(JOYSTICK).unwrap()[0];
    let b = c.preparsed();
    let p = Preparsed::new(&b).unwrap();
    let report = [0u8, 0b0000_0101, 0x10, 0xF0];
    assert_eq!(usages(&p, INPUT, 9, &report), Ok(alloc::vec![(9, 1), (9, 3)]));
    assert_eq!(p.usage_value(INPUT, 1, 0, 0x31, &report), Ok(0xF0));
    assert_eq!(p.usage_value(INPUT, 1, LINK_ROOT, 0x31, &report), Err(status::USAGE_NOT_FOUND));
    assert_eq!(p.usage_value(INPUT, 1, 1, 0x31, &report), Ok(0xF0));
    assert_eq!(p.usage_value(INPUT, 1, 0, 0x32, &report), Err(status::USAGE_NOT_FOUND));
    // No physical range: Learn's bad-range status.
    assert_eq!(p.scaled_usage_value(INPUT, 1, 0, 0x30, &report), Err(status::BAD_LOG_PHY_VALUES));
    assert_eq!(p.usage_value(INPUT, 1, 0, 0x30, &report[..3]), Err(status::INVALID_REPORT_LENGTH));
    assert_eq!(p.usage_value(3, 1, 0, 0x30, &report), Err(status::INVALID_REPORT_TYPE));
    assert_eq!(p.usage_value(OUTPUT, 1, 0, 0x30, &[0]), Err(status::REPORT_DOES_NOT_EXIST));
    assert_eq!(p.max_usage_list_length(INPUT, 9), 8);
    assert_eq!(p.max_usage_list_length(INPUT, 0), 8);
}

#[test]
fn arrays_give_their_usages_and_report_ids_are_matched() {
    let c = &parse(KEYBOARD).unwrap()[0];
    let b = c.preparsed();
    let p = Preparsed::new(&b).unwrap();
    let report = [1u8, 0x02, 0, 0x04, 0x05, 0, 0, 0, 0];
    assert_eq!(usages(&p, INPUT, 7, &report), Ok(alloc::vec![(7, 0xE1), (7, 0x04), (7, 0x05)]));
    // A report of another ID: no cap of this collection reads it.
    let other = [2u8, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(usages(&p, INPUT, 7, &other), Err(status::INCOMPATIBLE_REPORT_ID));
    assert_eq!(p.max_usage_list_length(INPUT, 7), 8 + 6);
    assert_eq!(p.max_usage_list_length(OUTPUT, 8), 5);
}

#[test]
fn the_dualsense_hat_scales_to_degrees_and_its_null_is_reported() {
    let c = &parse(DUALSENSE_BT).unwrap()[0];
    let b = c.preparsed();
    let p = Preparsed::new(&b).unwrap();
    let mut report = [0u8; 78];
    report[0] = 1;
    report[1] = 0x80; // X
    report[5] = 0x02; // the hat: east (2 of 0..7), no buttons
    assert_eq!(p.usage_value(INPUT, 1, 0, 0x30, &report), Ok(0x80));
    assert_eq!(p.scaled_usage_value(INPUT, 1, 0, 0x39, &report), Ok(90));
    report[5] = 0x08 | 0x20; // the hat's null (8), button 2
    assert_eq!(p.scaled_usage_value(INPUT, 1, 0, 0x39, &report), Err(status::NULL));
    assert_eq!(usages(&p, INPUT, 9, &report), Ok(alloc::vec![(9, 2)]));
}

#[test]
fn malformed_descriptors_are_refused() {
    assert_eq!(parse(&[0x05]), Err(Error::Truncated));
    assert_eq!(parse(&[0xB4]), Err(Error::GlobalStack));
    assert_eq!(parse(&[0xC0]), Err(Error::UnbalancedCollection));
    assert_eq!(parse(&[0xA1, 0x01]), Err(Error::UnbalancedCollection));
    assert_eq!(parse(&[0x85, 0x00]), Err(Error::ReportIdZero));
    assert_eq!(parse(&[0x05, 0x01]), Err(Error::NoCollection));
    assert_eq!(parse(&[0xFE, 0x05, 0x00]), Err(Error::Truncated));
    // A report longer than a USHORT length.
    assert_eq!(parse(&[0xA1, 0x01, 0x75, 0x20, 0x96, 0xFF, 0x7F, 0x81, 0x02, 0xC0]), Err(Error::ReportTooLong));
}
