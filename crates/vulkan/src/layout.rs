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

/// `VkExtensionProperties`.
#[derive(Debug)]
#[repr(C)]
pub struct ExtensionProperties {
    pub extension_name: [u8; MAX_EXTENSION_NAME_SIZE],
    pub spec_version: u32,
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
        assert_eq!(size_of::<CommandBufferAllocateInfo>(), 32);
        assert_eq!(offset_of!(CommandBufferAllocateInfo, command_pool), 16);
        assert_eq!(offset_of!(CommandBufferAllocateInfo, command_buffer_count), 28);
        assert_eq!(size_of::<PhysicalDeviceGroupProperties>(), 288);
        assert_eq!(offset_of!(PhysicalDeviceGroupProperties, physical_device_count), 16);
        assert_eq!(offset_of!(PhysicalDeviceGroupProperties, physical_devices), 24);
        assert_eq!(offset_of!(PhysicalDeviceProperties2, properties), 16);
        assert_eq!(size_of::<ExtensionProperties>(), 260);
        assert_eq!(offset_of!(BaseStructure, p_next), 8);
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
