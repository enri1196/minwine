//! What a 32-bit program is not offered, because it has no conversion
//! (D1168), next to a 64-bit one on the same driver.

use super::*;

pub(super) const EXTENSIONS: [&str; 4] =
    ["VK_KHR_swapchain", "VK_KHR_video_queue", "VK_KHR_video_decode_queue", "VK_KHR_video_decode_h264"];
pub(super) const COMMANDS: [&str; 2] = ["vkGetPhysicalDeviceVideoCapabilitiesKHR", "vkCmdDecodeVideoKHR"];

/// The extensions, whether the commands are found by instance and by device,
/// and what a device with the video extensions is.
fn offered(program32: bool) -> (Vec<String>, [bool; 3], i32) {
    let m = FakeMemory::new();
    let (e, h) = (Engine::new(), FakeHost { program32, video: true, ..FakeHost::new(&m) });
    make_device(&e, &h);
    let (count, props) = (m.zeroed(4), m.zeroed(260 * EXTENSIONS.len()));
    m.write_u32(count, EXTENSIONS.len() as u32).unwrap();
    assert_eq!(vk(call(&e, &h, "vkEnumerateDeviceExtensionProperties", &[PHYSICAL, 0, count, props])), 0);
    let found = |by: &str, handle: u64, name: &str| call(&e, &h, by, &[handle, m.cstr(name)]).unwrap() != 0;
    let commands = [
        found("vkGetInstanceProcAddr", INSTANCE, COMMANDS[0]),
        found("vkGetInstanceProcAddr", INSTANCE, COMMANDS[1]),
        found("vkGetDeviceProcAddr", DEVICE, COMMANDS[1]),
    ];
    assert!(found("vkGetDeviceProcAddr", DEVICE, "vkCreateSwapchainKHR"), "what is converted stays");
    let ptrs: Vec<u8> = EXTENSIONS[1..3].iter().flat_map(|e| m.cstr(e).to_le_bytes()).collect();
    let mut info = vec![0u8; size_of::<DeviceCreateInfo>()];
    info[0..4].copy_from_slice(&3u32.to_le_bytes());
    info[offset_of!(DeviceCreateInfo, enabled_extension_count)] = 2;
    let at = offset_of!(DeviceCreateInfo, pp_enabled_extension_names);
    info[at..at + 8].copy_from_slice(&m.map(&ptrs).to_le_bytes());
    let made = vk(call(&e, &h, "vkCreateDevice", &[PHYSICAL, m.map(&info), 0, m.zeroed(8)]));
    (names(&m, count, props), commands, made)
}

#[test]
fn a_32_bit_program_is_not_offered_what_is_not_converted() {
    assert_eq!(offered(false), (EXTENSIONS.map(String::from).to_vec(), [true; 3], 0));
    assert_eq!(offered(true), (vec!["VK_KHR_swapchain".to_string()], [false; 3], result::ERROR_EXTENSION_NOT_PRESENT));
}
