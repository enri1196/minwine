//! A container built from the typed layouts, read back.

extern crate std;
use std::vec::Vec;

use super::*;
use nt_types::abi::{DxbcChunk, DxbcHeader};

fn bytes<T: Plain>(v: T) -> Vec<u8> {
    let mut out = std::vec![0u8; T::SIZE];
    v.write_to(&mut out);
    out
}

fn words(w: &[u32]) -> Vec<u8> {
    w.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// A container of `chunks`.
fn container(chunks: &[(FourCc, Vec<u8>)]) -> Vec<u8> {
    let table = DxbcHeader::SIZE + 4 * chunks.len();
    let mut body = Vec::new();
    let mut offsets = Vec::new();
    for (code, data) in chunks {
        offsets.push((table + body.len()) as u32);
        body.extend(bytes(DxbcChunk { fourcc: *code, size: data.len() as u32 }));
        body.extend(data);
    }
    let mut out = bytes(DxbcHeader {
        magic: *b"DXBC",
        checksum: [0; 4],
        one: 1,
        total_size: (table + body.len()) as u32,
        chunk_count: chunks.len() as u32,
    });
    out.extend(words(&offsets));
    out.extend(body);
    out
}

/// A shader model 5 RDEF: one constant buffer `cb0` of 32 bytes with
/// `world` (a float4x4... here a struct of two float4 members) and
/// `tint` (float4); bindings `cb0` and `tex`; creator "minwine".
fn rdef() -> Vec<u8> {
    let header = RdefHeader::SIZE as u32 + Rd11::SIZE as u32;
    let cb_at = header;
    let binding_at = cb_at + RdefConstantBuffer::SIZE as u32;
    let var_size = (RdefVariable::SIZE + RdefVariable5::SIZE) as u32;
    let var_at = binding_at + 2 * RdefBinding::SIZE as u32;
    let type_size = 36u32;
    let float4_at = var_at + 2 * var_size;
    let struct_at = float4_at + type_size;
    let member_at = struct_at + type_size;
    let strings_at = member_at + 2 * RdefMember::SIZE as u32;
    let names = ["minwine", "cb0", "tex", "world", "tint", "float4", "S", "a", "b"];
    let mut name_at = Vec::new();
    let mut strings = Vec::new();
    for n in names {
        name_at.push(strings_at + strings.len() as u32);
        strings.extend(n.as_bytes());
        strings.push(0);
    }
    let mut out = bytes(RdefHeader {
        cb_count: 1,
        cb_offset: cb_at,
        binding_count: 2,
        binding_offset: binding_at,
        minor: 0,
        major: 5,
        program_type: 0xFFFF,
        flags: 0x100,
        creator_offset: name_at[0],
    });
    out.extend(bytes(Rd11 {
        magic: *b"RD11",
        header_size: 60,
        cb_size: RdefConstantBuffer::SIZE as u32,
        binding_size: RdefBinding::SIZE as u32,
        variable_size: var_size,
        type_size,
        member_size: RdefMember::SIZE as u32,
        interface_slots: 0,
    }));
    out.extend(bytes(RdefConstantBuffer {
        name_offset: name_at[1],
        variable_count: 2,
        variable_offset: var_at,
        size: 48,
        flags: 0,
        kind: 0,
    }));
    out.extend(bytes(RdefBinding {
        name_offset: name_at[1],
        kind: 0,
        return_type: 0,
        dimension: 0,
        samples: 0,
        bind_point: 0,
        bind_count: 1,
        flags: 0,
    }));
    out.extend(bytes(RdefBinding {
        name_offset: name_at[2],
        kind: 2,
        return_type: 5,
        dimension: 4,
        samples: u32::MAX,
        bind_point: 3,
        bind_count: 1,
        flags: 0xC,
    }));
    for (name, start, size, ty) in [(name_at[3], 0, 32, struct_at), (name_at[4], 32, 16, float4_at)] {
        out.extend(bytes(RdefVariable {
            name_offset: name,
            start_offset: start,
            size,
            flags: 2,
            type_offset: ty,
            default_offset: 0,
        }));
        out.extend(bytes(RdefVariable5 {
            start_texture: u32::MAX,
            texture_size: 0,
            start_sampler: u32::MAX,
            sampler_size: 0,
        }));
    }
    let ty = |class: u16, kind: u16, rows, columns, members, member_offset, name| {
        let mut t = bytes(RdefType { class, kind, rows, columns, elements: 0, members, member_offset });
        t.extend(words(&[0, 0, 0, 0, name]));
        t
    };
    out.extend(ty(1, 3, 1, 4, 0, 0, name_at[5]));
    out.extend(ty(5, 0, 1, 8, 2, member_at, name_at[6]));
    out.extend(bytes(RdefMember { name_offset: name_at[7], type_offset: float4_at, offset: 0 }));
    out.extend(bytes(RdefMember { name_offset: name_at[8], type_offset: float4_at, offset: 16 }));
    assert_eq!(out.len() as u32, strings_at);
    out.extend(strings);
    out
}

/// ISG1-style input signature with one element `TEXCOORD1`.
fn isg1() -> Vec<u8> {
    let mut out = bytes(SignatureHeader { count: 1, offset: 8 });
    let name_at = 8 + 32;
    out.extend(words(&[0]));
    out.extend(bytes(SignatureElement {
        name_offset: name_at,
        semantic_index: 1,
        system_value: 0,
        component_type: 3,
        register: 2,
        mask: 0x3,
        rw_mask: 0x3,
        reserved: 0,
    }));
    out.extend(words(&[1]));
    out.extend(b"TEXCOORD\0");
    out
}

fn shex() -> Vec<u8> {
    // cs_5_0: dcl_thread_group 8, 4, 2 (opcode 155, length 4), ret
    // (opcode 62, length 1).
    let version = (5 << 16) | (5 << 4);
    words(&[version, 7, 155 | (4 << 24), 8, 4, 2, 62 | (1 << 24)])
}

fn stat() -> Vec<u8> {
    let mut s = StatChunk { instruction_count: 12, mov_instruction_count: 3, ..StatChunk::default() };
    s.temp_register_count = 4;
    let mut out = bytes(s);
    out.extend(bytes(StatChunk5 { barrier_instructions: 1, ..StatChunk5::default() }));
    out
}

#[test]
fn a_shader_model_5_container_reads_back() {
    let blob = container(&[(*b"RDEF", rdef()), (*b"ISG1", isg1()), (*b"SHEX", shex()), (*b"STAT", stat())]);
    let c = Container::parse(&blob).unwrap();
    assert_eq!(c.len(), blob.len());
    let r = Rdef::new(&c).unwrap();
    let text = |abs: u32| {
        let tail = &blob[abs as usize..];
        &tail[..tail.iter().position(|&b| b == 0).unwrap()]
    };
    assert_eq!(text(r.creator().unwrap()), b"minwine");
    let cb = r.constant_buffer(0).unwrap();
    assert_eq!((cb.variable_count, cb.size), (2, 48));
    assert!(r.constant_buffer(1).is_none());
    let tex = r.binding(1).unwrap();
    assert_eq!((tex.kind, tex.bind_point, tex.dimension), (2, 3, 4));
    assert_eq!(r.binding_named(b"tex"), Some(1));
    assert_eq!(r.constant_buffer_named(b"cb0"), Some(0));
    assert_eq!(r.variable_named(b"tint"), Some((0, 1)));
    let world = r.variable(&cb, 0).unwrap();
    assert_eq!(world.sm5.start_texture, u32::MAX);
    let s = r.type_at(world.base.type_offset).unwrap();
    assert_eq!((s.base.class, s.base.members), (5, 2));
    assert_eq!(text(s.name.unwrap()), b"S");
    let b = r.member(&s.base, 1).unwrap();
    assert_eq!(b.offset, 16);
    assert_eq!(text(r.chunk.string(b.name_offset).unwrap()), b"b");
    let f4 = r.type_at(b.type_offset).unwrap().base;
    assert_eq!((f4.rows, f4.columns), (1, 4));

    let input = Signature::new(&c, Which::Input).unwrap();
    let p = input.parameter(0).unwrap();
    assert_eq!(text(p.name), b"TEXCOORD");
    assert_eq!((p.element.semantic_index, p.element.register, p.stream, p.min_precision), (1, 2, 0, 1));
    assert!(Signature::new(&c, Which::Output).is_none());

    let code = code(&c).unwrap();
    assert_eq!((code.major(), code.minor(), code.version >> 16), (5, 0, 5));
    assert_eq!(code.thread_group, Some([8, 4, 2]));
    let st = super::stat(&c);
    assert_eq!((st.sm4.instruction_count, st.sm4.mov_instruction_count, st.sm5.barrier_instructions), (12, 3, 1));
}

#[test]
fn a_broken_container_is_refused() {
    let mut blob = container(&[(*b"RDEF", rdef())]);
    assert!(Container::parse(&blob[..blob.len() - 1]).is_none(), "shorter than its total size");
    blob[0] = b'X';
    assert!(Container::parse(&blob).is_none(), "no magic");
    let mut bad = container(&[(*b"STAT", stat())]);
    let n = bad.len();
    bad.truncate(n - 4);
    let total = (n - 4) as u32;
    let h = DxbcHeader { magic: *b"DXBC", checksum: [0; 4], one: 1, total_size: total, chunk_count: 1 };
    h.write_to(&mut bad);
    assert!(Container::parse(&bad).is_none(), "a chunk past the end");
}

/// Where the parts of [`rdef`] are in its chunk.
mod place {
    pub const CB: usize = 60;
    pub const BINDING: usize = CB + 24;
    pub const VARIABLE: usize = BINDING + 2 * 32;
    pub const STRUCT: usize = VARIABLE + 2 * 40 + 36;
    pub const MEMBER: usize = STRUCT + 36;
}

/// Whether [`rdef`] with `value` at `at` is sound, each variable and member too.
fn sound_with(at: usize, value: u32) -> bool {
    let mut chunk = rdef();
    chunk[at..at + 4].copy_from_slice(&value.to_le_bytes());
    let blob = container(&[(*b"RDEF", chunk)]);
    let c = Container::parse(&blob).unwrap();
    let r = Rdef::new(&c).unwrap();
    let whole = |v: Variable| {
        let t = r.type_at(v.base.type_offset).unwrap().base;
        r.variable_sound(&v) && (0..u32::from(t.members)).all(|m| r.sound_member(&t, m).is_some())
    };
    r.sound()
        && (0..r.header.cb_count).all(|b| {
            let cb = r.constant_buffer(b).unwrap();
            (0..cb.variable_count)
                .all(|v| r.variable(&cb, v).is_some_and(|v| r.type_at(v.base.type_offset).is_some() && whole(v)))
        })
}

/// What Windows refuses (native run D39, D1506).
#[test]
fn a_claim_past_the_chunk_is_not_sound() {
    use place::*;
    let kept = u32::from_le_bytes(*b"RD11");
    assert!(sound_with(28, kept));
    assert!(sound_with(28, 0x2544_1313), "shader model 5.1");
    for (what, at, value) in [
        ("buffers", 0, 1000),
        ("buffers", 0, u32::MAX),
        ("buffers' place", 4, 0xFFFF_FFF0),
        ("bindings", 8, 1000),
        ("bindings' place", 12, 0xFFFF_FFF0),
        ("creator", 24, 0xFF_FFFF),
        ("a buffer's size", 28 + 8, 0),
        ("a variable's size", 28 + 16, 0),
        ("a variable's size", 28 + 16, u32::MAX),
        ("a buffer's name", CB, 0xFF_FFFF),
        ("variables", CB + 4, 1000),
        ("variables", CB + 4, u32::MAX),
        ("variables' place", CB + 8, 0xFFFF_FF00),
        ("a binding's name", BINDING, 0xFF_FFFF),
        ("a variable's name", VARIABLE, 0xFF_FFFF),
        ("a variable's type", VARIABLE + 16, 0xFF_FFFF),
        ("no type", VARIABLE + 16, 0),
        ("a variable's default", VARIABLE + 20, 0xFF_FFFF),
        ("members", STRUCT + 8, 1000 << 16),
        ("members' place", STRUCT + 12, 0xFF_FFFF),
        ("a member's name", MEMBER, 0xFF_FFFF),
        ("a member's type", MEMBER + 4, 0xFF_FFFF),
    ] {
        assert!(!sound_with(at, value), "{what}: {value:#x}");
    }
}

/// Native run D42.
#[test]
fn an_output_of_a_pixel_shader_goes_by_its_name() {
    assert_eq!(pixel_output(b"SV_Target"), 64);
    assert_eq!(pixel_output(b"sv_depth"), 65);
    assert_eq!(pixel_output(b"SV_Position"), 0);
}

/// The `Aon9` of vs_4_0_level_9_1 and vs_4_0_level_9_3 (native run D42).
#[test]
fn a_shader_for_level_9_says_so() {
    let with = |version| container(&[(*b"Aon9", words(&[24, 0xFFFE_0200, 4, 20, 0, version]))]);
    let level = |blob: &[u8]| level_9(&Container::parse(blob).unwrap());
    assert_eq!(level(&with(0xFFFE_0200)), Some(0x9100));
    assert_eq!(level(&with(0xFFFE_0201)), Some(0x9300));
    assert_eq!(level(&container(&[])), None);
}
