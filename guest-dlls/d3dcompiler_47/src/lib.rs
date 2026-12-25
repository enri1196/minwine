//! Our d3dcompiler_47.dll (M11, D807): `D3DReflect` and the shader
//! reflection interfaces of `d3d11shader.h` (`ID3D11ShaderReflection`,
//! `ID3D11ShaderReflectionConstantBuffer`, `...Variable`, `...Type`). No
//! compiler: a target program imports `D3DReflect` alone.
//!
//! `D3DReflect` copies the program's compiled shader to the process heap
//! and makes a reflection object over the copy; every method reads the
//! copy through `crates/dxbc`, and every name it hands out points into the
//! copy, which lives until the object's last `Release`. The constant
//! buffer, variable and type objects (interfaces without `IUnknown`) are
//! made with it, one block, so their addresses are stable for its life:
//! one per constant buffer, one per variable, and one per type a variable
//! or a structure member has (a member's type carries the member's
//! offset). An index or name that matches nothing gets a shared invalid
//! object whose `GetDesc` answers `E_FAIL`.
//!
//! What Windows answers for invalid arguments, and the STAT fields behind
//! the instruction counts, are inferred (the SDK documents the interfaces,
//! not their errors); `GetBitwiseInstructionCount` answers 0.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

#[allow(dead_code)]
mod imports;

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use dxbc::{Container, Rdef, Signature, Which};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{
    D3d11ShaderBufferDesc, D3d11ShaderDesc, D3d11ShaderInputBindDesc, D3d11ShaderTypeDesc, D3d11ShaderVariableDesc,
    D3d11SignatureParameterDesc, Guid,
};
use nt_types::{Ptr, narrow, wide};

use imports::{HeapBlock, ProcessHeap};

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

const S_OK: u32 = 0;
const S_FALSE: u32 = 1;
const E_FAIL: u32 = 0x8000_4005;
const E_INVALIDARG: u32 = 0x8007_0057;
const E_NOINTERFACE: u32 = 0x8000_4002;
const E_OUTOFMEMORY: u32 = 0x8007_000E;

/// `IID_IUnknown`.
const IID_IUNKNOWN: Guid = Guid { data1: 0, data2: 0, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] };
/// `IID_ID3D11ShaderReflection` (`d3d11shader.h`, d3dcompiler_47's).
const IID_ID3D11_SHADER_REFLECTION: Guid =
    Guid { data1: 0x8d53_6ca1, data2: 0x0cca, data3: 0x4956, data4: [0xa8, 0x37, 0x78, 0x69, 0x63, 0x75, 0x55, 0x84] };

/// `D3D_FEATURE_LEVEL_9_1`, `10_0`, `10_1`, `11_0`.
const LEVEL_9_1: u32 = 0x9100;
const LEVEL_10_0: u32 = 0xa000;
const LEVEL_10_1: u32 = 0xa100;
const LEVEL_11_0: u32 = 0xb000;

/// The most objects one reflection makes (constant buffers, variables and
/// types); a container that would need more is refused.
const MAX_SUBS: usize = 1 << 16;
/// How deep structure members nest before their types are left out.
const MAX_DEPTH: u32 = 32;
/// No sub-object.
const NONE: u32 = u32::MAX;

nt_types::abi_struct! {
    #[layout(size = 56, no_padding)]
    /// A reflection object: a process-heap block whose address the
    /// program holds as its `ID3D11ShaderReflection`.
    #[repr(C)]
    pub struct Reflector {
        /// The vtable: in a 32-bit program its pointer is the low half.
        pub vtbl: u64 = 0,
        /// The reference count, changed atomically.
        pub refs: u64 = 8,
        /// The copy of the compiled shader and its length.
        pub blob: u64 = 16,
        pub len: u64 = 24,
        /// The sub-objects' block and their count.
        pub subs: u64 = 32,
        pub sub_count: u64 = 40,
        /// The index of the first variable sub-object (the constant
        /// buffers' come first, in order).
        pub var_base: u64 = 48,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// A constant buffer, variable or type object. `owner` is 0 for the
    /// invalid objects.
    /// - constant buffer: `a` its index, `b` its first variable's object;
    /// - variable: `a` its buffer, `b` its index, `c` its type's object,
    ///   `d` its buffer's object;
    /// - type: `a` its RDEF offset, `b` the member offset, `c` its first
    ///   member's type object (members are consecutive).
    #[repr(C)]
    pub struct Sub {
        pub vtbl: u64 = 0,
        pub owner: u64 = 8,
        pub a: u32 = 16,
        pub b: u32 = 20,
        pub c: u32 = 24,
        pub d: u32 = 28,
    }
}

const SUB_SIZE: u64 = 32;

/// A [`Reflector`]'s fields, read or written one by one (it is this DLL's
/// own layout, not a `Pod` of `nt_types::abi`).
#[derive(Clone, Copy)]
struct ReflectorFields {
    vtbl: u64,
    refs: u64,
    blob: u64,
    len: u64,
    subs: u64,
    sub_count: u64,
    var_base: u64,
}

fn read_reflector(addr: u64) -> ReflectorFields {
    let p = GuestPtr::<Reflector>::new(addr);
    ReflectorFields {
        vtbl: field!(p, Reflector.vtbl).read(),
        refs: field!(p, Reflector.refs).read(),
        blob: field!(p, Reflector.blob).read(),
        len: field!(p, Reflector.len).read(),
        subs: field!(p, Reflector.subs).read(),
        sub_count: field!(p, Reflector.sub_count).read(),
        var_base: field!(p, Reflector.var_base).read(),
    }
}

fn write_reflector(addr: u64, r: ReflectorFields) {
    let p = GuestPtr::<Reflector>::new(addr);
    field!(p, Reflector.vtbl).write(r.vtbl);
    field!(p, Reflector.refs).write(r.refs);
    field!(p, Reflector.blob).write(r.blob);
    field!(p, Reflector.len).write(r.len);
    field!(p, Reflector.subs).write(r.subs);
    field!(p, Reflector.sub_count).write(r.sub_count);
    field!(p, Reflector.var_base).write(r.var_base);
}

/// A [`Sub`]'s fields.
#[derive(Clone, Copy)]
struct SubFields {
    vtbl: u64,
    owner: u64,
    a: u32,
    b: u32,
    c: u32,
    d: u32,
}

fn read_sub(addr: u64) -> SubFields {
    let p = GuestPtr::<Sub>::new(addr);
    SubFields {
        vtbl: field!(p, Sub.vtbl).read(),
        owner: field!(p, Sub.owner).read(),
        a: field!(p, Sub.a).read(),
        b: field!(p, Sub.b).read(),
        c: field!(p, Sub.c).read(),
        d: field!(p, Sub.d).read(),
    }
}

fn write_sub(addr: u64, s: SubFields) {
    let p = GuestPtr::<Sub>::new(addr);
    field!(p, Sub.vtbl).write(s.vtbl);
    field!(p, Sub.owner).write(s.owner);
    field!(p, Sub.a).write(s.a);
    field!(p, Sub.b).write(s.b);
    field!(p, Sub.c).write(s.c);
    field!(p, Sub.d).write(s.d);
}

/// A method's address, for a vtable.
macro_rules! f {
    ($f:expr) => {
        $f as *const () as u64
    };
}

/// The size of a vtable's entry, a pointer of this build's width.
const SLOT: usize = size_of::<Ptr>();

/// A vtable of `fns` on the heap for the rest of the process, made once.
fn vtable(slot: &AtomicU64, fns: &[u64]) -> u64 {
    let v = slot.load(Ordering::Acquire);
    if v != 0 {
        return v;
    }
    let Some(b) = HeapBlock::new_zeroed((SLOT * fns.len()) as u64) else { return 0 };
    let slots = GuestPtr::<Ptr>::new(b.addr());
    for (i, f) in fns.iter().enumerate() {
        slots.add(i).write(narrow(*f));
    }
    let a = b.into_raw();
    match slot.compare_exchange(0, a, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => a,
        // Another thread made one first; this copy stays (once).
        Err(other) => other,
    }
}

static REFLECTION_VTBL: AtomicU64 = AtomicU64::new(0);
static BUFFER_VTBL: AtomicU64 = AtomicU64::new(0);
static VARIABLE_VTBL: AtomicU64 = AtomicU64::new(0);
static TYPE_VTBL: AtomicU64 = AtomicU64::new(0);
static NULL_BUFFER: AtomicU64 = AtomicU64::new(0);
static NULL_VARIABLE: AtomicU64 = AtomicU64::new(0);
static NULL_TYPE: AtomicU64 = AtomicU64::new(0);

fn reflection_vtbl() -> u64 {
    vtable(
        &REFLECTION_VTBL,
        &[
            f!(r_query_interface),
            f!(r_add_ref),
            f!(r_release),
            f!(r_get_desc),
            f!(r_get_constant_buffer_by_index),
            f!(r_get_constant_buffer_by_name),
            f!(r_get_resource_binding_desc),
            f!(r_get_input_parameter_desc),
            f!(r_get_output_parameter_desc),
            f!(r_get_patch_constant_parameter_desc),
            f!(r_get_variable_by_name),
            f!(r_get_resource_binding_desc_by_name),
            f!(r_get_mov_instruction_count),
            f!(r_get_movc_instruction_count),
            f!(r_get_conversion_instruction_count),
            f!(r_get_bitwise_instruction_count),
            f!(r_get_gs_input_primitive),
            f!(r_is_sample_frequency_shader),
            f!(r_get_num_interface_slots),
            f!(r_get_min_feature_level),
            f!(r_get_thread_group_size),
            f!(r_get_requires_flags),
        ],
    )
}

fn buffer_vtbl() -> u64 {
    vtable(&BUFFER_VTBL, &[f!(cb_get_desc), f!(cb_get_variable_by_index), f!(cb_get_variable_by_name)])
}

fn variable_vtbl() -> u64 {
    vtable(&VARIABLE_VTBL, &[f!(v_get_desc), f!(v_get_type), f!(v_get_buffer), f!(v_get_interface_slot)])
}

fn type_vtbl() -> u64 {
    vtable(
        &TYPE_VTBL,
        &[
            f!(t_get_desc),
            f!(t_get_member_type_by_index),
            f!(t_get_member_type_by_name),
            f!(t_get_member_type_name),
            f!(t_is_equal),
            f!(t_get_sub_type),
            f!(t_get_base_class),
            f!(t_get_num_interfaces),
            f!(t_get_interface_by_index),
            f!(t_is_of_type),
            f!(t_implements_interface),
        ],
    )
}

/// The shared invalid object of a kind, made once.
fn null_object(slot: &AtomicU64, vtbl: u64) -> u64 {
    let v = slot.load(Ordering::Acquire);
    if v != 0 {
        return v;
    }
    let Some(b) = HeapBlock::new_zeroed(SUB_SIZE) else { return 0 };
    write_sub(b.addr(), SubFields { vtbl, owner: 0, a: NONE, b: NONE, c: NONE, d: NONE });
    let a = b.into_raw();
    match slot.compare_exchange(0, a, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => a,
        Err(other) => other,
    }
}

fn null_buffer() -> u64 {
    null_object(&NULL_BUFFER, buffer_vtbl())
}
fn null_variable() -> u64 {
    null_object(&NULL_VARIABLE, variable_vtbl())
}
fn null_type() -> u64 {
    null_object(&NULL_TYPE, type_vtbl())
}

fn read_guid(p: u64) -> Option<Guid> {
    (p != 0).then(|| GuestPtr::<Guid>::new(p).read())
}

/// The NUL-terminated string at `p`, without its NUL.
fn c_string<'a>(p: u64) -> &'a [u8] {
    ptr::bytes(p, ptr::strlen(p))
}

// ------------------------------------------------------------ D3DReflect

/// One sub-object before it is written.
#[derive(Clone, Copy)]
struct Init {
    vtbl: u64,
    a: u32,
    b: u32,
    c: u32,
    d: u32,
}

/// The constant buffer, variable and type objects of `c`, in that order;
/// `None` past [`MAX_SUBS`] or without memory.
fn plan(c: &Container<'_>) -> Option<(Vec<Init, ProcessHeap>, u32)> {
    let mut subs: Vec<Init, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    let Some(r) = Rdef::new(c) else { return Some((subs, 0)) };
    let (bv, vv, tv) = (buffer_vtbl(), variable_vtbl(), type_vtbl());
    let cbs = r.header.cb_count.min(MAX_SUBS as u32);
    let mut var_count = 0u32;
    for i in 0..cbs {
        let n = r.constant_buffer(i).map_or(0, |cb| cb.variable_count);
        subs.try_reserve(1).ok()?;
        subs.push(Init { vtbl: bv, a: i, b: cbs + var_count, c: NONE, d: NONE });
        var_count = var_count.checked_add(n)?;
        if (cbs + var_count) as usize > MAX_SUBS {
            return None;
        }
    }
    let var_base = cbs;
    for i in 0..cbs {
        let Some(cb) = r.constant_buffer(i) else { continue };
        for v in 0..cb.variable_count {
            subs.try_reserve(1).ok()?;
            subs.push(Init { vtbl: vv, a: i, b: v, c: NONE, d: i });
        }
    }
    // Types, breadth first: a variable's type, then each type's members,
    // consecutively.
    let mut depth: Vec<u32, ProcessHeap> = Vec::new_in(ProcessHeap::new());
    for k in var_base as usize..subs.len() {
        let (ci, vi) = (subs[k].a, subs[k].b);
        let Some(var) = r.constant_buffer(ci).and_then(|cb| r.variable(&cb, vi)) else { continue };
        if r.type_at(var.base.type_offset).is_none() {
            continue;
        }
        subs[k].c = subs.len() as u32;
        subs.try_reserve(1).ok()?;
        subs.push(Init { vtbl: tv, a: var.base.type_offset, b: 0, c: NONE, d: NONE });
        depth.try_reserve(1).ok()?;
        depth.push(0);
    }
    let first_type = subs.len() - depth.len();
    let mut k = first_type;
    while k < subs.len() {
        let level = depth[k - first_type];
        let Some((t, _)) = r.type_at(subs[k].a) else {
            k += 1;
            continue;
        };
        if t.members > 0 && level < MAX_DEPTH {
            if subs.len() + usize::from(t.members) > MAX_SUBS {
                return None;
            }
            subs[k].c = subs.len() as u32;
            for m in 0..u32::from(t.members) {
                let member = r.member(&t, m).unwrap_or_default();
                subs.try_reserve(1).ok()?;
                subs.push(Init { vtbl: tv, a: member.type_offset, b: member.offset, c: NONE, d: NONE });
                depth.try_reserve(1).ok()?;
                depth.push(level + 1);
            }
        }
        k += 1;
    }
    Some((subs, var_base))
}

/// `HRESULT D3DReflect(LPCVOID pSrcData, SIZE_T SrcDataSize, REFIID
/// pInterface, void **ppReflector)`: an `ID3D11ShaderReflection` over a
/// copy of the container. Another interface (d3dcompiler_47 also answers
/// `ID3D12ShaderReflection`) is `E_NOINTERFACE` here; a buffer that is
/// not a container is `E_FAIL` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn D3DReflect(src: Ptr, size: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (src, size, iid, out) = (wide(src), wide(size), wide(iid), wide(out));
    if out == 0 {
        return E_INVALIDARG;
    }
    ptr::write_ptr(out, 0);
    if src == 0 || size == 0 {
        return E_INVALIDARG;
    }
    if read_guid(iid) != Some(IID_ID3D11_SHADER_REFLECTION) {
        return E_NOINTERFACE;
    }
    let Ok(n) = usize::try_from(size) else { return E_INVALIDARG };
    let Some(len) = Container::parse(ptr::bytes(src, n)).map(|c| c.len()) else { return E_FAIL };
    let Some(blob) = HeapBlock::from_bytes(ptr::bytes(src, len)) else { return E_OUTOFMEMORY };
    let Some(c) = Container::parse(ptr::bytes(blob.addr(), len)) else { return E_FAIL };
    let Some((plan, var_base)) = plan(&c) else { return E_OUTOFMEMORY };
    let vtbl = reflection_vtbl();
    if vtbl == 0 || null_buffer() == 0 || null_variable() == 0 || null_type() == 0 {
        return E_OUTOFMEMORY;
    }
    let Some(obj) = HeapBlock::new_zeroed(size_of::<Reflector>() as u64) else { return E_OUTOFMEMORY };
    let subs = if plan.is_empty() {
        None
    } else {
        let Some(b) = HeapBlock::new_zeroed(SUB_SIZE * plan.len() as u64) else { return E_OUTOFMEMORY };
        for (i, p) in plan.iter().enumerate() {
            write_sub(
                b.addr() + SUB_SIZE * i as u64,
                SubFields { vtbl: p.vtbl, owner: obj.addr(), a: p.a, b: p.b, c: p.c, d: p.d },
            );
        }
        Some(b)
    };
    write_reflector(
        obj.addr(),
        ReflectorFields {
            vtbl,
            refs: 1,
            blob: blob.addr(),
            len: len as u64,
            subs: subs.as_ref().map_or(0, |b| b.addr()),
            sub_count: plan.len() as u64,
            var_base: u64::from(var_base),
        },
    );
    let _ = blob.into_raw();
    if let Some(b) = subs {
        let _ = b.into_raw();
    }
    ptr::write_ptr(out, obj.into_raw());
    S_OK
}

// ------------------------------------------------------------ the reflection

/// What a method reads: the object's container copy.
struct View {
    blob: u64,
    len: usize,
    subs: u64,
    sub_count: u64,
    var_base: u64,
}

fn view(this: u64) -> View {
    let r = read_reflector(this);
    View { blob: r.blob, len: r.len as usize, subs: r.subs, sub_count: r.sub_count, var_base: r.var_base }
}

impl View {
    fn container(&self) -> Option<Container<'_>> {
        Container::parse(ptr::bytes(self.blob, self.len))
    }

    /// The address of a name at container offset `at`.
    fn name(&self, at: Option<u32>) -> u64 {
        at.map_or(0, |o| self.blob + u64::from(o))
    }

    fn sub(&self, i: u32) -> Option<u64> {
        (u64::from(i) < self.sub_count).then(|| self.subs + SUB_SIZE * u64::from(i))
    }
}

/// The view of a sub-object's owner, or `None` for an invalid object.
fn owner_view(this: u64) -> Option<(View, SubFields)> {
    let s = read_sub(this);
    (s.owner != 0).then(|| (view(s.owner), s))
}

extern "system" fn r_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let (this, iid, out) = (wide(this), wide(iid), wide(out));
    if out == 0 {
        return E_INVALIDARG;
    }
    match read_guid(iid) {
        Some(g) if g == IID_IUNKNOWN || g == IID_ID3D11_SHADER_REFLECTION => {
            r_add_ref(narrow(this));
            ptr::write_ptr(out, this);
            S_OK
        }
        _ => {
            ptr::write_ptr(out, 0);
            E_NOINTERFACE
        }
    }
}

extern "system" fn r_add_ref(this: Ptr) -> u32 {
    let this = wide(this);
    let refs = field!(GuestPtr::<Reflector>::new(this), Reflector.refs);
    (ptr::fetch_add_u64(refs.addr(), 1) + 1) as u32
}

extern "system" fn r_release(this: Ptr) -> u32 {
    let this = wide(this);
    let refs = field!(GuestPtr::<Reflector>::new(this), Reflector.refs);
    let left = ptr::fetch_add_u64(refs.addr(), u64::MAX).wrapping_sub(1);
    if left == 0 {
        let r = read_reflector(this);
        drop(HeapBlock::from_raw(r.blob));
        drop(HeapBlock::from_raw(r.subs));
        drop(HeapBlock::from_raw(this));
    }
    left as u32
}

/// The minimum feature level of shader model `major.minor` (inferred:
/// 5.x is 11_0, 4.1 is 10_1, 4.0 is 10_0, an earlier one 9_1).
fn min_level(major: u32, minor: u32) -> u32 {
    match (major, minor) {
        (5.., _) => LEVEL_11_0,
        (4, 1..) => LEVEL_10_1,
        (4, _) => LEVEL_10_0,
        _ => LEVEL_9_1,
    }
}

extern "system" fn r_get_desc(this: Ptr, desc: Ptr) -> u32 {
    let (this, desc) = (wide(this), wide(desc));
    if desc == 0 {
        return E_FAIL;
    }
    let v = view(this);
    let Some(c) = v.container() else { return E_FAIL };
    let rdef = Rdef::new(&c);
    let code = dxbc::code(&c).unwrap_or_default();
    let st = dxbc::stat(&c);
    let count = |w| Signature::new(&c, w).map_or(0, |s| s.count());
    let (s4, s5) = (st.sm4, st.sm5);
    GuestPtr::<D3d11ShaderDesc>::new(desc).write(D3d11ShaderDesc {
        version: code.version,
        pad0: Default::default(),
        creator: narrow(v.name(rdef.and_then(|r| r.creator()))),
        flags: rdef.map_or(0, |r| r.header.flags),
        constant_buffers: rdef.map_or(0, |r| r.header.cb_count),
        bound_resources: rdef.map_or(0, |r| r.header.binding_count),
        input_parameters: count(Which::Input),
        output_parameters: count(Which::Output),
        instruction_count: s4.instruction_count,
        temp_register_count: s4.temp_register_count,
        temp_array_count: s4.temp_array_count,
        def_count: s4.def_count,
        dcl_count: s4.dcl_count,
        texture_normal_instructions: s4.texture_normal_instructions,
        texture_load_instructions: s4.texture_load_instructions,
        texture_comp_instructions: s4.texture_comp_instructions,
        texture_bias_instructions: s4.texture_bias_instructions,
        texture_gradient_instructions: s4.texture_gradient_instructions,
        float_instruction_count: s4.float_instruction_count,
        int_instruction_count: s4.int_instruction_count,
        uint_instruction_count: s4.uint_instruction_count,
        static_flow_control_count: s4.static_flow_control_count,
        dynamic_flow_control_count: s4.dynamic_flow_control_count,
        macro_instruction_count: s4.macro_instruction_count,
        array_instruction_count: s4.array_instruction_count,
        cut_instruction_count: s4.cut_instruction_count,
        emit_instruction_count: s4.emit_instruction_count,
        gs_output_topology: s4.gs_output_topology,
        gs_max_output_vertex_count: s4.gs_max_output_vertex_count,
        input_primitive: s4.input_primitive,
        patch_constant_parameters: count(Which::PatchConstant),
        gs_instance_count: s5.gs_instance_count,
        control_points: s5.control_points,
        hs_output_primitive: s5.hs_output_primitive,
        hs_partitioning: s5.hs_partitioning,
        tessellator_domain: s5.tessellator_domain,
        barrier_instructions: s5.barrier_instructions,
        interlocked_instructions: s5.interlocked_instructions,
        texture_store_instructions: s5.texture_store_instructions,
    });
    S_OK
}

extern "system" fn r_get_constant_buffer_by_index(this: Ptr, index: u32) -> u64 {
    let this = wide(this);
    let v = view(this);
    let n = v.container().and_then(|c| Rdef::new(&c)).map_or(0, |r| r.header.cb_count);
    if u64::from(index) >= u64::from(n).min(v.var_base) {
        return null_buffer();
    }
    v.sub(index).unwrap_or_else(null_buffer)
}

extern "system" fn r_get_constant_buffer_by_name(this: Ptr, name: Ptr) -> u64 {
    let (this, name) = (wide(this), wide(name));
    if name == 0 {
        return null_buffer();
    }
    let v = view(this);
    let i = v.container().and_then(|c| Rdef::new(&c)?.constant_buffer_named(c_string(name)));
    match i {
        Some(i) if u64::from(i) < v.var_base => v.sub(i).unwrap_or_else(null_buffer),
        _ => null_buffer(),
    }
}

fn write_binding(v: &View, r: &Rdef<'_>, i: u32, desc: u64) -> u32 {
    let Some(b) = r.binding(i) else { return E_INVALIDARG };
    GuestPtr::<D3d11ShaderInputBindDesc>::new(desc).write(D3d11ShaderInputBindDesc {
        name: narrow(v.name(r.chunk.string(b.name_offset))),
        kind: b.kind,
        bind_point: b.bind_point,
        bind_count: b.bind_count,
        flags: b.flags,
        return_type: b.return_type,
        dimension: b.dimension,
        samples: b.samples,
        pad0: Default::default(),
    });
    S_OK
}

extern "system" fn r_get_resource_binding_desc(this: Ptr, index: u32, desc: Ptr) -> u32 {
    let (this, desc) = (wide(this), wide(desc));
    if desc == 0 {
        return E_INVALIDARG;
    }
    let v = view(this);
    let Some(c) = v.container() else { return E_FAIL };
    let Some(r) = Rdef::new(&c) else { return E_INVALIDARG };
    write_binding(&v, &r, index, desc)
}

extern "system" fn r_get_resource_binding_desc_by_name(this: Ptr, name: Ptr, desc: Ptr) -> u32 {
    let (this, name, desc) = (wide(this), wide(name), wide(desc));
    if desc == 0 || name == 0 {
        return E_INVALIDARG;
    }
    let v = view(this);
    let Some(c) = v.container() else { return E_FAIL };
    let Some(r) = Rdef::new(&c) else { return E_INVALIDARG };
    let Some(i) = r.binding_named(c_string(name)) else { return E_INVALIDARG };
    write_binding(&v, &r, i, desc)
}

fn parameter(this: u64, which: Which, index: u32, desc: u64) -> u32 {
    if desc == 0 {
        return E_INVALIDARG;
    }
    let v = view(this);
    let Some(c) = v.container() else { return E_FAIL };
    let Some(p) = Signature::new(&c, which).and_then(|s| s.parameter(index)) else { return E_INVALIDARG };
    let e = p.element;
    GuestPtr::<D3d11SignatureParameterDesc>::new(desc).write(D3d11SignatureParameterDesc {
        semantic_name: narrow(v.name(Some(p.name))),
        semantic_index: e.semantic_index,
        register: e.register,
        system_value_type: e.system_value,
        component_type: e.component_type,
        mask: e.mask,
        read_write_mask: e.rw_mask,
        pad0: Default::default(),
        stream: p.stream,
        min_precision: p.min_precision,
        pad1: Default::default(),
    });
    S_OK
}

extern "system" fn r_get_input_parameter_desc(this: Ptr, index: u32, desc: Ptr) -> u32 {
    let (this, desc) = (wide(this), wide(desc));
    parameter(this, Which::Input, index, desc)
}

extern "system" fn r_get_output_parameter_desc(this: Ptr, index: u32, desc: Ptr) -> u32 {
    let (this, desc) = (wide(this), wide(desc));
    parameter(this, Which::Output, index, desc)
}

extern "system" fn r_get_patch_constant_parameter_desc(this: Ptr, index: u32, desc: Ptr) -> u32 {
    let (this, desc) = (wide(this), wide(desc));
    parameter(this, Which::PatchConstant, index, desc)
}

extern "system" fn r_get_variable_by_name(this: Ptr, name: Ptr) -> u64 {
    let (this, name) = (wide(this), wide(name));
    if name == 0 {
        return null_variable();
    }
    let v = view(this);
    let Some((cb, var)) = v.container().and_then(|c| Rdef::new(&c)?.variable_named(c_string(name))) else {
        return null_variable();
    };
    variable_object(&v, cb, var).unwrap_or_else(null_variable)
}

/// The object of variable `var` of buffer `cb`.
fn variable_object(v: &View, cb: u32, var: u32) -> Option<u64> {
    let first = read_sub(v.sub(cb)?).b;
    v.sub(first.checked_add(var)?)
}

fn stat(this: u64) -> dxbc::Stat {
    let v = view(this);
    v.container().map(|c| dxbc::stat(&c)).unwrap_or_default()
}

extern "system" fn r_get_mov_instruction_count(this: Ptr) -> u32 {
    let this = wide(this);
    stat(this).sm4.mov_instruction_count
}

extern "system" fn r_get_movc_instruction_count(this: Ptr) -> u32 {
    let this = wide(this);
    stat(this).sm4.movc_instruction_count
}

extern "system" fn r_get_conversion_instruction_count(this: Ptr) -> u32 {
    let this = wide(this);
    stat(this).sm4.conversion_instruction_count
}

extern "system" fn r_get_bitwise_instruction_count(_this: Ptr) -> u32 {
    0
}

extern "system" fn r_get_gs_input_primitive(this: Ptr) -> u32 {
    let this = wide(this);
    stat(this).sm4.input_primitive
}

extern "system" fn r_is_sample_frequency_shader(this: Ptr) -> u32 {
    let this = wide(this);
    let v = view(this);
    u32::from(v.container().and_then(|c| dxbc::code(&c)).is_some_and(|k| k.sample_frequency))
}

extern "system" fn r_get_num_interface_slots(this: Ptr) -> u32 {
    let this = wide(this);
    let v = view(this);
    v.container().and_then(|c| Rdef::new(&c)).map_or(0, |r| r.interface_slots())
}

extern "system" fn r_get_min_feature_level(this: Ptr, level: Ptr) -> u32 {
    let (this, level) = (wide(this), wide(level));
    if level == 0 {
        return E_INVALIDARG;
    }
    let v = view(this);
    let code = v.container().and_then(|c| dxbc::code(&c)).unwrap_or_default();
    ptr::write_u32(level, min_level(code.major(), code.minor()));
    S_OK
}

extern "system" fn r_get_thread_group_size(this: Ptr, x: Ptr, y: Ptr, z: Ptr) -> u32 {
    let (this, x, y, z) = (wide(this), wide(x), wide(y), wide(z));
    let v = view(this);
    let g = v.container().and_then(|c| dxbc::code(&c)).and_then(|k| k.thread_group).unwrap_or([0; 3]);
    for (p, n) in [(x, g[0]), (y, g[1]), (z, g[2])] {
        if p != 0 {
            ptr::write_u32(p, n);
        }
    }
    g[0].wrapping_mul(g[1]).wrapping_mul(g[2])
}

/// `GetRequiresFlags`: the SFI0 chunk's flags, which name the same
/// requirements as `D3D_SHADER_REQUIRES_*` (inferred), 0 without one.
extern "system" fn r_get_requires_flags(this: Ptr) -> u64 {
    let this = wide(this);
    let v = view(this);
    v.container().and_then(|c| c.chunk(b"SFI0")).and_then(|ch| ch.read::<u64>(0)).unwrap_or(0)
}

// ------------------------------------------------------------ constant buffers

extern "system" fn cb_get_desc(this: Ptr, desc: Ptr) -> u32 {
    let (this, desc) = (wide(this), wide(desc));
    let Some((v, s)) = owner_view(this) else { return E_FAIL };
    if desc == 0 {
        return E_FAIL;
    }
    let Some(c) = v.container() else { return E_FAIL };
    let Some(r) = Rdef::new(&c) else { return E_FAIL };
    let Some(cb) = r.constant_buffer(s.a) else { return E_FAIL };
    GuestPtr::<D3d11ShaderBufferDesc>::new(desc).write(D3d11ShaderBufferDesc {
        name: narrow(v.name(r.chunk.string(cb.name_offset))),
        kind: cb.kind,
        variables: cb.variable_count,
        size: cb.size,
        flags: cb.flags,
    });
    S_OK
}

extern "system" fn cb_get_variable_by_index(this: Ptr, index: u32) -> u64 {
    let this = wide(this);
    let Some((v, s)) = owner_view(this) else { return null_variable() };
    let n = v.container().and_then(|c| Rdef::new(&c)?.constant_buffer(s.a)).map_or(0, |cb| cb.variable_count);
    if index >= n {
        return null_variable();
    }
    s.b.checked_add(index).and_then(|i| v.sub(i)).unwrap_or_else(null_variable)
}

extern "system" fn cb_get_variable_by_name(this: Ptr, name: Ptr) -> u64 {
    let (this, name) = (wide(this), wide(name));
    let Some((v, s)) = owner_view(this) else { return null_variable() };
    if name == 0 {
        return null_variable();
    }
    let wanted = c_string(name);
    let Some(c) = v.container() else { return null_variable() };
    let Some(r) = Rdef::new(&c) else { return null_variable() };
    let Some(cb) = r.constant_buffer(s.a) else { return null_variable() };
    let found = (0..cb.variable_count)
        .find(|&i| r.variable(&cb, i).and_then(|x| r.chunk.text(x.base.name_offset)) == Some(wanted));
    found.and_then(|i| v.sub(s.b.checked_add(i)?)).unwrap_or_else(null_variable)
}

// ------------------------------------------------------------ variables

extern "system" fn v_get_desc(this: Ptr, desc: Ptr) -> u32 {
    let (this, desc) = (wide(this), wide(desc));
    let Some((v, s)) = owner_view(this) else { return E_FAIL };
    if desc == 0 {
        return E_FAIL;
    }
    let Some(c) = v.container() else { return E_FAIL };
    let Some(r) = Rdef::new(&c) else { return E_FAIL };
    let Some(var) = r.constant_buffer(s.a).and_then(|cb| r.variable(&cb, s.b)) else { return E_FAIL };
    let b = var.base;
    let default_value = if b.default_offset != 0 && (b.default_offset as usize) < r.chunk.data.len() {
        v.blob + u64::from(r.chunk.start) + u64::from(b.default_offset)
    } else {
        0
    };
    // Before shader model 5 there are no texture or sampler fields: no
    // start (-1) and no size (inferred).
    let sm5 = if r.header.major >= 5 {
        var.sm5
    } else {
        nt_types::abi::RdefVariable5 { start_texture: NONE, texture_size: 0, start_sampler: NONE, sampler_size: 0 }
    };
    GuestPtr::<D3d11ShaderVariableDesc>::new(desc).write(D3d11ShaderVariableDesc {
        name: narrow(v.name(r.chunk.string(b.name_offset))),
        start_offset: b.start_offset,
        size: b.size,
        flags: b.flags,
        pad0: Default::default(),
        default_value: narrow(default_value),
        start_texture: sm5.start_texture,
        texture_size: sm5.texture_size,
        start_sampler: sm5.start_sampler,
        sampler_size: sm5.sampler_size,
    });
    S_OK
}

extern "system" fn v_get_type(this: Ptr) -> u64 {
    let this = wide(this);
    let Some((v, s)) = owner_view(this) else { return null_type() };
    if s.c == NONE {
        return null_type();
    }
    v.sub(s.c).unwrap_or_else(null_type)
}

extern "system" fn v_get_buffer(this: Ptr) -> u64 {
    let this = wide(this);
    let Some((v, s)) = owner_view(this) else { return null_buffer() };
    v.sub(s.d).unwrap_or_else(null_buffer)
}

/// `GetInterfaceSlot`: no variable of a shader minwine reflects is an
/// interface: -1 (inferred).
extern "system" fn v_get_interface_slot(_this: Ptr, _index: u32) -> u32 {
    NONE
}

// ------------------------------------------------------------ types

extern "system" fn t_get_desc(this: Ptr, desc: Ptr) -> u32 {
    let (this, desc) = (wide(this), wide(desc));
    let Some((v, s)) = owner_view(this) else { return E_FAIL };
    if desc == 0 {
        return E_FAIL;
    }
    let Some(c) = v.container() else { return E_FAIL };
    let Some(r) = Rdef::new(&c) else { return E_FAIL };
    let Some((t, name)) = r.type_at(s.a) else { return E_FAIL };
    GuestPtr::<D3d11ShaderTypeDesc>::new(desc).write(D3d11ShaderTypeDesc {
        class: u32::from(t.class),
        kind: u32::from(t.kind),
        rows: u32::from(t.rows),
        columns: u32::from(t.columns),
        elements: u32::from(t.elements),
        members: u32::from(t.members),
        offset: s.b,
        pad0: Default::default(),
        name: narrow(v.name(name)),
    });
    S_OK
}

/// The member count of a type object's type.
fn members(v: &View, s: &SubFields) -> u32 {
    v.container().and_then(|c| Rdef::new(&c)?.type_at(s.a)).map_or(0, |(t, _)| u32::from(t.members))
}

extern "system" fn t_get_member_type_by_index(this: Ptr, index: u32) -> u64 {
    let this = wide(this);
    let Some((v, s)) = owner_view(this) else { return null_type() };
    if s.c == NONE || index >= members(&v, &s) {
        return null_type();
    }
    s.c.checked_add(index).and_then(|i| v.sub(i)).unwrap_or_else(null_type)
}

/// The index of the member named `name` of a type object's type.
fn member_named(v: &View, s: &SubFields, name: &[u8]) -> Option<u32> {
    let c = v.container()?;
    let r = Rdef::new(&c)?;
    let (t, _) = r.type_at(s.a)?;
    (0..u32::from(t.members)).find(|&i| r.member(&t, i).and_then(|m| r.chunk.text(m.name_offset)) == Some(name))
}

extern "system" fn t_get_member_type_by_name(this: Ptr, name: Ptr) -> u64 {
    let (this, name) = (wide(this), wide(name));
    let Some((v, s)) = owner_view(this) else { return null_type() };
    if name == 0 || s.c == NONE {
        return null_type();
    }
    member_named(&v, &s, c_string(name)).and_then(|i| v.sub(s.c.checked_add(i)?)).unwrap_or_else(null_type)
}

extern "system" fn t_get_member_type_name(this: Ptr, index: u32) -> u64 {
    let this = wide(this);
    let Some((v, s)) = owner_view(this) else { return 0 };
    let Some(c) = v.container() else { return 0 };
    let Some(r) = Rdef::new(&c) else { return 0 };
    let Some((t, _)) = r.type_at(s.a) else { return 0 };
    v.name(r.member(&t, index).and_then(|m| r.chunk.string(m.name_offset)))
}

/// `IsEqual`: the same type of the same reflection, S_OK; another,
/// S_FALSE; none, E_INVALIDARG (inferred).
extern "system" fn t_is_equal(this: Ptr, other: Ptr) -> u32 {
    let (this, other) = (wide(this), wide(other));
    if other == 0 {
        return E_INVALIDARG;
    }
    let (a, b) = (read_sub(this), read_sub(other));
    if a.owner != 0 && a.owner == b.owner && a.a == b.a { S_OK } else { S_FALSE }
}

extern "system" fn t_get_sub_type(_this: Ptr) -> u64 {
    null_type()
}

extern "system" fn t_get_base_class(_this: Ptr) -> u64 {
    null_type()
}

extern "system" fn t_get_num_interfaces(_this: Ptr) -> u32 {
    0
}

extern "system" fn t_get_interface_by_index(_this: Ptr, _index: u32) -> u64 {
    null_type()
}

extern "system" fn t_is_of_type(this: Ptr, other: Ptr) -> u32 {
    t_is_equal(this, other)
}

extern "system" fn t_implements_interface(_this: Ptr, base: Ptr) -> u32 {
    let base = wide(base);
    if base == 0 { E_INVALIDARG } else { S_FALSE }
}
