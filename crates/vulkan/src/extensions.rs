//! What a Windows program sees of the host's extensions, and the enabled
//! lists rewritten for the host (D754 "Filtering", minwine's rules).

use nt_types::vulkan::x86::{UNCONVERTED, Unconverted, Why};
use nt_types::vulkan::{self, Command, ExtKind, Origin, result};

use crate::external;

/// `VK_KHR_win32_surface`, served by minwine over the next two.
pub const WIN32_SURFACE: &str = "VK_KHR_win32_surface";
/// `VK_KHR_WIN32_SURFACE_SPEC_VERSION` in the pinned registry.
pub const WIN32_SURFACE_SPEC_VERSION: u32 = 6;
pub const SURFACE: &str = "VK_KHR_surface";
pub const WAYLAND_SURFACE: &str = "VK_KHR_wayland_surface";
/// `VK_EXT_debug_utils`, offered whatever the host has, as the Khronos
/// loader offers it on Windows (D1086).
pub const DEBUG_UTILS: &str = "VK_EXT_debug_utils";
/// `VK_EXT_DEBUG_UTILS_SPEC_VERSION` in the pinned registry: what the loader
/// advertises for its own.
pub const DEBUG_UTILS_SPEC_VERSION: u32 = 2;

/// Extensions hidden whatever the host has, apart from the
/// platform-specific ones (the registry's `platform`, which covers the
/// Win32 external handles and `VK_EXT_full_screen_exclusive`).
pub const HIDDEN: [&str; 9] = [
    // File descriptors: nothing in a Windows program has one.
    "VK_KHR_external_memory_fd",
    "VK_KHR_external_semaphore_fd",
    "VK_KHR_external_fence_fd",
    "VK_EXT_external_memory_dma_buf",
    "VK_EXT_acquire_drm_display",
    // Structures with function pointers: the driver would call guest code.
    // (`VK_EXT_debug_utils` has one too: minwine keeps it, D1086.)
    "VK_EXT_debug_report",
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

/// True when what `name` brings is converted for a 32-bit program (D1168):
/// not for the video extensions, whose structures lead to `StdVideo` ones, and
/// not for work graphs. The parts of video that would convert, its queues
/// among them, do nothing without a codec's extension: they go too.
pub fn converted(name: &str) -> bool {
    let refused = |u: &Unconverted| matches!(u.why, Why::Video | Why::WorkGraph) && u.extensions.contains(&name);
    !name.contains("_video_") && !UNCONVERTED.iter().any(refused)
}

/// Whether a 32-bit program may look `command` up, if a 64-bit one may.
pub fn converted_command(command: &Command) -> bool {
    match command.origin {
        Origin::Core(_) => true,
        Origin::Extensions(list) => list.iter().any(|&i| converted(vulkan::EXTENSIONS[usize::from(i)].name)),
    }
}

/// The instance extensions advertised, from the host's, in the host's
/// order, then `VK_KHR_win32_surface` when the host can serve it, then
/// `VK_EXT_debug_utils` when the host has none (D1086).
pub fn instance_extensions<'a>(host: &[&'a str]) -> Vec<&'a str> {
    let mut out: Vec<&str> = host
        .iter()
        .copied()
        .filter(|n| visible(n) && vulkan::extension(n).is_some_and(|e| e.kind == ExtKind::Instance))
        .collect();
    if host.contains(&SURFACE) && host.contains(&WAYLAND_SURFACE) {
        out.push(WIN32_SURFACE);
    }
    if !out.contains(&DEBUG_UTILS) {
        out.push(DEBUG_UTILS);
    }
    out
}

/// The device extensions advertised, from the host's, in the host's
/// order, then each Win32 external-handle extension whose file-descriptor
/// counterpart the host has (D938).
pub fn device_extensions<'a>(host: &[&'a str]) -> Vec<&'a str> {
    let mut out: Vec<&str> = host
        .iter()
        .copied()
        .filter(|n| visible(n) && vulkan::extension(n).is_some_and(|e| e.kind == ExtKind::Device))
        .collect();
    out.extend(external::SERVED.iter().filter(|(_, fd, _)| host.contains(fd)).map(|(w, _, _)| *w));
    out
}

/// `vkCreateInstance`'s enabled extensions as the host gets them:
/// `VK_KHR_win32_surface` becomes `VK_KHR_wayland_surface` (without a
/// duplicate), and `VK_EXT_debug_utils` goes only to a host that has it
/// (`host_debug_utils`, D1086). A name the guest was not offered is
/// `VK_ERROR_EXTENSION_NOT_PRESENT`, as the loader answers.
pub fn host_instance_list<'a>(
    guest: &[&'a str],
    advertised: &[&str],
    host_debug_utils: bool,
) -> Result<Vec<&'a str>, i32> {
    let mut out: Vec<&'a str> = Vec::with_capacity(guest.len());
    for &name in guest {
        if !advertised.contains(&name) {
            return Err(result::ERROR_EXTENSION_NOT_PRESENT);
        }
        if name == DEBUG_UTILS && !host_debug_utils {
            continue;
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

/// `vkCreateDevice`'s enabled extensions as the host gets them: each Win32
/// external-handle extension becomes its file-descriptor counterpart
/// (without a duplicate, D938). `None` when the list needs no change.
pub fn host_device_list<'a>(guest: &[&'a str]) -> Option<Vec<&'a str>> {
    if !guest.iter().any(|n| external::host_extension(n).is_some()) {
        return None;
    }
    let mut out: Vec<&'a str> = Vec::with_capacity(guest.len());
    for &name in guest {
        let host = external::host_extension(name).unwrap_or(name);
        if !out.contains(&host) {
            out.push(host);
        }
    }
    Some(out)
}

/// How a command reaches its implementation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The host's function, looked up by the command's own name.
    Host,
    /// Served by minwine: `VK_KHR_win32_surface`'s two commands.
    Win32Surface,
    /// Served by minwine over the host's file descriptors: the Win32
    /// external memory, semaphore and fence commands (D938).
    Win32Handles,
    /// `VK_EXT_debug_utils` (D1086): offered whatever the host has. Names,
    /// tags and labels go to the host's functions when it has them; the
    /// messengers are minwine's own.
    DebugUtils,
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
            } else if names().any(|n| external::host_extension(n).is_some()) {
                Route::Win32Handles
            } else if names().any(|n| n == DEBUG_UTILS) {
                Route::DebugUtils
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
            [
                "VK_KHR_surface",
                "VK_EXT_debug_utils",
                "VK_KHR_get_physical_device_properties2",
                "VK_KHR_display",
                "VK_KHR_win32_surface"
            ]
        );
        // A host without debug utils: offered all the same (D1086).
        assert_eq!(instance_extensions(&["VK_KHR_surface"]), ["VK_KHR_surface", "VK_EXT_debug_utils"]);
        assert_eq!(instance_extensions(&["VK_EXT_debug_report"]), ["VK_EXT_debug_utils"], "debug report stays hidden");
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
        assert_eq!(
            device_extensions(&host),
            ["VK_KHR_swapchain", "VK_KHR_dynamic_rendering", "VK_KHR_external_memory_win32"]
        );
        let host = ["VK_KHR_external_semaphore_fd", "VK_KHR_external_fence_fd", "VK_KHR_external_memory_win32"];
        assert_eq!(
            device_extensions(&host),
            ["VK_KHR_external_semaphore_win32", "VK_KHR_external_fence_win32"],
            "the host's own Win32 names are not passed on"
        );
        // From the 1.4.363 registry (D763): DXVK 3.2.1 needs the first two.
        let host = ["VK_KHR_load_store_op_none", "VK_KHR_maintenance6", "VK_NV_external_compute_queue"];
        assert_eq!(device_extensions(&host), ["VK_KHR_load_store_op_none", "VK_KHR_maintenance6"]);
    }

    /// Nothing a 32-bit program is offered lacks a conversion (D1168).
    #[test]
    fn a_32_bit_program_sees_no_extension_without_a_conversion() {
        let offered = |name: &str| (visible(name) || external::host_extension(name).is_some()) && converted(name);
        for u in UNCONVERTED {
            assert!(!u.extensions.iter().any(|e| offered(e)), "{} of {:?}", u.name, u.extensions);
        }
        let hidden: Vec<&str> =
            vulkan::EXTENSIONS.iter().map(|e| e.name).filter(|n| visible(n) && !converted(n)).collect();
        assert_eq!(hidden.len(), 16, "{hidden:?}");
        for name in ["VK_KHR_video_queue", "VK_KHR_video_decode_h264", "VK_KHR_video_maintenance1"] {
            assert!(hidden.contains(&name), "{name}");
        }
        for name in ["VK_KHR_swapchain", "VK_KHR_win32_surface", "VK_KHR_external_memory_win32", "VK_EXT_debug_utils"] {
            assert!(converted(name), "{name}");
        }
        assert!(!converted_command(cmd("vkCreateVideoSessionKHR")));
        assert!(!converted_command(cmd("vkCmdDispatchGraphAMDX")));
        assert!(converted_command(cmd("vkCreateSwapchainKHR")) && converted_command(cmd("vkCreateDevice")));
    }

    #[test]
    fn enabled_lists() {
        let adv = ["VK_KHR_surface", "VK_KHR_win32_surface", "VK_EXT_debug_utils"];
        assert_eq!(
            host_instance_list(&["VK_KHR_win32_surface", "VK_KHR_surface"], &adv, true),
            Ok(vec!["VK_KHR_wayland_surface", "VK_KHR_surface"])
        );
        assert_eq!(host_instance_list(&["VK_EXT_debug_report"], &adv, true), Err(result::ERROR_EXTENSION_NOT_PRESENT));
        // Debug utils: to a host that has it, else kept from it (D1086).
        let debug = ["VK_EXT_debug_utils", "VK_KHR_surface"];
        assert_eq!(host_instance_list(&debug, &adv, true), Ok(debug.to_vec()));
        assert_eq!(host_instance_list(&debug, &adv, false), Ok(vec!["VK_KHR_surface"]));
        assert_eq!(check_device_list(&["VK_KHR_swapchain"], &["VK_KHR_swapchain"]), Ok(()));
        assert_eq!(
            check_device_list(&["VK_KHR_external_memory_fd"], &["VK_KHR_swapchain"]),
            Err(result::ERROR_EXTENSION_NOT_PRESENT)
        );
        assert_eq!(host_device_list(&["VK_KHR_swapchain"]), None);
        assert_eq!(
            host_device_list(&[
                "VK_KHR_external_memory_win32",
                "VK_KHR_external_memory_fd",
                "VK_KHR_external_semaphore_win32",
                "VK_KHR_swapchain"
            ]),
            Some(vec!["VK_KHR_external_memory_fd", "VK_KHR_external_semaphore_fd", "VK_KHR_swapchain"])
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
        assert_eq!(route(cmd("vkGetMemoryWin32HandleKHR")), Route::Win32Handles);
        assert_eq!(route(cmd("vkGetMemoryWin32HandlePropertiesKHR")), Route::Win32Handles);
        assert_eq!(route(cmd("vkImportSemaphoreWin32HandleKHR")), Route::Win32Handles);
        assert_eq!(route(cmd("vkGetFenceWin32HandleKHR")), Route::Win32Handles);
        assert_eq!(route(cmd("vkGetMemoryWin32HandleNV")), Route::Hidden);
        assert_eq!(route(cmd("vkGetSemaphoreFdKHR")), Route::Hidden);
        assert_eq!(route(cmd("vkCreateDebugUtilsMessengerEXT")), Route::DebugUtils);
        assert_eq!(route(cmd("vkCmdBeginDebugUtilsLabelEXT")), Route::DebugUtils);
        assert_eq!(route(cmd("vkCreateDebugReportCallbackEXT")), Route::Hidden);
        assert_eq!(route(cmd("vkDebugMarkerSetObjectNameEXT")), Route::Hidden);
        assert_eq!(route(cmd("vkAcquireFullScreenExclusiveModeEXT")), Route::Hidden);
        assert_eq!(route(cmd("vkCmdPushDescriptorSet")), Route::Host);
        assert_eq!(route(cmd("vkCreateExternalComputeQueueNV")), Route::Hidden);
    }
}
