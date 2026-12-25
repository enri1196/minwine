//! `MinwineWindow`'s structures (D1133 rule 7), with hand-written x86 bytes.

use guest_mem::{GuestPtr, VecMemory};
use nt_types::abi::{
    DiDataFormat, DiObjectDataFormat, DiPropPointer, DibSection, MenuItemInfoW, Msg, NcCalcSizeParams, WindowPos,
    WndClassExW,
};

use super::super::{Translated, translate};
use super::*;
use nt_types::{RawCall, Sysno};

const SCRATCH: u64 = 0x10_0000;
const CALL: u64 = 0x2_0000;
const RESULT: u64 = 0x2_0100;
pub(super) const A: u64 = 0x3_0000;
pub(super) const B: u64 = 0x3_1000;

const CTX: super::super::Ctx = super::super::Ctx {
    scratch: SCRATCH,
    scratch_len: 0x1_0000,
    peb64: 0,
    peb32: 0,
    teb32_delta: 0,
    user_max: 0x7FFE_FFFF,
    fs_redirect: true,
};

pub(super) fn mem() -> VecMemory {
    let m = VecMemory::new();
    m.map(SCRATCH, 0x1_0000);
    m.map(CALL, 0x200);
    m.map(A, 0x2000);
    m
}

pub(super) fn words(m: &VecMemory, at: u64, v: &[u32]) {
    m.write(at, &v.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
}

pub(super) fn read_words(m: &VecMemory, at: u64, n: usize) -> Vec<u32> {
    (0..n).map(|i| m.read_pod(GuestPtr::<u32>::new(at).add(i)).unwrap()).collect()
}

/// Translate `operation` with `slots`: the slots the handler sees.
pub(super) fn call(m: &VecMemory, operation: u32, slots: &[u64]) -> (Translated, [u64; 12]) {
    let mut args = [0u64; 12];
    args[..slots.len()].copy_from_slice(slots);
    m.write_pod(GuestPtr::new(CALL), &WindowCall { args }).unwrap();
    let raw = RawCall::new(Sysno::MinwineWindow, &[u64::from(operation), CALL, RESULT]);
    let t = translate(Sysno::MinwineWindow, &raw, &CTX, m).unwrap();
    let seen: WindowCall = m.read_pod(GuestPtr::new(t.call.args[1])).unwrap();
    (t, seen.args)
}

/// The handler answered `value` and `error`; the value the caller reads.
pub(super) fn answer(m: &VecMemory, t: &Translated, value: u64, error: u32) -> (NtStatus, u64) {
    m.write_pod(GuestPtr::new(RESULT), &WindowResult { value, error, reserved: 0 }).unwrap();
    let s = super::super::finish(&t.fixups, NtStatus::SUCCESS, &CTX, m);
    (s, m.read_u64(RESULT).unwrap())
}

#[test]
fn an_operation_without_such_structures_passes_as_it_is() {
    let m = mem();
    let (t, seen) = call(&m, op::CLIENT_RECT, &[0x1_0001, A]);
    assert_eq!((t.call.args[1], seen[1], t.fixups.len()), (CALL, A, 0));
    // So does one whose record cannot be read.
    let raw = RawCall::new(Sysno::MinwineWindow, &[u64::from(op::GET), 0x7000_0000, RESULT]);
    assert_eq!(translate(Sysno::MinwineWindow, &raw, &CTX, &m).unwrap().call.args[1], 0x7000_0000);
}

#[test]
fn a_message_is_written_in_its_28_byte_form() {
    let m = mem();
    m.write(A, &[0xEE; 32]).unwrap();
    let (t, seen) = call(&m, op::GET, &[A, 0, 0, 0, 0, B]);
    assert_eq!(seen[5], B, "minwine's own record");
    let msg = Msg {
        hwnd: 0x1_0001,
        message: 0x100,
        w_param: 0x41,
        l_param: 0xFFFF_FFFF_C001_0001,
        time: 77,
        pt: nt_types::abi::Point { x: -3, y: 9 },
        ..Msg::default()
    };
    m.write_pod(GuestPtr::new(seen[0]), &msg).unwrap();
    assert_eq!(answer(&m, &t, 1, 0), (NtStatus::SUCCESS, 1));
    assert_eq!(read_words(&m, A, 8), [0x1_0001, 0x100, 0x41, 0xC001_0001, 77, -3i32 as u32, 9, 0xEEEE_EEEE]);
}

#[test]
fn nothing_the_handler_left_alone_is_written() {
    let m = mem();
    m.write(A, &[0xEE; 28]).unwrap();
    let (t, _) = call(&m, op::PEEK, &[A, 0, 0, 0, 0, B]);
    // Not even to memory that has gone since.
    assert_eq!(answer(&m, &t, 0, 0), (NtStatus::SUCCESS, 0));
    assert_eq!(m.read_u32(A).unwrap(), 0xEEEE_EEEE);
}

#[test]
fn a_class_is_registered_from_48_bytes_and_other_sizes_are_refused() {
    let m = mem();
    words(&m, A, &[48, 3, 0x40_1000, 0, 0, 0x40_0000, 0, 0x2001_0002, 6, 0, 0x40_3000, 0]);
    let (t, seen) = call(&m, op::REGISTER, &[A]);
    let c: WndClassExW = m.read_pod(GuestPtr::new(seen[0])).unwrap();
    assert_eq!((c.cb_size, c.style, c.wnd_proc, c.instance), (80, 3, 0x40_1000, 0x40_0000));
    assert_eq!((c.cursor, c.background, c.class_name), (0x2001_0002, 6, 0x40_3000));
    assert_eq!(answer(&m, &t, 0xC000, 0).0, NtStatus::SUCCESS);
    assert_eq!(m.read_u32(A).unwrap(), 48);
    // The x64 size from 32-bit code is as wrong as any other.
    for bad in [0, 40, 80] {
        words(&m, A, &[bad]);
        let (_, seen) = call(&m, op::REGISTER, &[A]);
        assert_eq!(m.read_u32(seen[0]).unwrap(), 0);
    }
}

#[test]
fn nccalcsize_params_name_the_callers_windowpos() {
    let m = mem();
    words(&m, A, &[0x1_0001, u32::MAX, 1, 2, 30, 40, 0x14]);
    let (t, seen) = call(&m, op::POS_CALC, &[A, 0, B]);
    let p: WindowPos = m.read_pod(GuestPtr::new(seen[0])).unwrap();
    assert_eq!((p.hwnd, p.hwnd_insert_after), (0x1_0001, u64::MAX), "HWND_TOPMOST is sign-extended");
    let n = NcCalcSizeParams { lppos: seen[0], ..NcCalcSizeParams::default() };
    m.write_pod(GuestPtr::new(seen[2]), &n).unwrap();
    assert_eq!(answer(&m, &t, 0, 0).0, NtStatus::SUCCESS);
    assert_eq!(read_words(&m, B, 13)[12], A as u32);
}

#[test]
fn a_menu_item_record_keeps_its_own_size() {
    let m = mem();
    for (cb, cb64) in [(48u32, 80), (44, 72), (80, 0)] {
        words(&m, A, &[cb, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x55, 0xEEEE_EEEE]);
        let (t, seen) = call(&m, op::MENU, &[op::menu::GET_ITEM, 0x1001_0001, 0, 1, A]);
        let mut i: MenuItemInfoW = m.read_pod(GuestPtr::new(seen[4])).unwrap();
        assert_eq!(i.cb_size, cb64);
        if cb64 == 0 {
            continue;
        }
        (i.item_data, i.bmp_item) = (0x1234_5678, 0x99);
        m.write_pod(GuestPtr::new(seen[4]), &i).unwrap();
        assert_eq!(answer(&m, &t, 1, 0).0, NtStatus::SUCCESS);
        let w = read_words(&m, A, 13);
        assert_eq!((w[0], w[8], w[12]), (cb, 0x1234_5678, 0xEEEE_EEEE));
        // Without room for hbmpItem it stays.
        assert_eq!(w[11], if cb == 48 { 0x99 } else { 0x55 });
    }
}

#[test]
fn an_object_answers_its_x86_size() {
    let m = mem();
    let (bitmap, brush, pen) = (0x105_0010, 0x110_0011, 0x130_0012);
    // The size alone.
    let (t, seen) = call(&m, op::GDI_OBJECT, &[bitmap, 0, 0, 0]);
    assert_eq!(seen[2], 0);
    assert_eq!(answer(&m, &t, 32, 0).1, 24);
    // A DIBSECTION, in a buffer that holds its x86 form.
    let (t, seen) = call(&m, op::GDI_OBJECT, &[bitmap, 84, A, 0]);
    assert_eq!(seen[1], 104);
    let mut d = DibSection { section: 0x44, offset: 7, ..DibSection::default() };
    (d.bm.width, d.bm.bits) = (5, 0x77_0000);
    m.write_pod(GuestPtr::new(seen[2]), &d).unwrap();
    assert_eq!(answer(&m, &t, 104, 0).1, 84);
    let w = read_words(&m, A, 21);
    assert_eq!((w[1], w[5], w[19], w[20]), (5, 0x77_0000, 0x44, 7));
    // A smaller one gets the BITMAP, one too small for that nothing.
    assert_eq!(call(&m, op::GDI_OBJECT, &[bitmap, 24, A, 0]).1[1], 32);
    assert_eq!(call(&m, op::GDI_OBJECT, &[bitmap, 23, A, 0]).1[1], 1);
    // A brush copies what fits and answers its size.
    let (t, seen) = call(&m, op::GDI_OBJECT, &[brush, 8, B, 0]);
    words(&m, seen[2], &[2, 0xFF, 4, 0]);
    words(&m, B, &[0, 0, 0xEE]);
    assert_eq!(answer(&m, &t, 16, 0).1, 12);
    assert_eq!(read_words(&m, B, 3), [2, 0xFF, 0xEE]);
    // LOGPEN is the same in both.
    assert!(call(&m, op::GDI_OBJECT, &[pen, 16, A, 0]).0.fixups.is_empty());
}

#[test]
fn an_extended_pen_keeps_its_style_entries() {
    let m = mem();
    let (t, seen) = call(&m, op::GDI_OBJECT, &[0x150_0010, 32, A, 0]);
    assert_eq!(seen[1], 36);
    // Style, width, brush, colour, an 8-byte hatch, two entries.
    words(&m, seen[2], &[0x1_0007, 3, 0, 0xFF, 6, 0, 2, 11, 12]);
    assert_eq!(answer(&m, &t, 36, 0).1, 32);
    assert_eq!(read_words(&m, A, 8), [0x1_0007, 3, 0, 0xFF, 6, 2, 11, 12]);
}

#[test]
fn wait_handles_and_layouts_change_width() {
    let m = mem();
    words(&m, A, &[0x44, 0xFFFF_FFFE]);
    let (_, seen) = call(&m, op::MSGWAIT, &[2, A, 0, 0xFF, 0]);
    assert_eq!(read_words(&m, seen[1], 4), [0x44, 0, u32::MAX - 1, u32::MAX]);
    let (t, seen) = call(&m, op::KEYBOARD, &[op::keyboard::LAYOUT_LIST, 3, B]);
    m.write(seen[2], &0x0409_0409u64.to_le_bytes()).unwrap();
    words(&m, B, &[0, 0xEE]);
    assert_eq!(answer(&m, &t, 1, 0), (NtStatus::SUCCESS, 1));
    assert_eq!(read_words(&m, B, 2), [0x0409_0409, 0xEE], "one entry");
}

#[test]
fn raw_input_is_8_bytes_shorter() {
    let m = mem();
    let raw = |size: u64, data: u64| [op::mouse::RAW_DATA, 0x5, 0x1000_0003, data, A, size];
    // The size: the thunk's header is 8 bytes longer.
    words(&m, A, &[0]);
    let (t, seen) = call(&m, op::MOUSE, &raw(16, 0));
    assert_eq!(seen[5], 24);
    words(&m, seen[4], &[48]);
    assert_eq!(answer(&m, &t, 0, 0).1, 0);
    assert_eq!(m.read_u32(A).unwrap(), 40);
    // The data.
    let (t, seen) = call(&m, op::MOUSE, &raw(16, B));
    assert_eq!(m.read_u32(seen[4]).unwrap(), 48);
    let mut x64 = vec![0, 48, 0x1_003B, 0, 1, 0];
    x64.extend([0xD0D0; 6]);
    words(&m, seen[3], &x64);
    assert_eq!(answer(&m, &t, 48, 0).1, 40);
    assert_eq!(read_words(&m, B, 5), [0, 40, 0x1_003B, 1, 0xD0D0]);
    // The x64 header size from 32-bit code is refused.
    assert_eq!(call(&m, op::MOUSE, &raw(24, B)).1[5], 0);
}

#[test]
fn registrations_and_the_device_list_change_their_entries() {
    let m = mem();
    words(&m, A, &[0x0002_0001, 0x100, 0x1_0001, 0x0006_0001, 0, 0]);
    let (_, seen) = call(&m, op::MOUSE, &[op::mouse::RAW_REGISTER, A, 2, 12]);
    assert_eq!(seen[3], 16);
    assert_eq!(read_words(&m, seen[1], 8), [0x0002_0001, 0x100, 0x1_0001, 0, 0x0006_0001, 0, 0, 0]);
    words(&m, A, &[4]);
    let (t, seen) = call(&m, op::MOUSE, &[op::mouse::RAW_DEVICES, B, A, 8]);
    words(&m, seen[1], &[0x1_003B, 0, 0, 0, 0x1_003D, 0, 1, 0]);
    assert_eq!(answer(&m, &t, 2, 0).1, 2);
    assert_eq!(read_words(&m, B, 4), [0x1_003B, 0, 0x1_003D, 1]);
}

#[test]
fn a_low_level_event_takes_its_hooks_form() {
    let m = mem();
    let (t, seen) = call(&m, op::HOOK, &[op::hook::LL_EVENT, 1, A]);
    words(&m, seen[2], &[5, 6, 7, 0, 99, 0, 0x55, 0]);
    assert_eq!(answer(&m, &t, 14 << 32 | 0x200, 0).0, NtStatus::SUCCESS);
    assert_eq!(read_words(&m, A, 6), [5, 6, 7, 0, 99, 0x55]);
    let (t, seen) = call(&m, op::HOOK, &[op::hook::LL_EVENT, 1, A]);
    words(&m, seen[2], &[0x41, 30, 0, 99, 0x66, 0]);
    assert_eq!(answer(&m, &t, 13 << 32 | 0x100, 0).0, NtStatus::SUCCESS);
    assert_eq!(read_words(&m, A, 5), [0x41, 30, 0, 99, 0x66]);
}

#[test]
fn outline_metrics_name_offsets_follow_the_shorter_structure() {
    let m = mem();
    let outline = |cb: u64, out: u64| [op::gdi_text::OUTLINE_METRICS, 0x101_0010, cb, out];
    let (t, _) = call(&m, op::GDI_TEXT, &outline(0, 0));
    assert_eq!(answer(&m, &t, 240, 0).1, 224);
    let (t, seen) = call(&m, op::GDI_TEXT, &outline(224, A));
    let otm = OutlineTextMetricW { size: 240, em_square: 2048, family_name: 232, ..OutlineTextMetricW::default() };
    m.write_pod(GuestPtr::new(seen[3]), &otm).unwrap();
    m.write(seen[3] + 232, b"A\0\0\0B\0\0\0").unwrap();
    assert_eq!(answer(&m, &t, 240, 0).1, 224);
    let out = read_words(&m, A, 55);
    assert_eq!((out[0], out[24], out[50], out[54]), (224, 2048, 216, u32::from(b'A')));
}

#[test]
fn a_directinput_data_format_and_its_objects_are_widened() {
    let m = mem();
    // DIDATAFORMAT: dwSize 24, dwObjSize 16, dwFlags, dwDataSize, dwNumObjs
    // and rgodf; two DIOBJECTDATAFORMATs: pguid, dwOfs, dwType, dwFlags.
    words(&m, A, &[24, 16, 2, 8, 2, B as u32]);
    words(&m, B, &[0x3_1800, 0, 0x80FF_FF03, 0x100, 0, 4, 0x00FF_FF03, 0]);
    let (t, seen) = call(&m, op::DINPUT, &[op::dinput::SET_FORMAT, 7, A]);
    let f: DiDataFormat = m.read_pod(GuestPtr::new(seen[2])).unwrap();
    assert_eq!((f.size, f.obj_size, f.flags, f.data_size, f.num_objs), (32, 24, 2, 8, 2));
    let objects = GuestPtr::<DiObjectDataFormat>::new(f.objects);
    let [a, b] = [0, 1].map(|i| m.read_pod(objects.add(i)).unwrap());
    assert_eq!((a.guid, a.ofs, a.ty, a.flags), (0x3_1800, 0, 0x80FF_FF03, 0x100));
    assert_eq!((b.guid, b.ofs, b.ty, b.flags), (0, 4, 0x00FF_FF03, 0));
    // Nothing of the caller's changes.
    assert_eq!(answer(&m, &t, 0, 0), (NtStatus::SUCCESS, 0));
    assert_eq!(read_words(&m, A, 6), [24, 16, 2, 8, 2, B as u32]);

    // The x64 sizes are not an x86 caller's, and an array that cannot be
    // read stays where it is.
    words(&m, A, &[32, 24, 2, 8, 2, 0x7000_0000]);
    let (_, seen) = call(&m, op::DINPUT, &[op::dinput::SET_FORMAT, 7, A]);
    let f: DiDataFormat = m.read_pod(GuestPtr::new(seen[2])).unwrap();
    assert_eq!((f.size, f.obj_size, f.objects), (0, 0, 0x7000_0000));
    assert_eq!(call(&m, op::DINPUT, &[op::dinput::SET_FORMAT, 7, 0]).1[2], 0);
    assert_eq!(call(&m, op::DINPUT, &[op::dinput::SET_FORMAT, 7, 0x7000_0000]).1[2], 0x7000_0000);
}

#[test]
fn directinputs_app_data_property_is_20_bytes() {
    let m = mem();
    words(&m, A, &[20, 16, 4, 1, 0xDEAD_BEEF, 0x5555_5555]);
    let (_, seen) = call(&m, op::DINPUT, &[op::dinput::SET_PROP, 7, DIPROP_APPDATA, A]);
    let p: DiPropPointer = m.read_pod(GuestPtr::new(seen[3])).unwrap();
    assert_eq!((p.header.size, p.header.header_size, p.header.obj, p.header.how, p.data), (24, 16, 4, 1, 0xDEAD_BEEF));

    let (t, seen) = call(&m, op::DINPUT, &[op::dinput::GET_PROP, 7, DIPROP_APPDATA, A, B]);
    let mut p: DiPropPointer = m.read_pod(GuestPtr::new(seen[3])).unwrap();
    assert_eq!((p.header.size, seen[4] != B), (24, true));
    p.data = 0xFFFF_FFFF_8000_0001;
    m.write_pod(GuestPtr::new(seen[4]), &p).unwrap();
    assert_eq!(answer(&m, &t, 0, 0).0, NtStatus::SUCCESS);
    assert_eq!(read_words(&m, B, 6), [0, 16, 4, 1, 0x8000_0001, 0]);

    // The x64 size is not an x86 caller's, and the other properties are the
    // same in both widths.
    words(&m, A, &[24]);
    let (_, seen) = call(&m, op::DINPUT, &[op::dinput::SET_PROP, 7, DIPROP_APPDATA, A]);
    assert_eq!(m.read_u32(seen[3]).unwrap(), 0);
    assert_eq!(call(&m, op::DINPUT, &[op::dinput::GET_PROP, 7, 1, A, B]).1[3..5], [A, B]);
}
