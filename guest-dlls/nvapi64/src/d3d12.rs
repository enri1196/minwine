//! Direct3D 12 raytracing extensions of `nvapi64.dll`.
//!
//! `NvAPI_D3D12_GetRaytracingCaps` reports NVIDIA-specific raytracing
//! extensions (Shader Execution Reordering, Opacity Micromaps, Displaced
//! Micromesh) as unsupported (`NONE`).
//!
//! `NvAPI_D3D12_GetRaytracingAccelerationStructurePrebuildInfoEx` and
//! `NvAPI_D3D12_BuildRaytracingAccelerationStructureEx` forward standard
//! top-level and bottom-level (`TRIANGLES` / `PROCEDURAL_PRIMITIVE_AABBS`)
//! acceleration structure inputs to `ID3D12Device5` and
//! `ID3D12GraphicsCommandList4`, rejecting extended geometry types or
//! non-standard build flags with `NVAPI_NOT_SUPPORTED`.
//!
//! Interface ids, struct layouts, version words and status codes are from
//! NVAPI's public headers (`nvapi.h`, `nvapi_interface.h`, MIT) and
//! Direct3D 12's headers (`d3d12.h`).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};

use crate::{
    NVAPI_ERROR, NVAPI_INCOMPATIBLE_STRUCT_VERSION, NVAPI_INVALID_ARGUMENT, NVAPI_NOT_SUPPORTED, NVAPI_OK, NvStatus,
    imports,
};

// The interface ids (nvapi_interface.h).
pub const GET_RAYTRACING_CAPS: u32 = 0x85a6_c2a0;
pub const GET_RAYTRACING_AS_PREBUILD_INFO_EX: u32 = 0x8d02_5b77;
pub const BUILD_RAYTRACING_AS_EX: u32 = 0xe24e_ad45;

// `NVAPI_D3D12_RAYTRACING_CAPS_TYPE` (nvapi.h).
const CAPS_TYPE_THREAD_REORDERING: u32 = 0;
const CAPS_TYPE_OPACITY_MICROMAP: u32 = 1;
const CAPS_TYPE_DISPLACED_MICROMESH: u32 = 2;

// `MAKE_NVAPI_VERSION(T, 1)` = `(1 << 16) | sizeof(T)` (nvapi.h).
const PREBUILD_INFO_EX_PARAMS_VER1: u32 = 0x0001_0018;
const BUILD_AS_EX_PARAMS_VER1: u32 = 0x0001_0020;

// Standard Direct3D 12 raytracing constants (d3d12.h).
const AS_TYPE_TOP_LEVEL: u32 = 0;
const AS_TYPE_BOTTOM_LEVEL: u32 = 1;
const LAYOUT_ARRAY: u32 = 0;
const LAYOUT_ARRAY_OF_POINTERS: u32 = 1;
const GEOM_TYPE_AABBS: u32 = 1;
const STANDARD_BUILD_FLAGS: u32 = 0x3f;
const D3D12_GEOMETRY_DESC_SIZE: u32 = 56;

// `IID_ID3D12Device5` (`8b4f173b-2fea-4b80-8f58-4307191ab95d`, d3d12.h).
const IID_ID3D12_DEVICE5: [u8; 16] =
    [0x3b, 0x17, 0x4f, 0x8b, 0xea, 0x2f, 0x80, 0x4b, 0x8f, 0x58, 0x43, 0x07, 0x19, 0x1a, 0xb9, 0x5d];

// `IID_ID3D12GraphicsCommandList4` (`8754318e-d3a9-4541-98cf-645b50dc4874`,
// d3d12.h).
const IID_ID3D12_GRAPHICS_COMMAND_LIST4: [u8; 16] =
    [0x8e, 0x31, 0x54, 0x87, 0xa9, 0xd3, 0x41, 0x45, 0x98, 0xcf, 0x64, 0x5b, 0x50, 0xdc, 0x48, 0x74];

const STACK_PTRS: usize = 64;

/// `IUnknownVtbl` (d3d12.h).
#[repr(C)]
struct IUnknownVtbl {
    query_interface: u64,
    _add_ref: u64,
    release: u64,
}

/// `ID3D12Device5Vtbl` up to `GetRaytracingAccelerationStructurePrebuildInfo`
/// (slot 63, offset `0x1f8`, d3d12.h).
#[repr(C)]
struct ID3D12Device5Vtbl {
    _head: [u64; 63],
    get_rt_as_prebuild_info: u64,
}

/// `ID3D12GraphicsCommandList4Vtbl` up to
/// `BuildRaytracingAccelerationStructure` (slot 72, offset `0x240`, d3d12.h).
#[repr(C)]
struct ID3D12GraphicsCommandList4Vtbl {
    _head: [u64; 72],
    build_rt_as: u64,
}

/// `NVAPI_D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_EX` (nvapi.h).
#[repr(C)]
struct NvBuildInputsEx {
    as_type: u32,
    flags: u32,
    num_descs: u32,
    descs_layout: u32,
    geom_stride: u32,
    _pad: u32,
    descs: u64,
}

/// `NVAPI_GET_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO_EX_PARAMS`
/// (nvapi.h).
#[repr(C)]
struct NvPrebuildInfoExParams {
    version: u32,
    _pad: u32,
    desc: u64,
    info: u64,
}

/// `NVAPI_D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC_EX` (nvapi.h).
#[repr(C)]
struct NvBuildDescEx {
    dest: u64,
    inputs: NvBuildInputsEx,
    source: u64,
    scratch: u64,
}

/// `NVAPI_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_EX_PARAMS` (nvapi.h).
#[repr(C)]
struct NvBuildAsExParams {
    version: u32,
    _pad: u32,
    desc: u64,
    num_postbuild: u32,
    _pad2: u32,
    postbuild: u64,
}

/// `D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS` (d3d12.h).
#[repr(C)]
struct D3D12BuildInputs {
    as_type: u32,
    flags: u32,
    num_descs: u32,
    descs_layout: u32,
    descs: u64,
}

/// `D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC` (d3d12.h).
#[repr(C)]
struct D3D12BuildDesc {
    dest: u64,
    inputs: D3D12BuildInputs,
    source: u64,
    scratch: u64,
}

/// `IUnknown::QueryInterface(obj, iid)`.
fn query_interface(obj: u64, iid: &[u8; 16]) -> Option<u64> {
    let vt = ptr::vtbl::<IUnknownVtbl>(obj);
    if vt.addr() == 0 {
        return None;
    }
    let qi = field!(vt, IUnknownVtbl.query_interface).read();
    let mut guid = *iid;
    let mut out = 0u64;
    let hr = ptr::call3(qi, obj, ptr::addr_of(&mut guid), ptr::addr_of(&mut out)) as i32;
    (hr >= 0 && out != 0).then_some(out)
}

/// `IUnknown::Release(obj)`.
fn release(obj: u64) {
    let vt = ptr::vtbl::<IUnknownVtbl>(obj);
    if vt.addr() != 0 {
        let rel = field!(vt, IUnknownVtbl.release).read();
        ptr::call1(rel, obj);
    }
}

/// Translate `NVAPI_D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_EX`
/// at `ex` into standard D3D12 inputs and invoke `f`.
///
/// The first 56 bytes of `NVAPI_D3D12_RAYTRACING_GEOMETRY_DESC_EX` for
/// `TRIANGLES` (0) and `PROCEDURAL_PRIMITIVE_AABBS` (1) match
/// `D3D12_RAYTRACING_GEOMETRY_DESC` layout-for-layout, so strided `ARRAY`
/// inputs are forwarded via `D3D12_ELEMENTS_LAYOUT_ARRAY_OF_POINTERS`
/// without copying descriptor payloads.
fn with_d3d12_inputs(ex: GuestPtr<NvBuildInputsEx>, f: impl FnOnce(D3D12BuildInputs) -> NvStatus) -> NvStatus {
    let as_type = field!(ex, NvBuildInputsEx.as_type).read();
    let flags = field!(ex, NvBuildInputsEx.flags).read();
    let num_descs = field!(ex, NvBuildInputsEx.num_descs).read();
    let descs_layout = field!(ex, NvBuildInputsEx.descs_layout).read();
    let geom_stride = field!(ex, NvBuildInputsEx.geom_stride).read();
    let descs = field!(ex, NvBuildInputsEx.descs).read();

    if flags & !STANDARD_BUILD_FLAGS != 0 {
        return NVAPI_NOT_SUPPORTED;
    }

    match as_type {
        AS_TYPE_TOP_LEVEL => {
            if descs_layout > LAYOUT_ARRAY_OF_POINTERS {
                return NVAPI_INVALID_ARGUMENT;
            }
            f(D3D12BuildInputs { as_type, flags, num_descs, descs_layout, descs })
        }
        AS_TYPE_BOTTOM_LEVEL => {
            if num_descs == 0 {
                if descs_layout > LAYOUT_ARRAY_OF_POINTERS {
                    return NVAPI_INVALID_ARGUMENT;
                }
                return f(D3D12BuildInputs { as_type, flags, num_descs: 0, descs_layout, descs: 0 });
            }
            if descs == 0 {
                return NVAPI_INVALID_ARGUMENT;
            }
            match descs_layout {
                LAYOUT_ARRAY_OF_POINTERS => {
                    let table = GuestPtr::<u64>::new(descs);
                    for i in 0..num_descs as usize {
                        let elem = table.add(i).read();
                        if elem == 0 {
                            return NVAPI_INVALID_ARGUMENT;
                        }
                        if ptr::read_u32(elem) > GEOM_TYPE_AABBS {
                            return NVAPI_NOT_SUPPORTED;
                        }
                    }
                    f(D3D12BuildInputs { as_type, flags, num_descs, descs_layout, descs })
                }
                LAYOUT_ARRAY => {
                    if geom_stride < D3D12_GEOMETRY_DESC_SIZE {
                        return NVAPI_INVALID_ARGUMENT;
                    }
                    let stride = u64::from(geom_stride);
                    for i in 0..u64::from(num_descs) {
                        let Some(elem) = i.checked_mul(stride).and_then(|o| descs.checked_add(o)) else {
                            return NVAPI_INVALID_ARGUMENT;
                        };
                        if ptr::read_u32(elem) > GEOM_TYPE_AABBS {
                            return NVAPI_NOT_SUPPORTED;
                        }
                    }
                    if geom_stride == D3D12_GEOMETRY_DESC_SIZE {
                        return f(D3D12BuildInputs { as_type, flags, num_descs, descs_layout: LAYOUT_ARRAY, descs });
                    }
                    let count = num_descs as usize;
                    if count <= STACK_PTRS {
                        let mut ptrs = [0u64; STACK_PTRS];
                        for (i, slot) in ptrs[..count].iter_mut().enumerate() {
                            *slot = descs + (i as u64) * stride;
                        }
                        f(D3D12BuildInputs {
                            as_type,
                            flags,
                            num_descs,
                            descs_layout: LAYOUT_ARRAY_OF_POINTERS,
                            descs: ptr::addr_of(&mut ptrs),
                        })
                    } else {
                        let Some(bytes) = u64::from(num_descs).checked_mul(8) else {
                            return NVAPI_INVALID_ARGUMENT;
                        };
                        let Some(buf) = imports::HeapBlock::new(bytes) else {
                            return NVAPI_ERROR;
                        };
                        let dst = GuestPtr::<u64>::new(buf.addr());
                        for i in 0..count {
                            dst.add(i).write(descs + (i as u64) * stride);
                        }
                        f(D3D12BuildInputs {
                            as_type,
                            flags,
                            num_descs,
                            descs_layout: LAYOUT_ARRAY_OF_POINTERS,
                            descs: buf.addr(),
                        })
                    }
                }
                _ => NVAPI_INVALID_ARGUMENT,
            }
        }
        _ => NVAPI_NOT_SUPPORTED,
    }
}

/// `NvAPI_Status NvAPI_D3D12_GetRaytracingCaps(ID3D12Device *pDevice,
/// NVAPI_D3D12_RAYTRACING_CAPS_TYPE type, void *pData, size_t dataSize)`.
pub extern "system" fn get_raytracing_caps(device: u64, cap_type: u32, data: u64, data_size: usize) -> NvStatus {
    if device == 0 || data == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    match cap_type {
        CAPS_TYPE_THREAD_REORDERING | CAPS_TYPE_OPACITY_MICROMAP | CAPS_TYPE_DISPLACED_MICROMESH => {
            if data_size != 4 {
                return NVAPI_INVALID_ARGUMENT;
            }
            ptr::write_u32(data, 0);
            NVAPI_OK
        }
        _ => NVAPI_NOT_SUPPORTED,
    }
}

/// `NvAPI_Status NvAPI_D3D12_GetRaytracingAccelerationStructurePrebuildInfoEx(
/// ID3D12Device5 *pDevice,
/// NVAPI_GET_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO_EX_PARAMS
/// *pParams)`.
pub extern "system" fn get_raytracing_as_prebuild_info_ex(device: u64, params: u64) -> NvStatus {
    if device == 0 || params == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    let p = GuestPtr::<NvPrebuildInfoExParams>::new(params);
    if field!(p, NvPrebuildInfoExParams.version).read() != PREBUILD_INFO_EX_PARAMS_VER1 {
        return NVAPI_INCOMPATIBLE_STRUCT_VERSION;
    }
    let desc = field!(p, NvPrebuildInfoExParams.desc).read();
    let info = field!(p, NvPrebuildInfoExParams.info).read();
    if desc == 0 || info == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    with_d3d12_inputs(GuestPtr::new(desc), |mut inputs| {
        let Some(dev5) = query_interface(device, &IID_ID3D12_DEVICE5) else {
            return NVAPI_NOT_SUPPORTED;
        };
        let prebuild = field!(ptr::vtbl::<ID3D12Device5Vtbl>(dev5), ID3D12Device5Vtbl.get_rt_as_prebuild_info).read();
        ptr::call3(prebuild, dev5, ptr::addr_of(&mut inputs), info);
        release(dev5);
        NVAPI_OK
    })
}

/// `NvAPI_Status NvAPI_D3D12_BuildRaytracingAccelerationStructureEx(
/// ID3D12GraphicsCommandList4 *pCommandList,
/// const NVAPI_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_EX_PARAMS *pParams)`.
pub extern "system" fn build_raytracing_as_ex(cmd_list: u64, params: u64) -> NvStatus {
    if cmd_list == 0 || params == 0 {
        return NVAPI_INVALID_ARGUMENT;
    }
    let p = GuestPtr::<NvBuildAsExParams>::new(params);
    if field!(p, NvBuildAsExParams.version).read() != BUILD_AS_EX_PARAMS_VER1 {
        return NVAPI_INCOMPATIBLE_STRUCT_VERSION;
    }
    let desc_addr = field!(p, NvBuildAsExParams.desc).read();
    let num_postbuild = field!(p, NvBuildAsExParams.num_postbuild).read();
    let postbuild = field!(p, NvBuildAsExParams.postbuild).read();
    if desc_addr == 0 || (num_postbuild != 0 && postbuild == 0) {
        return NVAPI_INVALID_ARGUMENT;
    }
    let desc = GuestPtr::<NvBuildDescEx>::new(desc_addr);
    let dest = field!(desc, NvBuildDescEx.dest).read();
    let source = field!(desc, NvBuildDescEx.source).read();
    let scratch = field!(desc, NvBuildDescEx.scratch).read();
    with_d3d12_inputs(field!(desc, NvBuildDescEx.inputs), |inputs| {
        let Some(cl4) = query_interface(cmd_list, &IID_ID3D12_GRAPHICS_COMMAND_LIST4) else {
            return NVAPI_NOT_SUPPORTED;
        };
        let mut d3d_desc = D3D12BuildDesc { dest, inputs, source, scratch };
        let build =
            field!(ptr::vtbl::<ID3D12GraphicsCommandList4Vtbl>(cl4), ID3D12GraphicsCommandList4Vtbl.build_rt_as).read();
        ptr::call4(build, cl4, ptr::addr_of(&mut d3d_desc), u64::from(num_postbuild), postbuild);
        release(cl4);
        NVAPI_OK
    })
}
