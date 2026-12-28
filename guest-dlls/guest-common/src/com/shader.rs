//! Shader reflection (D1506): `d3d11shader.h`'s interfaces, in the order of its
//! methods. Those of a constant buffer, a variable and a type are no COM
//! interfaces: they have none of `IUnknown`'s methods, and live as long as the
//! reflection that gave them.

use nt_types::abi::{
    D3d11ShaderBufferDesc, D3d11ShaderDesc, D3d11ShaderInputBindDesc, D3d11ShaderTypeDesc, D3d11ShaderVariableDesc,
    D3d11SignatureParameterDesc,
};

use super::{IUnknown, iid, interface};
use crate::ptr::{Arg64, GuestPtr};

interface! {
    /// `ID3D11ShaderReflection`, d3dcompiler_47's.
    ID3D11ShaderReflection(ID3D11ShaderReflectionVtbl): IUnknown = iid::IID_ID3D11SHADERREFLECTION {
        3 => get_desc(out: GuestPtr<D3d11ShaderDesc>);
        4 => get_constant_buffer_by_index(index: u32) -> GuestPtr<ID3D11ShaderReflectionConstantBuffer>;
        5 => get_constant_buffer_by_name(name: GuestPtr<u8>) -> GuestPtr<ID3D11ShaderReflectionConstantBuffer>;
        6 => get_resource_binding_desc(index: u32, out: GuestPtr<D3d11ShaderInputBindDesc>);
        7 => get_input_parameter_desc(index: u32, out: GuestPtr<D3d11SignatureParameterDesc>);
        8 => get_output_parameter_desc(index: u32, out: GuestPtr<D3d11SignatureParameterDesc>);
        9 => get_patch_constant_parameter_desc(index: u32, out: GuestPtr<D3d11SignatureParameterDesc>);
        10 => get_variable_by_name(name: GuestPtr<u8>) -> GuestPtr<ID3D11ShaderReflectionVariable>;
        11 => get_resource_binding_desc_by_name(name: GuestPtr<u8>, out: GuestPtr<D3d11ShaderInputBindDesc>);
        12 => get_mov_instruction_count() -> u32;
        13 => get_movc_instruction_count() -> u32;
        14 => get_conversion_instruction_count() -> u32;
        15 => get_bitwise_instruction_count() -> u32;
        16 => get_gs_input_primitive() -> u32;
        17 => is_sample_frequency_shader() -> u32;
        18 => get_num_interface_slots() -> u32;
        19 => get_min_feature_level(out: GuestPtr<u32>);
        20 => get_thread_group_size(x: GuestPtr<u32>, y: GuestPtr<u32>, z: GuestPtr<u32>) -> u32;
        21 => get_requires_flags() -> Arg64;
    }

    /// `ID3D11ShaderReflectionConstantBuffer`.
    ID3D11ShaderReflectionConstantBuffer(ID3D11ShaderReflectionConstantBufferVtbl) {
        0 => get_desc(out: GuestPtr<D3d11ShaderBufferDesc>);
        1 => get_variable_by_index(index: u32) -> GuestPtr<ID3D11ShaderReflectionVariable>;
        2 => get_variable_by_name(name: GuestPtr<u8>) -> GuestPtr<ID3D11ShaderReflectionVariable>;
    }

    /// `ID3D11ShaderReflectionVariable`.
    ID3D11ShaderReflectionVariable(ID3D11ShaderReflectionVariableVtbl) {
        0 => get_desc(out: GuestPtr<D3d11ShaderVariableDesc>);
        1 => get_type() -> GuestPtr<ID3D11ShaderReflectionType>;
        2 => get_buffer() -> GuestPtr<ID3D11ShaderReflectionConstantBuffer>;
        3 => get_interface_slot(index: u32) -> u32;
    }

    /// `ID3D11ShaderReflectionType`.
    ID3D11ShaderReflectionType(ID3D11ShaderReflectionTypeVtbl) {
        0 => get_desc(out: GuestPtr<D3d11ShaderTypeDesc>);
        1 => get_member_type_by_index(index: u32) -> GuestPtr<ID3D11ShaderReflectionType>;
        2 => get_member_type_by_name(name: GuestPtr<u8>) -> GuestPtr<ID3D11ShaderReflectionType>;
        3 => get_member_type_name(index: u32) -> GuestPtr<u8>;
        4 => is_equal(other: GuestPtr<ID3D11ShaderReflectionType>);
        5 => get_sub_type() -> GuestPtr<ID3D11ShaderReflectionType>;
        6 => get_base_class() -> GuestPtr<ID3D11ShaderReflectionType>;
        7 => get_num_interfaces() -> u32;
        8 => get_interface_by_index(index: u32) -> GuestPtr<ID3D11ShaderReflectionType>;
        9 => is_of_type(other: GuestPtr<ID3D11ShaderReflectionType>);
        10 => implements_interface(base: GuestPtr<ID3D11ShaderReflectionType>);
    }
}
