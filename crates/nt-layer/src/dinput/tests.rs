//! `nt_layer::dinput` against native runs r2 and r3 of `m9_dinput_probe`
//! (digest sections cited by number) and D461, D463.
use super::props::*;
use super::*;
use crate::sync::{Engine, SyncBackend};
use guest_mem::VecMemory;
use nt_types::abi::{DiPropDword, DiPropHeader, DiPropPointer, DiPropRange};

const GUID_AT: u64 = 0x1_0000;
const FORMAT_AT: u64 = 0x1_1000;
const OBJS_AT: u64 = 0x1_2000;
const GUIDS_AT: u64 = 0x1_8000;
const HEADER_AT: u64 = 0x1_9000;
const OUT: u64 = 0x2_0000;
/// Past the mapping.
const BAD: u64 = 0x9000_0000;
const A: u64 = 0x1000;
const B: u64 = 0x2000;
const KEY_A: u8 = 0x1E;
const KEY_B: u8 = 0x30;
const KEY_C: u8 = 0x2E;

fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map(0x1_0000, 0x8_0000);
    m
}

fn focus(fg: u64) -> Focus {
    Focus { foreground: fg, keyboard: fg != 0, pointer: fg != 0 }
}

fn alive(h: u64) -> bool {
    h == A || h == B
}

fn lo(v: Answer) -> u32 {
    v.unwrap() as u32
}

fn hi(v: Answer) -> u32 {
    (v.unwrap() >> 32) as u32
}

/// A GUID's 16 bytes, to compare with what a structure holds.
fn gb(g: &Guid) -> Vec<u8> {
    to_bytes(g)
}

/// Write the structure `v` at `at`.
fn put<T: Plain>(m: &VecMemory, at: u64, v: &T) {
    m.write_pod(GuestPtr::new(at), v).unwrap();
}

fn create(di: &mut DirectInput, m: &VecMemory, g: &Guid, legacy: bool) -> u64 {
    put(m, GUID_AT, g);
    let v = di.create(m, GUID_AT, legacy, 0);
    assert_eq!(lo(v), S_OK);
    u64::from(hi(v))
}

/// A format object: GUID (or none), offset, dwType, dwFlags.
type Fo = (Option<Guid>, u32, u32, u32);

/// One change to a DIDATAFORMAT, named.
type FormatChange = (&'static str, fn(&mut DiDataFormat));

fn put_format(m: &VecMemory, flags: u32, size: u32, objs: &[Fo]) {
    let format = DiDataFormat {
        size: dw_size::<DiDataFormat>(),
        obj_size: dw_size::<DiObjectDataFormat>(),
        flags,
        data_size: size,
        num_objs: objs.len() as u32,
        _pad0: [0; 4],
        objects: OBJS_AT,
    };
    put(m, FORMAT_AT, &format);
    let array = GuestPtr::<DiObjectDataFormat>::new(OBJS_AT);
    let guids = GuestPtr::<Guid>::new(GUIDS_AT);
    for (i, &(g, ofs, ty, flags)) in objs.iter().enumerate() {
        let guid = match g {
            Some(g) => {
                put(m, guids.add(i).addr(), &g);
                guids.add(i).addr()
            }
            None => 0,
        };
        put(m, array.add(i).addr(), &DiObjectDataFormat { guid, ofs, ty, flags, _pad0: [0; 4] });
    }
}

fn keyboard_format() -> Vec<Fo> {
    (0..256u32).map(|i| (Some(GUID_KEY), i, DIDFT_OPTIONAL | DIDFT_BUTTON | (i << 8), 0)).collect()
}

fn mouse_format() -> Vec<Fo> {
    let any = DIDFT_ANYINSTANCE;
    vec![
        (Some(GUID_X_AXIS), 0, DIDFT_AXIS | any, 0),
        (Some(GUID_Y_AXIS), 4, DIDFT_AXIS | any, 0),
        (Some(GUID_Z_AXIS), 8, DIDFT_OPTIONAL | DIDFT_AXIS | any, 0),
        (None, 12, DIDFT_BUTTON | any, 0),
        (None, 13, DIDFT_BUTTON | any, 0),
        (None, 14, DIDFT_OPTIONAL | DIDFT_BUTTON | any, 0),
        (None, 15, DIDFT_OPTIONAL | DIDFT_BUTTON | any, 0),
    ]
}

/// c_dfDIJoystick's shape: six axes, two sliders, four POVs, 32 buttons,
/// every object optional, absolute axes, 80 bytes.
fn joystick_format() -> Vec<Fo> {
    let opt = DIDFT_OPTIONAL | DIDFT_ANYINSTANCE;
    let mut v: Vec<Fo> = [GUID_X_AXIS, GUID_Y_AXIS, GUID_Z_AXIS, GUID_RX_AXIS, GUID_RY_AXIS, GUID_RZ_AXIS]
        .iter()
        .enumerate()
        .map(|(i, g)| (Some(*g), 4 * i as u32, opt | DIDFT_AXIS, DIDOI_ASPECTPOSITION))
        .collect();
    v.push((Some(GUID_SLIDER), 24, opt | DIDFT_AXIS, DIDOI_ASPECTPOSITION));
    v.push((Some(GUID_SLIDER), 28, opt | DIDFT_AXIS, DIDOI_ASPECTPOSITION));
    for i in 0..4 {
        v.push((Some(GUID_POV), 32 + 4 * i, opt | DIDFT_POV, 0));
    }
    for i in 0..32 {
        v.push((None, 48 + i, opt | DIDFT_BUTTON, 0));
    }
    v
}

fn set_format(di: &mut DirectInput, m: &VecMemory, id: u64, flags: u32, size: u32, objs: &[Fo]) -> u32 {
    put_format(m, flags, size, objs);
    lo(di.set_format(m, id, FORMAT_AT))
}

/// A DIPROPHEADER of `size` (the property's whole structure).
fn prop_header(size: u32, obj: u32, how: u32) -> DiPropHeader {
    DiPropHeader { size, header_size: dw_size::<DiPropHeader>(), obj, how }
}

fn dword_prop(m: &VecMemory, obj: u32, how: u32, value: u32) {
    put(m, HEADER_AT, &DiPropDword { header: prop_header(dw_size::<DiPropDword>(), obj, how), data: value });
}

fn header(m: &VecMemory, size: u32, obj: u32, how: u32) {
    put(m, HEADER_AT, &prop_header(size, obj, how));
}

fn set_dword(di: &mut DirectInput, m: &VecMemory, id: u64, p: u32, obj: u32, how: u32, v: u32) -> u32 {
    dword_prop(m, obj, how, v);
    lo(di.set_prop(m, id, u64::from(p), HEADER_AT))
}

/// GetProperty with a header of the property's own size: the code and the
/// bytes after the header.
fn get(di: &DirectInput, m: &VecMemory, id: u64, p: u32, obj: u32, how: u32) -> (u32, Vec<u8>) {
    let size = prop_size(p).unwrap_or(20);
    header(m, size, obj, how);
    m.write(OUT, &vec![0xCC; size as usize]).unwrap();
    let code = lo(di.get_prop(m, id, u64::from(p), HEADER_AT, OUT));
    (code, m.read_vec(OUT + 16, size as usize - 16).unwrap())
}

fn get_dword(di: &DirectInput, m: &VecMemory, id: u64, p: u32, obj: u32, how: u32) -> (u32, u32) {
    let (code, b) = get(di, m, id, p, obj, how);
    (code, u32::from_le_bytes(b[..4].try_into().unwrap()))
}

/// A keyboard on A with the standard format, FG+NE, BUFFERSIZE `n`,
/// acquired with A foreground.
fn keyboard(di: &mut DirectInput, m: &VecMemory, n: u32) -> u64 {
    let k = create(di, m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(set_format(di, m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_NONEXCLUSIVE)), S_OK);
    assert_eq!(set_dword(di, m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, n), S_OK);
    assert_eq!(di.acquire(k, &focus(A)).unwrap().0, S_OK);
    k
}

fn mouse(di: &mut DirectInput, m: &VecMemory, n: u32, coop: u32) -> u64 {
    let id = create(di, m, &GUID_SYS_MOUSE, false);
    assert_eq!(set_format(di, m, id, DIDF_RELAXIS, 16, &mouse_format()), S_OK);
    assert_eq!(lo(di.set_coop(id, CoopWindow::Valid(A), coop)), S_OK);
    assert_eq!(set_dword(di, m, id, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, n), S_OK);
    assert_eq!(di.acquire(id, &focus(A)).unwrap().0, S_OK);
    id
}

fn key(di: &mut DirectInput, dik: u8, down: bool, f: &Focus, time: u32) {
    di.feed(Input::Key { dik, down }, f, time, &alive);
}

fn tap(di: &mut DirectInput, dik: u8, f: &Focus) {
    key(di, dik, true, f, 7);
    key(di, dik, false, f, 8);
}

/// GetDeviceData into OUT: the code, the count, and the records.
fn data(di: &mut DirectInput, m: &VecMemory, id: u64, count: u32, flags: u32) -> (u32, u32, Vec<Record>) {
    let v = di.data(m, id, dw_size::<DiDeviceObjectData>(), OUT, count, flags).unwrap();
    let (code, n) = (v as u32, (v >> 32) as u32);
    let recs = if code == S_OK || code == S_FALSE {
        let b = m.read_vec(OUT, 24 * n as usize).unwrap();
        b.as_chunks::<24>()
            .0
            .iter()
            .map(|r| Record {
                ofs: u32::from_le_bytes(r[0..4].try_into().unwrap()),
                data: u32::from_le_bytes(r[4..8].try_into().unwrap()),
                time: u32::from_le_bytes(r[8..12].try_into().unwrap()),
                sequence: u32::from_le_bytes(r[12..16].try_into().unwrap()),
                app_data: u64::from_le_bytes(r[16..24].try_into().unwrap()),
            })
            .collect()
    } else {
        Vec::new()
    };
    (code, n, recs)
}

fn state(di: &mut DirectInput, m: &VecMemory, id: u64, size: u32) -> (u32, Vec<u8>) {
    m.write(OUT, &vec![0xCC; size as usize + 8]).unwrap();
    let code = lo(di.state(m, id, size, OUT));
    (code, m.read_vec(OUT, size as usize + 8).unwrap())
}

fn long(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

// ------------------------------------------------------------ identity

#[test]
fn ids_pack_a_slot_and_a_generation_and_stale_ids_are_refused() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_ne!(k, 0);
    assert_eq!(di.live(), 1);
    assert_eq!(lo(di.close(k)), S_OK);
    assert_eq!(di.live(), 0);
    // The same slot again, another generation: the old id is stale.
    let k2 = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(k2 & 0xFFFF, k & 0xFFFF);
    assert_ne!(k2, k);
    for bad in [k, 0, u64::MAX, 0x1_0000, 1 << 32 | k2, k2 + 1] {
        assert_eq!(di.caps(&m, bad, dw_size::<DiDevCaps>(), OUT), Err(Error::BadId), "{bad:#x}");
        assert_eq!(di.close(bad), Err(Error::BadId));
        assert_eq!(di.acquire(bad, &focus(A)), Err(Error::BadId));
        assert_eq!(di.data(&m, bad, 24, OUT, 1, 0), Err(Error::BadId));
    }
    // The bound on live devices.
    for _ in 1..MAX_DEVICES {
        create(&mut di, &m, &GUID_SYS_MOUSE, false);
    }
    put(&m, GUID_AT, &GUID_SYS_MOUSE);
    assert_eq!(lo(di.create(&m, GUID_AT, false, 0)), E_OUTOFMEMORY);
}

#[test]
fn create_device_serves_the_two_devices_and_their_aliases() {
    let (m, mut di) = (mem(), DirectInput::default());
    // Digest 5 `CreateDevice`.
    for g in [GUID_JOYSTICK, GUID_NULL, guid(0x6D77_0000, 0x1234, 0x4D77, [0x80, 1, 2, 3, 4, 5, 6, 7])] {
        put(&m, GUID_AT, &g);
        assert_eq!(di.create(&m, GUID_AT, false, 0), Ok(u64::from(DEVICENOTREG)));
    }
    assert_eq!(di.create(&m, 0, false, 0), Ok(u64::from(E_POINTER)));
    assert_eq!(di.create(&m, BAD, false, 0), Err(Error::Fault));
    for (g, inst, prod, ty) in [
        (GUID_SYS_KEYBOARD, GUID_SYS_KEYBOARD, GUID_SYS_KEYBOARD, 0x413),
        (GUID_SYS_MOUSE, GUID_SYS_MOUSE, GUID_SYS_MOUSE, 0x112),
        (GUID_SYS_KEYBOARD_EM, GUID_SYS_KEYBOARD_EM, GUID_SYS_KEYBOARD, 0x413),
        (GUID_SYS_KEYBOARD_EM2, GUID_SYS_KEYBOARD_EM2, GUID_SYS_KEYBOARD, 0x413),
        (GUID_SYS_MOUSE_EM, GUID_SYS_MOUSE_EM, GUID_SYS_MOUSE, 0x112),
        (GUID_SYS_MOUSE_EM2, GUID_SYS_MOUSE_EM2, GUID_SYS_MOUSE, 0x112),
    ] {
        let id = create(&mut di, &m, &g, false);
        assert_eq!(lo(di.info(&m, id, true, dw_size::<DiDeviceInstanceW>(), OUT)), S_OK);
        let b = m.read_vec(OUT, 40).unwrap();
        assert_eq!(
            (&b[4..20], &b[20..36], u32::from_le_bytes(b[36..40].try_into().unwrap())),
            (&gb(&inst)[..], &gb(&prod)[..], ty)
        );
    }
    // Initialize with another device: it becomes that one, unset; with an
    // unknown GUID it stays.
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    put(&m, GUID_AT, &GUID_JOYSTICK);
    assert_eq!(di.create(&m, GUID_AT, false, k), Ok(u64::from(DEVICENOTREG)));
    put(&m, GUID_AT, &GUID_SYS_KEYBOARD);
    assert_eq!(hi(di.create(&m, GUID_AT, false, k)), k as u32);
    assert_eq!(lo(di.acquire_code(k)), S_OK, "the same device keeps its format");
    assert_eq!(lo(di.unacquire(k)), S_OK);
    put(&m, GUID_AT, &GUID_SYS_MOUSE);
    assert_eq!(di.create(&m, GUID_AT, false, k), Ok(u64::from(S_OK) | k << 32));
    assert_eq!(lo(di.acquire_code(k)), E_INVALIDARG, "no format any more");
    assert_eq!(di.create(&m, GUID_AT, false, 0x7777), Err(Error::BadId));
}

impl DirectInput {
    fn acquire_code(&mut self, id: u64) -> Answer {
        self.acquire(id, &focus(A)).map(|(c, _)| u64::from(c))
    }
}

#[test]
fn enum_devices_counts_follow_digest_4() {
    let (m, di) = (mem(), DirectInput::default());
    let count = |ty: u32, flags: u32, legacy: bool| -> u32 {
        let v = di.enumerate(&m, ty, flags, legacy, true, OUT, 0, 16).unwrap();
        if v as u32 != S_OK { u32::MAX } else { (v >> 32) as u32 }
    };
    const INV: u32 = u32::MAX;
    let flags = [
        0,
        DIEDFL_ATTACHEDONLY,
        DIEDFL_FORCEFEEDBACK,
        DIEDFL_INCLUDEALIASES,
        DIEDFL_INCLUDEPHANTOMS,
        DIEDFL_INCLUDEHIDDEN,
        0x7_0101,
        0x2,
        0x8000_0000,
    ];
    let rows: [(u32, [u32; 9]); 9] = [
        (0, [2, 2, 0, 6, 2, 2, 0, INV, INV]),
        (1, [0, 0, 0, 0, 0, 0, 0, INV, INV]),
        (2, [1, 1, 0, 3, 1, 1, 0, INV, INV]),
        (3, [1, 1, 0, 3, 1, 1, 0, INV, INV]),
        (4, [0, 0, 0, 0, 0, 0, 0, INV, INV]),
        (0x12, [1, 1, 0, 3, 1, 1, 0, INV, INV]),
        (0x13, [1, 1, 0, 3, 1, 1, 0, INV, INV]),
        (0x15, [0, 0, 0, 0, 0, 0, 0, INV, INV]),
        (0xFF, [INV; 9]),
    ];
    for (ty, want) in rows {
        for (f, w) in flags.iter().zip(want) {
            assert_eq!(count(ty, *f, false), w, "type {ty:#x} flags {f:#x}");
        }
    }
    assert_eq!(count(0x14, 0, false), 0);
    // Legacy (`enum7-*`, `enum3-*`).
    for (ty, w) in [(0, 2), (1, 0), (2, 1), (3, 1), (4, 0), (DIDEVTYPE_HID, 0), (0x12, INV), (0xFF, INV)] {
        assert_eq!(count(ty, 0, true), w, "legacy type {ty:#x}");
    }
    assert_eq!(count(0, DIEDFL_ATTACHEDONLY, true), 2);
    assert_eq!(count(0, 2, true), INV);
    // Order, sizes and fields: the mouse first, its aliases after it.
    m.write(OUT, &[0xCC; 6 * 1100 + 4]).unwrap();
    assert_eq!(di.enumerate(&m, 0, DIEDFL_INCLUDEALIASES, false, true, OUT, 0, 16), Ok(6 << 32));
    let at = |i: u64, o: u64, n: usize| m.read_vec(OUT + i * 1100 + o, n).unwrap();
    let order = [
        GUID_SYS_MOUSE,
        GUID_SYS_MOUSE_EM,
        GUID_SYS_MOUSE_EM2,
        GUID_SYS_KEYBOARD,
        GUID_SYS_KEYBOARD_EM,
        GUID_SYS_KEYBOARD_EM2,
    ];
    for (i, g) in order.iter().enumerate() {
        assert_eq!(at(i as u64, 0, 4), 1100u32.to_le_bytes());
        assert_eq!(at(i as u64, 4, 16), gb(g));
    }
    assert_eq!(at(1, 20, 16), gb(&GUID_SYS_MOUSE), "an alias's product is the base device");
    assert_eq!(at(3, 36, 4), 0x413u32.to_le_bytes());
    assert_eq!(at(0, 40, 12), [b'M', 0, b'o', 0, b'u', 0, b's', 0, b'e', 0, 0, 0]);
    assert_eq!(at(6, 0, 4), [0xCC; 4], "nothing past the list");
    // Pages, the A form and the legacy types.
    m.write(OUT, &[0xCC; 584]).unwrap();
    assert_eq!(di.enumerate(&m, 0, 0, true, false, OUT, 1, 1), Ok(2 << 32));
    let b = m.read_vec(OUT, 580 + 4).unwrap();
    assert_eq!(
        (&b[0..4], &b[4..20], &b[36..40], &b[40..49]),
        (&580u32.to_le_bytes()[..], &gb(&GUID_SYS_KEYBOARD)[..], &0x403u32.to_le_bytes()[..], &b"Keyboard\0"[..])
    );
    assert_eq!(&b[580..], [0xCC; 4]);
    assert_eq!(di.enumerate(&m, 0, 0, false, true, BAD, 0, 16), Err(Error::Fault));
    assert_eq!(di.enumerate(&m, 0, 0, false, true, BAD, 2, 16), Ok(2 << 32), "nothing to write");
}

#[test]
fn device_status_and_find_device_follow_digest_4() {
    let (m, di) = (mem(), DirectInput::default());
    for (g, want) in [
        (GUID_SYS_KEYBOARD, S_OK),
        (GUID_SYS_MOUSE, S_OK),
        (GUID_SYS_KEYBOARD_EM, S_FALSE),
        (GUID_SYS_MOUSE_EM2, S_FALSE),
        (GUID_JOYSTICK, DEVICENOTREG),
        (GUID_NULL, DEVICENOTREG),
    ] {
        put(&m, GUID_AT, &g);
        assert_eq!(lo(di.status(&m, GUID_AT)), want);
    }
    assert_eq!(lo(di.status(&m, 0)), E_POINTER);
    assert_eq!(di.status(&m, BAD), Err(Error::Fault));
    assert_eq!(lo(di.find(&m, 0, 0, 0)), E_POINTER);
    assert_eq!(lo(di.find(&m, GUID_AT, 0, OUT)), E_INVALIDARG);
    assert_eq!(lo(di.find(&m, GUID_AT, OUT + 64, OUT)), DEVICENOTREG);
    assert_eq!(lo(di.find(&m, GUID_AT, OUT + 64, 0)), E_POINTER);
}

// ------------------------------------------------------------ capabilities and objects

#[test]
fn capabilities_and_device_info_take_their_sizes_only() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    let mo = create(&mut di, &m, &GUID_SYS_MOUSE, false);
    let words = |n: usize| -> Vec<u32> {
        m.read_vec(OUT, 4 * n).unwrap().as_chunks::<4>().0.iter().map(|&c| u32::from_le_bytes(c)).collect()
    };
    for size in [0, 45, 20, 48] {
        m.write(OUT, &[0xCC; 48]).unwrap();
        assert_eq!(lo(di.caps(&m, k, size, OUT)), E_INVALIDARG);
        assert_eq!(m.read_vec(OUT, 48).unwrap(), vec![0xCC; 48]);
    }
    m.write(OUT, &[0xCC; 48]).unwrap();
    assert_eq!(lo(di.caps(&m, k, 24, OUT)), S_OK);
    assert_eq!(words(7), [24, 5, 0x413, 0, 128, 0, 0xCCCC_CCCC]);
    assert_eq!(lo(di.caps(&m, mo, 44, OUT)), S_OK);
    assert_eq!(words(12), [44, 5, 0x112, 3, 5, 0, 0, 0, 0, 0, 0, 0xCCCC_CCCC]);
    assert_eq!(di.caps(&m, mo, 44, BAD), Err(Error::Fault));
    // A DirectX 3 keyboard (`dx3-caps-*`).
    let k3 = create(&mut di, &m, &GUID_SYS_KEYBOARD, true);
    assert_eq!(lo(di.caps(&m, k3, 24, OUT)), S_OK);
    assert_eq!(words(6), [24, 5, 0x403, 0, 128, 0]);
    // GetDeviceInfo: the sizes of its character set.
    for (wide, size, ok) in [
        (true, 1100, true),
        (true, 1080, true),
        (true, 0, false),
        (true, 1104, false),
        (true, 580, false),
        (false, 580, true),
        (false, 560, true),
        (false, 1100, false),
    ] {
        m.write(OUT, &[0xCC; 1104]).unwrap();
        let code = lo(di.info(&m, k, wide, size, OUT));
        assert_eq!(code == S_OK, ok, "{wide} {size}");
        let b = m.read_vec(OUT, 1104).unwrap();
        if ok {
            assert_eq!(&b[..4], size.to_le_bytes());
            assert!(b[size as usize..].iter().all(|&x| x == 0xCC), "nothing past dwSize");
        } else {
            assert!(b.iter().all(|&x| x == 0xCC));
        }
    }
}

/// Digest 5's names, by DIK code.
const NAMES: [(u8, &str); 127] = [
    (0x01, "Esc"),
    (0x02, "1"),
    (0x03, "2"),
    (0x04, "3"),
    (0x05, "4"),
    (0x06, "5"),
    (0x07, "6"),
    (0x08, "7"),
    (0x09, "8"),
    (0x0A, "9"),
    (0x0B, "0"),
    (0x0C, "-"),
    (0x0D, "="),
    (0x0E, "Backspace"),
    (0x0F, "Tab"),
    (0x10, "Q"),
    (0x11, "W"),
    (0x12, "E"),
    (0x13, "R"),
    (0x14, "T"),
    (0x15, "Y"),
    (0x16, "U"),
    (0x17, "I"),
    (0x18, "O"),
    (0x19, "P"),
    (0x1A, "["),
    (0x1B, "]"),
    (0x1C, "Enter"),
    (0x1D, "Ctrl"),
    (0x1E, "A"),
    (0x1F, "S"),
    (0x20, "D"),
    (0x21, "F"),
    (0x22, "G"),
    (0x23, "H"),
    (0x24, "J"),
    (0x25, "K"),
    (0x26, "L"),
    (0x27, ";"),
    (0x28, "'"),
    (0x29, "`"),
    (0x2A, "Shift"),
    (0x2B, "\\"),
    (0x2C, "Z"),
    (0x2D, "X"),
    (0x2E, "C"),
    (0x2F, "V"),
    (0x30, "B"),
    (0x31, "N"),
    (0x32, "M"),
    (0x33, ","),
    (0x34, "."),
    (0x35, "/"),
    (0x36, "Right Shift"),
    (0x37, "*"),
    (0x38, "Alt"),
    (0x39, "Space"),
    (0x3A, "Caps Lock"),
    (0x3B, "F1"),
    (0x3C, "F2"),
    (0x3D, "F3"),
    (0x3E, "F4"),
    (0x3F, "F5"),
    (0x40, "F6"),
    (0x41, "F7"),
    (0x42, "F8"),
    (0x43, "F9"),
    (0x44, "F10"),
    (0x45, "Num Lock"),
    (0x46, "Scroll Lock"),
    (0x47, "Num 7"),
    (0x48, "Num 8"),
    (0x49, "Num 9"),
    (0x4A, "-"),
    (0x4B, "Num 4"),
    (0x4C, "Num 5"),
    (0x4D, "Num 6"),
    (0x4E, "+"),
    (0x4F, "Num 1"),
    (0x50, "Num 2"),
    (0x51, "Num 3"),
    (0x52, "Num 0"),
    (0x53, "Num Del"),
    (0x56, "\\"),
    (0x57, "F11"),
    (0x58, "F12"),
    (0x7E, "F15"),
    (0x90, "Prev Track"),
    (0x99, "Next Track"),
    (0x9C, "Num Enter"),
    (0x9D, "Right Ctrl"),
    (0xA0, "Mute"),
    (0xA1, "Calculator"),
    (0xA2, "Play/Pause"),
    (0xA4, "Media Stop"),
    (0xAE, "Volume -"),
    (0xB0, "Volume +"),
    (0xB2, "Web/Home"),
    (0xB5, "Num /"),
    (0xB7, "Prnt Scrn"),
    (0xB8, "Right Alt"),
    (0xC5, "Pause"),
    (0xC7, "Home"),
    (0xC8, "Up"),
    (0xC9, "Page Up"),
    (0xCB, "Left"),
    (0xCD, "Right"),
    (0xCF, "End"),
    (0xD0, "Down"),
    (0xD1, "Page Down"),
    (0xD2, "Insert"),
    (0xD3, "Delete"),
    (0xDB, "Left Windows"),
    (0xDC, "Right Windows"),
    (0xDD, "Application"),
    (0xDE, "Power"),
    (0xDF, "Sleep"),
    (0xE3, "Wake"),
    (0xE5, "Search"),
    (0xE6, "Favorites"),
    (0xE7, "Refresh"),
    (0xE8, "Web Stop"),
    (0xE9, "Forward"),
    (0xEA, "Back"),
    (0xEB, "My Computer"),
    (0xEC, "Mail"),
    (0xED, "Media"),
];

#[test]
fn keyboard_objects_are_the_127_keys_with_digest_5s_names() {
    let objs = keyboard_objects(false);
    assert_eq!(objs.len(), 127);
    for (o, (dik, name)) in objs.iter().zip(NAMES) {
        assert_eq!(
            (o.ofs, o.ty, o.flags, o.guid, o.name.as_str()),
            (u32::from(dik), u32::from(dik) << 8 | 4, 0, GUID_KEY, name)
        );
    }
    // A legacy keyboard: 128, DIK 0x73 at index 86 (digest 13.2).
    let legacy = keyboard_objects(true);
    assert_eq!(legacy.len(), 128);
    assert_eq!((legacy[86].ofs, legacy[86].ty, legacy[86].name.as_str()), (0x73, 0x7304, "Non-US / ?"));
    assert_eq!(legacy[127].name, "Media");
    let without: Vec<_> = legacy.iter().filter(|o| o.ofs != 0x73).cloned().collect();
    assert_eq!(without, objs);
}

#[test]
fn enum_objects_lists_native_offsets_with_digest_5s_filters() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    let mo = create(&mut di, &m, &GUID_SYS_MOUSE, false);
    let n = |di: &DirectInput, id: u64, f: u32| {
        let v = di.objects(&m, id, f, true, OUT, 0, 256).unwrap();
        if v as u32 == S_OK { (v >> 32) as u32 } else { u32::MAX }
    };
    for (f, kn, mn) in [
        (0, 127, 8),
        (DIDFT_AXIS, 0, 3),
        (DIDFT_RELAXIS, 0, 3),
        (DIDFT_ABSAXIS, 0, 0),
        (DIDFT_BUTTON, 127, 5),
        (DIDFT_PSHBUTTON, 127, 5),
        (DIDFT_TGLBUTTON, 0, 0),
        (DIDFT_POV, 0, 0),
        (DIDFT_NODATA, 0, 0),
        (DIDFT_COLLECTION, 0, 0),
        (DIDFT_FFACTUATOR, 0, 0),
        (DIDFT_FFEFFECTTRIGGER, 0, 0),
        (DIDFT_OUTPUT, 0, 0),
        (DIDFT_ALIAS, 127, 8),
        (DIDFT_VENDORDEFINED, 127, 8),
        (0x20, u32::MAX, u32::MAX),
        (0x4000_0000, u32::MAX, u32::MAX),
    ] {
        assert_eq!((n(&di, k, f), n(&di, mo, f)), (kn, mn), "filter {f:#x}");
    }
    // The mouse's objects (`mouse-eo-native-obj-*`).
    m.write(OUT, &vec![0xCC; 9 * 576]).unwrap();
    assert_eq!(di.objects(&m, mo, 0, true, OUT, 0, 256), Ok(8 << 32));
    let rec = |i: u64| m.read_vec(OUT + 576 * i, 576).unwrap();
    let want: [(Guid, u32, u32, u32, &str); 8] = [
        (GUID_X_AXIS, 0, 0x001, 0x100, "X-axis"),
        (GUID_Y_AXIS, 4, 0x101, 0x100, "Y-axis"),
        (GUID_Z_AXIS, 8, 0x201, 0x100, "Wheel"),
        (GUID_BUTTON, 12, 0x304, 0, "Button 0"),
        (GUID_BUTTON, 13, 0x404, 0, "Button 1"),
        (GUID_BUTTON, 14, 0x504, 0, "Button 2"),
        (GUID_BUTTON, 15, 0x604, 0, "Button 3"),
        (GUID_BUTTON, 16, 0x704, 0, "Button 4"),
    ];
    for (i, (g, ofs, ty, fl, name)) in want.iter().enumerate() {
        let b = rec(i as u64);
        assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), 576);
        assert_eq!(&b[4..20], &gb(g)[..]);
        assert_eq!(long(&b, 20) as u32, *ofs);
        assert_eq!(long(&b, 24) as u32, *ty);
        assert_eq!(long(&b, 28) as u32, *fl);
        let w: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        assert_eq!(&b[32..32 + w.len()], &w[..]);
        assert!(b[552..].iter().all(|&x| x == 0), "every field after the name 0");
    }
    assert_eq!(rec(8), vec![0xCC; 576]);
    // Pages and the A form (316 bytes, first `Esc`).
    assert_eq!(di.objects(&m, k, 0, false, OUT, 0, 2), Ok(127 << 32));
    let b = m.read_vec(OUT, 2 * 316).unwrap();
    assert_eq!((&b[0..4], &b[32..36], &b[316 + 32..316 + 34]), (&316u32.to_le_bytes()[..], &b"Esc\0"[..], &b"1\0"[..]));
    assert_eq!(di.objects(&m, k, 0, true, OUT, 126, 5), Ok(127 << 32));
    assert_eq!(&m.read_vec(OUT + 20, 4).unwrap(), &0xEDu32.to_le_bytes());
    assert_eq!(di.objects(&m, k, 0, true, BAD, 0, 5), Err(Error::Fault));
    // The format changes nothing here (digest 5, 13.1).
    let before = {
        di.objects(&m, mo, 0, true, OUT, 0, 8).unwrap();
        m.read_vec(OUT, 8 * 576).unwrap()
    };
    assert_eq!(
        set_format(
            &mut di,
            &m,
            mo,
            DIDF_RELAXIS,
            16,
            &[
                (Some(GUID_Y_AXIS), 4, DIDFT_AXIS | DIDFT_ANYINSTANCE, 0),
                (None, 0, DIDFT_BUTTON | DIDFT_ANYINSTANCE, 0)
            ]
        ),
        S_OK
    );
    di.objects(&m, mo, 0, true, OUT, 0, 8).unwrap();
    assert_eq!(m.read_vec(OUT, 8 * 576).unwrap(), before);
    // A legacy keyboard lists 128.
    let k3 = create(&mut di, &m, &GUID_SYS_KEYBOARD, true);
    assert_eq!(n(&di, k3, 0), 128);
}

#[test]
fn object_info_looks_up_format_offsets_and_ids() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    let mo = create(&mut di, &m, &GUID_SYS_MOUSE, false);
    let info = |di: &DirectInput, id: u64, obj: u32, how: u32, size: u32| -> (u32, Vec<u8>) {
        m.write(OUT, &[0xCC; 600]).unwrap();
        let code = lo(di.object_info(&m, id, obj, how, true, size, OUT));
        (code, m.read_vec(OUT, 600).unwrap())
    };
    // Before a format, by offset: not found; by id: found.
    assert_eq!(info(&di, k, u32::from(KEY_A), DIPH_BYOFFSET, 576).0, OBJECTNOTFOUND);
    assert_eq!(info(&di, mo, 0, DIPH_BYOFFSET, 576).0, OBJECTNOTFOUND);
    let (code, b) = info(&di, k, 0x1E04, DIPH_BYID, 576);
    assert_eq!((code, long(&b, 20)), (S_OK, 0x1E));
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    let (code, b) = info(&di, k, u32::from(KEY_A), DIPH_BYOFFSET, 576);
    assert_eq!((code, &b[32..36], &b[576..580]), (S_OK, &[b'A', 0, 0, 0][..], &[0xCC; 4][..]));
    let (code, b) = info(&di, k, u32::from(KEY_A), DIPH_BYOFFSET, 552);
    assert_eq!((code, &b[..4], &b[552..556]), (S_OK, &552u32.to_le_bytes()[..], &[0xCC; 4][..]));
    for size in [0, 580] {
        let (code, b) = info(&di, k, u32::from(KEY_A), DIPH_BYOFFSET, size);
        assert_eq!((code, b[0]), (E_INVALIDARG, 0xCC));
    }
    assert_eq!(info(&di, k, 0, DIPH_DEVICE, 576).0, E_INVALIDARG);
    assert_eq!(info(&di, k, 0, 7, 576).0, E_INVALIDARG);
    assert_eq!(info(&di, k, (7 << 16) | 4, DIPH_BYUSAGE, 576).0, UNSUPPORTED);
    assert_eq!(info(&di, k, 0x400, DIPH_BYOFFSET, 576).0, OBJECTNOTFOUND);
    assert_eq!(info(&di, k, 0xFE00 | DIDFT_BUTTON, DIPH_BYID, 576).0, OBJECTNOTFOUND);
    // The A form's sizes.
    assert_eq!(lo(di.object_info(&m, k, 0x1E04, DIPH_BYID, false, 316, OUT)), S_OK);
    assert_eq!(lo(di.object_info(&m, k, 0x1E04, DIPH_BYID, false, 292, OUT)), S_OK);
    assert_eq!(lo(di.object_info(&m, k, 0x1E04, DIPH_BYID, false, 576, OUT)), E_INVALIDARG);
    assert_eq!(di.object_info(&m, k, 0x1E04, DIPH_BYID, true, 576, BAD), Err(Error::Fault));
    // Moved formats (digest 13.1): first button at 0, X at 8, Y at 12.
    let any = DIDFT_ANYINSTANCE;
    let moved = [
        (None, 0, DIDFT_BUTTON | any, 0),
        (Some(GUID_X_AXIS), 8, DIDFT_AXIS | any, 0),
        (Some(GUID_Y_AXIS), 12, DIDFT_AXIS | any, 0),
    ];
    assert_eq!(set_format(&mut di, &m, mo, DIDF_RELAXIS, 16, &moved), S_OK);
    let found = |di: &DirectInput, ofs: u32| {
        let (code, b) = info(di, mo, ofs, DIPH_BYOFFSET, 576);
        (code, if code == S_OK { long(&b, 20) } else { -1 })
    };
    assert_eq!(found(&di, 8), (S_OK, 0), "X by its format offset reports its native offset");
    assert_eq!(found(&di, 12), (S_OK, 4), "native 12 finds Y, which the format puts there");
    assert_eq!(found(&di, 0), (S_OK, 12), "native 0 finds button 0");
    assert_eq!(found(&di, 4), (OBJECTNOTFOUND, -1));
    assert_eq!(found(&di, 13), (OBJECTNOTFOUND, -1), "button 1 is not in the format");
}

// ------------------------------------------------------------ formats

#[test]
fn data_formats_are_validated_and_matched_as_digest_6() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    let mo = create(&mut di, &m, &GUID_SYS_MOUSE, false);
    // The standard formats.
    for (id, kf, mf, jf) in [(k, S_OK, E_INVALIDARG, S_OK), (mo, S_OK, S_OK, S_OK)] {
        assert_eq!(set_format(&mut di, &m, id, DIDF_RELAXIS, 256, &keyboard_format()), kf);
        assert_eq!(set_format(&mut di, &m, id, DIDF_RELAXIS, 16, &mouse_format()), mf);
        assert_eq!(set_format(&mut di, &m, id, DIDF_ABSAXIS, 80, &joystick_format()), jf);
    }
    // One field changed at a time.
    let format = |change: fn(&mut DiDataFormat)| {
        put_format(&m, DIDF_RELAXIS, 16, &mouse_format());
        let mut f = m.read_pod(GuestPtr::<DiDataFormat>::new(FORMAT_AT)).unwrap();
        change(&mut f);
        put(&m, FORMAT_AT, &f);
    };
    let field = |di: &mut DirectInput, id: u64, change: fn(&mut DiDataFormat)| {
        format(change);
        lo(di.set_format(&m, id, FORMAT_AT))
    };
    let bad: [FormatChange; 8] = [
        ("dwSize 0", |f| f.size = 0),
        ("dwSize 36", |f| f.size = 36),
        ("dwSize 24", |f| f.size = 24),
        ("dwObjSize 16", |f| f.obj_size = 16),
        ("dwObjSize 28", |f| f.obj_size = 28),
        ("dwDataSize 18", |f| f.data_size = 18),
        ("dwFlags 3", |f| f.flags = 3),
        ("dwFlags 4", |f| f.flags = 4),
    ];
    for id in [k, mo] {
        assert_eq!(lo(di.set_format(&m, id, 0)), E_POINTER);
        for (what, change) in bad {
            assert_eq!(field(&mut di, id, change), E_INVALIDARG, "{what}");
        }
        assert_eq!(field(&mut di, id, |f| f.num_objs = 0), S_OK, "no objects");
        format(|f| f.objects = 0);
        assert_eq!(lo(di.set_format(&m, id, FORMAT_AT)), E_POINTER, "NULL rgodf");
        format(|f| f.objects = BAD);
        assert_eq!(di.set_format(&m, id, FORMAT_AT), Err(Error::Fault));
        assert_eq!(di.set_format(&m, id, BAD), Err(Error::Fault));
        assert_eq!(field(&mut di, id, |f| f.num_objs = MAX_FORMAT_OBJECTS + 1), E_INVALIDARG);
        assert_eq!(field(&mut di, id, |f| f.flags = 0), if id == k { E_INVALIDARG } else { S_OK });
    }
    let any = DIDFT_ANYINSTANCE;
    let button = |ofs: u32| (None, ofs, DIDFT_BUTTON | any, 0);
    for id in [k, mo] {
        assert_eq!(set_format(&mut di, &m, id, 0, 8, &[button(8)]), E_INVALIDARG, "past the data");
        assert_eq!(set_format(&mut di, &m, id, 0, 8, &[button(7)]), S_OK, "the last byte");
        assert_eq!(set_format(&mut di, &m, id, 0, 8, &[button(1), button(1)]), S_OK, "two at one offset");
        assert_eq!(set_format(&mut di, &m, id, 0, 8, &[(None, 0, DIDFT_BUTTON | (0x3F0 << 8), 0)]), E_INVALIDARG);
    }
    // An axis at offset 1: optional on the keyboard (no axis), required
    // X on the mouse.
    assert_eq!(set_format(&mut di, &m, k, 0, 8, &[(Some(GUID_X_AXIS), 1, DIDFT_OPTIONAL | DIDFT_AXIS | any, 0)]), S_OK);
    assert_eq!(set_format(&mut di, &m, mo, 0, 8, &[(Some(GUID_X_AXIS), 1, DIDFT_AXIS | any, 0)]), E_INVALIDARG);
    assert_eq!(set_format(&mut di, &m, mo, 0, 8, &[(Some(GUID_X_AXIS), 4, DIDFT_AXIS | any, 0)]), S_OK);
    // A required object of a kind the device lacks, then optional.
    assert_eq!(set_format(&mut di, &m, k, 0, 8, &[(Some(GUID_X_AXIS), 4, DIDFT_AXIS | any, 0)]), E_INVALIDARG);
    assert_eq!(set_format(&mut di, &m, mo, 0, 8, &[(Some(GUID_POV), 4, DIDFT_POV | any, 0)]), E_INVALIDARG);
    assert_eq!(set_format(&mut di, &m, mo, 0, 8, &[(Some(GUID_POV), 4, DIDFT_OPTIONAL | DIDFT_POV | any, 0)]), S_OK);
    // Locked while acquired.
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(di.acquire_code(k), Ok(0));
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), ACQUIRED);
    assert_eq!(lo(di.set_format(&m, k, 0)), ACQUIRED);
}

// ------------------------------------------------------------ cooperative levels

#[test]
fn cooperative_levels_follow_digest_7() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    let mo = create(&mut di, &m, &GUID_SYS_MOUSE, false);
    let (fg, bg, ex, ne, nw) =
        (DISCL_FOREGROUND, DISCL_BACKGROUND, DISCL_EXCLUSIVE, DISCL_NONEXCLUSIVE, DISCL_NOWINKEY);
    let windows = [CoopWindow::Null, CoopWindow::Valid(A), CoopWindow::Invalid];
    for id in [k, mo] {
        for flags in [
            0,
            fg,
            bg,
            ex,
            ne,
            nw,
            fg | bg,
            ex | ne,
            fg | nw,
            bg | nw,
            ex | nw,
            ne | nw,
            fg | bg | ex | ne,
            fg | ne | 0x20,
        ] {
            for w in windows {
                assert_eq!(lo(di.set_coop(id, w, flags)), E_INVALIDARG, "{flags:#x} {w:?}");
            }
        }
        for flags in [fg | ex, fg | ne, fg | ex | nw, fg | ne | nw] {
            assert_eq!(lo(di.set_coop(id, CoopWindow::Null, flags)), E_HANDLE);
            assert_eq!(lo(di.set_coop(id, CoopWindow::Valid(A), flags)), S_OK);
            assert_eq!(lo(di.set_coop(id, CoopWindow::Invalid, flags)), E_HANDLE);
        }
        assert_eq!(lo(di.set_coop(id, CoopWindow::Null, bg | ne)), S_OK);
        assert_eq!(lo(di.set_coop(id, CoopWindow::Invalid, bg | ne)), E_HANDLE);
        for flags in [bg | ex, bg | ex | nw] {
            assert_eq!(lo(di.set_coop(id, CoopWindow::Null, flags)), E_HANDLE);
            assert_eq!(lo(di.set_coop(id, CoopWindow::Valid(A), flags)), UNSUPPORTED);
            assert_eq!(lo(di.set_coop(id, CoopWindow::Invalid, flags)), E_HANDLE);
        }
    }
    assert_eq!(lo(di.set_coop(k, CoopWindow::Null, bg | ne | nw)), UNSUPPORTED);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), bg | ne | nw)), UNSUPPORTED);
    assert_eq!(lo(di.set_coop(mo, CoopWindow::Null, bg | ne | nw)), S_OK);
    // A failed set keeps the previous level (`*-ex-bg-acquire 0x0`):
    // FG+EX on A acquires only with A foreground.
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), fg | ex)), S_OK);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), bg | ex)), UNSUPPORTED);
    assert_eq!(di.acquire(k, &focus(B)).unwrap().0, ACCESSDENIED);
    assert_eq!(di.acquire(k, &focus(A)).unwrap().0, S_OK);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), fg | ne)), ACQUIRED);
    // The default level is background and non-exclusive (digest 6).
    let k2 = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(set_format(&mut di, &m, k2, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(di.acquire(k2, &focus(B)).unwrap(), (S_OK, AcquireNote { accelerated_motion: false, background: true }));
}

// ------------------------------------------------------------ properties

#[test]
fn properties_answer_digest_8s_table() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    let mo = create(&mut di, &m, &GUID_SYS_MOUSE, false);
    let (ka, mx) = (u32::from(KEY_A), 0u32);
    let (ka_id, mx_id) = (0x1E04u32, 0x001u32);
    // Before a format: every BYOFFSET get is not found; BYID works.
    for p in 1..=31 {
        for (id, obj) in [(k, ka), (mo, mx)] {
            assert_eq!(get(&di, &m, id, p, obj, DIPH_BYOFFSET).0, OBJECTNOTFOUND, "prop {p}");
        }
    }
    assert_eq!(get(&di, &m, k, DIPROP_KEYNAME, ka_id, DIPH_BYID).1[..4], [b'A', 0, 0, 0]);
    assert_eq!(get_dword(&di, &m, mo, DIPROP_GRANULARITY, mx_id, DIPH_BYID), (S_OK, 1));
    assert_eq!(get(&di, &m, k, DIPROP_APPDATA, ka_id, DIPH_BYID).0, NOTINITIALIZED);
    assert_eq!(get_dword(&di, &m, k, DIPROP_AXISMODE, 0, DIPH_DEVICE), (S_OK, 0));
    // Device gets.
    for id in [k, mo] {
        assert_eq!(get_dword(&di, &m, id, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE), (S_OK, 0));
        assert_eq!(get_dword(&di, &m, id, DIPROP_FFGAIN, 0, DIPH_DEVICE), (S_OK, 10000));
        let (code, b) = get(&di, &m, id, DIPROP_USERNAME, 0, DIPH_DEVICE);
        assert_eq!((code, b.iter().all(|&x| x == 0)), (S_FALSE, true));
        for p in [DIPROP_KEYNAME, DIPROP_SCANCODE] {
            assert_eq!(get(&di, &m, id, p, 0, DIPH_DEVICE).0, E_INVALIDARG);
        }
        for p in [3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 22, 24, 26, 27, 31, 0, 0x20] {
            assert_eq!(get(&di, &m, id, p, 0, DIPH_DEVICE).0, UNSUPPORTED, "device prop {p}");
        }
    }
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(set_format(&mut di, &m, mo, DIDF_RELAXIS, 16, &mouse_format()), S_OK);
    assert_eq!(get_dword(&di, &m, k, DIPROP_AXISMODE, 0, DIPH_DEVICE), (S_OK, 1));
    assert_eq!(get_dword(&di, &m, mo, DIPROP_AXISMODE, 0, DIPH_DEVICE), (S_OK, 1));
    // Object gets after the format.
    let (code, b) = get(&di, &m, k, DIPROP_KEYNAME, ka, DIPH_BYOFFSET);
    assert_eq!((code, &b[..4]), (S_OK, &[b'A', 0, 0, 0][..]));
    assert_eq!(get_dword(&di, &m, k, DIPROP_SCANCODE, ka, DIPH_BYOFFSET), (S_OK, 0x1E));
    assert_eq!(get_dword(&di, &m, k, DIPROP_SCANCODE, 0x9D, DIPH_BYOFFSET), (S_OK, 0x9D), "an E0 key: its DIK code");
    assert_eq!(get_dword(&di, &m, mo, DIPROP_GRANULARITY, 0, DIPH_BYOFFSET), (S_OK, 1));
    assert_eq!(get_dword(&di, &m, mo, DIPROP_GRANULARITY, 8, DIPH_BYOFFSET), (S_OK, 120));
    assert_eq!(get(&di, &m, mo, DIPROP_GRANULARITY, 12, DIPH_BYOFFSET).0, UNSUPPORTED);
    let (code, b) = get(&di, &m, mo, DIPROP_RANGE, 8, DIPH_BYOFFSET);
    assert_eq!((code, long(&b, 0), long(&b, 4)), (S_OK, i32::MIN, i32::MAX));
    assert_eq!(get(&di, &m, mo, DIPROP_RANGE, 12, DIPH_BYOFFSET).0, UNSUPPORTED);
    for p in [DIPROP_KEYNAME, DIPROP_SCANCODE, DIPROP_GRANULARITY, DIPROP_RANGE] {
        let want = if matches!(p, DIPROP_KEYNAME | DIPROP_SCANCODE) { S_OK } else { UNSUPPORTED };
        assert_eq!(get(&di, &m, k, p, ka, DIPH_BYOFFSET).0, want);
        let want = if matches!(p, DIPROP_GRANULARITY | DIPROP_RANGE) { S_OK } else { UNSUPPORTED };
        assert_eq!(get(&di, &m, mo, p, mx, DIPH_BYOFFSET).0, want);
    }
    for p in [1, 2, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 21, 24, 25, 26, 27, 31] {
        assert_eq!(get(&di, &m, k, p, ka, DIPH_BYOFFSET).0, UNSUPPORTED, "object prop {p}");
    }
    let (code, b) = get(&di, &m, k, DIPROP_APPDATA, ka, DIPH_BYOFFSET);
    assert_eq!((code, &b[..8]), (S_OK, &[0xFF; 8][..]));
    // Sets on the device, unacquired.
    for (id, axis_rel) in [(k, S_FALSE), (mo, S_OK)] {
        assert_eq!(set_dword(&mut di, &m, id, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 8), S_OK);
        assert_eq!(set_dword(&mut di, &m, id, DIPROP_AXISMODE, 0, DIPH_DEVICE, 1), axis_rel);
        for p in [DIPROP_DEADZONE, DIPROP_SATURATION, DIPROP_CALIBRATIONMODE] {
            assert_eq!(set_dword(&mut di, &m, id, p, 0, DIPH_DEVICE, 1), S_OK);
            assert_eq!(get(&di, &m, id, p, 0, DIPH_DEVICE).0, UNSUPPORTED, "set changes nothing visible");
        }
        assert_eq!(set_dword(&mut di, &m, id, DIPROP_FFGAIN, 0, DIPH_DEVICE, 10000), S_OK);
        for p in [3, 8, 12, 16, 24, 25, 26] {
            header(&m, prop_size(p).unwrap(), 0, DIPH_DEVICE);
            assert_eq!(lo(di.set_prop(&m, id, u64::from(p), HEADER_AT)), ACCESSDENIED, "read-only {p}");
        }
        for p in [4, 9, 11, 13, 14, 15, 18, 19, 21, 22] {
            header(&m, prop_size(p).unwrap(), 0, DIPH_DEVICE);
            assert_eq!(lo(di.set_prop(&m, id, u64::from(p), HEADER_AT)), UNSUPPORTED, "device set {p}");
        }
        for p in [DIPROP_KEYNAME, DIPROP_SCANCODE] {
            header(&m, prop_size(p).unwrap(), 0, DIPH_DEVICE);
            assert_eq!(lo(di.set_prop(&m, id, u64::from(p), HEADER_AT)), E_INVALIDARG);
        }
    }
    assert_eq!(get_dword(&di, &m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE), (S_OK, 8));
    assert_eq!(get_dword(&di, &m, k, DIPROP_AXISMODE, 0, DIPH_DEVICE), (S_OK, 1));
    // Sets on an object.
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_BUFFERSIZE, ka, DIPH_BYOFFSET, 8), UNSUPPORTED);
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_FFGAIN, ka, DIPH_BYOFFSET, 1), UNSUPPORTED);
    assert_eq!(set_dword(&mut di, &m, mo, DIPROP_GRANULARITY, mx, DIPH_BYOFFSET, 1), ACCESSDENIED);
    header(&m, 536, ka, DIPH_BYOFFSET);
    assert_eq!(lo(di.set_prop(&m, k, u64::from(DIPROP_KEYNAME), HEADER_AT)), UNSUPPORTED);
    // APPDATA: one value by offset or by id (r3 `pr-*-appdata-id-fmt`).
    let set_app = |di: &mut DirectInput, id: u64, obj: u32, how: u32, v: u64| {
        put(&m, HEADER_AT, &DiPropPointer { header: prop_header(24, obj, how), data: v });
        lo(di.set_prop(&m, id, u64::from(DIPROP_APPDATA), HEADER_AT))
    };
    assert_eq!(set_app(&mut di, k, ka, DIPH_BYOFFSET, 0x1234), S_OK);
    assert_eq!(get(&di, &m, k, DIPROP_APPDATA, ka_id, DIPH_BYID).1[..8], 0x1234u64.to_le_bytes());
    assert_eq!(set_app(&mut di, k, 0, DIPH_DEVICE, 1), UNSUPPORTED);
    // BUFFERSIZE values (`pr-*-buffersize-0x*`).
    for v in [0, 1, 4, 1000, u32::MAX] {
        assert_eq!(set_dword(&mut di, &m, mo, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, v), S_OK);
        assert_eq!(get_dword(&di, &m, mo, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE), (S_OK, v));
    }
    // Acquired: the lock, but FFGAIN on the device and the never-settable.
    assert_eq!(di.acquire_code(k), Ok(0));
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 8), ACQUIRED);
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_DEADZONE, 0, DIPH_DEVICE, 1), ACQUIRED);
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_FFGAIN, 0, DIPH_DEVICE, 10000), S_OK);
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_FFGAIN, ka, DIPH_BYOFFSET, 1), UNSUPPORTED);
    assert_eq!(set_app(&mut di, k, ka, DIPH_BYOFFSET, 1), ACQUIRED);
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_RANGE, 0, DIPH_DEVICE, 0), E_INVALIDARG, "a RANGE's size is 24");
    header(&m, 24, 0, DIPH_DEVICE);
    assert_eq!(lo(di.set_prop(&m, k, u64::from(DIPROP_RANGE), HEADER_AT)), ACQUIRED);
    header(&m, 536, 0, DIPH_DEVICE);
    assert_eq!(lo(di.set_prop(&m, k, u64::from(DIPROP_INSTANCENAME), HEADER_AT)), UNSUPPORTED);
    assert_eq!(lo(di.set_prop(&m, k, u64::from(DIPROP_GRANULARITY), HEADER_AT)), E_INVALIDARG, "size checked first");
    // Gets while acquired are as before.
    assert_eq!(get_dword(&di, &m, k, DIPROP_SCANCODE, ka, DIPH_BYOFFSET), (S_OK, 0x1E));
}

#[test]
fn property_headers_are_checked_first() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    let bp = u64::from(DIPROP_BUFFERSIZE);
    let try_header = |di: &mut DirectInput, words: [u32; 4]| {
        let b: Vec<u8> = words.iter().chain(&[8]).flat_map(|w| w.to_le_bytes()).collect();
        m.write(HEADER_AT, &b).unwrap();
        (lo(di.get_prop(&m, k, bp, HEADER_AT, OUT)), lo(di.set_prop(&m, k, bp, HEADER_AT)))
    };
    for words in [[20, 0, 0, 0], [20, 20, 0, 0], [16, 16, 0, 0], [24, 16, 0, 0], [20, 16, 1, 0], [20, 16, 0, 7]] {
        assert_eq!(try_header(&mut di, words), (E_INVALIDARG, E_INVALIDARG), "{words:?}");
    }
    assert_eq!(try_header(&mut di, [20, 16, 0, 0]), (S_OK, S_OK));
    assert_eq!(lo(di.get_prop(&m, k, bp, 0, OUT)), E_INVALIDARG);
    assert_eq!(lo(di.set_prop(&m, k, bp, 0)), E_INVALIDARG);
    assert_eq!(di.get_prop(&m, k, bp, BAD, OUT), Err(Error::Fault));
    assert_eq!(di.get_prop(&m, k, bp, HEADER_AT, BAD), Err(Error::Fault));
    assert_eq!(di.set_prop(&m, k, bp, BAD), Err(Error::Fault));
    // A property named by a GUID's address, 0 and 0x20: unsupported.
    for p in [HEADER_AT, 0, 0x20] {
        assert_eq!(lo(di.get_prop(&m, k, p, HEADER_AT, OUT)), UNSUPPORTED);
        assert_eq!(lo(di.set_prop(&m, k, p, HEADER_AT)), UNSUPPORTED);
    }
    // Offset resolution before the device-only check: by offset before a
    // format is not found, after it unsupported.
    dword_prop(&m, u32::from(KEY_A), DIPH_BYOFFSET, 8);
    assert_eq!(lo(di.set_prop(&m, k, bp, HEADER_AT)), OBJECTNOTFOUND);
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    dword_prop(&m, u32::from(KEY_A), DIPH_BYOFFSET, 8);
    assert_eq!(lo(di.set_prop(&m, k, bp, HEADER_AT)), UNSUPPORTED);
    dword_prop(&m, (7 << 16) | 4, DIPH_BYUSAGE, 8);
    assert_eq!(lo(di.set_prop(&m, k, bp, HEADER_AT)), UNSUPPORTED);
}

#[test]
fn moved_formats_resolve_properties_by_format_offset() {
    // Digest 13.1: keyboard A at 4, B at 9; mouse button 0 at 0, X at 8,
    // Y at 12.
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    let mo = create(&mut di, &m, &GUID_SYS_MOUSE, false);
    let kobj = |dik: u32, ofs| (Some(GUID_KEY), ofs, DIDFT_BUTTON | (dik << 8), 0);
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 12, &[kobj(0x1E, 4), kobj(0x30, 9)]), S_OK);
    let any = DIDFT_ANYINSTANCE;
    let moved = [
        (None, 0, DIDFT_BUTTON | any, 0),
        (Some(GUID_X_AXIS), 8, DIDFT_AXIS | any, 0),
        (Some(GUID_Y_AXIS), 12, DIDFT_AXIS | any, 0),
    ];
    assert_eq!(set_format(&mut di, &m, mo, DIDF_RELAXIS, 16, &moved), S_OK);
    assert_eq!(get(&di, &m, k, DIPROP_KEYNAME, 4, DIPH_BYOFFSET).1[..2], [b'A', 0]);
    assert_eq!(get_dword(&di, &m, k, DIPROP_SCANCODE, 9, DIPH_BYOFFSET), (S_OK, 0x30));
    assert_eq!(get(&di, &m, k, DIPROP_KEYNAME, 30, DIPH_BYOFFSET).0, OBJECTNOTFOUND);
    assert_eq!(get_dword(&di, &m, mo, DIPROP_GRANULARITY, 12, DIPH_BYOFFSET), (S_OK, 1), "12 is Y now");
    assert_eq!(get(&di, &m, mo, DIPROP_GRANULARITY, 0, DIPH_BYOFFSET).0, UNSUPPORTED, "0 is button 0");
    assert_eq!(get(&di, &m, mo, DIPROP_GRANULARITY, 4, DIPH_BYOFFSET).0, OBJECTNOTFOUND);
    // APPDATA per object: through 0 button 0's, through 12 Y's.
    let set_app = |di: &mut DirectInput, obj: u32, v: u64| {
        put(&m, HEADER_AT, &DiPropPointer { header: prop_header(24, obj, DIPH_BYOFFSET), data: v });
        lo(di.set_prop(&m, mo, u64::from(DIPROP_APPDATA), HEADER_AT))
    };
    assert_eq!(set_app(&mut di, 0, 0xA1), S_OK);
    assert_eq!(set_app(&mut di, 12, 0xB2), S_OK);
    assert_eq!(get(&di, &m, mo, DIPROP_APPDATA, 0, DIPH_BYOFFSET).1[..8], 0xA1u64.to_le_bytes());
    assert_eq!(get(&di, &m, mo, DIPROP_APPDATA, 0x101, DIPH_BYID).1[..8], 0xB2u64.to_le_bytes());
    // Data: format offsets in the state and the records; absent objects
    // make nothing but take numbers.
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 8), S_OK);
    assert_eq!(set_dword(&mut di, &m, mo, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 8), S_OK);
    for id in [k, mo] {
        assert_eq!(lo(di.set_coop(id, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_NONEXCLUSIVE)), S_OK);
        assert_eq!(di.acquire_code(id), Ok(0));
    }
    let f = focus(A);
    key(&mut di, KEY_A, true, &f, 1);
    let (_, s) = state(&mut di, &m, k, 12);
    assert_eq!(&s[..12], [0, 0, 0, 0, 0x80, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(&s[12..], [0xCC; 8]);
    assert_eq!(state(&mut di, &m, k, 256).0, E_INVALIDARG);
    key(&mut di, KEY_A, false, &f, 2);
    tap(&mut di, KEY_C, &f);
    key(&mut di, KEY_B, true, &f, 3);
    let (_, _, r) = data(&mut di, &m, k, 16, 0);
    assert_eq!(r.iter().map(|r| (r.ofs, r.data)).collect::<Vec<_>>(), [(4, 0x80), (4, 0), (9, 0x80)]);
    assert_eq!(r[2].sequence, r[1].sequence + 3, "C's two events took numbers");
    di.feed(Input::Motion { relative: None, at: (100, 100) }, &f, 4, &alive);
    di.feed(Input::Motion { relative: None, at: (104, 103) }, &f, 5, &alive);
    di.feed(Input::Button { index: 0, down: true }, &f, 6, &alive);
    di.feed(Input::Button { index: 1, down: true }, &f, 6, &alive);
    di.feed(Input::Wheel(120), &f, 6, &alive);
    let (_, _, r) = data(&mut di, &m, mo, 16, 0);
    assert_eq!(
        r.iter().map(|r| (r.ofs, r.data, r.app_data)).collect::<Vec<_>>(),
        [(8, 4, u64::MAX), (12, 3, 0xB2), (0, 0x80, 0xA1)]
    );
    assert_eq!(r[0].sequence, r[1].sequence);
    let (_, s) = state(&mut di, &m, mo, 16);
    assert_eq!((s[0], long(&s, 8), long(&s, 12)), (0x80, 4, 3));
}

// ------------------------------------------------------------ acquisition

#[test]
fn acquisition_and_the_no_input_answers_follow_digest_9() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    // Reads before a format and before an acquire (digest 5).
    assert_eq!(state(&mut di, &m, k, 16).0, NOTACQUIRED);
    assert_eq!(data(&mut di, &m, k, 4, 0).0, NOTBUFFERED);
    assert_eq!(lo(di.acquire_code(k)), E_INVALIDARG);
    assert_eq!(lo(di.unacquire(k)), S_FALSE);
    assert_eq!(lo(di.unacquire(k)), S_FALSE);
    assert_eq!(lo(di.poll(k)), NOTACQUIRED);
    assert_eq!(lo(di.send(k)), NOTACQUIRED);
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(data(&mut di, &m, k, 4, 0).0, NOTBUFFERED, "checked before acquisition");
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 8), S_OK);
    assert_eq!(data(&mut di, &m, k, 4, 0).0, NOTACQUIRED);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_NONEXCLUSIVE)), S_OK);
    assert_eq!(di.acquire(k, &focus(B)).unwrap().0, ACCESSDENIED, "OTHERAPPHASPRIO");
    assert_eq!(di.acquire(k, &focus(0)).unwrap().0, ACCESSDENIED);
    assert_eq!(di.acquire(k, &focus(A)).unwrap(), (S_OK, AcquireNote::default()));
    assert_eq!(di.acquire(k, &focus(A)).unwrap().0, S_FALSE);
    assert_eq!(lo(di.poll(k)), S_FALSE, "DI_NOEFFECT");
    assert_eq!(lo(di.send(k)), E_NOTIMPL);
    assert_eq!(data(&mut di, &m, k, 4, 0), (S_OK, 0, vec![]));
    assert_eq!(state(&mut di, &m, k, 256).0, S_OK);
    for size in [252, 260] {
        let (code, s) = state(&mut di, &m, k, size);
        assert_eq!((code, s[0]), (E_INVALIDARG, 0xCC));
    }
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), ACQUIRED);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_NONEXCLUSIVE)), ACQUIRED);
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 4), ACQUIRED);
    assert_eq!(lo(di.unacquire(k)), S_OK);
    assert_eq!(data(&mut di, &m, k, 4, 0).0, NOTACQUIRED);
    assert_eq!(state(&mut di, &m, k, 256).0, NOTACQUIRED);
    assert_eq!(lo(di.poll(k)), NOTACQUIRED);
    // Two foreground exclusive keyboards acquire together (digest 7).
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_EXCLUSIVE)), S_OK);
    let k2 = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(set_format(&mut di, &m, k2, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(lo(di.set_coop(k2, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_EXCLUSIVE)), S_OK);
    assert_eq!(di.acquire_code(k), Ok(0));
    assert_eq!(di.acquire_code(k2), Ok(0));
    assert!(di.suppresses(Kind::Keyboard, &focus(A)));
    assert!(!di.suppresses(Kind::Mouse, &focus(A)));
    assert!(!di.suppresses(Kind::Keyboard, &focus(B)));
    // The process's end unacquires everything.
    di.end();
    assert_eq!(lo(di.poll(k)), NOTACQUIRED);
    assert!(!di.watching());
}

#[test]
fn restriction_notes_name_the_non_exclusive_mouse_and_background_devices() {
    let (m, mut di) = (mem(), DirectInput::default());
    let mo = create(&mut di, &m, &GUID_SYS_MOUSE, false);
    assert_eq!(set_format(&mut di, &m, mo, DIDF_RELAXIS, 16, &mouse_format()), S_OK);
    assert_eq!(di.acquire(mo, &focus(A)).unwrap().1, AcquireNote { accelerated_motion: true, background: true });
    di.unacquire(mo).unwrap();
    assert_eq!(lo(di.set_coop(mo, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_EXCLUSIVE)), S_OK);
    assert_eq!(di.acquire(mo, &focus(A)).unwrap().1, AcquireNote::default());
    assert_eq!(di.exclusive_mouse(&focus(A)), Some(A));
    assert_eq!(di.exclusive_mouse(&focus(B)), None);
    assert!(di.watching());
}

// ------------------------------------------------------------ data

#[test]
fn keyboard_records_and_state_follow_data_keyboard() {
    let (m, mut di) = (mem(), DirectInput::default());
    let k = keyboard(&mut di, &m, 8);
    let f = focus(A);
    key(&mut di, KEY_A, true, &f, 100);
    let (_, s) = state(&mut di, &m, k, 256);
    assert_eq!((s[0x1E], s[256]), (0x80, 0xCC));
    key(&mut di, KEY_A, false, &f, 101);
    assert_eq!(state(&mut di, &m, k, 256).1[0x1E], 0);
    // PEEK keeps; the read removes; then nothing.
    let (code, n, peeked) = data(&mut di, &m, k, 16, DIGDD_PEEK);
    assert_eq!((code, n), (S_OK, 2));
    assert_eq!(
        peeked.iter().map(|r| (r.ofs, r.data, r.time, r.app_data)).collect::<Vec<_>>(),
        [(0x1E, 0x80, 100, u64::MAX), (0x1E, 0, 101, u64::MAX)]
    );
    assert_eq!(peeked[1].sequence, peeked[0].sequence + 1);
    let (_, _, read) = data(&mut di, &m, k, 16, 0);
    assert_eq!(read, peeked);
    assert_eq!(data(&mut di, &m, k, 16, 0), (S_OK, 0, vec![]));
    // NULL buffers: PEEK counts, INFINITE flushes; count 1 on empty.
    tap(&mut di, KEY_B, &f);
    assert_eq!(di.data(&m, k, 24, 0, u32::MAX, DIGDD_PEEK), Ok(2 << 32));
    assert_eq!(di.data(&m, k, 24, 0, u32::MAX, 0), Ok(2 << 32));
    assert_eq!(di.data(&m, k, 24, 0, 1, 0), Ok(0));
    // Count 0 leaves the records (digest 13.6).
    tap(&mut di, KEY_B, &f);
    assert_eq!(di.data(&m, k, 24, OUT, 0, DIGDD_PEEK), Ok(0));
    assert_eq!(di.data(&m, k, 24, OUT, 0, 0), Ok(0));
    // Record sizes: only 24 (count untouched otherwise).
    for cb in [16, 20, 32, 0] {
        assert_eq!(di.data(&m, k, cb, OUT, 16, 0), Ok(u64::from(E_INVALIDARG)));
    }
    assert_eq!(di.data(&m, k, 24, OUT, 16, 2), Ok(u64::from(E_INVALIDARG)), "unknown flags");
    // One of two: the oldest.
    let (_, n, r) = data(&mut di, &m, k, 1, 0);
    assert_eq!((n, r[0].data), (1, 0x80));
    let (_, n, r) = data(&mut di, &m, k, 16, 0);
    assert_eq!((n, r[0].data), (1, 0));
    // A held key repeats: no record and no number.
    key(&mut di, KEY_A, true, &f, 1);
    key(&mut di, KEY_A, true, &f, 2);
    key(&mut di, KEY_A, true, &f, 3);
    key(&mut di, KEY_A, false, &f, 4);
    let (_, n, r) = data(&mut di, &m, k, 16, 0);
    assert_eq!((n, r[1].sequence - r[0].sequence), (2, 1));
    // Right Ctrl and Pause by their DIK codes; Left Shift.
    for dik in [0x9D, 0xC5, 0x2A] {
        tap(&mut di, dik, &f);
    }
    let (_, _, r) = data(&mut di, &m, k, 16, 0);
    assert_eq!(r.iter().map(|r| r.ofs).collect::<Vec<_>>(), [0x9D, 0x9D, 0xC5, 0xC5, 0x2A, 0x2A]);
    // A bad buffer is a fault and keeps the records.
    tap(&mut di, KEY_A, &f);
    assert_eq!(di.data(&m, k, 24, BAD, 16, 0), Err(Error::Fault));
    assert_eq!(data(&mut di, &m, k, 16, 0).1, 2);
    assert_eq!(di.state(&m, k, 256, BAD), Err(Error::Fault));
}

#[test]
fn buffers_keep_bufersize_minus_one_and_report_overflow_once() {
    // Digest 13.3: N + 2 events in the order A down, A up, B down, ...
    let f = focus(A);
    for (n, kept) in [
        (1, &[][..]),
        (2, &[(KEY_B, 0)][..]),
        (3, &[(KEY_B, 0), (KEY_C, 0x80)][..]),
        (4, &[(KEY_B, 0), (KEY_C, 0x80), (KEY_C, 0)][..]),
        (8, &[(KEY_B, 0), (KEY_C, 0x80), (KEY_C, 0), (KEY_A, 0x80), (KEY_A, 0), (KEY_B, 0x80), (KEY_B, 0)][..]),
    ] {
        let (m, mut di) = (mem(), DirectInput::default());
        let k = keyboard(&mut di, &m, n);
        for i in 0..n + 2 {
            key(&mut di, [KEY_A, KEY_B, KEY_C][(i as usize / 2) % 3], i % 2 == 0, &f, i);
        }
        let (code, count, r) = data(&mut di, &m, k, 32, 0);
        assert_eq!((code, count), (S_FALSE, kept.len() as u32), "BUFFERSIZE {n}");
        assert_eq!(r.iter().map(|r| (r.ofs as u8, r.data)).collect::<Vec<_>>(), kept);
        assert_eq!(data(&mut di, &m, k, 32, 0), (S_OK, 0, vec![]));
    }
    // A PEEK reports and clears the flag; a NULL flush too.
    let (m, mut di) = (mem(), DirectInput::default());
    let k = keyboard(&mut di, &m, 4);
    for _ in 0..3 {
        tap(&mut di, KEY_A, &f);
    }
    let (code, n, _) = data(&mut di, &m, k, 16, DIGDD_PEEK);
    assert_eq!((code, n), (S_FALSE, 3));
    assert_eq!(data(&mut di, &m, k, 16, 0).0, S_OK);
    for _ in 0..3 {
        tap(&mut di, KEY_A, &f);
    }
    assert_eq!(di.data(&m, k, 24, 0, u32::MAX, 0), Ok(u64::from(S_FALSE) | 3 << 32));
    assert_eq!(di.data(&m, k, 24, 0, u32::MAX, 0), Ok(0));
    // BUFFERSIZE 0 set unacquired: NOTBUFFERED while acquired.
    di.unacquire(k).unwrap();
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 0), S_OK);
    di.acquire_code(k).unwrap();
    assert_eq!(di.data(&m, k, 24, OUT, 7, 0), Ok(u64::from(NOTBUFFERED)));
    // A huge BUFFERSIZE keeps minwine's bound.
    di.unacquire(k).unwrap();
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, u32::MAX), S_OK);
    di.acquire_code(k).unwrap();
    for _ in 0..=MAX_RECORDS / 2 {
        tap(&mut di, KEY_A, &f);
    }
    assert_eq!(di.data(&m, k, 24, 0, u32::MAX, DIGDD_PEEK), Ok(u64::from(S_FALSE) | u64::from(MAX_RECORDS) << 32));
}

#[test]
fn legacy_devices_take_16_byte_records_only() {
    // Digest 13.7.
    let (m, mut di) = (mem(), DirectInput::default());
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, true);
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_NONEXCLUSIVE)), S_OK);
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 8), S_OK);
    di.acquire_code(k).unwrap();
    tap(&mut di, KEY_A, &focus(A));
    m.write(OUT, &[0xCC; 64]).unwrap();
    for cb in [20, 24] {
        assert_eq!(di.data(&m, k, cb, OUT, 32, DIGDD_PEEK), Ok(32 << 32), "S_OK, count left");
        assert_eq!(di.data(&m, k, cb, 0, u32::MAX, 0), Ok(u64::from(u32::MAX) << 32));
    }
    assert_eq!(m.read_vec(OUT, 64).unwrap(), vec![0xCC; 64]);
    assert_eq!(di.data(&m, k, 16, OUT, 32, 0), Ok(2 << 32));
    let b = m.read_vec(OUT, 36).unwrap();
    assert_eq!(
        (long(&b, 0), long(&b, 4), long(&b, 16), long(&b, 20), &b[32..36]),
        (0x1E, 0x80, 0x1E, 0, &[0xCC; 4][..])
    );
    assert_eq!(long(&b, 28), long(&b, 12) + 1);
}

#[test]
fn mouse_motion_wheel_and_buttons_follow_data_mouse() {
    let (m, mut di) = (mem(), DirectInput::default());
    let mo = mouse(&mut di, &m, 16, DISCL_FOREGROUND | DISCL_NONEXCLUSIVE);
    let f = focus(A);
    let at = |di: &mut DirectInput, x: i32, y: i32, rel: Option<(i32, i32)>| {
        di.feed(Input::Motion { relative: rel, at: (x, y) }, &f, 9, &alive);
    };
    at(&mut di, 50, 50, None);
    at(&mut di, 54, 53, None);
    let (_, s) = state(&mut di, &m, mo, 16);
    assert_eq!((long(&s, 0), long(&s, 4)), (4, 3));
    assert_eq!(state(&mut di, &m, mo, 16).1[..8], [0; 8], "deltas reset by each read");
    let (_, _, r) = data(&mut di, &m, mo, 16, 0);
    assert_eq!(r.iter().map(|r| (r.ofs, r.data as i32)).collect::<Vec<_>>(), [(0, 4), (4, 3)]);
    assert_eq!(r[0].sequence, r[1].sequence);
    // Two moves unread: the state sums them; two records.
    at(&mut di, 56, 53, None);
    at(&mut di, 59, 53, None);
    assert_eq!(long(&state(&mut di, &m, mo, 16).1, 0), 5);
    let (_, _, r) = data(&mut di, &m, mo, 16, 0);
    assert_eq!(r.iter().map(|r| r.data).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(r[1].sequence, r[0].sequence + 1);
    // A non-exclusive mouse ignores the lock's deltas: the pointer's place.
    at(&mut di, 60, 53, Some((7, 7)));
    assert_eq!(data(&mut di, &m, mo, 16, 0).2.iter().map(|r| r.data).collect::<Vec<_>>(), [1]);
    // The wheel and the buttons.
    di.feed(Input::Wheel(120), &f, 9, &alive);
    di.feed(Input::Wheel(-240), &f, 9, &alive);
    di.feed(Input::Button { index: 0, down: true }, &f, 9, &alive);
    let (_, s) = state(&mut di, &m, mo, 16);
    assert_eq!((long(&s, 8), s[12], s[13]), (-120, 0x80, 0));
    di.feed(Input::Button { index: 0, down: false }, &f, 9, &alive);
    di.feed(Input::Button { index: 1, down: true }, &f, 9, &alive);
    di.feed(Input::Button { index: 1, down: false }, &f, 9, &alive);
    di.feed(Input::Other, &f, 9, &alive);
    let (_, _, r) = data(&mut di, &m, mo, 16, 0);
    assert_eq!(
        r.iter().map(|r| (r.ofs, r.data as i32)).collect::<Vec<_>>(),
        [(8, 120), (8, -240), (12, 0x80), (12, 0), (13, 0x80), (13, 0)]
    );
    // Absolute axis mode: a running sum from 0, in the state and the records.
    di.unacquire(mo).unwrap();
    assert_eq!(set_dword(&mut di, &m, mo, DIPROP_AXISMODE, 0, DIPH_DEVICE, 0), S_OK);
    assert_eq!(get_dword(&di, &m, mo, DIPROP_AXISMODE, 0, DIPH_DEVICE), (S_OK, 0));
    assert_eq!(get_dword(&di, &m, mo, DIPROP_GRANULARITY, 0, DIPH_BYOFFSET), (S_OK, 1), "ABS changes no property");
    di.acquire_code(mo).unwrap();
    let before = long(&state(&mut di, &m, mo, 16).1, 0);
    at(&mut di, 64, 56, None);
    let (_, s) = state(&mut di, &m, mo, 16);
    assert_eq!((long(&s, 0) - before, long(&s, 4)), (4, 6), "Y's sum since the acquire");
    assert_eq!(long(&state(&mut di, &m, mo, 16).1, 0) - before, 4, "not reset by a read");
    let (_, _, r) = data(&mut di, &m, mo, 16, 0);
    assert_eq!((r[0].data as i32 - before, r[0].sequence), (4, r[1].sequence));
    // The pointer placed by SetCursorPos makes no motion.
    di.pointer_at((500, 500));
    at(&mut di, 500, 500, None);
    assert_eq!(data(&mut di, &m, mo, 16, 0).1, 0);
}

#[test]
fn an_exclusive_mouse_records_the_locks_deltas() {
    let (m, mut di) = (mem(), DirectInput::default());
    let mo = mouse(&mut di, &m, 16, DISCL_FOREGROUND | DISCL_EXCLUSIVE);
    let f = focus(A);
    di.feed(Input::Motion { relative: Some((3, 2)), at: (240, 200) }, &f, 9, &alive);
    di.feed(Input::Motion { relative: Some((3, 2)), at: (240, 200) }, &f, 9, &alive);
    let (_, _, r) = data(&mut di, &m, mo, 16, 0);
    assert_eq!(r.iter().map(|r| (r.ofs, r.data)).collect::<Vec<_>>(), [(0, 3), (4, 2), (0, 3), (4, 2)]);
    assert!(di.suppresses(Kind::Mouse, &f));
    assert_eq!(di.exclusive_mouse(&f), Some(A));
}

#[test]
fn joystick_formats_on_the_keyboard_and_the_mouse() {
    // Digest 10: an unmapped POV reads 0xFFFFFFFF, the rest 0.
    let (m, mut di) = (mem(), DirectInput::default());
    for g in [GUID_SYS_KEYBOARD, GUID_SYS_MOUSE] {
        let id = create(&mut di, &m, &g, false);
        assert_eq!(set_format(&mut di, &m, id, DIDF_ABSAXIS, 80, &joystick_format()), S_OK);
        di.acquire_code(id).unwrap();
        let (code, s) = state(&mut di, &m, id, 80);
        assert_eq!(code, S_OK);
        assert_eq!(&s[32..48], [0xFF; 16]);
        assert_eq!(s[..32].iter().chain(&s[48..80]).filter(|&&b| b != 0).count(), 0);
        assert_eq!(&s[80..], [0xCC; 8]);
    }
}

#[test]
fn one_sequence_counter_serves_every_device() {
    // r2 `dm-interleave k+0 m+1 k+2 m+3`.
    let (m, mut di) = (mem(), DirectInput::default());
    let k = keyboard(&mut di, &m, 8);
    let mo = mouse(&mut di, &m, 8, DISCL_FOREGROUND | DISCL_NONEXCLUSIVE);
    let f = focus(A);
    di.feed(Input::Motion { relative: None, at: (0, 0) }, &f, 1, &alive);
    key(&mut di, KEY_A, true, &f, 1);
    di.feed(Input::Motion { relative: None, at: (1, 1) }, &f, 1, &alive);
    key(&mut di, KEY_A, false, &f, 1);
    di.feed(Input::Motion { relative: None, at: (2, 1) }, &f, 1, &alive);
    let ks: Vec<u32> = data(&mut di, &m, k, 8, 0).2.iter().map(|r| r.sequence).collect();
    let ms: Vec<u32> = data(&mut di, &m, mo, 8, 0).2.iter().map(|r| r.sequence).collect();
    assert_eq!([ks[0], ms[0], ks[1], ms[2]].map(|s| s - ks[0]), [0, 1, 2, 3]);
    assert_eq!(ms[0], ms[1], "X and Y of one event");
    // Events no device records still take numbers.
    di.unacquire(mo).unwrap();
    di.feed(Input::Button { index: 0, down: true }, &f, 1, &alive);
    di.feed(Input::Other, &f, 1, &alive);
    key(&mut di, KEY_A, true, &f, 1);
    assert_eq!(data(&mut di, &m, k, 8, 0).2[0].sequence, ks[1] + 4);
}

// ------------------------------------------------------------ focus

#[test]
fn input_lost_lasts_until_the_next_acquire_and_the_buffer_survives() {
    // Digest 9 `data-focus` and 13.5.
    let (m, mut di) = (mem(), DirectInput::default());
    let kf = keyboard(&mut di, &m, 8);
    let kb = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(set_format(&mut di, &m, kb, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(lo(di.set_coop(kb, CoopWindow::Valid(A), DISCL_BACKGROUND | DISCL_NONEXCLUSIVE)), S_OK);
    assert_eq!(set_dword(&mut di, &m, kb, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 8), S_OK);
    di.acquire_code(kb).unwrap();
    tap(&mut di, KEY_A, &focus(A));
    assert_eq!(data(&mut di, &m, kb, 8, 0).1, 2);
    // B comes to the foreground.
    assert!(di.sync_focus(&focus(B), &alive));
    m.write(OUT, &[0xCC; 8]).unwrap();
    for _ in 0..2 {
        assert_eq!(di.data(&m, kf, 24, OUT, 8, 0), Ok(u64::from(INPUTLOST)));
    }
    assert_eq!(state(&mut di, &m, kf, 256).0, INPUTLOST);
    assert_eq!(lo(di.poll(kf)), INPUTLOST);
    assert_eq!(m.read_vec(OUT, 8).unwrap(), [0xCC; 8]);
    assert!(!di.suppresses(Kind::Keyboard, &focus(B)));
    // The background keyboard keeps receiving; the lost one records nothing.
    tap(&mut di, KEY_C, &focus(B));
    assert_eq!(data(&mut di, &m, kb, 8, 0).1, 2);
    // A back in the foreground: still lost (`dl-read-back-*`).
    di.sync_focus(&focus(A), &alive);
    assert_eq!(data(&mut di, &m, kf, 8, 0).0, INPUTLOST);
    assert_eq!(state(&mut di, &m, kf, 256).0, INPUTLOST);
    // The next Acquire resumes with the buffer kept.
    assert_eq!(di.acquire_code(kf), Ok(0));
    let (_, n, r) = data(&mut di, &m, kf, 8, 0);
    assert_eq!((n, r[0].ofs), (2, 0x1E));
    // Lost again; Unacquire answers S_FALSE.
    di.sync_focus(&focus(B), &alive);
    assert_eq!(lo(di.unacquire(kf)), S_FALSE);
    // A failed Acquire turns it into not acquired (`df-fg-acquire-not-fg`).
    di.acquire_code(kf).unwrap();
    tap(&mut di, KEY_B, &focus(A));
    di.sync_focus(&focus(B), &alive);
    assert_eq!(di.acquire(kf, &focus(B)).unwrap().0, ACCESSDENIED);
    assert_eq!(data(&mut di, &m, kf, 8, 0).0, NOTACQUIRED);
    assert_eq!(di.acquire_code(kf), Ok(0));
    assert_eq!(data(&mut di, &m, kf, 8, 0).1, 2, "the B tap before the loss");
    // The window destroyed: lost; the buffer survives a new level.
    let w = 0x7000;
    let alive_w = |h: u64| h == w || h == A;
    assert_eq!(di.unacquire(kf), Ok(0));
    assert_eq!(lo(di.set_coop(kf, CoopWindow::Valid(w), DISCL_FOREGROUND | DISCL_NONEXCLUSIVE)), S_OK);
    assert_eq!(di.acquire(kf, &focus(w)).unwrap().0, S_OK);
    di.feed(Input::Key { dik: KEY_A, down: true }, &focus(w), 1, &alive_w);
    di.feed(Input::Key { dik: KEY_A, down: false }, &focus(w), 2, &alive_w);
    di.sync_focus(&focus(A), &alive);
    assert_eq!(data(&mut di, &m, kf, 8, 0).0, INPUTLOST);
    assert_eq!(di.acquire(kf, &focus(A)).unwrap().0, ACCESSDENIED);
    assert_eq!(data(&mut di, &m, kf, 8, 0).0, NOTACQUIRED);
    assert_eq!(lo(di.set_coop(kf, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_NONEXCLUSIVE)), S_OK);
    assert_eq!(di.acquire_code(kf), Ok(0));
    assert_eq!(data(&mut di, &m, kf, 8, 0).1, 2, "`dl-w-read-a`");
    // A window that is gone though still named foreground loses the device.
    di.sync_focus(&focus(A), &|_| false);
    assert_eq!(lo(di.poll(kf)), INPUTLOST);
}

#[test]
fn background_devices_get_input_only_while_the_process_has_the_focus_or_pointer() {
    let (m, mut di) = (mem(), DirectInput::default());
    let kb = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(set_format(&mut di, &m, kb, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(set_dword(&mut di, &m, kb, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 8), S_OK);
    di.acquire_code(kb).unwrap();
    tap(&mut di, KEY_A, &Focus { foreground: 0, keyboard: false, pointer: false });
    assert_eq!(data(&mut di, &m, kb, 8, 0).1, 0);
    tap(&mut di, KEY_A, &Focus { foreground: 0, keyboard: false, pointer: true });
    assert_eq!(data(&mut di, &m, kb, 8, 0).1, 2);
}

#[test]
fn keys_held_at_acquire_read_down_and_a_lost_keyboard_releases_them() {
    let (m, mut di) = (mem(), DirectInput::default());
    let f = focus(A);
    key(&mut di, KEY_A, true, &f, 1);
    let k = keyboard(&mut di, &m, 8);
    assert_eq!(state(&mut di, &m, k, 256).1[0x1E], 0x80);
    di.keyboard_reset();
    assert_eq!(state(&mut di, &m, k, 256).1[0x1E], 0);
    key(&mut di, KEY_A, true, &f, 2);
    assert_eq!(data(&mut di, &m, k, 8, 0).1, 1, "not a repeat after the reset");
}

// ------------------------------------------------------------ notification

#[test]
fn event_notification_follows_data_notify() {
    let (m, mut di) = (mem(), DirectInput::default());
    let engine = Engine::new();
    let event = |manual| Notify { engine: engine.clone(), event: engine.create_event(manual, false).unwrap() };
    let (ev, ev2) = (event(false), event(false));
    let signaled = |n: &Notify| {
        let s = engine.read_event(&n.event).unwrap().1;
        engine.reset_event(&n.event).unwrap();
        s
    };
    let k = create(&mut di, &m, &GUID_SYS_KEYBOARD, false);
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &keyboard_format()), S_OK);
    assert_eq!(lo(di.set_coop(k, CoopWindow::Valid(A), DISCL_FOREGROUND | DISCL_NONEXCLUSIVE)), S_OK);
    assert_eq!(set_dword(&mut di, &m, k, DIPROP_BUFFERSIZE, 0, DIPH_DEVICE, 8), S_OK);
    assert_eq!(lo(di.notify(k, NotifyArg::Event(ev.clone()))), S_OK);
    // Any handle is refused while one is set, the same one included.
    assert_eq!(lo(di.notify(k, NotifyArg::Event(ev.clone()))), ACCESSDENIED);
    assert_eq!(lo(di.notify(k, NotifyArg::Event(ev2.clone()))), ACCESSDENIED);
    assert_eq!(di.acquire_code(k), Ok(0));
    assert!(!signaled(&ev), "Acquire does not set it");
    let f = focus(A);
    key(&mut di, KEY_A, true, &f, 1);
    assert!(signaled(&ev));
    assert!(!signaled(&ev));
    key(&mut di, KEY_A, false, &f, 2);
    assert!(signaled(&ev));
    // A key the format leaves out changes nothing: no signal.
    let mut short = keyboard_format();
    short.truncate(0x20);
    assert_eq!(lo(di.notify(k, NotifyArg::Event(ev2.clone()))), ACQUIRED);
    assert_eq!(lo(di.notify(k, NotifyArg::Clear)), ACQUIRED);
    assert_eq!(lo(di.unacquire(k)), S_OK);
    assert!(!signaled(&ev), "Unacquire does not set it");
    assert_eq!(set_format(&mut di, &m, k, DIDF_RELAXIS, 256, &short), S_OK);
    di.acquire_code(k).unwrap();
    tap(&mut di, KEY_B, &f);
    assert!(!signaled(&ev));
    di.unacquire(k).unwrap();
    assert_eq!(lo(di.notify(k, NotifyArg::Clear)), S_OK);
    assert_eq!(lo(di.notify(k, NotifyArg::Clear)), S_OK);
    assert_eq!(lo(di.notify(k, NotifyArg::Invalid)), E_HANDLE);
    di.acquire_code(k).unwrap();
    tap(&mut di, KEY_A, &f);
    assert!(!signaled(&ev), "cleared");
    // The device holds the object: it lives on with the device's reference.
    di.unacquire(k).unwrap();
    assert_eq!(lo(di.notify(k, NotifyArg::Event(event(true)))), S_OK);
    assert_eq!(lo(di.close(k)), S_OK);
}

// Game controllers (D462) live in their own file.
#[path = "controller_tests.rs"]
mod controllers;
