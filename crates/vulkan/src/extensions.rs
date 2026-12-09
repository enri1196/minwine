//! What a Windows program sees of the host's extensions, and the enabled
//! lists rewritten for the host (D754 "Filtering", minwine's rules).

use nt_types::vulkan::{self, Command, ExtKind, Origin, result};

/// `VK_KHR_win32_surface`, served by minwine over the next two.
pub const WIN32_SURFACE: &str = "VK_KHR_win32_surface";
/// `VK_KHR_WIN32_SURFACE_SPEC_VERSION` in the pinned registry.
pub const WIN32_SURFACE_SPEC_VERSION: u32 = 6;
pub const SURFACE: &str = "VK_KHR_surface";
pub const WAYLAND_SURFACE: &str = "VK_KHR_wayland_surface";

/// Extensions hidden whatever the host has, apart from the
/// platform-specific ones (the registry's `platform`, which covers the
/// Win32 external handles and `VK_EXT_full_screen_exclusive`).
pub const HIDDEN: [&str; 10] = [
    // File descriptors: nothing in a Windows program has one.
    "VK_KHR_external_memory_fd",
    "VK_KHR_external_semaphore_fd",
    "VK_KHR_external_fence_fd",
    "VK_EXT_external_memory_dma_buf",
    "VK_EXT_acquire_drm_display",
    // Structures with function pointers: the driver would call guest code.
    "VK_EXT_debug_report",
    "VK_EXT_debug_utils",
    "VK_EXT_device_memory_report",
    "VK_LUNARG_direct_driver_loading",
    // A dispatchable handle of its own (`VkExternalComputeQueueNV`) that
    // minwine's dispatch does not map (D763).
    "VK_NV_external_compute_queue",
];

/// Hidden because an extension it depends on is.
const HIDDEN_DEPENDENTS: [&str; 1] = ["VK_EXT_debug_marker"];

/// True when the guest may see `name` if the host has it.
pub fn visible(name: &str) -> bool {
    let Some(ext) = vulkan::extension(name) else { return false };
    ext.platform.is_none() && !HIDDEN.contains(&name) && !HIDDEN_DEPENDENTS.contains(&name)
}

/// The instance extensions advertised, from the host's, in the host's
/// order, then `VK_KHR_win32_surface` when the host can serve it.
pub fn instance_extensions<'a>(host: &[&'a str]) -> Vec<&'a str> {
    let mut out: Vec<&str> = host
        .iter()
        .copied()
        .filter(|n| visible(n) && vulkan::extension(n).is_some_and(|e| e.kind == ExtKind::Instance))
        .collect();
    if host.contains(&SURFACE) && host.contains(&WAYLAND_SURFACE) {
        out.push(WIN32_SURFACE);
    }
    out
}

/// The device extensions advertised, from the host's.
pub fn device_extensions<'a>(host: &[&'a str]) -> Vec<&'a str> {
    host.iter()
        .copied()
        .filter(|n| visible(n) && vulkan::extension(n).is_some_and(|e| e.kind == ExtKind::Device))
        .collect()
}

/// `vkCreateInstance`'s enabled extensions as the host gets them:
/// `VK_KHR_win32_surface` becomes `VK_KHR_wayland_surface` (without a
/// duplicate). A name the guest was not offered is
/// `VK_ERROR_EXTENSION_NOT_PRESENT`, as the loader answers.
pub fn host_instance_list<'a>(guest: &[&'a str], advertised: &[&str]) -> Result<Vec<&'a str>, i32> {
    let mut out: Vec<&'a str> = Vec::with_capacity(guest.len());
    for &name in guest {
        if !advertised.contains(&name) {
            return Err(result::ERROR_EXTENSION_NOT_PRESENT);
        }
        let host = if name == WIN32_SURFACE { WAYLAND_SURFACE } else { name };
        if !out.contains(&host) {
            out.push(host);
        }
    }
    Ok(out)
}

/// `vkCreateDevice`'s enabled extensions: only advertised ones pass.
pub fn check_device_list(guest: &[&str], advertised: &[&str]) -> Result<(), i32> {
    if guest.iter().all(|n| advertised.contains(n)) { Ok(()) } else { Err(result::ERROR_EXTENSION_NOT_PRESENT) }
}

/// How a command reaches its implementation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The host's function, looked up by the command's own name.
    Host,
    /// Served by minwine: `VK_KHR_win32_surface`'s two commands.
    Win32Surface,
    /// Never offered: `vkGet*ProcAddr` answers NULL.
    Hidden,
}

/// The route of a command (D754 "Dispatch"). A command some visible
/// extension brings in, or a core one, goes to the host.
pub fn route(command: &Command) -> Route {
    match command.origin {
        Origin::Core(_) => Route::Host,
        Origin::Extensions(list) => {
            let names = || list.iter().map(|&i| vulkan::EXTENSIONS[usize::from(i)].name);
            if names().any(|n| n == WIN32_SURFACE) {
                Route::Win32Surface
            } else if names().any(visible) {
                Route::Host
            } else {
                Route::Hidden
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(name: &str) -> &'static Command {
        vulkan::command(vulkan::command_index(name).unwrap()).unwrap()
    }

    #[test]
    fn instance_filter() {
        let host = [
            "VK_KHR_surface",
            "VK_KHR_wayland_surface",
            "VK_KHR_xcb_surface",
            "VK_EXT_debug_utils",
            "VK_KHR_get_physical_device_properties2",
            "VK_KHR_display",
            "VK_KHR_swapchain",
            "VK_UNKNOWN_future",
        ];
        assert_eq!(
            instance_extensions(&host),
            ["VK_KHR_surface", "VK_KHR_get_physical_device_properties2", "VK_KHR_display", "VK_KHR_win32_surface"]
        );
        assert_eq!(instance_extensions(&["VK_KHR_surface"]), ["VK_KHR_surface"]);
    }

    #[test]
    fn device_filter() {
        let host = [
            "VK_KHR_swapchain",
            "VK_KHR_external_memory_fd",
            "VK_EXT_external_memory_dma_buf",
            "VK_EXT_debug_marker",
            "VK_EXT_device_memory_report",
            "VK_KHR_dynamic_rendering",
            "VK_KHR_surface",
        ];
        assert_eq!(device_extensions(&host), ["VK_KHR_swapchain", "VK_KHR_dynamic_rendering"]);
        // From the 1.4.363 registry (D763): DXVK 3.2.1 needs the first two.
        let host = ["VK_KHR_load_store_op_none", "VK_KHR_maintenance6", "VK_NV_external_compute_queue"];
        assert_eq!(device_extensions(&host), ["VK_KHR_load_store_op_none", "VK_KHR_maintenance6"]);
    }

    #[test]
    fn enabled_lists() {
        let adv = ["VK_KHR_surface", "VK_KHR_win32_surface"];
        assert_eq!(
            host_instance_list(&["VK_KHR_win32_surface", "VK_KHR_surface"], &adv),
            Ok(vec!["VK_KHR_wayland_surface", "VK_KHR_surface"])
        );
        assert_eq!(host_instance_list(&["VK_EXT_debug_utils"], &adv), Err(result::ERROR_EXTENSION_NOT_PRESENT));
        assert_eq!(check_device_list(&["VK_KHR_swapchain"], &["VK_KHR_swapchain"]), Ok(()));
        assert_eq!(
            check_device_list(&["VK_KHR_external_memory_fd"], &["VK_KHR_swapchain"]),
            Err(result::ERROR_EXTENSION_NOT_PRESENT)
        );
    }

    #[test]
    fn routes() {
        assert_eq!(route(cmd("vkCreateDevice")), Route::Host);
        assert_eq!(route(cmd("vkCreateSwapchainKHR")), Route::Host);
        assert_eq!(route(cmd("vkGetPhysicalDeviceFeatures2KHR")), Route::Host);
        assert_eq!(route(cmd("vkCreateWin32SurfaceKHR")), Route::Win32Surface);
        assert_eq!(route(cmd("vkGetPhysicalDeviceWin32PresentationSupportKHR")), Route::Win32Surface);
        assert_eq!(route(cmd("vkCreateWaylandSurfaceKHR")), Route::Hidden);
        assert_eq!(route(cmd("vkGetMemoryFdKHR")), Route::Hidden);
        assert_eq!(route(cmd("vkGetMemoryWin32HandleKHR")), Route::Hidden);
        assert_eq!(route(cmd("vkCreateDebugUtilsMessengerEXT")), Route::Hidden);
        assert_eq!(route(cmd("vkAcquireFullScreenExclusiveModeEXT")), Route::Hidden);
        assert_eq!(route(cmd("vkCmdPushDescriptorSet")), Route::Host);
        assert_eq!(route(cmd("vkCreateExternalComputeQueueNV")), Route::Hidden);
    }
}
