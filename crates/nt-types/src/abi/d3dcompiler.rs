//! Shader reflection (M11, D807): the compiled-shader container `D3DReflect`
//! reads, and the descriptions `ID3D11ShaderReflection` and its constant
//! buffer, variable and type interfaces fill (`d3d11shader.h`).
//!
//! The container ("DXBC") and its RDEF, signature and STAT chunks are not
//! described by any SDK header: their layouts here are the format as shader
//! tools and drivers read it. Windows' `D3DReflect` reads what its compiler makes the
//! same way (native run D42, D1506). The
//! instruction stream in SHDR/SHEX is the tokenized program format of the
//! WDK's `d3d11TokenizedProgramFormat.hpp`. The `D3D11_*_DESC` structures
//! are the SDK's.

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// The container's header: `DXBC`, a 16-byte checksum, 1, the total
    /// size and the chunk count; the chunks' offsets (from the container's
    /// start) follow as `u32`s.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DxbcHeader {
        pub magic: [u8; 4] = 0,
        pub checksum: [u32; 4] = 4,
        pub one: u32 = 20,
        pub total_size: u32 = 24,
        pub chunk_count: u32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// A chunk's header: its four-character code and the size of the data
    /// that follows.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct DxbcChunk {
        pub fourcc: [u8; 4] = 0,
        pub size: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// RDEF's header. Offsets are from the chunk data's start. `version`
    /// is the minor version, the major version, then the program type
    /// (`0xFFFF` pixel, `0xFFFE` vertex, `0x4753` geometry, `0x4853` hull,
    /// `0x4453` domain, `0x4353` compute).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RdefHeader {
        pub cb_count: u32 = 0,
        pub cb_offset: u32 = 4,
        pub binding_count: u32 = 8,
        pub binding_offset: u32 = 12,
        pub minor: u8 = 16,
        pub major: u8 = 17,
        pub program_type: u16 = 18,
        pub flags: u32 = 20,
        pub creator_offset: u32 = 24,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// RDEF's shader model 5 extension after the header: `RD11`, then the
    /// sizes of the header, a constant buffer, a binding, a variable, a
    /// type and a member description, and the interface slot count.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Rd11 {
        pub magic: [u8; 4] = 0,
        pub header_size: u32 = 4,
        pub cb_size: u32 = 8,
        pub binding_size: u32 = 12,
        pub variable_size: u32 = 16,
        pub type_size: u32 = 20,
        pub member_size: u32 = 24,
        pub interface_slots: u32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// A constant buffer in RDEF: name, variable count and offset, size,
    /// flags, `D3D_CBUFFER_TYPE`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RdefConstantBuffer {
        pub name_offset: u32 = 0,
        pub variable_count: u32 = 4,
        pub variable_offset: u32 = 8,
        pub size: u32 = 12,
        pub flags: u32 = 16,
        pub kind: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// A resource binding in RDEF: name, `D3D_SHADER_INPUT_TYPE`,
    /// `D3D_RESOURCE_RETURN_TYPE`, `D3D_SRV_DIMENSION`, sample count, bind
    /// point, bind count, flags. Shader model 5.1 adds a space and an id
    /// after it (RD11's binding size, 40).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RdefBinding {
        pub name_offset: u32 = 0,
        pub kind: u32 = 4,
        pub return_type: u32 = 8,
        pub dimension: u32 = 12,
        pub samples: u32 = 16,
        pub bind_point: u32 = 20,
        pub bind_count: u32 = 24,
        pub flags: u32 = 28,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// A variable in RDEF (shader model 4): name, start offset, size,
    /// flags, type offset, default value offset (0: none).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RdefVariable {
        pub name_offset: u32 = 0,
        pub start_offset: u32 = 4,
        pub size: u32 = 8,
        pub flags: u32 = 12,
        pub type_offset: u32 = 16,
        pub default_offset: u32 = 20,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// What shader model 5 adds after [`RdefVariable`]: start texture,
    /// texture size, start sampler, sampler size.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RdefVariable5 {
        pub start_texture: u32 = 0,
        pub texture_size: u32 = 4,
        pub start_sampler: u32 = 8,
        pub sampler_size: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// A type in RDEF: `D3D_SHADER_VARIABLE_CLASS`,
    /// `D3D_SHADER_VARIABLE_TYPE`, rows, columns, elements, member count,
    /// member offset.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RdefType {
        pub class: u16 = 0,
        pub kind: u16 = 2,
        pub rows: u16 = 4,
        pub columns: u16 = 6,
        pub elements: u16 = 8,
        pub members: u16 = 10,
        pub member_offset: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 20, no_padding, plain)]
    /// What shader model 5 adds after [`RdefType`]: the offsets of the type an interface
    /// is of and of a class's base, 0 for none; how many interfaces a class has, and the
    /// offset of their types' offsets; the name's offset (native run D42, D1506).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RdefType5 {
        pub sub_type: u32 = 0,
        pub base_class: u32 = 4,
        pub interface_count: u32 = 8,
        pub interface_offset: u32 = 12,
        pub name_offset: u32 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// A structure member in RDEF: name, type offset, offset in the
    /// structure.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RdefMember {
        pub name_offset: u32 = 0,
        pub type_offset: u32 = 4,
        pub offset: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// A signature chunk's header (ISGN, OSGN, PCSG and their 1/5
    /// forms): the element count and the elements' offset (8).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SignatureHeader {
        pub count: u32 = 0,
        pub offset: u32 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 24, no_padding, plain)]
    /// A signature element (ISGN, OSGN, PCSG): semantic name offset (from
    /// the chunk data's start), semantic index, `D3D_NAME`,
    /// `D3D_REGISTER_COMPONENT_TYPE`, register, mask, read/write mask.
    /// ISG1, OSG1 and PSG1 put a stream before it and a minimum precision
    /// after it (32 bytes); OSG5 puts only the stream before it (28).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SignatureElement {
        pub name_offset: u32 = 0,
        pub semantic_index: u32 = 4,
        pub system_value: u32 = 8,
        pub component_type: u32 = 12,
        pub register: u32 = 16,
        pub mask: u8 = 20,
        pub rw_mask: u8 = 21,
        pub reserved: u16 = 22,
    }
}

crate::abi_struct! {
    #[layout(size = 160, x86 = 152, no_padding, plain)]
    /// `D3D11_SHADER_DESC` (`d3d11shader.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3d11ShaderDesc {
        pub version: u32 = 0 | 0,
        pub pad0: [u8; crate::pick(4, 0)] = 4 | 4,
        pub creator: crate::Ptr = 8 | 4,
        pub flags: u32 = 16 | 8,
        pub constant_buffers: u32 = 20 | 12,
        pub bound_resources: u32 = 24 | 16,
        pub input_parameters: u32 = 28 | 20,
        pub output_parameters: u32 = 32 | 24,
        pub instruction_count: u32 = 36 | 28,
        pub temp_register_count: u32 = 40 | 32,
        pub temp_array_count: u32 = 44 | 36,
        pub def_count: u32 = 48 | 40,
        pub dcl_count: u32 = 52 | 44,
        pub texture_normal_instructions: u32 = 56 | 48,
        pub texture_load_instructions: u32 = 60 | 52,
        pub texture_comp_instructions: u32 = 64 | 56,
        pub texture_bias_instructions: u32 = 68 | 60,
        pub texture_gradient_instructions: u32 = 72 | 64,
        pub float_instruction_count: u32 = 76 | 68,
        pub int_instruction_count: u32 = 80 | 72,
        pub uint_instruction_count: u32 = 84 | 76,
        pub static_flow_control_count: u32 = 88 | 80,
        pub dynamic_flow_control_count: u32 = 92 | 84,
        pub macro_instruction_count: u32 = 96 | 88,
        pub array_instruction_count: u32 = 100 | 92,
        pub cut_instruction_count: u32 = 104 | 96,
        pub emit_instruction_count: u32 = 108 | 100,
        pub gs_output_topology: u32 = 112 | 104,
        pub gs_max_output_vertex_count: u32 = 116 | 108,
        pub input_primitive: u32 = 120 | 112,
        pub patch_constant_parameters: u32 = 124 | 116,
        pub gs_instance_count: u32 = 128 | 120,
        pub control_points: u32 = 132 | 124,
        pub hs_output_primitive: u32 = 136 | 128,
        pub hs_partitioning: u32 = 140 | 132,
        pub tessellator_domain: u32 = 144 | 136,
        pub barrier_instructions: u32 = 148 | 140,
        pub interlocked_instructions: u32 = 152 | 144,
        pub texture_store_instructions: u32 = 156 | 148,
    }
}

crate::abi_struct! {
    #[layout(size = 24, x86 = 20, no_padding, plain)]
    /// `D3D11_SHADER_BUFFER_DESC`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3d11ShaderBufferDesc {
        pub name: crate::Ptr = 0 | 0,
        pub kind: u32 = 8 | 4,
        pub variables: u32 = 12 | 8,
        pub size: u32 = 16 | 12,
        pub flags: u32 = 20 | 16,
    }
}

crate::abi_struct! {
    #[layout(size = 48, x86 = 36, no_padding, plain)]
    /// `D3D11_SHADER_VARIABLE_DESC`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3d11ShaderVariableDesc {
        pub name: crate::Ptr = 0 | 0,
        pub start_offset: u32 = 8 | 4,
        pub size: u32 = 12 | 8,
        pub flags: u32 = 16 | 12,
        pub pad0: [u8; crate::pick(4, 0)] = 20 | 16,
        pub default_value: crate::Ptr = 24 | 16,
        pub start_texture: u32 = 32 | 20,
        pub texture_size: u32 = 36 | 24,
        pub start_sampler: u32 = 40 | 28,
        pub sampler_size: u32 = 44 | 32,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 32, no_padding, plain)]
    /// `D3D11_SHADER_TYPE_DESC`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3d11ShaderTypeDesc {
        pub class: u32 = 0 | 0,
        pub kind: u32 = 4 | 4,
        pub rows: u32 = 8 | 8,
        pub columns: u32 = 12 | 12,
        pub elements: u32 = 16 | 16,
        pub members: u32 = 20 | 20,
        pub offset: u32 = 24 | 24,
        pub pad0: [u8; crate::pick(4, 0)] = 28 | 28,
        pub name: crate::Ptr = 32 | 28,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 32, no_padding, plain)]
    /// `D3D11_SHADER_INPUT_BIND_DESC`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3d11ShaderInputBindDesc {
        pub name: crate::Ptr = 0 | 0,
        pub kind: u32 = 8 | 4,
        pub bind_point: u32 = 12 | 8,
        pub bind_count: u32 = 16 | 12,
        pub flags: u32 = 20 | 16,
        pub return_type: u32 = 24 | 20,
        pub dimension: u32 = 28 | 24,
        pub samples: u32 = 32 | 28,
        pub pad0: [u8; crate::pick(4, 0)] = 36 | 32,
    }
}

crate::abi_struct! {
    #[layout(size = 40, x86 = 32, no_padding, plain)]
    /// `D3D11_SIGNATURE_PARAMETER_DESC`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct D3d11SignatureParameterDesc {
        pub semantic_name: crate::Ptr = 0 | 0,
        pub semantic_index: u32 = 8 | 4,
        pub register: u32 = 12 | 8,
        pub system_value_type: u32 = 16 | 12,
        pub component_type: u32 = 20 | 16,
        pub mask: u8 = 24 | 20,
        pub read_write_mask: u8 = 25 | 21,
        pub pad0: u16 = 26 | 22,
        pub stream: u32 = 28 | 24,
        pub min_precision: u32 = 32 | 28,
        pub pad1: [u8; crate::pick(4, 0)] = 36 | 32,
    }
}

crate::abi_struct! {
    #[layout(size = 116, no_padding, plain)]
    /// The STAT chunk's shader model 4 statistics (29 `u32`s, inferred
    /// order): the counts `D3D11_SHADER_DESC` and the instruction-count
    /// methods report. `unknown*` are not reported.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StatChunk {
        pub instruction_count: u32 = 0,
        pub temp_register_count: u32 = 4,
        pub def_count: u32 = 8,
        pub dcl_count: u32 = 12,
        pub float_instruction_count: u32 = 16,
        pub int_instruction_count: u32 = 20,
        pub uint_instruction_count: u32 = 24,
        pub static_flow_control_count: u32 = 28,
        pub dynamic_flow_control_count: u32 = 32,
        pub macro_instruction_count: u32 = 36,
        pub temp_array_count: u32 = 40,
        pub array_instruction_count: u32 = 44,
        pub cut_instruction_count: u32 = 48,
        pub emit_instruction_count: u32 = 52,
        pub texture_normal_instructions: u32 = 56,
        pub texture_load_instructions: u32 = 60,
        pub texture_comp_instructions: u32 = 64,
        pub texture_bias_instructions: u32 = 68,
        pub texture_gradient_instructions: u32 = 72,
        pub mov_instruction_count: u32 = 76,
        pub movc_instruction_count: u32 = 80,
        pub conversion_instruction_count: u32 = 84,
        pub unknown0: u32 = 88,
        pub input_primitive: u32 = 92,
        pub gs_output_topology: u32 = 96,
        pub gs_max_output_vertex_count: u32 = 100,
        pub unknown1: u32 = 104,
        pub unknown2: u32 = 108,
        /// Whether a pixel shader runs for each sample (native run D42, D1506).
        pub sample_frequency: u32 = 112,
    }
}

crate::abi_struct! {
    #[layout(size = 32, no_padding, plain)]
    /// What a shader model 5 STAT chunk (148 bytes) adds after
    /// [`StatChunk`] (inferred order).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct StatChunk5 {
        pub gs_instance_count: u32 = 0,
        pub control_points: u32 = 4,
        pub hs_output_primitive: u32 = 8,
        pub hs_partitioning: u32 = 12,
        pub tessellator_domain: u32 = 16,
        pub barrier_instructions: u32 = 20,
        pub interlocked_instructions: u32 = 24,
        pub texture_store_instructions: u32 = 28,
    }
}
