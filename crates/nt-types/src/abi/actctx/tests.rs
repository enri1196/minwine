//! Each struct against today's code (D689 §3, the plan's §6 "Bytes a
//! program sees"): a struct written whole stores exactly the bytes today's
//! field-by-field writer stores, a partial struct written field by field up
//! to `cbSize` touches the bytes today's writer touches, and a struct read
//! whole finds each field where today's reader reads it. "Today's" writers
//! and readers are copies of ntdll's, kernelbase's and the host's code at
//! 50b10a25, over a byte buffer, with their literal offsets.

extern crate std;

use std::vec;
use std::vec::Vec;

use super::*;
use crate::sync::CLIENT_ID_SIZE;
use crate::sync::thread::{ATTRIBUTE_CLIENT_ID, ATTRIBUTE_TEB_ADDRESS};

/// A program's buffer: today's `write_u32`, `write_u64` and `ptr::fill`
/// over it. It starts as 0xAA, so a byte nobody writes shows.
struct Mem(Vec<u8>);

impl Mem {
    fn new(n: usize) -> Mem {
        Mem(vec![0xAA; n])
    }

    fn w32(&mut self, at: u64, v: u32) {
        self.0[at as usize..at as usize + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn w64(&mut self, at: u64, v: u64) {
        self.0[at as usize..at as usize + 8].copy_from_slice(&v.to_le_bytes());
    }

    fn fill(&mut self, at: u64, n: u64, v: u8) {
        self.0[at as usize..(at + n) as usize].fill(v);
    }

    fn r32(&self, at: usize) -> u32 {
        u32::from_le_bytes(self.0[at..at + 4].try_into().unwrap())
    }

    fn r64(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.0[at..at + 8].try_into().unwrap())
    }
}

/// `v` written whole at the start of an `n`-byte buffer of 0xAA.
fn whole<T: Plain>(v: &T, n: usize) -> Vec<u8> {
    let mut b = vec![0xAA; n];
    v.write_to(&mut b);
    b
}

#[test]
fn the_stack_is_todays_zeroed_block_with_its_three_fields() {
    for (flags, id) in [(2, 1), (0, 7), (2, 0x0FFF_FFFF)] {
        // ntdll `stack`: `HeapBlock::new_zeroed(st::SIZE)`, then FLAGS,
        // NEXT_SEQ and ID.
        let mut today = Mem::new(0x28);
        today.fill(0, 0x28, 0);
        today.w32(0x18, flags);
        today.w32(0x1C, 1);
        today.w32(0x20, id);
        let s = ActivationContextStack { flags, next_cookie_sequence_number: 1, stack_id: id, ..Default::default() };
        assert_eq!(whole(&s, 0x28), today.0);
    }
    // `push` then writes ACTIVE and NEXT_SEQ alone: the fields at 0 and 0x1C.
    assert_eq!(offset_of!(ActivationContextStack, active_frame), 0);
    assert_eq!(offset_of!(ActivationContextStack, next_cookie_sequence_number), 0x1C);
}

#[test]
fn a_frame_is_todays_three_fields_and_a_zero_word_with_the_cookie_after_it() {
    use frame_flags::*;
    for (prev, ctx, flags) in [
        (0, 0x1234_5000, OBSERVED_PUSHED),
        (0x7000_0010, 0x1234_5000, OBSERVED_INHERITED),
        (0x7000_0010, 0, OBSERVED_INIT_ROUTINE),
    ] {
        // ntdll `push` and `push_init_frame` over a 0x20-byte frame block.
        let mut today = Mem::new(0x20);
        today.w64(0, prev);
        today.w64(8, ctx);
        today.w32(0x10, flags);
        today.w32(0x10 + 4, 0);
        let f =
            RtlActivationContextStackFrame { previous: prev, activation_context: ctx, flags, _pad: Default::default() };
        let mut b = whole(&f, 0x20);
        assert_eq!(&b[0x18..], &[0xAA; 8], "the cookie's word is not the frame's");
        today.w64(0x18, 0x1000_0001_0000_0002);
        b[0x18..].copy_from_slice(&0x1000_0001_0000_0002u64.to_le_bytes());
        assert_eq!(b, today.0);
    }
    // ntdll `fr`'s values.
    assert_eq!((RELEASE_ON_DEACTIVATION, NO_DEACTIVATE), (0x1, 0x2));
    assert_eq!((OBSERVED_PUSHED, OBSERVED_INHERITED, OBSERVED_INIT_ROUTINE), (0x28, 0x2B, 0x20));
}

#[test]
fn the_basic_answer_is_the_handle_and_a_zero_word() {
    for handle in [0, 0x0000_1234_5678_9000] {
        let mut today = Mem::new(24);
        today.w64(0, handle);
        today.w64(8, 0);
        let a = ActivationContextBasicInformation { act_ctx: handle, ..Default::default() };
        assert_eq!(whole(&a, 24), today.0);
    }
}

/// ntdll `detailed`'s fixed part when the buffer fits, with the root's
/// manifest and directory lengths in bytes.
fn detailed_today(buf: u64, count: u32, man_len: u32, dir_len: u32) -> Mem {
    let mut m = Mem::new(72);
    m.fill(0, 64, 0);
    m.w32(4, 1);
    m.w32(8, count);
    m.w32(12, 2);
    m.w32(16, man_len / 2);
    m.w32(20, 1);
    m.w32(28, 2);
    m.w32(32, dir_len / 2 + 1);
    m.w64(40, buf + 64);
    let d = buf + 64 + man_len as u64 + 2;
    m.w64(56, d);
    m
}

#[test]
fn the_detailed_answer_matches_todays_writer() {
    for (buf, count, man_len, dir_len) in [(0x10_0000, 1, 40, 20), (0x7FFF_0000_1000, 3, 0, 2), (0x2000, 9, 520, 518)] {
        let a = ActivationContextDetailedInformation {
            format_version: 1,
            assembly_count: count,
            root_manifest_path_type: 2,
            root_manifest_path_chars: man_len / 2,
            root_configuration_path_type: 1,
            app_dir_path_type: 2,
            app_dir_path_chars: dir_len / 2 + 1,
            root_manifest_path: buf + 64,
            app_dir_path: buf + 64 + man_len as u64 + 2,
            ..Default::default()
        };
        assert_eq!(whole(&a, 72), detailed_today(buf, count, man_len, dir_len).0);
    }
    // Without a context: 64 zero bytes.
    let mut today = Mem::new(72);
    today.fill(0, 64, 0);
    assert_eq!(whole(&ActivationContextDetailedInformation::default(), 72), today.0);
}

/// ntdll `assembly`'s fixed part when the buffer fits.
fn assembly_today(buf: u64, root: bool, id_len: u32, man_len: u32, dir_len: u32) -> Mem {
    let mut m = Mem::new(112);
    m.fill(0, 104, 0);
    m.w32(0, if root { 0x11 } else { 0 });
    m.w32(4, id_len);
    m.w32(8, 2);
    m.w32(12, man_len);
    m.w32(24, 1);
    m.w32(44, 1);
    m.w32(60, if root { 0 } else { dir_len });
    let (id, man) = (id_len as u64 + 2, man_len as u64 + 2);
    let s = buf + 104;
    m.w64(64, s);
    m.w64(72, s + id);
    if !root {
        m.w64(88, s + id + man);
    }
    m
}

#[test]
fn the_assembly_answer_matches_todays_writer() {
    for (buf, root, id_len, man_len, dir_len) in
        [(0x10_0000, true, 120, 40, 20), (0x10_0000, false, 200, 64, 30), (0x7FFF_0000_1000, false, 0, 0, 0)]
    {
        let (id, man) = (id_len as u64 + 2, man_len as u64 + 2);
        let s = buf + 104;
        let a = ActivationContextAssemblyDetailedInformation {
            flags: if root { 0x11 } else { 0 },
            encoded_assembly_identity_length: id_len,
            manifest_path_type: 2,
            manifest_path_length: man_len,
            policy_path_type: 1,
            manifest_version_major: 1,
            assembly_directory_name_length: if root { 0 } else { dir_len },
            assembly_encoded_assembly_identity: s,
            assembly_manifest_path: s + id,
            assembly_directory_name: if root { 0 } else { s + id + man },
            ..Default::default()
        };
        assert_eq!(whole(&a, 112), assembly_today(buf, root, id_len, man_len, dir_len).0);
    }
}

#[test]
fn the_run_level_and_compatibility_answers_match_todays_writer() {
    for (level, ui) in [(0, 0), (2, 1), (3, 0)] {
        let mut today = Mem::new(16);
        today.w32(0, 0);
        today.w32(4, level);
        today.w32(8, ui);
        let a = ActivationContextRunLevelInformation { flags: 0, run_level: level, ui_access: ui };
        assert_eq!(whole(&a, 16), today.0);
    }
    for count in [0, 1, 4] {
        let mut today = Mem::new(16);
        today.w32(0, count);
        today.w32(4, 0);
        let a = ActivationContextCompatibilityInformation { element_count: count, _pad: 0 };
        assert_eq!(whole(&a, 16), today.0, "the elements start at 8");
    }
}

/// The values a section lookup answers with.
struct Found {
    data: u64,
    len: u32,
    section: u64,
    section_len: u32,
    handle: u64,
    roster: u32,
    /// The GUID lookup's compiled context, as section global data.
    global: Option<(u64, u32)>,
}

const FOUND: [Found; 2] = [
    Found { data: 0x10_0040, len: 20, section: 0x10_0010, section_len: 300, handle: 0, roster: 1, global: None },
    Found {
        data: 0x7FFF_0000_2040,
        len: 40,
        section: 0x7FFF_0000_2000,
        section_len: 800,
        handle: 0x0000_1234_5678_9000,
        roster: 2,
        global: Some((0x7FFF_0000_0000, 0x1234)),
    },
];

/// ntdll `fill_keyed` (and the GUID lookup's two writes after it) into a
/// program's buffer whose `cbSize` is `size`.
fn keyed_today(size: u32, f: &Found) -> Mem {
    let mut m = Mem::new(120);
    m.w32(0, size);
    let size = m.r32(0) as u64;
    m.w32(4, 1);
    m.w64(8, f.data);
    m.w32(16, f.len);
    m.w64(24, 0);
    m.w32(32, 0);
    m.w64(40, f.section);
    m.w32(48, f.section_len);
    m.w64(56, f.handle);
    if size >= 68 {
        m.w32(64, f.roster);
    }
    if size >= 72 {
        m.w32(68, 0);
    }
    if let Some((base, len)) = f.global {
        m.w64(24, base);
        m.w32(32, len);
    }
    m
}

/// The same answer written field by field through the struct's offsets,
/// up to `cbSize` (D689 §4), as ntdll's `field!` projections will.
fn keyed_by_field(size: u32, f: &Found) -> Vec<u8> {
    type K = ActCtxSectionKeyedData;
    let mut b = vec![0xAA; 120];
    let mut put = |at: usize, v: &dyn Fn(&mut [u8])| v(&mut b[at..]);
    put(offset_of!(K, cb_size), &|o| size.write_to(o));
    put(offset_of!(K, data_format_version), &|o| 1u32.write_to(o));
    put(offset_of!(K, data), &|o| f.data.write_to(o));
    put(offset_of!(K, length), &|o| f.len.write_to(o));
    let (global, global_len) = f.global.unwrap_or((0, 0));
    put(offset_of!(K, section_global_data), &|o| global.write_to(o));
    put(offset_of!(K, section_global_data_length), &|o| global_len.write_to(o));
    put(offset_of!(K, section_base), &|o| f.section.write_to(o));
    put(offset_of!(K, section_total_length), &|o| f.section_len.write_to(o));
    put(offset_of!(K, act_ctx), &|o| f.handle.write_to(o));
    if size >= K::SIZE_TO_ASSEMBLY_ROSTER_INDEX {
        put(offset_of!(K, assembly_roster_index), &|o| f.roster.write_to(o));
    }
    if size >= K::SIZE_TO_FLAGS {
        put(offset_of!(K, flags), &|o| 0u32.write_to(o));
    }
    b
}

#[test]
fn keyed_data_is_written_where_and_as_far_as_today() {
    type K = ActCtxSectionKeyedData;
    assert_eq!((K::SIZE_TO_ACT_CTX, K::SIZE_TO_ASSEMBLY_ROSTER_INDEX, K::SIZE_TO_FLAGS), (0x40, 68, 72));
    assert_eq!(offset_of!(K, assembly_metadata), 0x48, "combase's form ends where the metadata starts");
    for f in &FOUND {
        for size in [0x40, 66, 68, 70, 72, 0x48 + 8, 112] {
            let today = keyed_today(size, f);
            assert_eq!(keyed_by_field(size, f), today.0, "cbSize {size}");
            // Bytes neither writes: the holes and the metadata.
            assert_eq!(today.0[20..24], [0xAA; 4]);
            assert_eq!(today.0[72..], [0xAA; 48]);
        }
    }
}

#[test]
fn keyed_data_reads_where_combase_and_comctl32_read() {
    let f = &FOUND[1];
    let mut m = keyed_today(112, f);
    m.fill(72, 40, 0);
    m.w64(72 + 8, 0x5000);
    let k = ActCtxSectionKeyedData::read_from(&m.0).unwrap();
    // combase `from_context`/`guid.rs`: data[8..16], [16..20], [24..32], [32..36].
    assert_eq!((k.data, k.length), (m.r64(8), m.r32(16)));
    assert_eq!((k.section_global_data, k.section_global_data_length), (m.r64(24), m.r32(32)));
    // comctl32: data[56..64] in the 112-byte form.
    assert_eq!(k.act_ctx, m.r64(56));
    assert_eq!(k.assembly_metadata.section_base, 0x5000);
}

/// A 56-byte `ACTCTX` whose every byte differs.
fn actctx_bytes() -> Vec<u8> {
    (0..56u8).map(|i| i.wrapping_mul(37).wrapping_add(11)).collect()
}

#[test]
fn actctxw_fields_are_where_create_reads_them() {
    let b = actctx_bytes();
    let m = Mem(b.clone());
    let a = ActCtxW::read_from(&b).unwrap();
    // kernelbase `create`: actctx, +4, +8, +24, +32.
    assert_eq!((a.cb_size, a.flags, a.source), (m.r32(0), m.r32(4), m.r64(8)));
    assert_eq!((a.assembly_directory, a.resource_name), (m.r64(24), m.r64(32)));
    assert_eq!(whole(&a, 56), b);
}

#[test]
fn actctxa_is_todays_seven_words() {
    let b = actctx_bytes();
    // kernelbase `CreateActCtxA`: `w[i] = read_u64(actctx + 8 * i)`.
    let w: Vec<u64> = (0..7).map(|i| Mem(b.clone()).r64(8 * i)).collect();
    let a = ActCtxA::read_from(&b).unwrap();
    assert_eq!(whole(&a, 56), b, "one read keeps every byte the seven words held");
    assert_eq!((a.source, a.assembly_directory, a.resource_name, a.application_name), (w[1], w[3], w[4], w[5]));
    assert_eq!(a.module, w[6]);
}

#[test]
fn attribute_lists_are_todays_arrays() {
    let (cid, teb) = (0x7FFF_0000_1000u64, 0x7FFF_0000_2000u64);
    let client_id = PsAttribute { attribute: ATTRIBUTE_CLIENT_ID, size: 16, value: cid, return_length: 0 };
    // kernelbase `CreateRemoteThreadEx`: `[8 + 32, CLIENT_ID, 16, cid, 0, 0,
    // 0, 0, 0]`, and with the TEB `list[0] += 32` and words 5 to 7.
    let mut list = [8 + 32, ATTRIBUTE_CLIENT_ID, 16, cid, 0, 0, 0, 0, 0];
    let one = PsAttributeList { total_length: 40, attributes: [client_id, PsAttribute::default()] };
    assert_eq!(whole(&one, 72), whole(&list, 72));
    list[0] += 32;
    list[5] = ATTRIBUTE_TEB_ADDRESS;
    list[6] = 8;
    list[7] = teb;
    let two = PsAttributeList {
        total_length: 72,
        attributes: [
            client_id,
            PsAttribute { attribute: ATTRIBUTE_TEB_ADDRESS, size: 8, value: teb, return_length: 0 },
        ],
    };
    assert_eq!(whole(&two, 72), whole(&list, 72));
    assert_eq!(PsAttributeList::<2>::read_from(&whole(&list, 72)), Some(two));
    // ntdll `RtlCreateUserThread`: `[40, CLIENT_ID, CLIENT_ID_SIZE, client_id, 0]`.
    let list = [40, ATTRIBUTE_CLIENT_ID, CLIENT_ID_SIZE as u64, cid, 0];
    let one = PsAttributeList { total_length: 40, attributes: [client_id] };
    assert_eq!(whole(&one, 40), whole(&list, 40));
    // The host's `thread_attributes`: 32-byte chunks after `TotalLength`,
    // the attribute, size and value pointer as words 0 to 2.
    let b = whole(&two, 72);
    let chunk = &b[8 + 32..8 + 64];
    let word = |i: usize| u64::from_le_bytes(chunk[8 * i..8 * i + 8].try_into().unwrap());
    assert_eq!((word(0), word(1), word(2)), (ATTRIBUTE_TEB_ADDRESS, 8, teb));
}
