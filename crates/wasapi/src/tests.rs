//! Host tests of the device half's logic (D479 to D482).

extern crate std;

use std::format;
use std::string::String;
use std::vec::Vec;

use nt_types::abi::PropertyKey;

use crate::device::{self, Activation, Flow};
use crate::guid::{self, Guid};
use crate::hr;
use crate::id;
use crate::notify::{self, Callback, MAX_CLIENTS};
use crate::props;
use crate::status;
use crate::table;

/// `{12345678-9abc-def0-1122-334455667788}`.
const G: Guid = guid::of(0x1234_5678, 0x9ABC, 0xDEF0, [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);

fn units(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

/// `parse` over a string, reading 0 past its end and counting the furthest
/// unit read.
fn parse_str(s: &str) -> (Option<(Flow, Guid)>, usize) {
    let u = units(s);
    let furthest = std::cell::Cell::new(0usize);
    let r = id::parse(|i| {
        furthest.set(furthest.get().max(i));
        u.get(i).copied().unwrap_or(0)
    });
    (r, furthest.get())
}

#[test]
fn ids_have_the_shape_and_case_of_d480() {
    let r = id::format(Flow::Render, &G);
    let c = id::format(Flow::Capture, &G);
    assert_eq!(String::from_utf16(&r[..id::UNITS]).unwrap(), "{0.0.0.00000000}.{12345678-9abc-def0-1122-334455667788}");
    assert_eq!(String::from_utf16(&c[..id::UNITS]).unwrap(), "{0.0.1.00000000}.{12345678-9abc-def0-1122-334455667788}");
    assert_eq!(r[id::UNITS], 0, "NUL-terminated");
    assert_eq!(id::UNITS, 55);
}

#[test]
fn ids_parse_back_in_either_case() {
    for flow in [Flow::Render, Flow::Capture] {
        let f = id::format(flow, &G);
        let s = String::from_utf16(&f[..id::UNITS]).unwrap();
        assert_eq!(parse_str(&s).0, Some((flow, G)));
        let upper_guid = format!("{}{}", &s[..17], s[17..].to_uppercase());
        assert_eq!(parse_str(&upper_guid).0, Some((flow, G)), "hex digits in either case");
    }
    let zero = id::format(Flow::Render, &[0; 16]);
    assert_eq!(parse_str(&String::from_utf16(&zero[..55]).unwrap()).0, Some((Flow::Render, [0; 16])));
    let ff = id::format(Flow::Capture, &[0xFF; 16]);
    assert_eq!(parse_str(&String::from_utf16(&ff[..55]).unwrap()).0, Some((Flow::Capture, [0xFF; 16])));
}

#[test]
fn bad_ids_are_refused_without_reading_past_the_end() {
    let good = "{0.0.0.00000000}.{12345678-9abc-def0-1122-334455667788}";
    let bad = [
        "",
        "bogus",
        "{0.0.2.00000000}.{12345678-9abc-def0-1122-334455667788}",
        "{0.0.0.00000000}{12345678-9abc-def0-1122-334455667788}",
        "{0.0.0.00000000}.12345678-9abc-def0-1122-334455667788",
        "{0.0.0.00000000}.{12345678-9abc-def0-1122-33445566778}",
        "{0.0.0.00000000}.{12345678-9abc-def0-1122-3344556677889}",
        "{0.0.0.00000000}.{12345678-9abc-def0-1122-334455667788}x",
        "{0.0.0.00000000}.{12345678_9abc-def0-1122-334455667788}",
        "{0.0.0.00000000}.{1234567g-9abc-def0-1122-334455667788}",
        "{0.0.0.00000000}.{12345678-9abc-def01122-334455667788}",
        " {0.0.0.00000000}.{12345678-9abc-def0-1122-334455667788}",
    ];
    for s in bad {
        let (r, furthest) = parse_str(s);
        assert_eq!(r, None, "{s:?}");
        assert!(furthest <= s.encode_utf16().count(), "{s:?} read past its NUL ({furthest})");
    }
    // A string cut anywhere is refused at its NUL.
    for n in 0..good.len() {
        let (r, furthest) = parse_str(&good[..n]);
        assert_eq!(r, None, "cut at {n}");
        assert!(furthest <= n, "cut at {n} read {furthest}");
    }
}

#[test]
fn states_follow_operation_114s_table() {
    assert_eq!(device::state_of(0), device::DEVICE_STATE_ACTIVE);
    assert_eq!(device::state_of(1), device::DEVICE_STATE_NOTPRESENT);
    assert_eq!(device::DEVICE_STATEMASK_ALL, 0xF);
}

#[test]
fn enumeration_arguments_and_filters() {
    let all = device::enum_args(device::E_ALL, device::DEVICE_STATEMASK_ALL).unwrap();
    for flow in [Flow::Render, Flow::Capture] {
        assert!(all.admits(flow, device::DEVICE_STATE_ACTIVE));
        assert!(all.admits(flow, device::DEVICE_STATE_NOTPRESENT));
    }
    let active_render = device::enum_args(device::E_RENDER, device::DEVICE_STATE_ACTIVE).unwrap();
    assert!(active_render.admits(Flow::Render, device::DEVICE_STATE_ACTIVE));
    assert!(!active_render.admits(Flow::Render, device::DEVICE_STATE_NOTPRESENT));
    assert!(!active_render.admits(Flow::Capture, device::DEVICE_STATE_ACTIVE));
    let absent_capture = device::enum_args(device::E_CAPTURE, device::DEVICE_STATE_NOTPRESENT).unwrap();
    assert!(absent_capture.admits(Flow::Capture, device::DEVICE_STATE_NOTPRESENT));
    assert!(!absent_capture.admits(Flow::Capture, device::DEVICE_STATE_ACTIVE));
    // D507: a mask of 0 is E_INVALIDARG for every flow (r1 and r2 `enum-*-zero`).
    for (flow, mask) in [(3, 1), (u32::MAX, 1), (0, 0x10), (0, 0xFFFF_FFFF), (2, 0x8000_0001), (0, 0), (1, 0), (2, 0)] {
        assert_eq!(device::enum_args(flow, mask), Err(hr::E_INVALIDARG), "{flow} {mask:#x}");
    }
}

#[test]
fn default_arguments_take_two_flows_and_three_roles() {
    for role in 0..3 {
        assert_eq!(device::default_args(0, role), Ok(Flow::Render));
        assert_eq!(device::default_args(1, role), Ok(Flow::Capture));
        assert_eq!(device::default_args(2, role), Err(hr::E_INVALIDARG), "eAll");
        assert_eq!(device::default_args(3, role), Err(hr::E_INVALIDARG));
    }
    for role in [3, 4, u32::MAX] {
        assert_eq!(device::default_args(0, role), Err(hr::E_INVALIDARG));
        // D507: checked before the out-pointer is written.
        assert_eq!(device::default_role(role), Err(hr::E_INVALIDARG));
    }
    for role in 0..3 {
        assert_eq!(device::default_role(role), Ok(()));
    }
}

#[test]
fn get_device_tells_a_malformed_id_from_an_unknown_one() {
    // D507: r1 and r2 `getdevice-bogus 0x80070057`, `getdevice-shape-unknown`
    // (well formed, then looked up: E_NOTFOUND is the DLL's).
    let at = |s: &str| {
        let v: Vec<u16> = s.encode_utf16().collect();
        id::parse_for_get_device(|i| v.get(i).copied().unwrap_or(0))
    };
    assert_eq!(at("bogus"), Err(hr::E_INVALIDARG));
    assert_eq!(at(""), Err(hr::E_INVALIDARG));
    assert_eq!(at("{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}"), Ok((Flow::Render, [0; 16])));
}

#[test]
fn collection_items_are_numbered_from_zero() {
    assert_eq!(device::item(0, 2), Ok(0));
    assert_eq!(device::item(1, 2), Ok(1));
    assert_eq!(device::item(2, 2), Err(hr::E_INVALIDARG));
    assert_eq!(device::item(0, 0), Err(hr::E_INVALIDARG));
    assert_eq!(device::item(u32::MAX, 3), Err(hr::E_INVALIDARG));
}

#[test]
fn activation_makes_clients_and_answers_no_interface_and_invalidated_endpoints() {
    for g in [guid::IID_IAUDIOCLIENT, guid::IID_IAUDIOCLIENT2, guid::IID_IAUDIOCLIENT3] {
        assert_eq!(device::activation(&g), Activation::Client);
    }
    assert_eq!(device::activate(device::DEVICE_STATE_ACTIVE, Activation::Client), hr::S_OK);
    assert_eq!(device::activate(device::DEVICE_STATE_NOTPRESENT, Activation::Client), hr::AUDCLNT_E_DEVICE_INVALIDATED);
    for g in [guid::IID_IAUDIOSESSIONMANAGER, guid::IID_IAUDIOSESSIONMANAGER2] {
        assert_eq!(device::activation(&g), Activation::SessionManager, "D489 item 8");
    }
    assert_eq!(device::activate(device::DEVICE_STATE_ACTIVE, Activation::SessionManager), hr::S_OK);
    assert_eq!(
        device::activate(device::DEVICE_STATE_NOTPRESENT, Activation::SessionManager),
        hr::AUDCLNT_E_DEVICE_INVALIDATED
    );
    for g in [guid::IID_IAUDIOENDPOINTVOLUME, guid::IID_IAUDIOMETERINFORMATION, guid::IID_IDEVICETOPOLOGY] {
        assert_eq!(device::activation(&g), Activation::LeftOut);
    }
    for g in [guid::IID_IUNKNOWN, guid::IID_IMMDEVICE, guid::IID_IAUDIORENDERCLIENT, G] {
        assert_eq!(device::activation(&g), Activation::Unknown);
    }
    for a in [Activation::LeftOut, Activation::Unknown] {
        assert_eq!(device::activate(device::DEVICE_STATE_ACTIVE, a), hr::E_NOINTERFACE);
        assert_eq!(device::activate(device::DEVICE_STATE_NOTPRESENT, a), hr::AUDCLNT_E_DEVICE_INVALIDATED);
    }
}

#[test]
fn guids_have_windows_layout() {
    // {BCDE0395-E52F-467C-8E3D-C4579291692E}
    assert_eq!(
        guid::CLSID_MMDEVICEENUMERATOR,
        [0x95, 0x03, 0xDE, 0xBC, 0x2F, 0xE5, 0x7C, 0x46, 0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E]
    );
    assert_eq!(guid::IID_IUNKNOWN[8], 0xC0);
    assert_eq!(guid::IID_IMARSHAL[0], 3);
}

#[test]
fn the_store_holds_the_friendly_name_and_answers_empty_for_others() {
    assert_eq!(props::count(), 2);
    assert_eq!(props::key_at(0), Ok(props::PKEY_DEVICE_FRIENDLYNAME));
    assert_eq!(props::key_at(1), Ok(props::PKEY_AUDIOENGINE_DEVICEFORMAT), "D490 item 3");
    assert_eq!(props::key_at(2), Err(hr::E_INVALIDARG));
    assert_eq!(props::lookup(&props::PKEY_AUDIOENGINE_DEVICEFORMAT), Some(props::Prop::DeviceFormat));
    // {f19f064d-082c-4e27-bc73-6882a1bb8e4c}, 0
    assert_eq!(&props::PKEY_AUDIOENGINE_DEVICEFORMAT.to_bytes()[..4], &[0x4D, 0x06, 0x9F, 0xF1]);
    assert_eq!(&props::PKEY_AUDIOENGINE_DEVICEFORMAT.to_bytes()[16..], &[0, 0, 0, 0]);
    assert_eq!(props::key_at(u32::MAX), Err(hr::E_INVALIDARG));
    assert_eq!(props::lookup(&props::PKEY_DEVICE_FRIENDLYNAME), Some(props::Prop::FriendlyName));
    assert_eq!(props::lookup(&props::PKEY_DEVICE_DEVICEDESC), None, "left out (D480 item 7)");
    let mut other_pid = props::PKEY_DEVICE_FRIENDLYNAME;
    other_pid.pid = 15;
    assert_eq!(props::lookup(&other_pid), None);
    assert_eq!(props::lookup(&PropertyKey::default()), None);
    // {a45c254e-df1c-4efd-8020-67d146a850e0}, 14
    assert_eq!(&props::PKEY_DEVICE_FRIENDLYNAME.to_bytes()[..4], &[0x4E, 0x25, 0x5C, 0xA4]);
    assert_eq!(&props::PKEY_DEVICE_FRIENDLYNAME.to_bytes()[16..], &[14, 0, 0, 0]);
    assert_eq!(props::open_mode(props::STGM_READ), Ok(()));
    assert_eq!(props::open_mode(props::STGM_WRITE), Ok(()));
    assert_eq!(props::open_mode(props::STGM_READWRITE), Ok(()));
    for bad in [3, 0xFF, 0x10, u32::MAX] {
        assert_eq!(props::open_mode(bad), Err(hr::E_INVALIDARG), "{bad:#x}");
    }
    assert_eq!(props::SET_VALUE, 0x8007_0005);
    assert_eq!(props::COMMIT, 0);
}

#[test]
fn documented_statuses_map_and_the_rest_are_pending() {
    use status::*;
    let mapped = [
        (STATUS_SUCCESS, hr::S_OK),
        (STATUS_DEVICE_REMOVED, 0x8889_0004),
        (STATUS_INVALID_DEVICE_STATE, 0x8889_0005),
        (STATUS_INVALID_DEVICE_REQUEST, 0x8889_0003),
        (STATUS_NOT_SUPPORTED, 0x8889_0008),
        (STATUS_BUFFER_TOO_SMALL, 0x8889_0006),
        (STATUS_NO_SUCH_DEVICE, 0x8007_0490),
        (STATUS_INVALID_PARAMETER, 0x8007_0057),
        (STATUS_NO_MEMORY, 0x8007_000E),
        (STATUS_INSUFFICIENT_RESOURCES, 0x8007_000E),
    ];
    for (s, h) in mapped {
        assert_eq!(hresult(s), Some(h), "{s:#x}");
    }
    for s in [
        STATUS_INVALID_HANDLE,
        STATUS_INVALID_BUFFER_SIZE,
        STATUS_IO_DEVICE_ERROR,
        STATUS_DEVICE_NOT_CONNECTED,
        STATUS_ACCESS_VIOLATION,
        0xC000_0002,
        1,
    ] {
        assert_eq!(hresult(s), None, "{s:#x} is pending (D482)");
    }
}

fn endpoint_record(guid: &Guid, dir: u32, state: u32, default: u32, name: &str) -> Vec<u8> {
    let mut b = std::vec![0u8; table::ENDPOINT];
    b[..16].copy_from_slice(guid);
    b[16..20].copy_from_slice(&dir.to_le_bytes());
    b[20..24].copy_from_slice(&state.to_le_bytes());
    b[24..28].copy_from_slice(&default.to_le_bytes());
    let n: Vec<u16> = name.encode_utf16().collect();
    b[28..32].copy_from_slice(&(n.len() as u32).to_le_bytes());
    for (i, u) in n.iter().enumerate() {
        b[table::NAME + 2 * i..table::NAME + 2 * i + 2].copy_from_slice(&u.to_le_bytes());
    }
    b
}

#[test]
fn records_parse_at_the_abi_offsets() {
    let mut h = [0u8; 16];
    h[..8].copy_from_slice(&0x0102_0304_0506_0708u64.to_le_bytes());
    h[8..12].copy_from_slice(&3u32.to_le_bytes());
    h[12..16].copy_from_slice(&2u32.to_le_bytes());
    assert_eq!(table::header(&h), Some(table::Header { generation: 0x0102_0304_0506_0708, total: 3, written: 2 }));
    assert_eq!(table::header(&h[..15]), None);

    let e = table::endpoint(&endpoint_record(&G, 1, 1, 1, "minwine test mic")).unwrap();
    assert_eq!(
        e,
        table::Endpoint {
            guid: G,
            flow: Flow::Capture,
            state: device::DEVICE_STATE_NOTPRESENT,
            is_default: true,
            name_len: 16
        }
    );
    let e = table::endpoint(&endpoint_record(&G, 0, 0, 0, "x")).unwrap();
    assert_eq!((e.flow, e.state, e.is_default), (Flow::Render, device::DEVICE_STATE_ACTIVE, false));
    assert_eq!(table::endpoint(&endpoint_record(&G, 2, 0, 0, "x")), None, "a bad direction");
    assert_eq!(table::endpoint(&[0u8; 47]), None, "short");

    let mut n = [0u8; table::NOTIFICATION];
    n[..8].copy_from_slice(&7u64.to_le_bytes());
    n[8..12].copy_from_slice(&0u32.to_le_bytes());
    n[12..16].copy_from_slice(&table::KIND_DEFAULT_CHANGED.to_le_bytes());
    n[16..32].copy_from_slice(&G);
    let note = table::note(&n).unwrap();
    assert_eq!((note.generation, note.flow, note.kind, note.guid), (7, Flow::Render, 3, G));
    assert!(!note.no_endpoint());
    n[16..32].copy_from_slice(&[0; 16]);
    assert!(table::note(&n).unwrap().no_endpoint());
    assert_eq!(note.channels, 0, "only a format record carries channels");
    n[12..16].copy_from_slice(&table::KIND_FORMAT_CHANGED.to_le_bytes());
    n[36..40].copy_from_slice(&6u32.to_le_bytes());
    assert_eq!(table::note(&n).unwrap().channels, 6, "SDL's channels at 36");
    n[8] = 9;
    assert_eq!(table::note(&n), None, "a bad direction");
    assert_eq!(table::note(&n[..47]), None, "short");
}

#[test]
fn the_format_cache_reports_only_changes_of_the_property() {
    let mut f = notify::Formats::default();
    const H: Guid = [7; 16];
    f.know(Flow::Render, &G, 2);
    assert!(!f.update(Flow::Render, &G, 2), "same channels");
    assert!(!f.update(Flow::Render, &G, 3), "3 is no mix layout: still 2 (D484 item 1)");
    assert!(f.update(Flow::Render, &G, 6), "stereo to 5.1");
    assert!(f.update(Flow::Capture, &G, 6), "another flow is another endpoint");
    assert!(f.update(Flow::Render, &H, 2), "an endpoint never seen counts as changed");
    for i in 0..notify::MAX_FORMATS as u8 {
        f.know(Flow::Capture, &[i; 16], 1);
    }
    assert!(f.update(Flow::Render, &G, 6), "forgotten when the cache is full: a change");
}

#[test]
fn registration_never_counts_references_and_finds_by_pointer() {
    let mut s = [0u64; MAX_CLIENTS];
    assert_eq!(notify::register(&mut s, 0), Err(hr::E_POINTER));
    assert_eq!(notify::unregister(&mut s, 0), Err(hr::E_POINTER));
    assert_eq!(notify::unregister(&mut s, 0x1000), Err(hr::E_NOTFOUND));
    assert_eq!(notify::register(&mut s, 0x1000), Ok(0));
    assert_eq!(notify::register(&mut s, 0x2000), Ok(1));
    assert_eq!(notify::register(&mut s, 0x1000), Ok(2), "a second registration takes a second slot");
    assert_eq!(notify::unregister(&mut s, 0x1000), Ok(0));
    assert_eq!(notify::unregister(&mut s, 0x1000), Ok(2));
    assert_eq!(notify::unregister(&mut s, 0x1000), Err(hr::E_NOTFOUND));
    assert_eq!(notify::register(&mut s, 0x3000), Ok(0), "the lowest free slot");
    for i in 0..MAX_CLIENTS as u64 - 2 {
        notify::register(&mut s, 0x10_0000 + i).unwrap();
    }
    assert_eq!(notify::register(&mut s, 0x4000), Err(hr::E_OUTOFMEMORY), "64 at most");
    assert_eq!(notify::unregister(&mut s, 0x2000), Ok(1));
    assert_eq!(notify::register(&mut s, 0x4000), Ok(1));
}

fn note(kind: u32, flow: Flow, guid: Guid) -> table::Note {
    table::Note { generation: 1, flow, kind, guid, channels: 0 }
}

#[test]
fn each_record_gives_d481s_callbacks() {
    let added: Vec<Callback> = notify::callbacks(&note(table::KIND_ADDED, Flow::Render, G), false).iter().collect();
    assert_eq!(added, [Callback::Added, Callback::StateChanged(device::DEVICE_STATE_ACTIVE)]);
    let removed: Vec<Callback> =
        notify::callbacks(&note(table::KIND_REMOVED, Flow::Capture, G), false).iter().collect();
    assert_eq!(removed, [Callback::StateChanged(device::DEVICE_STATE_NOTPRESENT)]);
    let default: Vec<Callback> =
        notify::callbacks(&note(table::KIND_DEFAULT_CHANGED, Flow::Capture, [0; 16]), false).iter().collect();
    assert_eq!(
        default,
        [0, 1, 2].map(|role| Callback::DefaultChanged { flow: device::E_CAPTURE, role }),
        "once per role, console first"
    );
    for kind in [table::KIND_FORMAT_CHANGED, 0, 5, u32::MAX] {
        assert_eq!(notify::callbacks(&note(kind, Flow::Render, G), false).iter().count(), 0, "kind {kind}");
    }
    for kind in [0, 5, u32::MAX] {
        assert_eq!(notify::callbacks(&note(kind, Flow::Render, G), true).iter().count(), 0, "kind {kind}");
    }
    let format: Vec<Callback> =
        notify::callbacks(&note(table::KIND_FORMAT_CHANGED, Flow::Render, G), true).iter().collect();
    assert_eq!(format, [Callback::PropertyChanged], "D490 item 2");
    assert_eq!(Callback::PropertyChanged.slot(), 7);
    assert_eq!(Callback::StateChanged(1).slot(), 3);
    assert_eq!(Callback::Added.slot(), 4);
    assert_eq!(Callback::DefaultChanged { flow: 0, role: 0 }.slot(), 6);
}
