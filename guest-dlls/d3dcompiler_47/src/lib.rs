//! Our d3dcompiler_47.dll (M11, D807): `D3DReflect` and the shader
//! reflection interfaces of `d3d11shader.h` (`ID3D11ShaderReflection`,
//! `ID3D11ShaderReflectionConstantBuffer`, `...Variable`, `...Type`). No
//! compiler: a target program imports `D3DReflect` alone.
//!
//! `D3DReflect` copies the program's compiled shader and makes a reflection
//! object over the copy; every method reads the copy through `crates/dxbc`, and
//! every name it hands out points into the copy, which lives until the object's
//! last `Release`. The constant buffer, variable and type objects ([`parts`])
//! are made with it, so their addresses are stable for its life.
//!
//! What it answers for invalid arguments and for a container that claims what is not
//! in it is Windows' (native run D39, D1506), but the checksum is not looked at. What it
//! says of shaders that Microsoft's compiler made is what Windows says of them (native
//! run D42).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

#[allow(dead_code)]
mod imports;
mod parts;

use alloc::vec::Vec;

use dxbc::{Chunk, Code, Container, Rdef, Signature, Stat, Which};
use guest_common::com::{Guid, ID3D11ShaderReflection, Identified};
use guest_common::object::{Answer, OK, code, create};
use guest_common::ptr::{Arg64, GuestPtr, GuestSlice, bytes, start_of, strlen};
use guest_common::{class, field, implement};
use nt_types::abi::{D3d11ShaderDesc, D3d11ShaderInputBindDesc, D3d11SignatureParameterDesc, DxbcHeader};

use imports::ProcessHeap;
use parts::{List, Parts};

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

const S_OK: u32 = 0;
const S_FALSE: u32 = 1;
const E_FAIL: u32 = 0x8000_4005;
const E_INVALIDARG: u32 = 0x8007_0057;
const E_OUTOFMEMORY: u32 = 0x8007_000E;
const D3DERR_INVALIDCALL: u32 = 0x8876_086C;

/// `D3D_FEATURE_LEVEL_9_1`, `10_0`, `10_1`, `11_0`, `11_1`.
const LEVEL_9_1: u32 = 0x9100;
const LEVEL_10_0: u32 = 0xa000;
const LEVEL_10_1: u32 = 0xa100;
const LEVEL_11_0: u32 = 0xb000;
const LEVEL_11_1: u32 = 0xb100;

/// Three of `D3D_SHADER_REQUIRES_*`.
const REQUIRES_EARLY_DEPTH_STENCIL: u64 = 2;
const REQUIRES_UAVS_AT_EVERY_STAGE: u64 = 4;
const REQUIRES_64_UAVS: u64 = 8;

/// The program's NUL-terminated string, without its NUL.
fn text<'a>(name: GuestPtr<u8>) -> &'a [u8] {
    bytes(name.addr(), strlen(name.addr()))
}

/// A reflection object.
pub struct Reflection {
    /// The copy of the compiled shader, a container that has been parsed once.
    shader: List<u8>,
    parts: Parts,
}

class! { Reflection in ProcessHeap { ID3D11ShaderReflection } }

/// `HRESULT D3DReflect(LPCVOID pSrcData, SIZE_T SrcDataSize, REFIID
/// pInterface, void **ppReflector)`: an `ID3D11ShaderReflection` over a
/// copy of the container. Another interface is `E_INVALIDARG` (d3dcompiler_47 also has
/// `ID3D12ShaderReflection`, which this one does not). The place of a call that fails is
/// left as it is (native run D39).
#[unsafe(no_mangle)]
pub extern "system" fn D3DReflect(
    src: GuestPtr<u8>,
    size: usize,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<ID3D11ShaderReflection>>,
) -> u32 {
    if out.is_null() {
        return E_FAIL;
    }
    code(copy_of(src, size).and_then(|shader| {
        if iid.read() != ID3D11ShaderReflection::IID {
            return Err(E_INVALIDARG);
        }
        let parts = Parts::new(rdef_of(&shader)?.as_ref())?;
        let reflection = create(Reflection { shader, parts })?;
        reflection.parts.belong_to(reflection.as_ptr());
        reflection.into_com::<ID3D11ShaderReflection>().give(out);
        OK
    }))
}

/// A copy of the container at `src`, which is `size` bytes and no more or less (native run
/// D39). The program may change it meanwhile, so what counts is the copy.
fn copy_of(src: GuestPtr<u8>, size: usize) -> Result<List<u8>, u32> {
    let header = src.cast::<DxbcHeader>();
    if src.is_null() || size < size_of::<DxbcHeader>() || field!(header, DxbcHeader.total_size).read() as usize != size
    {
        return Err(D3DERR_INVALIDCALL);
    }
    let mut shader = Vec::new_in(ProcessHeap::new());
    shader.try_reserve_exact(size).map_err(|_| E_OUTOFMEMORY)?;
    shader.extend(GuestSlice::new(src, size).iter());
    match Container::parse(&shader) {
        Some(c) if c.len() == size => Ok(shader),
        _ => Err(D3DERR_INVALIDCALL),
    }
}

/// The RDEF of a container; `None` when it has none, `E_INVALIDARG` when it is too short.
fn rdef_of(shader: &[u8]) -> Result<Option<Rdef<'_>>, u32> {
    let c = Container::parse(shader).ok_or(D3DERR_INVALIDCALL)?;
    if c.chunk(b"RDEF").is_none() {
        return Ok(None);
    }
    Rdef::new(&c).map(Some).ok_or(E_INVALIDARG)
}

/// The minimum feature level of shader model `major.minor` (native run D42).
fn min_level(major: u32, minor: u32) -> u32 {
    match (major, minor) {
        (5.., _) => LEVEL_11_0,
        (4, 1..) => LEVEL_10_1,
        (4, _) => LEVEL_10_0,
        _ => LEVEL_9_1,
    }
}

impl Reflection {
    fn container(&self) -> Option<Container<'_>> {
        Container::parse(&self.shader)
    }

    fn rdef(&self) -> Option<Rdef<'_>> {
        Rdef::new(&self.container()?)
    }

    fn code(&self) -> Option<Code> {
        dxbc::code(&self.container()?)
    }

    fn stat(&self) -> Stat {
        self.container().map(|c| dxbc::stat(&c)).unwrap_or_default()
    }

    fn chunk(&self, name: &[u8; 4]) -> Option<Chunk<'_>> {
        self.container()?.chunk(name)
    }

    /// `D3D_SHADER_REQUIRES_*`: the SFI0 chunk's flags, 0 without one, and that the depth
    /// test comes first, which only the instructions say (native run D43).
    fn requires(&self) -> u64 {
        let flags = self.chunk(b"SFI0").and_then(|c| c.read(0)).unwrap_or(0);
        let early = self.code().is_some_and(|c| c.early_depth_stencil);
        flags | if early { REQUIRES_EARLY_DEPTH_STENCIL } else { 0 }
    }

    /// What it runs on at least (native runs D42 and D43; that one of the two flags is
    /// enough for 11_1 is inferred).
    fn min_level(&self) -> u32 {
        let level_9 = self.container().and_then(|c| dxbc::level_9(&c));
        if self.requires() & (REQUIRES_UAVS_AT_EVERY_STAGE | REQUIRES_64_UAVS) != 0 {
            return LEVEL_11_1;
        }
        let code = self.code().unwrap_or_default();
        level_9.unwrap_or_else(|| min_level(code.major(), code.minor()))
    }

    /// What is at `at` in the container, for the program; NULL for nothing.
    fn name(&self, at: Option<u32>) -> GuestPtr<u8> {
        at.map_or(GuestPtr::null(), |at| start_of(&self.shader).add(at as usize))
    }

    /// Parameter `index` of a signature.
    fn parameter(&self, which: Which, index: u32, out: GuestPtr<D3d11SignatureParameterDesc>) -> Answer {
        if out.is_null() {
            return Err(E_INVALIDARG);
        }
        let c = self.container().ok_or(E_FAIL)?;
        let p = Signature::new(&c, which).and_then(|s| s.parameter(index)).ok_or(E_INVALIDARG)?;
        let e = p.element;
        let system_value =
            if e.system_value == 0 && which == Which::Output && dxbc::code(&c).is_some_and(|c| c.is_pixel()) {
                dxbc::pixel_output(text(self.name(Some(p.name))))
            } else {
                e.system_value
            };
        out.write(D3d11SignatureParameterDesc {
            semantic_name: self.name(Some(p.name)).arg(),
            semantic_index: e.semantic_index,
            register: e.register,
            system_value_type: system_value,
            component_type: e.component_type,
            mask: e.mask,
            read_write_mask: e.rw_mask,
            pad0: Default::default(),
            stream: p.stream,
            min_precision: p.min_precision,
            pad1: Default::default(),
        });
        OK
    }

    /// The resource binding that `which` picks.
    fn binding(&self, which: impl FnOnce(&Rdef<'_>) -> Option<u32>, out: GuestPtr<D3d11ShaderInputBindDesc>) -> Answer {
        let rdef = self.rdef().ok_or(E_INVALIDARG)?;
        let b = which(&rdef).and_then(|i| rdef.binding(i)).ok_or(E_INVALIDARG)?;
        out.write(D3d11ShaderInputBindDesc {
            name: self.name(rdef.chunk.string(b.name_offset)).arg(),
            kind: b.kind,
            bind_point: b.bind_point,
            bind_count: b.bind_count,
            flags: b.flags,
            return_type: b.return_type,
            dimension: b.dimension,
            samples: b.samples,
            pad0: Default::default(),
        });
        OK
    }

    fn describe(&self) -> Option<D3d11ShaderDesc> {
        let c = self.container()?;
        let rdef = Rdef::new(&c);
        let code = dxbc::code(&c).unwrap_or_default();
        let Stat { sm4: s4, sm5: s5 } = dxbc::stat(&c);
        let count = |which| Signature::new(&c, which).map_or(0, |s| s.count());
        Some(D3d11ShaderDesc {
            version: code.version,
            pad0: Default::default(),
            creator: self.name(rdef.and_then(|r| r.creator())).arg(),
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
        })
    }
}

implement! {
    /// None of it calls anything of the program's: the caller's reference keeps
    /// the object.
    ID3D11ShaderReflection for Reflection {
        fn get_desc(s: Uncounted, out: GuestPtr<D3d11ShaderDesc>) {
            if out.is_null() {
                return Err(E_FAIL);
            }
            out.write(s.describe().ok_or(E_FAIL)?);
            OK
        }
        fn get_constant_buffer_by_index(s: Uncounted, index: u32)
            -> GuestPtr<guest_common::com::ID3D11ShaderReflectionConstantBuffer> {
            s.parts.buffer(Some(index))
        }
        fn get_constant_buffer_by_name(s: Uncounted, name: GuestPtr<u8>)
            -> GuestPtr<guest_common::com::ID3D11ShaderReflectionConstantBuffer> {
            let wanted = (!name.is_null()).then(|| text(name));
            s.parts.buffer(wanted.and_then(|name| s.rdef()?.constant_buffer_named(name)))
        }
        fn get_resource_binding_desc(s: Uncounted, index: u32, out: GuestPtr<D3d11ShaderInputBindDesc>) {
            if out.is_null() {
                return Err(E_INVALIDARG);
            }
            s.binding(|_| Some(index), out)
        }
        fn get_input_parameter_desc(s: Uncounted, index: u32, out: GuestPtr<D3d11SignatureParameterDesc>) {
            s.parameter(Which::Input, index, out)
        }
        fn get_output_parameter_desc(s: Uncounted, index: u32, out: GuestPtr<D3d11SignatureParameterDesc>) {
            s.parameter(Which::Output, index, out)
        }
        fn get_patch_constant_parameter_desc(s: Uncounted, index: u32, out: GuestPtr<D3d11SignatureParameterDesc>) {
            s.parameter(Which::PatchConstant, index, out)
        }
        fn get_variable_by_name(s: Uncounted, name: GuestPtr<u8>)
            -> GuestPtr<guest_common::com::ID3D11ShaderReflectionVariable> {
            let wanted = (!name.is_null()).then(|| text(name));
            s.parts.variable(wanted.and_then(|name| s.rdef()?.variable_named(name)))
        }
        fn get_resource_binding_desc_by_name(
            s: Uncounted, name: GuestPtr<u8>, out: GuestPtr<D3d11ShaderInputBindDesc>,
        ) {
            if out.is_null() || name.is_null() {
                return Err(E_INVALIDARG);
            }
            let wanted = text(name);
            s.binding(|rdef| rdef.binding_named(wanted), out)
        }
        fn get_mov_instruction_count(s: Uncounted) -> u32 {
            s.stat().sm4.mov_instruction_count
        }
        fn get_movc_instruction_count(s: Uncounted) -> u32 {
            s.stat().sm4.movc_instruction_count
        }
        fn get_conversion_instruction_count(s: Uncounted) -> u32 {
            s.stat().sm4.conversion_instruction_count
        }
        fn get_bitwise_instruction_count(s: Uncounted) -> u32 {
            0
        }
        fn get_gs_input_primitive(s: Uncounted) -> u32 {
            s.stat().sm4.input_primitive
        }
        fn is_sample_frequency_shader(s: Uncounted) -> u32 {
            u32::from(s.stat().sm4.sample_frequency != 0)
        }
        fn get_num_interface_slots(s: Uncounted) -> u32 {
            s.rdef().map_or(0, |r| r.interface_slots())
        }
        fn get_min_feature_level(s: Uncounted, out: GuestPtr<u32>) {
            if out.is_null() {
                return Err(E_INVALIDARG);
            }
            out.write(s.min_level());
            OK
        }
        fn get_thread_group_size(s: Uncounted, x: GuestPtr<u32>, y: GuestPtr<u32>, z: GuestPtr<u32>) -> u32 {
            let group = s.code().and_then(|c| c.thread_group).unwrap_or_default();
            for (out, n) in [x, y, z].into_iter().zip(group) {
                if !out.is_null() {
                    out.write(n);
                }
            }
            group.into_iter().fold(1, u32::wrapping_mul)
        }
        fn get_requires_flags(s: Uncounted) -> Arg64 {
            Arg64(s.requires())
        }
    }
}
