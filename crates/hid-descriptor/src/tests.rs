use alloc::vec::Vec;

use super::ReportType::{Feature, Input, Output};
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

const X: Usage = Usage(0x30);
const Y: Usage = Usage(0x31);
const HAT: Usage = Usage(0x39);
const DESKTOP: UsagePage = UsagePage(1);
const BUTTONS: UsagePage = UsagePage(9);
const ANYWHERE: LinkCollection = LinkCollection::UNSPECIFIED;

/// The buttons on in an input report, as (page, usage).
fn usages(p: &Preparsed<'_>, page: UsagePage, report: &[u8]) -> Result<Vec<(u16, u16)>, Status> {
    let mut v = Vec::new();
    p.usages(Input, page, ANYWHERE, report, |pg, u| v.push((pg.0, u.0))).map(|()| v)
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
    assert_eq!(p.caps(), &c.caps_struct());
    assert_eq!((p.node_count(), p.cap_count()), (2, c.caps.len()));
    let nodes: Vec<(u16, u16, u16)> = p.nodes().map(|n| (n.link_usage, n.parent, n.first_child)).collect();
    assert_eq!(nodes, [(4, 0, 1), (0, 0, 0)]);
    assert_eq!(p.cap(0).windows(), &c.caps[0].windows());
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
    assert_eq!(usages(&p, BUTTONS, &report), Ok(alloc::vec![(9, 1), (9, 3)]));
    assert_eq!(p.usage_value(Input, DESKTOP, ANYWHERE, Y, &report), Ok(0xF0));
    assert_eq!(p.usage_value(Input, DESKTOP, LinkCollection::ROOT, Y, &report), Err(Status::USAGE_NOT_FOUND));
    assert_eq!(p.usage_value(Input, DESKTOP, LinkCollection(1), Y, &report), Ok(0xF0));
    assert_eq!(p.usage_value(Input, DESKTOP, ANYWHERE, Usage(0x32), &report), Err(Status::USAGE_NOT_FOUND));
    // No physical range: Learn's bad-range status.
    assert_eq!(p.scaled_usage_value(Input, DESKTOP, ANYWHERE, X, &report), Err(Status::BAD_LOG_PHY_VALUES));
    assert_eq!(p.usage_value(Input, DESKTOP, ANYWHERE, X, &report[..3]), Err(Status::INVALID_REPORT_LENGTH));
    assert_eq!((ReportType::given(2), ReportType::given(3)), (Ok(Feature), Err(Status::INVALID_REPORT_TYPE)));
    assert_eq!(p.usage_value(Output, DESKTOP, ANYWHERE, X, &[0]), Err(Status::REPORT_DOES_NOT_EXIST));
    assert_eq!(p.max_usage_list_length(Input, BUTTONS), 8);
    assert_eq!(p.max_usage_list_length(Input, UsagePage::ANY), 8);
}

#[test]
fn arrays_give_their_usages_and_report_ids_are_matched() {
    let c = &parse(KEYBOARD).unwrap()[0];
    let b = c.preparsed();
    let p = Preparsed::new(&b).unwrap();
    let report = [1u8, 0x02, 0, 0x04, 0x05, 0, 0, 0, 0];
    assert_eq!(usages(&p, UsagePage(7), &report), Ok(alloc::vec![(7, 0xE1), (7, 0x04), (7, 0x05)]));
    // A report of another ID: no cap of this collection reads it.
    let other = [2u8, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(usages(&p, UsagePage(7), &other), Err(Status::INCOMPATIBLE_REPORT_ID));
    assert_eq!(p.max_usage_list_length(Input, UsagePage(7)), 8 + 6);
    assert_eq!(p.max_usage_list_length(Output, UsagePage(8)), 5);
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
    assert_eq!(p.usage_value(Input, DESKTOP, ANYWHERE, X, &report), Ok(0x80));
    assert_eq!(p.scaled_usage_value(Input, DESKTOP, ANYWHERE, HAT, &report), Ok(90));
    report[5] = 0x08 | 0x20; // the hat's null (8), button 2
    assert_eq!(p.scaled_usage_value(Input, DESKTOP, ANYWHERE, HAT, &report), Err(Status::NULL));
    assert_eq!(usages(&p, BUTTONS, &report), Ok(alloc::vec![(9, 2)]));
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

/// Media keys, no report IDs: two fields of three listed usages, two of key
/// codes 0 to 255, and eight buttons in a collection of their own (D1361).
const MEDIA_KEYS: &[u8] = &[
    0x05, 0x0C, 0x09, 0x01, 0xA1, 0x01, 0x09, 0xCD, 0x09, 0xB5, 0x09, 0xB6, //
    0x15, 0x01, 0x25, 0x03, 0x75, 0x08, 0x95, 0x02, 0x81, 0x00, //
    0x05, 0x07, 0x19, 0x00, 0x2A, 0xFF, 0x00, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x02, 0x81, 0x00, //
    0x05, 0x09, 0x09, 0x01, 0xA1, 0x02, //
    0x19, 0x01, 0x29, 0x08, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0xC0, 0xC0,
];

#[test]
fn an_arrays_field_gives_one_of_the_listed_usages() {
    let b = parse(MEDIA_KEYS).unwrap()[0].preparsed();
    let p = Preparsed::new(&b).unwrap();
    let media = |a, b| usages(&p, UsagePage(12), &[0, a, b, 0, 0, 0]);
    assert_eq!(media(1, 0), Ok(alloc::vec![(12, 0xCD)]));
    assert_eq!(media(3, 2), Ok(alloc::vec![(12, 0xB5), (12, 0xB6)]));
    assert_eq!(media(4, 0xFF), Ok(Vec::new()));
}

#[test]
fn an_array_counts_through_ranges_and_single_usages_and_below_zero() {
    // Usages 10 to 12, 20 and 31, logical -1 to 3.
    let d = [
        0x05, 0x09, 0x09, 0x01, 0xA1, 0x01, 0x19, 0x0A, 0x29, 0x0C, 0x09, 0x14, 0x09, 0x1F, //
        0x15, 0xFF, 0x25, 0x03, 0x75, 0x08, 0x95, 0x01, 0x81, 0x00, 0xC0,
    ];
    let b = parse(&d).unwrap()[0].preparsed();
    let p = Preparsed::new(&b).unwrap();
    let on = |v| usages(&p, BUTTONS, &[0, v]).unwrap();
    assert_eq!([0xFF, 0, 1, 2, 3].map(|v| on(v)[0].1), [10, 11, 12, 20, 31]);
    assert_eq!((on(4).len(), on(0xFE).len(), on(0x80).len(), on(1).len()), (0, 0, 0, 1));
}

#[test]
fn a_key_code_over_127_is_given() {
    let b = parse(MEDIA_KEYS).unwrap()[0].preparsed();
    let p = Preparsed::new(&b).unwrap();
    assert_eq!(usages(&p, UsagePage(7), &[0, 0, 0, 0xE8, 0x7F, 0]), Ok(alloc::vec![(7, 0xE8), (7, 0x7F)]));
}

#[test]
fn a_search_for_the_root_finds_what_is_in_no_inner_collection() {
    let b = parse(MEDIA_KEYS).unwrap()[0].preparsed();
    let p = Preparsed::new(&b).unwrap();
    let found = |link| p.caps_of(Input, true).filter(|c| c.is_found(UsagePage::ANY, link, Usage::ANY)).count();
    assert_eq!((found(LinkCollection::ROOT), found(LinkCollection(1)), found(ANYWHERE)), (4, 1, 5));
}

/// A 32-bit signed X with the same physical range, then six usages for two
/// 8-bit fields, then a hat.
const WIDE: &[u8] = &[
    0x05, 0x01, 0x09, 0x04, 0xA1, 0x01, 0x09, 0x30, 0x17, 0, 0, 0, 0x80, 0x27, 0xFF, 0xFF, 0xFF, 0x7F, //
    0x37, 0, 0, 0, 0x80, 0x47, 0xFF, 0xFF, 0xFF, 0x7F, 0x75, 0x20, 0x95, 0x01, 0x81, 0x02, //
    0x19, 0x31, 0x29, 0x36, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x02, 0x81, 0x02, //
    0x09, 0x39, 0x95, 0x01, 0x81, 0x02, 0xC0,
];

#[test]
fn a_value_of_32_bits_is_scaled_without_overflow() {
    let b = parse(WIDE).unwrap()[0].preparsed();
    let p = Preparsed::new(&b).unwrap();
    for v in [i32::MIN, i32::MIN + 1, -1, 0, 1, 0x4000_0000, i32::MAX - 1, i32::MAX] {
        let mut report = [0u8; 8];
        report[1..5].copy_from_slice(&v.to_le_bytes());
        assert_eq!(p.scaled_usage_value(Input, DESKTOP, ANYWHERE, X, &report), Ok(v));
    }
}

#[test]
fn a_usage_without_a_field_has_no_value() {
    let b = parse(WIDE).unwrap()[0].preparsed();
    let p = Preparsed::new(&b).unwrap();
    let value = |u| p.usage_value(Input, DESKTOP, ANYWHERE, u, &[0, 0, 0, 0, 0, 0x11, 0x22, 0x33]);
    assert_eq!((value(Y), value(Usage(0x32)), value(HAT)), (Ok(0x11), Ok(0x22), Ok(0x33)));
    assert_eq!([0x33, 0x36].map(|u| value(Usage(u))), [Err(Status::USAGE_NOT_FOUND); 2]);
}
