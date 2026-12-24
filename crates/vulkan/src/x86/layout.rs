//! The few x86 structures the converter reads by name. Everything else goes
//! through the generated tables, which the test below holds these to.

/// `VkBaseInStructure`.
#[repr(C)]
pub struct BaseStructure {
    pub s_type: u32,
    pub p_next: u32,
}

/// `VkCommandBufferAllocateInfo`, up to the pool.
#[repr(C)]
pub struct CommandBufferAllocateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub command_pool: u64,
}

/// `VkPipelineShaderStageCreateInfo`.
#[repr(C)]
pub struct PipelineShaderStageCreateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub flags: u32,
    pub stage: u32,
    pub module: u64,
    pub p_name: u32,
    pub p_specialization_info: u32,
}

/// `VkGraphicsPipelineCreateInfo`, up to its states.
#[repr(C)]
pub struct GraphicsPipelineCreateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub flags: u32,
    pub stage_count: u32,
    pub p_stages: u32,
    pub p_vertex_input_state: u32,
    pub p_input_assembly_state: u32,
    pub p_tessellation_state: u32,
    pub p_viewport_state: u32,
    pub p_rasterization_state: u32,
    pub p_multisample_state: u32,
    pub p_depth_stencil_state: u32,
    pub p_color_blend_state: u32,
    pub p_dynamic_state: u32,
}

/// `VkGraphicsShaderGroupCreateInfoNV`.
#[repr(C)]
pub struct GraphicsShaderGroupCreateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub stage_count: u32,
    pub p_stages: u32,
    pub p_vertex_input_state: u32,
    pub p_tessellation_state: u32,
}

/// `VkGraphicsPipelineLibraryCreateInfoEXT`.
#[repr(C)]
pub struct GraphicsPipelineLibraryCreateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub flags: u32,
}

/// `VkPipelineLibraryCreateInfoKHR`.
#[repr(C)]
pub struct PipelineLibraryCreateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub library_count: u32,
    pub p_libraries: u32,
}

/// `VkPipelineCreateFlags2CreateInfo`, whose flags are 64 bits: the low half.
#[repr(C)]
pub struct PipelineCreateFlags2CreateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub flags: u32,
    pub flags_high: u32,
}

/// `VkPipelineViewportShadingRateImageStateCreateInfoNV`.
#[repr(C)]
pub struct PipelineViewportShadingRateImageStateCreateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub shading_rate_image_enable: u32,
    pub viewport_count: u32,
    pub p_shading_rate_palettes: u32,
}

/// `VkShadingRatePaletteNV`.
#[repr(C)]
pub struct ShadingRatePalette {
    pub entry_count: u32,
    pub p_entries: u32,
}

/// `VkPipelineRasterizationStateCreateInfo`, up to `rasterizerDiscardEnable`.
#[repr(C)]
pub struct PipelineRasterizationStateCreateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub flags: u32,
    pub depth_clamp_enable: u32,
    pub rasterizer_discard_enable: u32,
}

/// `VkPipelineDynamicStateCreateInfo`.
#[repr(C)]
pub struct PipelineDynamicStateCreateInfo {
    pub s_type: u32,
    pub p_next: u32,
    pub flags: u32,
    pub dynamic_state_count: u32,
    pub p_dynamic_states: u32,
}

/// `VkAccelerationStructureGeometryKHR` whose `geometry` is a
/// `VkAccelerationStructureGeometryInstancesDataKHR`, up to its data.
#[repr(C)]
pub struct AccelerationStructureGeometryInstances {
    pub s_type: u32,
    pub p_next: u32,
    pub geometry_type: u32,
    /// The union has a device address in it, and with it 8-byte alignment.
    pub _pad: u32,
    pub instances_s_type: u32,
    pub instances_p_next: u32,
    pub array_of_pointers: u32,
}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    use nt_types::vulkan::x86::{Kind, by_name};

    use super::*;

    /// The kind of the field of `name` at `at`, which starts there.
    fn kind(name: &str, at: usize) -> Kind {
        let l = by_name(name).unwrap();
        l.fields.iter().find(|f| usize::from(f.at32) == at).unwrap_or_else(|| panic!("{name}: nothing at {at}")).kind
    }

    #[test]
    fn the_structures_read_by_name_are_the_tables() {
        use GraphicsPipelineCreateInfo as G;
        for at in [
            offset_of!(G, p_stages),
            offset_of!(G, p_vertex_input_state),
            offset_of!(G, p_input_assembly_state),
            offset_of!(G, p_tessellation_state),
            offset_of!(G, p_viewport_state),
            offset_of!(G, p_rasterization_state),
            offset_of!(G, p_multisample_state),
            offset_of!(G, p_depth_stencil_state),
            offset_of!(G, p_color_blend_state),
            offset_of!(G, p_dynamic_state),
        ] {
            assert!(matches!(kind("VkGraphicsPipelineCreateInfo", at), Kind::Pointer { .. }), "{at}");
        }
        let group = "VkGraphicsShaderGroupCreateInfoNV";
        for at in [
            offset_of!(GraphicsShaderGroupCreateInfo, p_stages),
            offset_of!(GraphicsShaderGroupCreateInfo, p_vertex_input_state),
            offset_of!(GraphicsShaderGroupCreateInfo, p_tessellation_state),
        ] {
            assert!(matches!(kind(group, at), Kind::Pointer { loose, .. } if loose == (at > 12)), "{at}");
        }
        let palettes = "VkPipelineViewportShadingRateImageStateCreateInfoNV";
        let at = offset_of!(PipelineViewportShadingRateImageStateCreateInfo, p_shading_rate_palettes);
        assert!(matches!(kind(palettes, at), Kind::Pointer { loose: true, .. }));
        for (name, size) in [
            (group, size_of::<GraphicsShaderGroupCreateInfo>()),
            (palettes, size_of::<PipelineViewportShadingRateImageStateCreateInfo>()),
            ("VkShadingRatePaletteNV", size_of::<ShadingRatePalette>()),
            ("VkGraphicsPipelineLibraryCreateInfoEXT", size_of::<GraphicsPipelineLibraryCreateInfo>()),
            ("VkPipelineLibraryCreateInfoKHR", size_of::<PipelineLibraryCreateInfo>()),
            ("VkPipelineCreateFlags2CreateInfo", size_of::<PipelineCreateFlags2CreateInfo>()),
        ] {
            assert_eq!(size, by_name(name).unwrap().size32 as usize, "{name}");
        }
        let stage = by_name("VkPipelineShaderStageCreateInfo").unwrap();
        assert_eq!(size_of::<PipelineShaderStageCreateInfo>(), stage.size32 as usize);
        let at = offset_of!(PipelineShaderStageCreateInfo, p_name);
        assert_eq!(kind(stage.name, at), Kind::Address);
        let dynamic = by_name("VkPipelineDynamicStateCreateInfo").unwrap();
        assert_eq!(size_of::<PipelineDynamicStateCreateInfo>(), dynamic.size32 as usize);
        assert_eq!(kind(dynamic.name, offset_of!(PipelineDynamicStateCreateInfo, p_dynamic_states)), Kind::Address);
        assert_eq!(offset_of!(PipelineRasterizationStateCreateInfo, rasterizer_discard_enable), 16);
        assert_eq!(offset_of!(CommandBufferAllocateInfo, command_pool), 8);
        let at = offset_of!(AccelerationStructureGeometryInstances, instances_s_type);
        let Kind::Union { selector32, .. } = kind("VkAccelerationStructureGeometryKHR", at) else { panic!() };
        assert_eq!(usize::from(selector32), offset_of!(AccelerationStructureGeometryInstances, geometry_type));
    }
}
