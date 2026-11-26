//! Game controllers as DirectInput devices (D462) and their input path
//! (D463): identity, objects, values, properties, hotplug, sequence
//! numbers, cooperative levels and delivery. Every value here is D462's
//! (Microsoft's documentation or minwine's rule), unobserved on Windows.
use super::*;

const PAD_KEY: u32 = 7;
const JOY_KEY: u32 = 9;
const BG_EX: u32 = DISCL_BACKGROUND | DISCL_EXCLUSIVE;

fn pad(key: u32, slot: u8, vendor: u16, product: u16) -> Controller {
    Controller {
        key,
        kind: Kind::Pad,
        slot: Some(slot),
        name: format!("Pad {key}"),
        vendor,
        product,
        axes: 6,
        buttons: 15,
        hats: 0,
    }
}

fn joystick(key: u32, axes: u32, buttons: u32, hats: u32) -> Controller {
    Controller {
        key,
        kind: Kind::Joystick,
        slot: None,
        name: "Flight Stick".into(),
        vendor: 0x044f,
        product: 0xb10a,
        axes,
        buttons,
        hats,
    }
}

fn add(di: &mut DirectInput, c: Controller, input: CtrlInput) {
    di.controller(CtrlEvent::Added(c, input), &focus(0), 1, &alive);
}

fn at_rest(c: &Controller) -> CtrlInput {
    match c.kind {
        Kind::Pad => pad_input(0, [0; 6]),
        _ => joystick_input(&vec![0; c.axes as usize], 0, &vec![0; c.hats as usize]),
    }
}

/// A process with the pad of slot 0 (Microsoft's 360 ids) and a
/// three-axis, 12-button, one-hat joystick.
fn two() -> (VecMemory, DirectInput) {
    let (m, mut di) = (mem(), DirectInput::default());
    let p = pad(PAD_KEY, 0, 0x045e, 0x028e);
    add(&mut di, p.clone(), at_rest(&p));
    let j = joystick(JOY_KEY, 3, 12, 1);
    add(&mut di, j.clone(), at_rest(&j));
    (m, di)
}

/// The listed devices: (instance GUID, product GUID, dwDevType, name,
/// usage page, usage).
fn listed(
    di: &DirectInput,
    m: &VecMemory,
    ty: u32,
    flags: u32,
    legacy: bool,
) -> Vec<(Guid, Guid, u32, String, u16, u16)> {
    let n = di.enumerate(m, ty, flags, legacy, true, OUT, 0, 16).unwrap() >> 32;
    (0..n)
        .map(|i| {
            let b = m.read_vec(OUT + i * 1100, 1100).unwrap();
            let name: Vec<u16> =
                b[40..560].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
            (
                b[4..20].try_into().unwrap(),
                b[20..36].try_into().unwrap(),
                u32::from_le_bytes(b[36..40].try_into().unwrap()),
                String::from_utf16(&name).unwrap(),
                u16::from_le_bytes([b[1096], b[1097]]),
                u16::from_le_bytes([b[1098], b[1099]]),
            )
        })
        .collect()
}

/// A device on `g`, the joystick format, BUFFERSIZE 16, `coop` on window
/// A, acquired with A foreground.
fn device(di: &mut DirectInput, m: &VecMemory, g: &Guid, coop: u32) -> u64 {
    let id = create(di, m, g, false);
    assert_eq!(set_format(di, m, id, DIDF_ABSAXIS, 80, &joystick_format()), S_OK);
    assert_eq!(lo(di.set_coop(id, CoopWindow::Valid(A), coop)), S_OK);
    assert_eq!(set_dword(di, m, id, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 16), S_OK);
    assert_eq!(di.acquire(id, &focus(A)).unwrap().0, S_OK);
    id
}

fn pad_guid() -> Guid {
    instance_guid(0x045e, 0x028e, 0)
}

fn joy_guid() -> Guid {
    instance_guid(0x044f, 0xb10a, 0)
}

fn send(di: &mut DirectInput, key: u32, input: CtrlInput, f: &Focus, time: u32) {
    di.controller(CtrlEvent::State(key, input), f, time, &alive);
}

fn u32s(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

// ------------------------------------------------------------ identity

#[test]
fn game_controllers_follow_the_mouse_and_keyboard_with_d462s_identity() {
    let (m, di) = two();
    let all = listed(&di, &m, 0, 0, false);
    assert_eq!(all.len(), 4);
    assert_eq!((all[0].0, all[1].0), (GUID_SYS_MOUSE, GUID_SYS_KEYBOARD));
    let pad_product = guid(0x028e_045e, 0, 0, [0, 0, b'P', b'I', b'D', b'V', b'I', b'D']);
    let pad_instance = guid(0x028e_045e, 0, 0, [0, 0, b'M', b'I', b'N', b'W', b'N', b'E']);
    assert_eq!(all[2], (pad_instance, pad_product, 0x1_0215, "Pad 7".into(), 1, 5));
    assert_eq!(all[3], (joy_guid(), product_guid(0x044f, 0xb10a), 0x1_0214, "Flight Stick".into(), 1, 4));
    // The system devices keep no usages.
    assert_eq!((all[0].4, all[0].5), (0, 0));
    // Legacy objects: a pad is a gamepad-subtype joystick.
    let legacy = listed(&di, &m, 0, 0, true);
    assert_eq!((legacy[2].2, legacy[3].2), (0x1_0804, 0x1_0204));
    // Filters: the game-controller class, the types, the legacy joystick
    // type and HID bit; force feedback leaves them out.
    let count = |ty, flags, legacy| listed(&di, &m, ty, flags, legacy).len();
    assert_eq!(count(4, 0, false), 2, "DI8DEVCLASS_GAMECTRL");
    assert_eq!(count(4, DIEDFL_ATTACHEDONLY, false), 2);
    assert_eq!(listed(&di, &m, 0x15, 0, false)[0].0, pad_instance, "DI8DEVTYPE_GAMEPAD");
    assert_eq!(listed(&di, &m, 0x14, 0, false)[0].0, joy_guid(), "DI8DEVTYPE_JOYSTICK");
    assert_eq!(count(0x16, 0, false), 0);
    assert_eq!(count(1, 0, false), 0, "DI8DEVCLASS_DEVICE");
    assert_eq!(count(2, 0, false), 1);
    assert_eq!(count(4, DIEDFL_FORCEFEEDBACK, false), 0, "no force feedback (D459 item 4)");
    assert_eq!(count(0, DIEDFL_INCLUDEALIASES, false), 8, "no alias of a controller");
    assert_eq!(count(4, 0, true), 2, "DIDEVTYPE_JOYSTICK");
    assert_eq!(count(DIDEVTYPE_HID, 0, true), 2, "only the HID devices");
    assert_eq!(count(4 | DIDEVTYPE_HID, 0, true), 2);
    assert_eq!(count(3 | DIDEVTYPE_HID, 0, true), 0);
    assert_eq!(count(0, 0, true), 4);
}

#[test]
fn pads_list_in_slot_order_and_joysticks_in_connection_order() {
    let (m, mut di) = (mem(), DirectInput::default());
    for c in [
        joystick(20, 2, 2, 0),
        pad(11, 1, 0x054c, 0x0ce6),
        Controller { name: "Second Stick".into(), product: 0xb10b, ..joystick(21, 2, 2, 0) },
        pad(10, 0, 0x28de, 0x1102),
    ] {
        let i = at_rest(&c);
        add(&mut di, c, i);
    }
    let names: Vec<String> = listed(&di, &m, 4, 0, false).into_iter().map(|l| l.3).collect();
    assert_eq!(names, ["Pad 10", "Pad 11", "Flight Stick", "Second Stick"]);
}

#[test]
fn instance_guids_take_the_lowest_free_ordinal_and_come_back_with_their_device() {
    let (m, mut di) = (mem(), DirectInput::default());
    let (a, b) = (pad(1, 0, 0x054c, 0x0ce6), pad(2, 1, 0x054c, 0x0ce6));
    add(&mut di, a.clone(), at_rest(&a));
    add(&mut di, b.clone(), at_rest(&b));
    let g = |o| instance_guid(0x054c, 0x0ce6, o);
    let got: Vec<Guid> = listed(&di, &m, 4, 0, false).into_iter().map(|l| l.0).collect();
    assert_eq!(got, [g(0), g(1)]);
    let status = |di: &DirectInput, guid: &Guid| {
        m.write(GUID_AT, guid).unwrap();
        lo(di.status(&m, GUID_AT))
    };
    assert_eq!(status(&di, &g(0)), S_OK);
    // The first goes: the second keeps its GUID; the first is known and
    // gone (DI_NOTATTACHED); a GUID never seen is not registered.
    di.controller(CtrlEvent::Removed(1), &focus(0), 2, &alive);
    let got: Vec<Guid> = listed(&di, &m, 4, 0, false).into_iter().map(|l| l.0).collect();
    assert_eq!(got, [g(1)]);
    assert_eq!(status(&di, &g(0)), S_FALSE);
    assert_eq!(status(&di, &g(2)), DEVICENOTREG);
    // CreateDevice serves connected controllers only.
    m.write(GUID_AT, &g(0)).unwrap();
    assert_eq!(lo(di.create(&m, GUID_AT, false, 0)), DEVICENOTREG);
    // It comes back under a new SDL id: the same GUID.
    let a2 = pad(3, 0, 0x054c, 0x0ce6);
    add(&mut di, a2.clone(), at_rest(&a2));
    assert_eq!(status(&di, &g(0)), S_OK);
    let got: Vec<Guid> = listed(&di, &m, 4, 0, false).into_iter().map(|l| l.0).collect();
    assert_eq!(got, [g(0), g(1)]);
}

#[test]
fn guid_and_path_ids_names_and_find_device() {
    let (m, mut di) = two();
    let p = create(&mut di, &m, &pad_guid(), false);
    let j = create(&mut di, &m, &joy_guid(), false);
    let pad_path = "\\\\?\\hid#vid_045e&pid_028e&ig_00#minwine&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    let joy_path = "\\\\?\\hid#vid_044f&pid_b10a#minwine&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    for (id, want) in [(p, pad_path), (j, joy_path)] {
        let (code, b) = get(&di, &m, id, DIPROP_GUIDANDPATH, 0, DIPH_DEVICE);
        assert_eq!(code, S_OK);
        assert_eq!(&b[..16], GUID_DEVCLASS_HIDCLASS);
        let path: Vec<u16> =
            b[16..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
        assert_eq!(String::from_utf16(&path).unwrap(), want);
    }
    assert_eq!(get_dword(&di, &m, p, DIPROP_VIDPID, 0, DIPH_DEVICE), (S_OK, 0x028e_045e));
    assert_eq!(get_dword(&di, &m, p, DIPROP_JOYSTICKID, 0, DIPH_DEVICE), (S_OK, 0));
    assert_eq!(get_dword(&di, &m, j, DIPROP_JOYSTICKID, 0, DIPH_DEVICE), (S_OK, 1));
    for prop in [DIPROP_PRODUCTNAME, DIPROP_INSTANCENAME] {
        let (code, b) = get(&di, &m, j, prop, 0, DIPH_DEVICE);
        assert_eq!((code, &b[..8]), (S_OK, &[b'F', 0, b'l', 0, b'i', 0, b'g', 0][..]));
    }
    assert_eq!(get(&di, &m, j, DIPROP_TYPENAME, 0, DIPH_DEVICE).0, UNSUPPORTED);
    // Read-only, as on the keyboard.
    header(&m, 552, 0, DIPH_DEVICE);
    assert_eq!(lo(di.set_prop(&m, p, u64::from(DIPROP_GUIDANDPATH), HEADER_AT)), ACCESSDENIED);
    // FindDevice: the HID class or interface GUID and the path, any case.
    let find = |di: &DirectInput, class: &Guid, path: &str| {
        m.write(GUID_AT, class).unwrap();
        let mut units: Vec<u8> = path.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        units.extend_from_slice(&[0, 0]);
        m.write(OUT + 0x1000, &units).unwrap();
        m.write(OUT, &[0xCC; 16]).unwrap();
        let code = lo(di.find(&m, GUID_AT, OUT + 0x1000, OUT));
        (code, m.read_vec(OUT, 16).unwrap())
    };
    assert_eq!(find(&di, &GUID_DEVCLASS_HIDCLASS, pad_path), (S_OK, pad_guid().to_vec()));
    assert_eq!(find(&di, &GUID_DEVINTERFACE_HID, &joy_path.to_uppercase()), (S_OK, joy_guid().to_vec()));
    assert_eq!(find(&di, &GUID_SYS_MOUSE, pad_path), (DEVICENOTREG, vec![0xCC; 16]));
    assert_eq!(find(&di, &GUID_DEVCLASS_HIDCLASS, "\\\\?\\hid#vid_0000"), (DEVICENOTREG, vec![0xCC; 16]));
    assert_eq!(di.find(&m, GUID_AT, BAD, OUT), Err(Error::Fault));
}

// ------------------------------------------------------------ objects

#[test]
fn a_pad_has_five_axes_a_pov_and_ten_buttons_in_dijoystate2s_layout() {
    let (m, mut di) = two();
    let p = create(&mut di, &m, &pad_guid(), false);
    assert_eq!(hi(di.objects(&m, p, 0, true, OUT, 0, 64)), 16);
    let obj = |i: u64| {
        let b = m.read_vec(OUT + i * 576, 576).unwrap();
        let name: Vec<u16> =
            b[32..552].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
        let guid: Guid = b[4..20].try_into().unwrap();
        let usage = (u16::from_le_bytes([b[564], b[565]]), u16::from_le_bytes([b[566], b[567]]));
        (guid, u32s(&b, 20), u32s(&b, 24), u32s(&b, 28), String::from_utf16(&name).unwrap(), usage)
    };
    assert_eq!(obj(0), (GUID_X_AXIS, 0, 0x002, DIDOI_ASPECTPOSITION, "X Axis".into(), (1, 0x30)));
    assert_eq!(obj(1), (GUID_Y_AXIS, 4, 0x102, DIDOI_ASPECTPOSITION, "Y Axis".into(), (1, 0x31)));
    assert_eq!(obj(2), (GUID_Z_AXIS, 8, 0x202, DIDOI_ASPECTPOSITION, "Z Axis".into(), (1, 0x32)));
    assert_eq!(obj(3), (GUID_RX_AXIS, 12, 0x302, DIDOI_ASPECTPOSITION, "X Rotation".into(), (1, 0x33)));
    assert_eq!(obj(4), (GUID_RY_AXIS, 16, 0x402, DIDOI_ASPECTPOSITION, "Y Rotation".into(), (1, 0x34)));
    assert_eq!(obj(5), (GUID_POV, 32, 0x010, 0, "Hat Switch".into(), (1, 0x39)));
    assert_eq!(obj(6), (GUID_BUTTON, 48, 0x004, 0, "Button 0".into(), (9, 1)));
    assert_eq!(obj(15), (GUID_BUTTON, 57, 0x904, 0, "Button 9".into(), (9, 10)));
    // The filters by kind.
    assert_eq!(hi(di.objects(&m, p, DIDFT_AXIS, true, OUT, 0, 0)), 5);
    assert_eq!(hi(di.objects(&m, p, DIDFT_POV, true, OUT, 0, 0)), 1);
    assert_eq!(hi(di.objects(&m, p, DIDFT_BUTTON, true, OUT, 0, 0)), 10);
    // GetCapabilities: attached only, the counts.
    m.write(OUT, &[0xCC; 48]).unwrap();
    assert_eq!(lo(di.caps(&m, p, CAPS, OUT)), S_OK);
    let b = m.read_vec(OUT, 48).unwrap();
    let words: Vec<u32> = (0..11).map(|i| u32s(&b, 4 * i)).collect();
    assert_eq!(words, [44, DIDC_ATTACHED, 0x1_0215, 5, 10, 1, 0, 0, 0, 0, 0]);
    // DIPH_BYUSAGE finds the hat and a button (DIMAKEUSAGEDWORD).
    m.write(OUT, &[0; 576]).unwrap();
    assert_eq!(lo(di.object_info(&m, p, 0x39 | 1 << 16, DIPH_BYUSAGE, true, 576, OUT)), S_OK);
    assert_eq!(u32s(&m.read_vec(OUT, 32).unwrap(), 20), 32);
    assert_eq!(lo(di.object_info(&m, p, 3 | 9 << 16, DIPH_BYUSAGE, true, 576, OUT)), S_OK);
    assert_eq!(u32s(&m.read_vec(OUT, 32).unwrap(), 20), 50, "button 2");
    assert_eq!(lo(di.object_info(&m, p, 0x35 | 1 << 16, DIPH_BYUSAGE, true, 576, OUT)), OBJECTNOTFOUND);
    // The keyboard still refuses usages.
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(lo(di.object_info(&m, k, 0x39 | 1 << 16, DIPH_BYUSAGE, true, 576, OUT)), UNSUPPORTED);
}

#[test]
fn a_joystick_presents_eight_axes_four_hats_and_128_buttons_and_says_so_once() {
    let (m, mut di) = (mem(), DirectInput::default());
    let small = joystick(1, 3, 12, 1);
    add(&mut di, small.clone(), at_rest(&small));
    assert!(!di.take_truncated());
    let big = Controller { vendor: 0x1234, ..joystick(2, 9, 130, 5) };
    add(&mut di, big.clone(), at_rest(&big));
    assert!(di.take_truncated(), "the restriction line's note");
    assert!(!di.take_truncated(), "once");
    let id = create(&mut di, &m, &instance_guid(0x1234, 0xb10a, 0), false);
    assert_eq!(hi(di.objects(&m, id, DIDFT_AXIS, true, OUT, 0, 16)), 8);
    let b = m.read_vec(OUT + 7 * 576, 576).unwrap();
    assert_eq!((&b[4..20], u32s(&b, 20), u32s(&b, 24)), (&GUID_SLIDER[..], 28, 0x702));
    assert_eq!(hi(di.objects(&m, id, DIDFT_POV, true, OUT, 0, 16)), 4);
    assert_eq!(hi(di.objects(&m, id, DIDFT_BUTTON, true, OUT, 0, 0)), 128);
    m.write(OUT, &[0; 44]).unwrap();
    assert_eq!(lo(di.caps(&m, id, CAPS, OUT)), S_OK);
    let b = m.read_vec(OUT, 24).unwrap();
    assert_eq!((u32s(&b, 12), u32s(&b, 16), u32s(&b, 20)), (8, 128, 4));
}

// ------------------------------------------------------------ values

#[test]
fn hats_and_the_d_pad_read_hundredths_of_a_degree() {
    let want =
        [(0, u32::MAX), (1, 0), (3, 4500), (2, 9000), (6, 13500), (4, 18000), (12, 22500), (8, 27000), (9, 31500)];
    for (bits, angle) in want {
        assert_eq!(hat_angle(bits), angle, "hat {bits:#x}");
    }
    assert_eq!(hat_angle(5), u32::MAX, "up and down cancel");
    // D-pad up and right (SDL buttons 11 and 14).
    assert_eq!(pad_input(1 << 11 | 1 << 14, [0; 6]).povs, [4500]);
    assert_eq!(pad_input(1 << 12, [0; 6]).povs, [18000]);
}

#[test]
fn a_pads_state_maps_triggers_onto_z_and_its_buttons_in_xinput_order() {
    // Left trigger full: Z toward the maximum; right full: the minimum;
    // both cancel.
    assert_eq!(pad_input(0, [0, 0, 0, 0, 32767, 0]).axes[2], 32767);
    assert_eq!(pad_input(0, [0, 0, 0, 0, 0, 32767]).axes[2], -32767);
    assert_eq!(pad_input(0, [0, 0, 0, 0, 32767, 32767]).axes[2], 0);
    // X, Y left stick (Y as SDL reports it), Rx, Ry right stick.
    assert_eq!(pad_input(0, [1, -2, 3, 4, 0, 0]).axes, [1, -2, 0, 3, 4]);
    // SDL's south, east, west, north, back, guide, start, sticks,
    // shoulders: A, B, X, Y, Back -> 6, no Guide, Start -> 7, LS -> 8,
    // RS -> 9, LB -> 4, RB -> 5.
    let b = |sdl: u32| pad_input(1 << sdl, [0; 6]).buttons;
    let got: Vec<u128> = (0..11).map(b).collect();
    assert_eq!(got, [1, 2, 4, 8, 1 << 6, 0, 1 << 7, 1 << 8, 1 << 9, 1 << 4, 1 << 5]);
}

#[test]
fn axes_follow_range_dead_zone_and_saturation() {
    let p = ObjectProps::default();
    assert_eq!((scale(-32768, &p), scale(0, &p), scale(32767, &p)), (0, 32768, 65535));
    assert_eq!(scale(16384, &p), 49152);
    let r = ObjectProps { range: (-1000, 1000), ..p };
    assert_eq!((scale(-32768, &r), scale(0, &r), scale(32767, &r)), (-1000, 0, 1000));
    let dz = ObjectProps { dead_zone: 2000, ..p };
    assert_eq!(scale(6000, &dz), 32768, "inside the dead zone: the centre");
    assert_eq!(scale(-6000, &dz), 32768);
    assert_eq!(scale(16384, &dz), 45056, "linear between dead zone and saturation");
    let sat = ObjectProps { saturation: 8000, ..p };
    assert_eq!((scale(26214, &sat), scale(-26215, &sat)), (65535, 0), "beyond saturation: the end");
    let both = ObjectProps { dead_zone: 9000, saturation: 1000, ..p };
    assert_eq!((scale(100, &both), scale(32000, &both)), (32768, 65535));
}

#[test]
fn properties_set_ranges_dead_zones_and_saturation_per_axis_or_device() {
    let (m, mut di) = two();
    let p = create(&mut di, &m, &pad_guid(), false);
    assert_eq!(set_format(&mut di, &m, p, DIDF_ABSAXIS, 80, &joystick_format()), S_OK);
    let range = |di: &DirectInput, obj: u32, how: u32| {
        let (code, b) = get(di, &m, p, DIPROP_RANGE, obj, how);
        (code, long(&b, 0), long(&b, 4))
    };
    let set_range = |di: &mut DirectInput, obj: u32, how: u32, lo_: i32, hi_: i32| {
        let mut b = Vec::new();
        for v in [24, HEADER_SIZE, obj, how] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&lo_.to_le_bytes());
        b.extend_from_slice(&hi_.to_le_bytes());
        m.write(HEADER_AT, &b).unwrap();
        lo(di.set_prop(&m, p, u64::from(DIPROP_RANGE), HEADER_AT))
    };
    assert_eq!(range(&di, 0, DIPH_BYOFFSET), (S_OK, 0, 65535));
    assert_eq!(range(&di, 32, DIPH_BYOFFSET).0, UNSUPPORTED, "a POV has no range");
    assert_eq!(range(&di, 0, DIPH_DEVICE).0, UNSUPPORTED, "the device has none to read");
    // Per axis, by offset and by id; then the device for every axis.
    assert_eq!(set_range(&mut di, 4, DIPH_BYOFFSET, -100, 100), S_OK);
    assert_eq!(range(&di, 0x102, DIPH_BYID), (S_OK, -100, 100));
    assert_eq!(range(&di, 0, DIPH_BYOFFSET), (S_OK, 0, 65535));
    assert_eq!(set_range(&mut di, 0, DIPH_DEVICE, -1000, 1000), S_OK);
    for ofs in [0, 4, 8, 12, 16] {
        assert_eq!(range(&di, ofs, DIPH_BYOFFSET), (S_OK, -1000, 1000));
    }
    assert_eq!(set_range(&mut di, 0, DIPH_DEVICE, 5, 5), E_INVALIDARG);
    assert_eq!(set_range(&mut di, 0, DIPH_BYOFFSET, 6, 5), E_INVALIDARG);
    assert_eq!(range(&di, 0, DIPH_BYOFFSET), (S_OK, -1000, 1000), "a refused set changes nothing");
    assert_eq!(set_range(&mut di, 48, DIPH_BYOFFSET, 0, 1), UNSUPPORTED);
    // Dead zone and saturation: per axis, then the device.
    assert_eq!(set_dword(&mut di, &m, p, DIPROP_DEADZONE, 0, DIPH_BYOFFSET, 2500), S_OK);
    assert_eq!(get_dword(&di, &m, p, DIPROP_DEADZONE, 0, DIPH_BYOFFSET), (S_OK, 2500));
    assert_eq!(get_dword(&di, &m, p, DIPROP_DEADZONE, 4, DIPH_BYOFFSET), (S_OK, 0));
    assert_eq!(set_dword(&mut di, &m, p, DIPROP_SATURATION, 0, DIPH_DEVICE, 9000), S_OK);
    assert_eq!(get_dword(&di, &m, p, DIPROP_SATURATION, 16, DIPH_BYOFFSET), (S_OK, 9000));
    assert_eq!(set_dword(&mut di, &m, p, DIPROP_DEADZONE, 0, DIPH_DEVICE, 10001), E_INVALIDARG);
    assert_eq!(get_dword(&di, &m, p, DIPROP_DEADZONE, 0, DIPH_DEVICE).0, UNSUPPORTED);
    // The fixed answers.
    assert_eq!(get_dword(&di, &m, p, DIPROP_GRANULARITY, 0, DIPH_BYOFFSET), (S_OK, 1));
    assert_eq!(get_dword(&di, &m, p, DIPROP_GRANULARITY, 48, DIPH_BYOFFSET).0, UNSUPPORTED);
    for prop in [DIPROP_LOGICALRANGE, DIPROP_PHYSICALRANGE] {
        let (code, b) = get(&di, &m, p, prop, 0, DIPH_BYOFFSET);
        assert_eq!((code, long(&b, 0), long(&b, 4)), (S_OK, -32768, 32767));
    }
    assert_eq!(get_dword(&di, &m, p, DIPROP_AXISMODE, 0, DIPH_DEVICE), (S_OK, 0));
    assert_eq!(set_dword(&mut di, &m, p, DIPROP_AXISMODE, 0, DIPH_DEVICE, 1), S_FALSE, "DI_PROPNOEFFECT");
    assert_eq!(set_dword(&mut di, &m, p, DIPROP_AXISMODE, 0, DIPH_DEVICE, 0), S_OK);
    assert_eq!(get_dword(&di, &m, p, DIPROP_AXISMODE, 0, DIPH_DEVICE), (S_OK, 0));
    // Force feedback answers as on the keyboard.
    assert_eq!(get_dword(&di, &m, p, DIPROP_FFGAIN, 0, DIPH_DEVICE), (S_OK, 10000));
    assert_eq!(get_dword(&di, &m, p, DIPROP_AUTOCENTER, 0, DIPH_DEVICE).0, UNSUPPORTED);
    assert_eq!(get_dword(&di, &m, p, DIPROP_FFLOAD, 0, DIPH_DEVICE).0, UNSUPPORTED);
    // Locked while acquired.
    assert_eq!(lo(di.set_coop(p, CoopWindow::Null, DISCL_BACKGROUND | DISCL_NONEXCLUSIVE)), S_OK);
    assert_eq!(di.acquire_code(p), Ok(0));
    assert_eq!(set_range(&mut di, 0, DIPH_DEVICE, 0, 10), ACQUIRED);
}

#[test]
fn state_and_records_read_scaled_axes_povs_and_buttons() {
    let (m, mut di) = two();
    let p = device(&mut di, &m, &pad_guid(), BG_EX);
    // At rest: centred axes, a centred POV, POVs it lacks centred too.
    let (code, b) = state(&mut di, &m, p, 80);
    assert_eq!(code, S_OK);
    let axes: Vec<i32> = (0..8).map(|i| long(&b, 4 * i)).collect();
    assert_eq!(axes, [32768, 32768, 32768, 32768, 32768, 0, 0, 0]);
    assert_eq!((u32s(&b, 32), u32s(&b, 36)), (u32::MAX, u32::MAX));
    // Left stick full left and up, the left trigger full, A and the D-pad
    // down: one pump, one sequence number, the pump's time.
    let f = focus(0);
    send(&mut di, PAD_KEY, pad_input(1 | 1 << 12, [-32768, -32768, 0, 0, 32767, 0]), &f, 500);
    let (code, b) = state(&mut di, &m, p, 80);
    assert_eq!(code, S_OK);
    assert_eq!((long(&b, 0), long(&b, 4), long(&b, 8)), (0, 0, 65535));
    assert_eq!((u32s(&b, 32), b[48], b[49]), (18000, 0x80, 0));
    let (code, n, recs) = data(&mut di, &m, p, 16, 0);
    assert_eq!((code, n), (S_OK, 5));
    let got: Vec<(u32, u32)> = recs.iter().map(|r| (r.ofs, r.data)).collect();
    assert_eq!(got, [(0, 0), (4, 0), (8, 65535), (32, 18000), (48, 0x80)]);
    assert!(recs.iter().all(|r| r.sequence == recs[0].sequence && r.time == 500));
    // The same state again, or Guide alone (no object), is no change: no
    // record and no number.
    let before = di.sequence;
    send(&mut di, PAD_KEY, pad_input(1 | 1 << 12, [-32768, -32768, 0, 0, 32767, 0]), &f, 501);
    send(&mut di, PAD_KEY, pad_input(1 | 1 << 12 | 1 << 5, [-32768, -32768, 0, 0, 32767, 0]), &f, 502);
    assert_eq!((data(&mut di, &m, p, 16, 0).1, di.sequence), (0, before));
}

#[test]
fn one_sequence_number_per_pump_of_a_device_shared_with_the_keyboard() {
    let (m, mut di) = two();
    let j = device(&mut di, &m, &joy_guid(), DISCL_FOREGROUND | DISCL_NONEXCLUSIVE);
    let k = keyboard(&mut di, &m, 8);
    let f = focus(A);
    send(&mut di, JOY_KEY, joystick_input(&[100, 0, 0], 0b11, &[1]), &f, 10);
    key(&mut di, KEY_A, true, &f, 11);
    send(&mut di, JOY_KEY, joystick_input(&[100, 0, 0], 0b01, &[1]), &f, 12);
    let (_, _, recs) = data(&mut di, &m, j, 16, 0);
    let seq: Vec<(u32, u32)> = recs.iter().map(|r| (r.ofs, r.sequence)).collect();
    let s = recs[0].sequence;
    assert_eq!(seq, [(0, s), (32, s), (48, s), (49, s), (49, s + 2)]);
    assert_eq!(data(&mut di, &m, k, 8, 0).2[0].sequence, s + 1);
}

// ------------------------------------------------------------ levels, delivery, hotplug

#[test]
fn background_exclusive_is_a_game_controllers_and_its_input_ignores_the_focus() {
    let (m, mut di) = two();
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), BG_EX)), UNSUPPORTED);
    let bg = device(&mut di, &m, &pad_guid(), BG_EX);
    let fg = device(&mut di, &m, &pad_guid(), DISCL_FOREGROUND | DISCL_EXCLUSIVE);
    assert_eq!(lo(di.poll(bg)), S_FALSE, "DI_NOEFFECT");
    // The note of a background device is the keyboard's and mouse's only.
    assert_eq!(lo(di.unacquire(bg)), S_OK);
    assert_eq!(di.acquire(bg, &focus(0)).unwrap(), (S_OK, AcquireNote::default()));
    // B foreground: the foreground device is lost, the background one
    // still gets the pad.
    send(&mut di, PAD_KEY, pad_input(1, [0; 6]), &focus(B), 3);
    assert_eq!(data(&mut di, &m, bg, 16, 0).1, 1);
    assert_eq!(data(&mut di, &m, fg, 16, 0).0, INPUTLOST);
    // Nothing foreground at all: the background device still gets it.
    send(&mut di, PAD_KEY, pad_input(0, [0; 6]), &focus(0), 4);
    assert_eq!(data(&mut di, &m, bg, 16, 0).1, 1);
    // The foreground device back on A: it reads the pad as it is now.
    assert_eq!(di.acquire(fg, &focus(A)).unwrap().0, S_OK);
    send(&mut di, PAD_KEY, pad_input(2, [0; 6]), &focus(A), 5);
    let (_, _, recs) = data(&mut di, &m, fg, 16, 0);
    let got: Vec<(u32, u32)> = recs.iter().map(|r| (r.ofs, r.data)).collect();
    assert_eq!(got[got.len() - 1], (49, 0x80));
}

#[test]
fn notification_is_set_once_per_pump_that_changes_the_device() {
    let (m, mut di) = two();
    let engine = crate::sync::Engine::new();
    let n = Notify { engine: engine.clone(), event: engine.create_event(false, false).unwrap() };
    let signaled = || {
        let s = engine.read_event(&n.event).unwrap().1;
        engine.reset_event(&n.event).unwrap();
        s
    };
    let j = create(&mut di, &m, &joy_guid(), false);
    assert_eq!(set_format(&mut di, &m, j, DIDF_ABSAXIS, 80, &joystick_format()), S_OK);
    assert_eq!(lo(di.notify(j, NotifyArg::Event(n.clone()))), S_OK);
    assert_eq!(di.acquire_code(j), Ok(0));
    assert!(!signaled());
    send(&mut di, JOY_KEY, joystick_input(&[5, 5, 5], 1, &[0]), &focus(0), 1);
    assert!(signaled());
    // The same state again: no change, no signal.
    send(&mut di, JOY_KEY, joystick_input(&[5, 5, 5], 1, &[0]), &focus(0), 2);
    assert!(!signaled());
    // Button 40 changes, which the joystick (12 buttons) lacks: no
    // signal either.
    send(&mut di, JOY_KEY, joystick_input(&[5, 5, 5], 1 | 1 << 40, &[0]), &focus(0), 3);
    assert!(!signaled());
}

#[test]
fn a_gone_controller_is_lost_unplugged_left_out_and_comes_back_with_an_empty_buffer() {
    let (m, mut di) = two();
    let j = device(&mut di, &m, &joy_guid(), BG_EX);
    send(&mut di, JOY_KEY, joystick_input(&[9, 0, 0], 0, &[0]), &focus(0), 1);
    assert_eq!(data(&mut di, &m, j, 16, DIGDD_PEEK).1, 1);
    di.controller(CtrlEvent::Removed(JOY_KEY), &focus(0), 2, &alive);
    assert_eq!(data(&mut di, &m, j, 16, 0).0, INPUTLOST);
    assert_eq!(state(&mut di, &m, j, 80).0, INPUTLOST);
    assert_eq!(lo(di.poll(j)), INPUTLOST);
    assert_eq!(di.acquire_code(j), Ok(u64::from(UNPLUGGED)));
    assert_eq!(data(&mut di, &m, j, 16, 0).0, NOTACQUIRED, "a failed Acquire leaves it unacquired");
    assert_eq!(listed(&di, &m, 4, 0, false).len(), 1, "left out");
    assert_eq!(listed(&di, &m, 4, DIEDFL_ATTACHEDONLY, false).len(), 1);
    m.write(OUT, &[0; 8]).unwrap();
    assert_eq!(lo(di.caps(&m, j, CAPS_DX3, OUT)), S_OK);
    assert_eq!(u32s(&m.read_vec(OUT, 8).unwrap(), 4), 0, "not attached");
    // The identity stays readable.
    assert_eq!(get_dword(&di, &m, j, DIPROP_JOYSTICKID, 0, DIPH_DEVICE), (S_OK, 1));
    // Input of a gone key changes nothing.
    send(&mut di, JOY_KEY, joystick_input(&[1, 1, 1], 1, &[0]), &focus(0), 3);
    // It returns under another SDL id: the old object acquires again,
    // with an empty buffer and the state as it is.
    let back = joystick(42, 3, 12, 1);
    add(&mut di, back, joystick_input(&[-32768, 0, 0], 0, &[0]));
    assert_eq!(di.acquire_code(j), Ok(0));
    assert_eq!(data(&mut di, &m, j, 16, 0).1, 0);
    assert_eq!(long(&state(&mut di, &m, j, 80).1, 0), 0);
    send(&mut di, 42, joystick_input(&[-32768, 0, 0], 1, &[0]), &focus(0), 4);
    assert_eq!(data(&mut di, &m, j, 16, 0).1, 1);
}

#[test]
fn legacy_game_controllers_take_16_byte_records() {
    let (m, mut di) = two();
    let p = create(&mut di, &m, &pad_guid(), true);
    assert_eq!(set_format(&mut di, &m, p, DIDF_ABSAXIS, 80, &joystick_format()), S_OK);
    assert_eq!(set_dword(&mut di, &m, p, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 4), S_OK);
    assert_eq!(di.acquire_code(p), Ok(0));
    send(&mut di, PAD_KEY, pad_input(1, [0; 6]), &focus(0), 1);
    assert_eq!(hi(di.data(&m, p, RECORD_SIZE_DX3, OUT, 4, 0)), 1);
    m.write(OUT, &[0; 44]).unwrap();
    assert_eq!(lo(di.caps(&m, p, CAPS, OUT)), S_OK);
    assert_eq!(u32s(&m.read_vec(OUT, 12).unwrap(), 8), 0x1_0804);
}
