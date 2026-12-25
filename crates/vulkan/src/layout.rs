//! The Vulkan structures the engine reads or rewrites, for their sizes
//! and their fields' offsets (`offset_of!`, D688 rule 13): x86-64, laid
//! out as the registry's C declarations are, on Windows and Linux alike.
//! They are never built; the engine reads and writes their bytes.

// Only `offset_of!` and `size_of` use these types.
#![allow(dead_code)]

/// `VK_MAX_EXTENSION_NAME_SIZE`.
pub const MAX_EXTENSION_NAME_SIZE: usize = 256;
/// `VK_MAX_DEVICE_GROUP_SIZE`.
pub const MAX_DEVICE_GROUP_SIZE: usize = 32;

/// `VkBaseInStructure`: the head of every structure in a `pNext` chain.
#[derive(Debug)]
#[repr(C)]
pub struct BaseStructure {
    pub s_type: u32,
    pub p_next: u64,
}

/// `VkInstanceCreateInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct InstanceCreateInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub p_application_info: u64,
    pub enabled_layer_count: u32,
    pub pp_enabled_layer_names: u64,
    pub enabled_extension_count: u32,
    pub pp_enabled_extension_names: u64,
}

/// `VkDeviceCreateInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct DeviceCreateInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub queue_create_info_count: u32,
    pub p_queue_create_infos: u64,
    pub enabled_layer_count: u32,
    pub pp_enabled_layer_names: u64,
    pub enabled_extension_count: u32,
    pub pp_enabled_extension_names: u64,
    pub p_enabled_features: u64,
}

/// `VkCommandBufferAllocateInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct CommandBufferAllocateInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub command_pool: u64,
    pub level: u32,
    pub command_buffer_count: u32,
}

/// `VkPhysicalDeviceFeatures`: a `VkBool32` each.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceFeatures {
    /// `robustBufferAccess` to `shaderResourceMinLod`.
    pub before: [u32; 44],
    /// `sparseBinding` to `sparseResidencyAliased`.
    pub sparse: [u32; 9],
    /// `variableMultisampleRate` and `inheritedQueries`.
    pub after: [u32; 2],
}

/// `VkPhysicalDeviceFeatures2`.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceFeatures2 {
    pub s_type: u32,
    pub p_next: u64,
    pub features: PhysicalDeviceFeatures,
}

/// `VkPhysicalDeviceImageFormatInfo2`.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceImageFormatInfo2 {
    pub s_type: u32,
    pub p_next: u64,
    pub format: u32,
    pub image_type: u32,
    pub tiling: u32,
    pub usage: u32,
    pub flags: u32,
}

/// `VkPhysicalDeviceGroupProperties`.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceGroupProperties {
    pub s_type: u32,
    pub p_next: u64,
    pub physical_device_count: u32,
    pub physical_devices: [u64; MAX_DEVICE_GROUP_SIZE],
    pub subset_allocation: u32,
}

/// `VkPhysicalDeviceProperties`' first field; the version is all the
/// engine touches.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceProperties {
    pub api_version: u32,
}

/// `VkPhysicalDeviceProperties2`, up to its `properties`.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceProperties2 {
    pub s_type: u32,
    pub p_next: u64,
    pub properties: PhysicalDeviceProperties,
}

/// `VkPhysicalDeviceIDProperties` (D825), and the same fields at the same
/// offsets at the head of `VkPhysicalDeviceVulkan11Properties`.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceIdProperties {
    pub s_type: u32,
    pub p_next: u64,
    pub device_uuid: [u8; 16],
    pub driver_uuid: [u8; 16],
    pub device_luid: [u8; 8],
    pub device_node_mask: u32,
    pub device_luid_valid: u32,
}

/// `VkPhysicalDeviceDrmPropertiesEXT` (D825).
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceDrmProperties {
    pub s_type: u32,
    pub p_next: u64,
    pub has_primary: u32,
    pub has_render: u32,
    pub primary_major: i64,
    pub primary_minor: i64,
    pub render_major: i64,
    pub render_minor: i64,
}

const _: () = {
    assert!(core::mem::offset_of!(PhysicalDeviceIdProperties, device_luid) == 48);
    assert!(core::mem::offset_of!(PhysicalDeviceIdProperties, device_node_mask) == 56);
    assert!(core::mem::offset_of!(PhysicalDeviceIdProperties, device_luid_valid) == 60);
    assert!(core::mem::size_of::<PhysicalDeviceDrmProperties>() == 56);
    assert!(core::mem::offset_of!(PhysicalDeviceDrmProperties, primary_minor) == 32);
};

/// `VkExtensionProperties`.
#[derive(Debug)]
#[repr(C)]
pub struct ExtensionProperties {
    pub extension_name: [u8; MAX_EXTENSION_NAME_SIZE],
    pub spec_version: u32,
}

/// `VK_STRUCTURE_TYPE_WAYLAND_SURFACE_CREATE_INFO_KHR` (extension 7,
/// offset 0).
pub const WAYLAND_SURFACE_CREATE_INFO_KHR: u32 = 1_000_006_000;

/// `VkWin32SurfaceCreateInfoKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct Win32SurfaceCreateInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub hinstance: u64,
    pub hwnd: u64,
}

/// `VkWaylandSurfaceCreateInfoKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct WaylandSurfaceCreateInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub display: u64,
    pub surface: u64,
}

/// `VkExtent2D`.
#[derive(Debug)]
#[repr(C)]
pub struct Extent2D {
    pub width: u32,
    pub height: u32,
}

/// `VkSurfaceCapabilitiesKHR`, up to the extents minwine rewrites.
#[derive(Debug)]
#[repr(C)]
pub struct SurfaceCapabilities {
    pub min_image_count: u32,
    pub max_image_count: u32,
    pub current_extent: Extent2D,
    pub min_image_extent: Extent2D,
    pub max_image_extent: Extent2D,
}

/// `VkSurfaceCapabilities2KHR`.
#[derive(Debug)]
#[repr(C)]
pub struct SurfaceCapabilities2 {
    pub s_type: u32,
    pub p_next: u64,
    pub surface_capabilities: SurfaceCapabilities,
}

/// `VkSurfaceCapabilities2EXT` (`VK_EXT_display_surface_counter`), up to
/// its extents.
#[derive(Debug)]
#[repr(C)]
pub struct SurfaceCapabilities2Ext {
    pub s_type: u32,
    pub p_next: u64,
    pub capabilities: SurfaceCapabilities,
}

/// `VkPhysicalDeviceSurfaceInfo2KHR`.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceSurfaceInfo2 {
    pub s_type: u32,
    pub p_next: u64,
    pub surface: u64,
}

/// `VkSwapchainCreateInfoKHR`, up to its `imageExtent`.
#[derive(Debug)]
#[repr(C)]
pub struct SwapchainCreateInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub surface: u64,
    pub min_image_count: u32,
    pub image_format: u32,
    pub image_color_space: u32,
    pub image_extent: Extent2D,
    pub image_array_layers: u32,
    pub image_usage: u32,
    pub image_sharing_mode: u32,
    pub queue_family_index_count: u32,
    pub p_queue_family_indices: u64,
    pub pre_transform: u32,
    pub composite_alpha: u32,
    pub present_mode: u32,
    pub clipped: u32,
    pub old_swapchain: u64,
}

/// `VkSurfacePresentModeKHR`: the present mode a surface query is about.
#[derive(Debug)]
#[repr(C)]
pub struct SurfacePresentMode {
    pub s_type: u32,
    pub p_next: u64,
    pub present_mode: u32,
}

/// A structure that is a list of present modes, one shape for
/// `VkSurfacePresentModeCompatibilityKHR` and
/// `VkLatencySurfaceCapabilitiesNV` (which the driver fills),
/// `VkSwapchainPresentModesCreateInfoKHR` and
/// `VkSwapchainPresentModeInfoKHR` (whose count is the swapchains').
#[derive(Debug)]
#[repr(C)]
pub struct PresentModeList {
    pub s_type: u32,
    pub p_next: u64,
    pub count: u32,
    pub p_present_modes: u64,
}

/// `VkDebugUtilsObjectNameInfoEXT` and `VkDebugUtilsObjectTagInfoEXT`, up to
/// the object.
#[derive(Debug)]
#[repr(C)]
pub struct DebugUtilsObject {
    pub s_type: u32,
    pub p_next: u64,
    pub object_type: u32,
    pub object_handle: u64,
}

/// `VkAcquireNextImageInfoKHR`, up to its swapchain.
#[derive(Debug)]
#[repr(C)]
pub struct AcquireNextImageInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub swapchain: u64,
}

/// `VkPresentInfoKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct PresentInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub wait_semaphore_count: u32,
    pub p_wait_semaphores: u64,
    pub swapchain_count: u32,
    pub p_swapchains: u64,
    pub p_image_indices: u64,
    pub p_results: u64,
}

/// `VkSwapchainPresentFenceInfoKHR`: a fence for each swapchain of a present.
#[derive(Debug)]
#[repr(C)]
pub struct PresentFences {
    pub s_type: u32,
    pub p_next: u64,
    pub swapchain_count: u32,
    pub p_fences: u64,
}

/// `VkPresentWait2InfoKHR`.
#[derive(Debug)]
#[repr(C)]
pub struct PresentWait2Info {
    pub s_type: u32,
    pub p_next: u64,
    pub present_id: u64,
    pub timeout: u64,
}

/// `VkApplicationInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct ApplicationInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub p_application_name: u64,
    pub application_version: u32,
    pub p_engine_name: u64,
    pub engine_version: u32,
    pub api_version: u32,
}

/// `VkPhysicalDeviceMemoryProperties`, up to its heaps.
#[derive(Debug)]
#[repr(C)]
pub struct PhysicalDeviceMemoryProperties {
    pub memory_type_count: u32,
    /// `propertyFlags`, then `heapIndex`.
    pub memory_types: [[u32; 2]; 32],
}

/// `VkMemoryAllocateInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct MemoryAllocateInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub allocation_size: u64,
    pub memory_type_index: u32,
}

/// `VkImportMemoryHostPointerInfoEXT`.
#[derive(Debug)]
#[repr(C)]
pub struct ImportMemoryHostPointerInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub handle_type: u32,
    pub p_host_pointer: u64,
}

/// A structure with one 64-bit field: `VkMemoryMapPlacedInfoEXT`,
/// `VkPhysicalDeviceMapMemoryPlacedPropertiesEXT` and
/// `VkPhysicalDeviceExternalMemoryHostPropertiesEXT`.
#[derive(Debug)]
#[repr(C)]
pub struct OneU64 {
    pub s_type: u32,
    pub p_next: u64,
    pub value: u64,
}

/// A structure with one 32-bit field: `VkExternalMemoryBufferCreateInfo`,
/// `VkExternalMemoryImageCreateInfo` and `VkMemoryHostPointerPropertiesEXT`.
#[derive(Debug)]
#[repr(C)]
pub struct OneU32 {
    pub s_type: u32,
    pub p_next: u64,
    pub value: u32,
}

/// `VkPhysicalDeviceMapMemoryPlacedFeaturesEXT`.
#[derive(Debug)]
#[repr(C)]
pub struct MapMemoryPlacedFeatures {
    pub s_type: u32,
    pub p_next: u64,
    pub memory_map_placed: u32,
    pub memory_map_range_placed: u32,
    pub memory_unmap_reserve: u32,
}

/// `VkMemoryMapInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct MemoryMapInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub memory: u64,
    pub offset: u64,
    pub size: u64,
}

/// `VkMemoryUnmapInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct MemoryUnmapInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub memory: u64,
}

/// `VkBufferCreateInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct BufferCreateInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub size: u64,
    pub usage: u32,
    pub sharing_mode: u32,
    pub queue_family_index_count: u32,
    pub p_queue_family_indices: u64,
}

/// `VkImageCreateInfo`.
#[derive(Debug)]
#[repr(C)]
pub struct ImageCreateInfo {
    pub s_type: u32,
    pub p_next: u64,
    pub flags: u32,
    pub image_type: u32,
    pub format: u32,
    pub extent: [u32; 3],
    pub mip_levels: u32,
    pub array_layers: u32,
    pub samples: u32,
    pub tiling: u32,
    pub usage: u32,
    pub sharing_mode: u32,
    pub queue_family_index_count: u32,
    pub p_queue_family_indices: u64,
    pub initial_layout: u32,
}

/// A `u32` field of a structure's bytes.
pub fn field_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + size_of::<u32>()].try_into().expect("a 4-byte field"))
}

/// A `u64` field of a structure's bytes.
pub fn field_u64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + size_of::<u64>()].try_into().expect("an 8-byte field"))
}

/// Sets a `u32` field of a structure's bytes.
pub fn set_field_u32(bytes: &mut [u8], at: usize, v: u32) {
    bytes[at..at + size_of::<u32>()].copy_from_slice(&v.to_le_bytes());
}

/// Sets a `u64` field of a structure's bytes.
pub fn set_field_u64(bytes: &mut [u8], at: usize, v: u64) {
    bytes[at..at + size_of::<u64>()].copy_from_slice(&v.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::offset_of;

    #[test]
    fn layouts_match_the_registry() {
        // Sizes and offsets as gcc gives them for the registry's headers.
        assert_eq!(size_of::<InstanceCreateInfo>(), 64);
        assert_eq!(offset_of!(InstanceCreateInfo, enabled_layer_count), 32);
        assert_eq!(offset_of!(InstanceCreateInfo, enabled_extension_count), 48);
        assert_eq!(offset_of!(InstanceCreateInfo, pp_enabled_extension_names), 56);
        assert_eq!(size_of::<DeviceCreateInfo>(), 72);
        assert_eq!(offset_of!(DeviceCreateInfo, enabled_layer_count), 32);
        assert_eq!(offset_of!(DeviceCreateInfo, pp_enabled_extension_names), 56);
        assert_eq!(offset_of!(DeviceCreateInfo, p_enabled_features), 64);
        assert_eq!((size_of::<PhysicalDeviceFeatures>(), offset_of!(PhysicalDeviceFeatures, sparse)), (220, 176));
        assert_eq!((size_of::<PhysicalDeviceFeatures2>(), offset_of!(PhysicalDeviceFeatures2, features)), (240, 16));
        assert_eq!(size_of::<PhysicalDeviceImageFormatInfo2>(), 40);
        assert_eq!(offset_of!(PhysicalDeviceImageFormatInfo2, flags), 32);
        assert_eq!(size_of::<CommandBufferAllocateInfo>(), 32);
        assert_eq!(offset_of!(CommandBufferAllocateInfo, command_pool), 16);
        assert_eq!(offset_of!(CommandBufferAllocateInfo, command_buffer_count), 28);
        assert_eq!(size_of::<PhysicalDeviceGroupProperties>(), 288);
        assert_eq!(offset_of!(PhysicalDeviceGroupProperties, physical_device_count), 16);
        assert_eq!(offset_of!(PhysicalDeviceGroupProperties, physical_devices), 24);
        assert_eq!(offset_of!(PhysicalDeviceProperties2, properties), 16);
        assert_eq!(size_of::<ExtensionProperties>(), 260);
        assert_eq!(offset_of!(BaseStructure, p_next), 8);
        assert_eq!(offset_of!(Win32SurfaceCreateInfo, hwnd), 32);
        assert_eq!(size_of::<WaylandSurfaceCreateInfo>(), 40);
        assert_eq!(offset_of!(WaylandSurfaceCreateInfo, display), 24);
        assert_eq!(offset_of!(WaylandSurfaceCreateInfo, surface), 32);
        assert_eq!(offset_of!(SurfaceCapabilities, current_extent), 8);
        assert_eq!(offset_of!(SurfaceCapabilities, min_image_extent), 16);
        assert_eq!(offset_of!(SurfaceCapabilities, max_image_extent), 24);
        assert_eq!(offset_of!(SurfaceCapabilities2, surface_capabilities), 16);
        assert_eq!(offset_of!(SurfaceCapabilities2Ext, capabilities), 16);
        assert_eq!(offset_of!(PhysicalDeviceSurfaceInfo2, surface), 16);
        assert_eq!(size_of::<SwapchainCreateInfo>(), 104);
        assert_eq!(offset_of!(SwapchainCreateInfo, surface), 24);
        assert_eq!(offset_of!(SwapchainCreateInfo, image_extent), 44);
        assert_eq!(offset_of!(SwapchainCreateInfo, present_mode), 88);
        assert_eq!(offset_of!(SwapchainCreateInfo, old_swapchain), 96);
        assert_eq!(size_of::<PhysicalDeviceSurfaceInfo2>(), 24);
        assert_eq!(offset_of!(SurfacePresentMode, present_mode), 16);
        assert_eq!(size_of::<PresentModeList>(), 32);
        assert_eq!(offset_of!(PresentModeList, count), 16);
        assert_eq!(offset_of!(PresentModeList, p_present_modes), 24);
        assert_eq!(offset_of!(DebugUtilsObject, object_type), 16);
        assert_eq!(offset_of!(DebugUtilsObject, object_handle), 24);
        assert_eq!(offset_of!(AcquireNextImageInfo, swapchain), 16);
        assert_eq!(size_of::<PresentInfo>(), 64);
        assert_eq!(offset_of!(PresentInfo, wait_semaphore_count), 16);
        assert_eq!(offset_of!(PresentInfo, p_wait_semaphores), 24);
        assert_eq!(offset_of!(PresentInfo, swapchain_count), 32);
        assert_eq!(offset_of!(PresentInfo, p_swapchains), 40);
        assert_eq!(offset_of!(PresentInfo, p_results), 56);
        assert_eq!(offset_of!(PresentFences, swapchain_count), 16);
        assert_eq!(offset_of!(PresentFences, p_fences), 24);
        assert_eq!(size_of::<PresentWait2Info>(), 32);
        assert_eq!(offset_of!(PresentWait2Info, timeout), 24);
        assert_eq!((size_of::<ApplicationInfo>(), offset_of!(ApplicationInfo, api_version)), (48, 44));
        assert_eq!(size_of::<PhysicalDeviceMemoryProperties>(), 260, "the heaps follow, 8-aligned");
        assert_eq!((size_of::<MemoryAllocateInfo>(), offset_of!(MemoryAllocateInfo, memory_type_index)), (32, 24));
        assert_eq!(size_of::<ImportMemoryHostPointerInfo>(), 32);
        assert_eq!(offset_of!(ImportMemoryHostPointerInfo, p_host_pointer), 24);
        assert_eq!((size_of::<OneU64>(), size_of::<OneU32>()), (24, 24));
        assert_eq!(size_of::<MapMemoryPlacedFeatures>(), 32);
        assert_eq!((size_of::<MemoryMapInfo>(), offset_of!(MemoryMapInfo, memory)), (48, 24));
        assert_eq!((size_of::<MemoryUnmapInfo>(), offset_of!(MemoryUnmapInfo, memory)), (32, 24));
        assert_eq!((size_of::<BufferCreateInfo>(), offset_of!(BufferCreateInfo, usage)), (56, 32));
        assert_eq!((size_of::<ImageCreateInfo>(), offset_of!(ImageCreateInfo, initial_layout)), (88, 80));
    }

    #[test]
    fn fields() {
        let mut b = [0u8; 16];
        set_field_u32(&mut b, 4, 7);
        set_field_u64(&mut b, 8, u64::MAX - 1);
        assert_eq!(field_u32(&b, 4), 7);
        assert_eq!(field_u64(&b, 8), u64::MAX - 1);
    }
}
