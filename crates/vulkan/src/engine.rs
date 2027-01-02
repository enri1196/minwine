//! One `MinwineVulkan` call, from the command index and its block to the
//! result slot (D754 §2).
//!
//! Most commands go straight to the host function their first argument
//! leads to ([`crate::dispatch`]), with any `pAllocator` passed as NULL.
//! A few are served here ([`Intercept`]): the procedure-address lookups,
//! the enumerations and version queries the filter and clamp apply to,
//! the creations that rewrite their create info, and the calls that
//! create or free dispatchable handles.
//!
//! The state is behind one lock, never held across a host call or a round
//! trip to the window system: a driver call can block (`vkWaitForFences`)
//! on work another thread submits, and a window release waits for the
//! owner thread. A handle the driver frees leaves the state before the
//! driver frees it (D761): once the driver has freed it, another thread can
//! get the same handle back, and a late removal would drop its entry.

use core::mem::offset_of;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

use nt_types::vulkan::{self as vk, BLOCK_SLOTS, COMMANDS, Command, Ret, result, stype};

use crate::args::{Split, result_slot};
use crate::dispatch::{DispatchError, Registry, Table};
use crate::extensions::{self, Route};
use crate::external;
pub use crate::external::Class;
use crate::layout::{
    AcquireNextImageInfo, BaseStructure, CommandBufferAllocateInfo, DeviceCreateInfo, ExtensionProperties, Extent2D,
    InstanceCreateInfo, MAX_EXTENSION_NAME_SIZE, PhysicalDeviceDrmProperties, PhysicalDeviceGroupProperties,
    PhysicalDeviceIdProperties, PhysicalDeviceProperties2, PhysicalDeviceSurfaceInfo2, PresentInfo,
    SurfaceCapabilities, SurfaceCapabilities2Ext, SwapchainCreateInfo, WAYLAND_SURFACE_CREATE_INFO_KHR,
    WaylandSurfaceCreateInfo, Win32SurfaceCreateInfo, field_u32, field_u64, set_field_u32, set_field_u64,
};
use crate::memory::{Fault, Memory, Scratch};
use crate::surface::Snapshot;
use crate::{version, win32};

/// The host's Vulkan loader, as the engine uses it.
pub trait Host {
    /// A host function (`sys::vulkan::VkFn`).
    type Fn: Copy;
    /// False when the host has no Vulkan loader.
    fn available(&self) -> bool;
    /// Whether the calls come from a 32-bit program, through [`crate::x86`]:
    /// it is not offered what has no conversion (D1168).
    fn program32(&self) -> bool {
        false
    }
    /// `vkGetInstanceProcAddr(instance, name)`; instance 0 for the global
    /// commands.
    fn instance_proc(&self, instance: u64, name: &str) -> Option<Self::Fn>;
    /// `vkGetDeviceProcAddr(device, name)` through `instance`'s loader.
    fn device_proc(&self, instance: u64, device: u64, name: &str) -> Option<Self::Fn>;
    /// Calls `f` with `ints`, then `floats`; `rax` as the host left it.
    fn call(&self, f: Self::Fn, ints: &[u64], floats: &[f32]) -> u64;
    /// Before `vkCreateInstance` and `vkCreateDevice`: the host
    /// environment the driver and layers read then put back as minwine set
    /// it (D804: the Steam client's cache variables).
    fn before_create(&self) {}

    // The window system's side of the surface contract (D754 §1). Without
    // one (a headless run, a test) no window can be acquired.

    /// `vkCreateWin32SurfaceKHR`'s window: acquired for WSI through the
    /// owner thread, or the `VkResult` to answer.
    fn acquire_window(&self, hwnd: u64) -> Result<WaylandWindow, i32> {
        let _ = hwnd;
        Err(result::ERROR_INITIALIZATION_FAILED)
    }
    /// `vkDestroySurfaceKHR`'s token, released (a stale one too).
    fn release_window(&self, token: u64) {
        let _ = token;
    }
    /// The window's snapshot behind `token`; `None` when it is stale
    /// (`VK_ERROR_SURFACE_LOST_KHR`).
    fn window_snapshot(&self, token: u64) -> Option<Snapshot> {
        let _ = token;
        None
    }
    /// Runs `present`, the driver's present of the windows behind `tokens`:
    /// a driver must not commit a window while it is hidden or shown
    /// (D1089).
    fn presenting<R>(&self, tokens: &[u64], present: impl FnOnce() -> R) -> R {
        let _ = tokens;
        present()
    }
    /// Before the driver's present `f` of the window behind `token`, on a
    /// swapchain whose program named a FIFO mode (D1090): waits as long as
    /// the driver would for the window's last frame to be drawn. False when
    /// the compositor does not draw the window: the driver, which could wait
    /// for good, does not get the present.
    fn fifo_frame(&self, token: u64, f: FifoFrame) -> bool {
        let _ = (token, f);
        true
    }
    /// The window behind `token` is not drawn, as [`Host::fifo_frame`] found;
    /// `look` looks whether its last FIFO frame is overdue now.
    fn undrawn(&self, token: u64, look: bool) -> bool {
        let _ = (token, look);
        false
    }
    /// SDL's global `wl_display`, 0 for none.
    fn wayland_display(&self) -> u64 {
        0
    }
    /// The adapter LUID of the graphics card whose DRM primary node has
    /// `minor` (`/dev/dri/card1` is 1), `None` for none (D825).
    fn adapter_luid(&self, minor: u32) -> Option<u64> {
        let _ = minor;
        None
    }

    // Direct calls (D827): the guest's thunk calls these host functions
    // itself, without the gate.

    /// `device` was created: its [`direct`] commands' host functions, for
    /// the guest to call directly.
    fn publish_device(&self, device: u64, fns: &[(u16, Self::Fn)]) {
        let _ = (device, fns);
    }
    /// `device` is about to be destroyed: no direct call may reach it from
    /// now on. Called before the driver call that destroys it.
    fn withdraw_device(&self, device: u64) {
        let _ = device;
    }

    // Win32 external handles (D938): shared GPU objects in the process's
    // handle table, each owning a host descriptor. Without them (a test
    // host) nothing can be shared.

    /// A shared GPU object of `class` that owns the host descriptor `fd`,
    /// named `name` (an NT name) when given; else `fd` is closed and the
    /// `VkResult` to answer is returned.
    fn share_fd(&self, fd: i32, class: Class, name: Option<&[u16]>) -> Result<Shared, i32> {
        let _ = (class, name);
        self.close_fd(fd);
        Err(result::ERROR_OUT_OF_HOST_MEMORY)
    }
    /// A new handle to `shared` with the Win32 `access` asked for (generic
    /// rights included) and inheritable when `inherit`.
    fn open_shared(&self, shared: &Shared, access: u32, inherit: bool) -> Result<u64, i32> {
        let _ = (shared, access, inherit);
        Err(result::ERROR_OUT_OF_HOST_MEMORY)
    }
    /// The shared GPU object of `class` a handle of the process refers to.
    fn shared_of_handle(&self, handle: u64, class: Class) -> Option<Shared> {
        let _ = (handle, class);
        None
    }
    /// The shared GPU object of `class` named `name` (an NT name).
    fn shared_by_name(&self, name: &[u16], class: Class) -> Option<Shared> {
        let _ = (name, class);
        None
    }
    /// The KMT handle of `shared`, the same each time (D1661): it names the
    /// object while the object lives.
    fn global_of(&self, shared: &Shared) -> Result<u64, i32> {
        let _ = shared;
        Err(result::ERROR_OUT_OF_HOST_MEMORY)
    }
    /// The shared GPU object of `class` whose KMT handle is `handle`.
    fn shared_of_global(&self, handle: u64, class: Class) -> Option<Shared> {
        let _ = (handle, class);
        None
    }
    /// A new descriptor for `shared`'s payload, for a driver's import.
    fn dup_shared(&self, shared: &Shared) -> Option<i32> {
        let _ = shared;
        None
    }
    /// A descriptor the engine owns, closed (a failed import's).
    fn close_fd(&self, fd: i32) {
        let _ = fd;
    }
}

/// A shared GPU object of the process, as the host made it (D938): kept by
/// the engine while its Vulkan object lives, opaque to it.
pub type Shared = std::sync::Arc<dyn std::any::Any + Send + Sync>;

/// How a command's thunk reaches the host's function (D827, extended to
/// every device-level command by default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    /// Called directly, without the gate, when its handle's device is in
    /// the directory.
    Direct,
    /// [`Path::Direct`] when every `pAllocator` argument is NULL; a
    /// non-NULL one takes the gate, which passes NULL (D754 "Filtering").
    DirectWithoutAllocator,
    /// Always the gate.
    Gate(Gated),
}

/// Why a command keeps the gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gated {
    /// Its first parameter is not a device, a queue or a command buffer:
    /// a global, instance or physical-device command (rare, and many are
    /// served here).
    NotDeviceLevel,
    /// Served here ([`Intercept`]): procedure addresses, device and queue
    /// lifetimes, command buffers, surfaces and swapchains.
    Served,
    /// It returns a function pointer (`vkGetDeviceProcAddr`).
    FunctionPointer,
    /// Its extension is hidden or served by minwine ([`Route`]).
    NotHost,
    /// A window-system command: swapchain, surface, display, present, low
    /// latency, HDR metadata (D754 §1).
    WindowSystem,
    /// It may compile shaders or run other deep driver work on the calling
    /// thread ([`driver_work`]): it needs the gate's 8 MiB host stack
    /// (D761 §1), not a guest thread's, whose reserve the program chooses.
    DriverWork,
    /// It may wait for the GPU, for ever ([`waits`]): in the gate another
    /// thread can suspend it and read its registers meanwhile (D1106).
    Waits,
}

/// The path of command `index`, derived from the command table alone. A
/// direct command:
/// - takes a device, a queue or a command buffer first, whose first word,
///   the device's dispatch key, leads to the function; a handle whose key
///   the directory does not hold takes the gate, where an unknown device
///   answers D761's failure value;
/// - is forwarded unchanged by the gate: not served here ([`Intercept`]),
///   and offered by the host as it is (no hidden or minwine-served
///   extension); a `pAllocator` the gate would clear is checked for NULL
///   by the thunk ([`Path::DirectWithoutAllocator`]);
/// - is not a window-system command, whose rules stay in the gate;
/// - does no driver work deeper than a guest stack may hold
///   ([`driver_work`]);
/// - does not wait for the GPU ([`waits`]).
///
/// Its arguments, pointers included, reach the driver as the gate would
/// pass them (D754 "Handles and memory"): Vulkan's types have the same
/// layout on Windows and Linux x86-64.
pub fn path(index: u16) -> Path {
    let Some(c) = COMMANDS.get(usize::from(index)) else { return Path::Gate(Gated::NotDeviceLevel) };
    let gated = if !c.dispatch.is_device_level() {
        Gated::NotDeviceLevel
    } else if intercepts()[usize::from(index)].is_some_and(|i| !i.sometimes()) {
        Gated::Served
    } else if c.ret == Ret::Ptr {
        Gated::FunctionPointer
    } else if !matches!(extensions::route(c), Route::Host | Route::DebugUtils) {
        Gated::NotHost
    } else if window_system(c) {
        Gated::WindowSystem
    } else if driver_work(c) {
        Gated::DriverWork
    } else if waits(c) {
        Gated::Waits
    } else if c.allocator != 0 {
        return Path::DirectWithoutAllocator;
    } else {
        return Path::Direct;
    };
    Path::Gate(gated)
}

/// Whether the host publishes command `index`'s function for direct calls
/// ([`path`]).
pub fn direct(index: u16) -> bool {
    !matches!(path(index), Path::Gate(_))
}

/// A device-level command that may run a compiler or similarly deep driver
/// work on the calling thread, by its name:
/// - every pipeline creation (`vkCreate*Pipelines*`: graphics, compute,
///   ray tracing, data graph, execution graph), the shader and module
///   creations (`vkCreateShaderModule`, `vkCreateShadersEXT`, CUDA and Cu
///   modules) and pipeline binaries, which may compile from create infos;
/// - deferred compiles: `vkCompileDeferredNV`, and
///   `vkDeferredOperationJoinKHR`, which runs a deferred operation's work
///   on the joining thread;
/// - shader disassembly (`vkGetPipelineExecutableInternalRepresentationsKHR`,
///   `vkGetShaderInfoAMD`), which a driver may produce with its compiler's
///   disassembler (inferred);
/// - host builds and copies of acceleration structures and micromaps
///   (`vkBuild*`, `vkCopy*` outside a command buffer), the driver's BVH
///   builder on the CPU.
///
/// Every other direct command is bounded driver work (object creation,
/// memory, descriptors, queries, synchronisation), as a command buffer's
/// recording is (D827); that is inferred from what the commands do.
fn driver_work(c: &Command) -> bool {
    const COMPILES: [&str; 9] = [
        "CreateShaderModule",
        "CreateShaders",
        "CreateCuModule",
        "CreateCudaModule",
        "CreatePipelineBinaries",
        "CompileDeferred",
        "DeferredOperationJoin",
        "GetPipelineExecutableInternalRepresentations",
        "GetShaderInfo",
    ];
    let n = c.name.strip_prefix("vk").unwrap_or(c.name);
    let pipelines = n.starts_with("Create") && n.contains("Pipelines");
    let host_build = !n.starts_with("Cmd")
        && (n.starts_with("Build") || n.starts_with("Copy"))
        && (n.contains("AccelerationStructure") || n.contains("Micromap"));
    pipelines || host_build || COMPILES.iter().any(|p| n.starts_with(p))
}

/// A device-level command that may wait for the GPU (D1106): a thread stopped
/// in a direct call has not stopped before the driver returns, and the wait
/// may need the thread that asks. `vkGetQueryPoolResults` waits only with
/// `VK_QUERY_RESULT_WAIT_BIT`, which the table cannot tell;
/// `vkAntiLagUpdateAMD` may sleep to pace the frames (inferred).
fn waits(c: &Command) -> bool {
    const WAITS: [&str; 7] = [
        "vkWaitForFences",
        "vkWaitSemaphores",
        "vkWaitSemaphoresKHR",
        "vkQueueWaitIdle",
        "vkDeviceWaitIdle",
        "vkGetQueryPoolResults",
        "vkAntiLagUpdateAMD",
    ];
    WAITS.contains(&c.name)
}

/// A command of a window-system extension (D754 §1 keeps them in the gate).
fn window_system(c: &Command) -> bool {
    const WORDS: [&str; 6] = ["swapchain", "surface", "display", "present", "low_latency", "hdr_metadata"];
    match c.origin {
        vk::Origin::Core(_) => false,
        vk::Origin::Extensions(list) => list.iter().any(|&e| {
            let name = vk::EXTENSIONS[usize::from(e)].name.to_ascii_lowercase();
            WORDS.iter().any(|w| name.contains(w))
        }),
    }
}

/// A present of a swapchain whose program named a FIFO mode (D1090).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FifoFrame {
    /// The swapchain's number: a driver gives a destroyed one's handle to
    /// the next.
    pub swapchain: u64,
    /// The present's mode is FIFO to the program.
    pub fifo: bool,
    /// The swapchain was made while the window was not drawn, and the driver
    /// has another mode for FIFO.
    pub stand_in: bool,
}

/// A window acquired for a Vulkan surface: its token and the two Wayland
/// objects `vkCreateWaylandSurfaceKHR` takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaylandWindow {
    pub token: u64,
    pub display: u64,
    pub surface: u64,
}

/// Why a call failed outside Vulkan's own results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallError {
    /// A guest pointer the engine reads or writes is bad
    /// (`STATUS_ACCESS_VIOLATION`).
    Fault,
    /// The first argument is not a live handle, or the host has no such
    /// function (`STATUS_INVALID_HANDLE`).
    Dispatch(DispatchError),
}

impl From<Fault> for CallError {
    fn from(_: Fault) -> CallError {
        CallError::Fault
    }
}

impl From<DispatchError> for CallError {
    fn from(e: DispatchError) -> CallError {
        CallError::Dispatch(e)
    }
}

/// The commands served here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intercept {
    GetInstanceProcAddr,
    GetDeviceProcAddr,
    EnumerateInstanceVersion,
    EnumerateInstanceExtensionProperties,
    EnumerateInstanceLayerProperties,
    EnumerateDeviceExtensionProperties,
    EnumerateDeviceLayerProperties,
    CreateInstance,
    DestroyInstance,
    EnumeratePhysicalDevices,
    EnumeratePhysicalDeviceGroups,
    GetPhysicalDeviceProperties,
    GetPhysicalDeviceProperties2,
    CreateDevice,
    DestroyDevice,
    GetDeviceQueue,
    GetDeviceQueue2,
    AllocateCommandBuffers,
    FreeCommandBuffers,
    DestroyCommandPool,
    // The surface contract (D754 §1).
    CreateWin32Surface,
    Win32PresentationSupport,
    DestroySurface,
    /// A query on the surface in this argument slot: stale is
    /// `VK_ERROR_SURFACE_LOST_KHR`.
    SurfaceQuery(usize),
    /// `vkGetPhysicalDeviceSurfaceFormats2KHR`: the surface in its info.
    SurfaceInfoQuery,
    /// `vkGetPhysicalDeviceSurfacePresentModesKHR` (D1086).
    SurfacePresentModes,
    SurfaceCapabilities,
    SurfaceCapabilities2,
    SurfaceCapabilities2Ext,
    CreateSwapchain,
    CreateSharedSwapchains,
    DestroySwapchain,
    AcquireNextImage,
    AcquireNextImage2,
    QueuePresent,
    WaitForPresent,
    WaitForPresent2,
    // `VK_EXT_debug_utils`, whatever the host has (D1086).
    CreateMessenger,
    /// `vkDestroyDebugUtilsMessengerEXT`, `vkSubmitDebugUtilsMessageEXT`.
    MessengerNoOp,
    /// `vkSetDebugUtilsObject{Name,Tag}EXT`.
    NameObject,
    /// `vk{Cmd,Queue}{Begin,End,Insert}DebugUtilsLabelEXT`.
    DebugLabel,
    // Win32 external handles over the host's descriptors (D938).
    /// `vkGet{Memory,Semaphore,Fence}Win32HandleKHR`.
    Win32Get(Class),
    /// `vkImport{Semaphore,Fence}Win32HandleKHR`.
    Win32Import(Class),
    MemoryWin32Properties,
    /// `vkAllocateMemory`, `vkCreateSemaphore`, `vkCreateFence`: export and
    /// import structures in the chain.
    CreateExportable(Class),
    /// `vkFreeMemory`, `vkDestroySemaphore`, `vkDestroyFence`.
    DestroyExportable(Class),
    /// `vkCreateBuffer` and `vkCreateImage`: their external handle types.
    CreateResource,
    /// `vkGetDevice{Buffer,Image,ImageSparse}MemoryRequirements`: those of
    /// the create info they carry.
    DeviceRequirements,
    /// `vkQueueSubmit`: a D3D12 fence's values.
    QueueSubmit,
    /// `vkGetPhysicalDeviceExternal{Buffer,Semaphore,Fence}Properties`.
    ExternalProperties(Class),
    ImageFormatProperties2,
}

impl Intercept {
    /// Served here only for a device that enabled a Win32 external-handle
    /// extension (D938): such a device's directory leaves the command out,
    /// so the thunk takes the gate; any other device calls it directly.
    fn per_device(self) -> bool {
        matches!(
            self,
            Intercept::CreateExportable(_)
                | Intercept::DestroyExportable(_)
                | Intercept::CreateResource
                | Intercept::DeviceRequirements
                | Intercept::QueueSubmit
        )
    }

    /// Served here only for some devices: the others call the host's function
    /// directly. A label is served here where the host has no
    /// `VK_EXT_debug_utils`, so no function to publish (D1086).
    fn sometimes(self) -> bool {
        self.per_device() || self == Intercept::DebugLabel
    }
}

fn intercepts() -> &'static [Option<Intercept>] {
    static TABLE: OnceLock<Vec<Option<Intercept>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        COMMANDS
            .iter()
            .map(|c| {
                Some(match c.name {
                    "vkGetInstanceProcAddr" => Intercept::GetInstanceProcAddr,
                    "vkGetDeviceProcAddr" => Intercept::GetDeviceProcAddr,
                    "vkEnumerateInstanceVersion" => Intercept::EnumerateInstanceVersion,
                    "vkEnumerateInstanceExtensionProperties" => Intercept::EnumerateInstanceExtensionProperties,
                    "vkEnumerateInstanceLayerProperties" => Intercept::EnumerateInstanceLayerProperties,
                    "vkEnumerateDeviceExtensionProperties" => Intercept::EnumerateDeviceExtensionProperties,
                    "vkEnumerateDeviceLayerProperties" => Intercept::EnumerateDeviceLayerProperties,
                    "vkCreateInstance" => Intercept::CreateInstance,
                    "vkDestroyInstance" => Intercept::DestroyInstance,
                    "vkEnumeratePhysicalDevices" => Intercept::EnumeratePhysicalDevices,
                    "vkEnumeratePhysicalDeviceGroups" | "vkEnumeratePhysicalDeviceGroupsKHR" => {
                        Intercept::EnumeratePhysicalDeviceGroups
                    }
                    "vkGetPhysicalDeviceProperties" => Intercept::GetPhysicalDeviceProperties,
                    "vkGetPhysicalDeviceProperties2" | "vkGetPhysicalDeviceProperties2KHR" => {
                        Intercept::GetPhysicalDeviceProperties2
                    }
                    "vkCreateDevice" => Intercept::CreateDevice,
                    "vkDestroyDevice" => Intercept::DestroyDevice,
                    "vkGetDeviceQueue" => Intercept::GetDeviceQueue,
                    "vkGetDeviceQueue2" => Intercept::GetDeviceQueue2,
                    "vkAllocateCommandBuffers" => Intercept::AllocateCommandBuffers,
                    "vkFreeCommandBuffers" => Intercept::FreeCommandBuffers,
                    "vkDestroyCommandPool" => Intercept::DestroyCommandPool,
                    "vkCreateWin32SurfaceKHR" => Intercept::CreateWin32Surface,
                    "vkGetPhysicalDeviceWin32PresentationSupportKHR" => Intercept::Win32PresentationSupport,
                    "vkDestroySurfaceKHR" => Intercept::DestroySurface,
                    "vkGetPhysicalDeviceSurfaceSupportKHR" => Intercept::SurfaceQuery(2),
                    "vkGetPhysicalDeviceSurfacePresentModesKHR" => Intercept::SurfacePresentModes,
                    "vkGetPhysicalDeviceSurfaceFormatsKHR"
                    | "vkGetDeviceGroupSurfacePresentModesKHR"
                    | "vkGetPhysicalDevicePresentRectanglesKHR" => Intercept::SurfaceQuery(1),
                    "vkGetPhysicalDeviceSurfaceFormats2KHR" => Intercept::SurfaceInfoQuery,
                    "vkGetPhysicalDeviceSurfaceCapabilitiesKHR" => Intercept::SurfaceCapabilities,
                    "vkGetPhysicalDeviceSurfaceCapabilities2KHR" => Intercept::SurfaceCapabilities2,
                    "vkGetPhysicalDeviceSurfaceCapabilities2EXT" => Intercept::SurfaceCapabilities2Ext,
                    "vkCreateSwapchainKHR" => Intercept::CreateSwapchain,
                    "vkCreateSharedSwapchainsKHR" => Intercept::CreateSharedSwapchains,
                    "vkDestroySwapchainKHR" => Intercept::DestroySwapchain,
                    "vkAcquireNextImageKHR" => Intercept::AcquireNextImage,
                    "vkAcquireNextImage2KHR" => Intercept::AcquireNextImage2,
                    "vkQueuePresentKHR" => Intercept::QueuePresent,
                    "vkWaitForPresentKHR" => Intercept::WaitForPresent,
                    "vkWaitForPresent2KHR" => Intercept::WaitForPresent2,
                    "vkCreateDebugUtilsMessengerEXT" => Intercept::CreateMessenger,
                    "vkDestroyDebugUtilsMessengerEXT" | "vkSubmitDebugUtilsMessageEXT" => Intercept::MessengerNoOp,
                    "vkSetDebugUtilsObjectNameEXT" | "vkSetDebugUtilsObjectTagEXT" => Intercept::NameObject,
                    "vkCmdBeginDebugUtilsLabelEXT"
                    | "vkCmdEndDebugUtilsLabelEXT"
                    | "vkCmdInsertDebugUtilsLabelEXT"
                    | "vkQueueBeginDebugUtilsLabelEXT"
                    | "vkQueueEndDebugUtilsLabelEXT"
                    | "vkQueueInsertDebugUtilsLabelEXT" => Intercept::DebugLabel,
                    "vkGetMemoryWin32HandleKHR" => Intercept::Win32Get(Class::Memory),
                    "vkGetSemaphoreWin32HandleKHR" => Intercept::Win32Get(Class::Semaphore),
                    "vkGetFenceWin32HandleKHR" => Intercept::Win32Get(Class::Fence),
                    "vkImportSemaphoreWin32HandleKHR" => Intercept::Win32Import(Class::Semaphore),
                    "vkImportFenceWin32HandleKHR" => Intercept::Win32Import(Class::Fence),
                    "vkGetMemoryWin32HandlePropertiesKHR" => Intercept::MemoryWin32Properties,
                    "vkAllocateMemory" => Intercept::CreateExportable(Class::Memory),
                    "vkCreateSemaphore" => Intercept::CreateExportable(Class::Semaphore),
                    "vkCreateFence" => Intercept::CreateExportable(Class::Fence),
                    "vkFreeMemory" => Intercept::DestroyExportable(Class::Memory),
                    "vkDestroySemaphore" => Intercept::DestroyExportable(Class::Semaphore),
                    "vkDestroyFence" => Intercept::DestroyExportable(Class::Fence),
                    "vkCreateBuffer" | "vkCreateImage" => Intercept::CreateResource,
                    "vkGetDeviceBufferMemoryRequirements"
                    | "vkGetDeviceBufferMemoryRequirementsKHR"
                    | "vkGetDeviceImageMemoryRequirements"
                    | "vkGetDeviceImageMemoryRequirementsKHR"
                    | "vkGetDeviceImageSparseMemoryRequirements"
                    | "vkGetDeviceImageSparseMemoryRequirementsKHR" => Intercept::DeviceRequirements,
                    "vkQueueSubmit" => Intercept::QueueSubmit,
                    "vkGetPhysicalDeviceExternalBufferProperties"
                    | "vkGetPhysicalDeviceExternalBufferPropertiesKHR" => Intercept::ExternalProperties(Class::Memory),
                    "vkGetPhysicalDeviceExternalSemaphoreProperties"
                    | "vkGetPhysicalDeviceExternalSemaphorePropertiesKHR" => {
                        Intercept::ExternalProperties(Class::Semaphore)
                    }
                    "vkGetPhysicalDeviceExternalFenceProperties" | "vkGetPhysicalDeviceExternalFencePropertiesKHR" => {
                        Intercept::ExternalProperties(Class::Fence)
                    }
                    "vkGetPhysicalDeviceImageFormatProperties2" | "vkGetPhysicalDeviceImageFormatProperties2KHR" => {
                        Intercept::ImageFormatProperties2
                    }
                    _ => return None,
                })
            })
            .collect()
    })
}

/// The global commands `vkGetInstanceProcAddr(NULL, ..)` answers.
const GLOBAL_NAMES: [&str; 5] = [
    "vkEnumerateInstanceVersion",
    "vkEnumerateInstanceExtensionProperties",
    "vkEnumerateInstanceLayerProperties",
    "vkCreateInstance",
    "vkGetInstanceProcAddr",
];

/// `VK_MAX_EXTENSION_NAME_SIZE`, and `VkExtensionProperties`' size.
const NAME_SIZE: usize = MAX_EXTENSION_NAME_SIZE;
const EXTENSION_PROPERTIES: usize = size_of::<ExtensionProperties>();
/// The longest `pNext` chain walked: only a guard against a chain that
/// loops, since Vulkan sets no limit. vkd3d-proton 3.2 hangs up to 86
/// feature structures off `VkDeviceCreateInfo`, and the earlier 64 failed
/// its `vkCreateDevice` before the driver saw it.
const MAX_CHAIN: usize = 4096;
/// `VkPhysicalDeviceGroupProperties`' size.
const GROUP_PROPERTIES: u64 = size_of::<PhysicalDeviceGroupProperties>() as u64;

#[derive(Debug, Default)]
struct State<F> {
    registry: Registry<F>,
    /// The instance extensions offered, once asked.
    instance_extensions: Option<Vec<(String, u32)>>,
    /// The host has `VK_EXT_debug_utils` (known with the list above).
    host_debug_utils: bool,
    /// The device extensions offered per physical device.
    device_extensions: HashMap<u64, Vec<(String, u32)>>,
    /// Each physical device's adapter LUID, once asked (D825).
    luids: HashMap<u64, Option<u64>>,
    /// The instances created with `VK_KHR_win32_surface` enabled.
    win32_instances: HashSet<u64>,
    /// The instances created with `VK_EXT_debug_utils` enabled (D1086).
    debug_instances: HashSet<u64>,
    /// The last debug messenger's handle.
    last_messenger: u64,
    /// Each Win32 surface (D754 §1).
    surfaces: HashMap<u64, Surface>,
    /// Each swapchain on a Win32 surface.
    swapchains: HashMap<u64, Swapchain>,
    /// Each window's swapchain that is not retired, by token, or
    /// [`CREATING`] while one is being made (D949).
    presenting: HashMap<u64, u64>,
    /// The devices whose frames of SwapBuffers minwine paces (D1089).
    paced: HashSet<u64>,
    /// Each device's physical device (D938).
    physical_of: HashMap<u64, u64>,
    /// The memory, semaphores and fences created exportable (D938) or
    /// imported from a Win32 handle (D1661).
    exports: HashMap<(Class, u64), win32_handles::Export>,
    /// The last [`Fifo::number`].
    last_fifo: u64,
    /// The tokens of windows whose Win32 surface was destroyed while a
    /// swapchain of theirs still existed or was being made (invalid use):
    /// released once none is left (D1031). One entry per surface.
    held: Vec<u64>,
}

/// A Win32 surface: its instance and its window's token.
#[derive(Clone, Copy, Debug)]
struct Surface {
    instance: u64,
    token: u64,
}

/// A swapchain on a Win32 surface: its device, its window's token, the
/// size generation it was created at, and what the host has for `IMMEDIATE`.
#[derive(Clone, Copy, Debug)]
struct Swapchain {
    device: u64,
    token: u64,
    created_at: u32,
    immediate: Immediate,
    fifo: Option<Fifo>,
    /// A present was not given to the driver (D1090): out of date.
    dropped: bool,
    /// Made at another size than the window's (D1096): out of date.
    stale: bool,
}

/// A swapchain whose program named a FIFO mode (D1090).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fifo {
    /// Its number among such swapchains.
    number: u64,
    /// The window was not drawn when the swapchain was made.
    undrawn: bool,
    /// The host's mode for FIFO then; `None`: FIFO itself.
    stand_in: Option<u32>,
    /// The program's mode now, which a present may change
    /// (`VkSwapchainPresentModeInfoKHR`), is FIFO.
    now: bool,
    /// The driver may wait in the next present for the last one's frame.
    pending: bool,
}

/// What stands for `IMMEDIATE` on a swapchain whose program named that mode.
#[derive(Clone, Copy, Debug, Default)]
struct Immediate {
    /// The host's mode in its place (D1086); `None`: `IMMEDIATE` itself.
    stand_in: Option<u32>,
    /// Whether the device was paced (D1089), where that decides the mode.
    paced: Option<bool>,
}

/// [`State::presenting`]'s value while a swapchain is being created on the
/// window: `VK_NULL_HANDLE`, which no created swapchain is.
const CREATING: u64 = 0;

impl<F: Copy> State<F> {
    /// `vkDestroyInstance`: the instance and everything recorded under it.
    /// The tokens of the Win32 surfaces it still had, to release once the
    /// driver let go of them.
    fn forget_instance(&mut self, instance: u64) -> Vec<u64> {
        let (physical, devices) = self.registry.remove_instance(instance);
        self.win32_instances.remove(&instance);
        self.debug_instances.remove(&instance);
        for p in physical {
            self.device_extensions.remove(&p);
            self.luids.remove(&p);
        }
        for d in devices {
            self.forget_device(d);
        }
        let mut tokens = Vec::new();
        self.surfaces.retain(|_, s| {
            let keep = s.instance != instance;
            if !keep {
                tokens.push(s.token);
            }
            keep
        });
        tokens
    }

    /// `vkDestroyDevice`: the device, its queues, command buffers and
    /// swapchains.
    fn forget_device(&mut self, device: u64) {
        self.registry.remove_device(device);
        let swapchains = &self.swapchains;
        self.presenting.retain(|_, h| swapchains.get(h).is_none_or(|s| s.device != device));
        self.swapchains.retain(|_, s| s.device != device);
        self.physical_of.remove(&device);
        self.paced.remove(&device);
        let gone: Vec<(Class, u64)> =
            self.exports.iter().filter(|(_, e)| e.device == device).map(|(k, _)| *k).collect();
        for (class, object) in gone {
            self.forget_export(class, object);
        }
    }

    /// `vkFreeMemory`, `vkDestroySemaphore`, `vkDestroyFence`: the export
    /// record (D938). The shared object, and with it its KMT handle, goes when
    /// its last handle is closed (D1661).
    fn forget_export(&mut self, class: Class, object: u64) {
        self.exports.remove(&(class, object));
    }

    /// A swapchain of the window behind `token` exists (retired ones too) or
    /// is being made.
    fn in_use(&self, token: u64) -> bool {
        self.presenting.get(&token) == Some(&CREATING) || self.swapchains.values().any(|s| s.token == token)
    }

    /// `vkDestroySurfaceKHR`'s window: its token to release now, or `None`
    /// when a swapchain of it is left, which a program may not leave
    /// (VUID-vkDestroySurfaceKHR-surface-01266). Its release then waits
    /// until the last one is destroyed, so GDI never commits on a surface
    /// the driver still presents to (D1031, the user's answer of
    /// 2026-12-21).
    fn release_or_hold(&mut self, surface: Option<Surface>) -> Option<u64> {
        let token = surface?.token;
        if self.in_use(token) {
            self.held.push(token);
            None
        } else {
            Some(token)
        }
    }

    /// The held tokens no swapchain is left of, taken out to release.
    fn releasable(&mut self) -> Vec<u64> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.held.len() {
            if self.in_use(self.held[i]) {
                i += 1;
            } else {
                out.push(self.held.swap_remove(i));
            }
        }
        out
    }

    /// D949: a swapchain creation of `device` takes each of its windows,
    /// given as (token, `oldSwapchain`): a window is free when it has no
    /// swapchain that is not retired, or when `oldSwapchain` is that
    /// swapchain (on the same device), which the creation retires. All of
    /// them are taken ([`CREATING`]), or none and false.
    fn take_windows(&mut self, device: u64, windows: &[(u64, u64)]) -> bool {
        let mut taken: Vec<(u64, Option<u64>)> = Vec::new();
        for &(token, old) in windows {
            let free = match self.presenting.get(&token) {
                None => true,
                Some(&current) => {
                    current != CREATING
                        && current == old
                        && self.swapchains.get(&old).is_some_and(|s| s.device == device)
                }
            };
            if !free {
                for (token, before) in taken.into_iter().rev() {
                    match before {
                        Some(h) => self.presenting.insert(token, h),
                        None => self.presenting.remove(&token),
                    };
                }
                return false;
            }
            taken.push((token, self.presenting.insert(token, CREATING)));
        }
        true
    }
}

/// The Vulkan state of the process.
#[derive(Debug)]
pub struct Engine<F> {
    state: RwLock<State<F>>,
    /// The global table is in the registry: read without the lock, so a
    /// forwarded call takes the shared lock once, not twice (each a locked
    /// instruction on a cache line every Vulkan thread shares).
    global_ready: AtomicBool,
}

impl<F: Copy> Default for Engine<F> {
    fn default() -> Engine<F> {
        Engine {
            state: RwLock::new(State {
                registry: Registry::new(),
                instance_extensions: None,
                host_debug_utils: false,
                device_extensions: HashMap::new(),
                luids: HashMap::new(),
                win32_instances: HashSet::new(),
                debug_instances: HashSet::new(),
                last_messenger: 0,
                surfaces: HashMap::new(),
                swapchains: HashMap::new(),
                presenting: HashMap::new(),
                paced: HashSet::new(),
                physical_of: HashMap::new(),
                exports: HashMap::new(),
                last_fifo: 0,
                held: Vec::new(),
            }),
            global_ready: AtomicBool::new(false),
        }
    }
}

/// The result of a command that failed before the driver: `VkResult`
/// commands get `error`, others 0.
fn failed(command: &Command, error: i32) -> u64 {
    if command.ret == Ret::I32 { error as i64 as u64 } else { 0 }
}

fn vk_result(r: i32) -> u64 {
    r as i64 as u64
}

impl<F: Copy> Engine<F> {
    pub fn new() -> Engine<F> {
        Engine::default()
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, State<F>> {
        self.state.read().unwrap_or_else(|p| p.into_inner())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, State<F>> {
        self.state.write().unwrap_or_else(|p| p.into_inner())
    }

    /// One call: `index` is checked by the decoder, `block` holds the
    /// arguments. The value is the result slot's.
    pub fn call<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        index: u16,
        block: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let command = &COMMANDS[usize::from(index)];
        if !host.available() {
            return self.without_loader(mem, command, index, block);
        }
        self.ensure_global(host);
        match intercepts()[usize::from(index)] {
            None => self.forward(host, command, index, block),
            Some(i) => self.intercept(host, mem, scratch, i, command, index, block),
        }
    }

    fn ensure_global<H: Host<Fn = F>>(&self, host: &H) {
        if self.global_ready.load(Ordering::Acquire) {
            return;
        }
        let table = Table::global(|n| host.instance_proc(0, n));
        self.write().registry.set_global(table);
        self.global_ready.store(true, Ordering::Release);
    }

    /// The host function for `index` with first argument `first`, and the
    /// call, `pAllocator` slots zeroed.
    fn forward<H: Host<Fn = F>>(
        &self,
        host: &H,
        command: &Command,
        index: u16,
        block: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let f = self.read().registry.resolve(index, block[0])?;
        Ok(self.raw(host, f, command, block))
    }

    fn raw<H: Host<Fn = F>>(&self, host: &H, f: F, command: &Command, block: &[u64; BLOCK_SLOTS]) -> u64 {
        let mut block = *block;
        for (i, slot) in block.iter_mut().enumerate() {
            if command.allocator & (1 << i) != 0 {
                *slot = 0;
            }
        }
        let split = Split::new(command, &block).expect("the generator bounds every shape");
        result_slot(command, host.call(f, split.ints(), split.floats()))
    }

    /// [`Engine::forward`] for a command that frees handles: `forget`
    /// changes the state under the lock that resolves the function, and the
    /// call is made after it, outside the lock.
    fn forget_then_forward<H: Host<Fn = F>, R>(
        &self,
        host: &H,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        forget: impl FnOnce(&mut State<F>) -> R,
    ) -> Result<(u64, R), CallError> {
        let (f, forgotten) = {
            let mut s = self.write();
            let f = s.registry.resolve(index, a[0])?;
            (f, forget(&mut s))
        };
        Ok((self.raw(host, f, command, a), forgotten))
    }

    /// A call through the host function named `name` at `instance`'s level
    /// (0: global), outside the registry.
    fn call_named<H: Host<Fn = F>>(&self, host: &H, instance: u64, name: &str, args: &[u64]) -> Option<u64> {
        let f = host.instance_proc(instance, name)?;
        let index = vk::command_index(name)?;
        let mut block = [0u64; BLOCK_SLOTS];
        block[..args.len()].copy_from_slice(args);
        Some(self.raw(host, f, &COMMANDS[usize::from(index)], &block))
    }

    /// No host loader: no instance can be created, and the enumerations
    /// report nothing (D754 "The host loader").
    fn without_loader(
        &self,
        mem: &dyn Memory,
        command: &Command,
        index: u16,
        block: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        Ok(match intercepts()[usize::from(index)] {
            Some(Intercept::GetInstanceProcAddr) if block[0] == 0 => {
                let name = String::from_utf8_lossy(&mem.read_cstr(block[1], NAME_SIZE)?).into_owned();
                match vk::command_index(&name) {
                    Some(i) if GLOBAL_NAMES.contains(&name.as_str()) => u64::from(i) + 1,
                    _ => 0,
                }
            }
            Some(Intercept::EnumerateInstanceVersion) => {
                mem.write_u32(block[0], vk::MAX_API_VERSION)?;
                vk_result(result::SUCCESS)
            }
            Some(Intercept::EnumerateInstanceExtensionProperties | Intercept::EnumerateInstanceLayerProperties) => {
                let count = if command.name == "vkEnumerateInstanceLayerProperties" { block[0] } else { block[1] };
                mem.write_u32(count, 0)?;
                vk_result(result::SUCCESS)
            }
            Some(Intercept::CreateInstance) => vk_result(result::ERROR_INCOMPATIBLE_DRIVER),
            _ => failed(command, result::ERROR_INITIALIZATION_FAILED),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn intercept<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        which: Intercept,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        match which {
            Intercept::GetInstanceProcAddr => self.get_instance_proc_addr(host, mem, a[0], a[1]),
            Intercept::GetDeviceProcAddr => self.get_device_proc_addr(host, mem, a[0], a[1]),
            Intercept::EnumerateInstanceVersion => {
                let out = scratch.alloc(4);
                let v = match self.call_named(host, 0, "vkEnumerateInstanceVersion", &[out]) {
                    Some(0) => scratch.read_u32(out)?,
                    _ => vk::make_api_version(0, 1, 0, 0),
                };
                mem.write_u32(a[0], version::clamp(v))?;
                Ok(vk_result(result::SUCCESS))
            }
            Intercept::EnumerateInstanceExtensionProperties => {
                if a[0] != 0 {
                    return Ok(vk_result(result::ERROR_LAYER_NOT_PRESENT));
                }
                let list = self.instance_extensions(host, scratch)?;
                write_extensions(mem, &list, a[1], a[2])
            }
            Intercept::EnumerateInstanceLayerProperties => {
                mem.write_u32(a[0], 0)?;
                Ok(vk_result(result::SUCCESS))
            }
            Intercept::EnumerateDeviceLayerProperties => {
                mem.write_u32(a[1], 0)?;
                Ok(vk_result(result::SUCCESS))
            }
            Intercept::EnumerateDeviceExtensionProperties => {
                if a[1] != 0 {
                    return Ok(vk_result(result::ERROR_LAYER_NOT_PRESENT));
                }
                let list = self.device_extensions(host, scratch, index, a[0])?;
                write_extensions(mem, &list, a[2], a[3])
            }
            Intercept::CreateInstance => self.create_instance(host, mem, scratch, a),
            Intercept::DestroyInstance => {
                let devices = self.read().registry.devices_of(a[0]);
                for d in devices {
                    host.withdraw_device(d);
                }
                let (r, mut tokens) = self.forget_then_forward(host, command, index, a, |s| s.forget_instance(a[0]))?;
                // Held windows whose swapchains went with the instance's
                // devices (D1031).
                tokens.extend(self.write().releasable());
                // Surfaces the program left behind (invalid use): their
                // windows go back to the window system.
                for token in tokens {
                    host.release_window(token);
                }
                Ok(r)
            }
            Intercept::EnumeratePhysicalDevices => {
                self.enumerate_physical_devices(host, mem, scratch, command, index, a)
            }
            Intercept::EnumeratePhysicalDeviceGroups => {
                self.enumerate_physical_device_groups(host, mem, scratch, command, index, a)
            }
            Intercept::GetPhysicalDeviceProperties => {
                let r = self.forward(host, command, index, a)?;
                clamp_version_at(mem, a[1])?;
                Ok(r)
            }
            Intercept::GetPhysicalDeviceProperties2 => {
                let r = self.forward(host, command, index, a)?;
                clamp_version_at(mem, a[1] + offset_of!(PhysicalDeviceProperties2, properties) as u64)?;
                self.fill_luid(host, mem, scratch, index, a[0], a[1])?;
                Ok(r)
            }
            Intercept::CreateDevice => self.create_device(host, mem, scratch, index, a),
            Intercept::DestroyDevice => {
                host.withdraw_device(a[0]);
                let r = self.forget_then_forward(host, command, index, a, |s| s.forget_device(a[0]))?.0;
                // Held windows whose swapchains went with the device (D1031).
                let tokens = self.write().releasable();
                for token in tokens {
                    host.release_window(token);
                }
                Ok(r)
            }
            Intercept::GetDeviceQueue | Intercept::GetDeviceQueue2 => {
                let r = self.forward(host, command, index, a)?;
                let out = if which == Intercept::GetDeviceQueue { a[3] } else { a[2] };
                let queue = mem.read_u64(out)?;
                if queue != 0 {
                    self.write().registry.add_queue(a[0], queue)?;
                }
                Ok(r)
            }
            Intercept::AllocateCommandBuffers => {
                let r = self.forward(host, command, index, a)?;
                if r as i32 == result::SUCCESS {
                    let pool = mem.read_u64(a[1] + offset_of!(CommandBufferAllocateInfo, command_pool) as u64)?;
                    let n = mem.read_u32(a[1] + offset_of!(CommandBufferAllocateInfo, command_buffer_count) as u64)?
                        as usize;
                    let handles = read_handles(mem, a[2], n)?;
                    self.write().registry.add_command_buffers(a[0], pool, &handles)?;
                }
                Ok(r)
            }
            Intercept::FreeCommandBuffers => {
                let handles = if a[3] == 0 { Vec::new() } else { read_handles(mem, a[3], a[2] as u32 as usize)? };
                let forget = |s: &mut State<F>| s.registry.free_command_buffers(a[0], a[1], &handles);
                Ok(self.forget_then_forward(host, command, index, a, forget)?.0)
            }
            Intercept::DestroyCommandPool => {
                Ok(self.forget_then_forward(host, command, index, a, |s| s.registry.remove_pool(a[0], a[1]))?.0)
            }
            Intercept::CreateWin32Surface => self.create_win32_surface(host, mem, scratch, a),
            Intercept::Win32PresentationSupport => self.win32_presentation_support(host, a),
            Intercept::DestroySurface => {
                let forget = |s: &mut State<F>| {
                    let surface = s.surfaces.remove(&a[1]);
                    s.release_or_hold(surface)
                };
                let (r, token) = self.forget_then_forward(host, command, index, a, forget)?;
                // Released once the driver let go of the window's surface,
                // and with no lock held: the release waits for the owner.
                if let Some(token) = token {
                    host.release_window(token);
                }
                Ok(r)
            }
            Intercept::SurfaceQuery(slot) => match self.window_of(host, a[slot]) {
                Some(Err(e)) => Ok(failed(command, e)),
                _ => self.forward(host, command, index, a),
            },
            Intercept::SurfaceInfoQuery => {
                let surface = mem.read_u64(a[1] + offset_of!(PhysicalDeviceSurfaceInfo2, surface) as u64)?;
                match self.window_of(host, surface) {
                    None => self.forward(host, command, index, a),
                    Some(Err(e)) => Ok(failed(command, e)),
                    Some(Ok(_)) => {
                        let mut block = *a;
                        block[1] = match self.host_surface_info(host, mem, scratch, a[0], a[1])? {
                            Ok(info) => info,
                            Err(e) => return Ok(vk_result(e)),
                        };
                        self.forward(host, command, index, &block)
                    }
                }
            }
            Intercept::SurfacePresentModes => self.surface_present_modes(host, mem, scratch, command, index, a),
            Intercept::SurfaceCapabilities => self.surface_capabilities(host, mem, command, index, a, a[1], a[2]),
            Intercept::SurfaceCapabilities2 => self.surface_capabilities_2(host, mem, scratch, command, index, a),
            Intercept::SurfaceCapabilities2Ext => {
                let caps = a[2] + offset_of!(SurfaceCapabilities2Ext, capabilities) as u64;
                self.surface_capabilities(host, mem, command, index, a, a[1], caps)
            }
            Intercept::CreateSwapchain => self.create_swapchains(host, mem, scratch, command, index, a, 1, 1, a[3]),
            Intercept::CreateSharedSwapchains => {
                self.create_swapchains(host, mem, scratch, command, index, a, 2, a[1] as u32, a[4])
            }
            Intercept::DestroySwapchain => {
                let (r, gone) = self.forget_then_forward(host, command, index, a, |s| s.swapchains.remove(&a[1]))?;
                // D949: the window is free once the driver destroyed its
                // swapchain, not before: the next one must not meet it.
                let tokens = match gone {
                    Some(gone) => {
                        let mut s = self.write();
                        if s.presenting.get(&gone.token) == Some(&a[1]) {
                            s.presenting.remove(&gone.token);
                        }
                        // A held window's last swapchain (D1031).
                        s.releasable()
                    }
                    None => Vec::new(),
                };
                for token in tokens {
                    host.release_window(token);
                }
                Ok(r)
            }
            Intercept::AcquireNextImage | Intercept::AcquireNextImage2 => {
                let swapchain = if which == Intercept::AcquireNextImage {
                    a[1]
                } else {
                    mem.read_u64(a[1] + offset_of!(AcquireNextImageInfo, swapchain) as u64)?
                };
                match self.swapchain_window(host, swapchain) {
                    Some(Err(e)) => Ok(vk_result(e)),
                    _ => self.forward(host, command, index, a),
                }
            }
            Intercept::QueuePresent => self.queue_present(host, mem, scratch, command, index, a),
            Intercept::WaitForPresent | Intercept::WaitForPresent2 => {
                self.wait_for_present(host, mem, scratch, command, index, a, which == Intercept::WaitForPresent2)
            }
            Intercept::CreateMessenger => self.create_messenger(mem, a),
            Intercept::MessengerNoOp => self.messenger_no_op(a),
            Intercept::NameObject => self.name_object(host, mem, command, index, a),
            Intercept::DebugLabel => self.forward_if_host_has(host, command, index, a),
            Intercept::Win32Get(class) => self.win32_get(host, mem, scratch, class, a),
            Intercept::Win32Import(class) => self.win32_import(host, mem, scratch, class, a),
            Intercept::MemoryWin32Properties => self.memory_win32_properties(host, mem, scratch, a),
            Intercept::CreateExportable(class) => self.create_exportable(host, mem, scratch, class, command, index, a),
            Intercept::DestroyExportable(class) => {
                Ok(self.forget_then_forward(host, command, index, a, |s| s.forget_export(class, a[1]))?.0)
            }
            Intercept::CreateResource => self.create_resource(host, mem, scratch, command, index, a),
            Intercept::DeviceRequirements => self.device_requirements(host, mem, scratch, command, index, a),
            Intercept::QueueSubmit => self.queue_submit(host, mem, scratch, command, index, a),
            Intercept::ExternalProperties(class) => {
                self.external_properties(host, mem, scratch, class, command, index, a)
            }
            Intercept::ImageFormatProperties2 => self.image_format_properties(host, mem, scratch, command, index, a),
        }
    }

    /// A Win32 surface's window: `None` for a surface minwine did not
    /// make, else its snapshot or `VK_ERROR_SURFACE_LOST_KHR` when stale.
    fn window_of<H: Host<Fn = F>>(&self, host: &H, surface: u64) -> Option<Result<Snapshot, i32>> {
        let token = self.read().surfaces.get(&surface)?.token;
        Some(host.window_snapshot(token).ok_or(result::ERROR_SURFACE_LOST_KHR))
    }

    /// Whether the window behind `token` has a swapchain of a paced device
    /// (D1089): one that presents SwapBuffers' frames, at a swap interval
    /// of 1. `IMMEDIATE` is `MAILBOX` for it where the host has both, and a
    /// swapchain made before that changed is out of date, once.
    pub fn paced(&self, token: u64) -> bool {
        let s = self.read();
        s.presenting.get(&token).and_then(|h| s.swapchains.get(h)).is_some_and(|c| s.paced.contains(&c.device))
    }

    /// The device of the swapchain on the window behind `token` is paced
    /// from now on; false when the window has none.
    pub fn pace(&self, token: u64) -> bool {
        let mut s = self.write();
        let Some(device) = s.presenting.get(&token).and_then(|h| s.swapchains.get(h)).map(|c| c.device) else {
            return false;
        };
        s.paced.insert(device);
        true
    }

    /// No device is paced any more: the swap interval is 0.
    pub fn unpace(&self) {
        self.write().paced.clear();
    }

    /// A swapchain on a Win32 surface against its window (D754 "Win32
    /// surface semantics"): `None` for any other swapchain.
    fn swapchain_window<H: Host<Fn = F>>(&self, host: &H, swapchain: u64) -> Option<Result<(), i32>> {
        let (Swapchain { token, created_at, fifo, .. }, replace) = {
            let s = self.read();
            let c = *s.swapchains.get(&swapchain)?;
            (c, c.dropped || c.stale || c.immediate.paced.is_some_and(|p| p != s.paced.contains(&c.device)))
        };
        let replace = replace || fifo.is_some_and(|f| f.undrawn != host.undrawn(token, false));
        Some(match host.window_snapshot(token) {
            Some(_) if replace => Err(result::ERROR_OUT_OF_DATE_KHR),
            Some(snapshot) => win32::check_present(created_at, &snapshot),
            None => Err(result::ERROR_SURFACE_LOST_KHR),
        })
    }

    /// `vkCreateWin32SurfaceKHR(instance, pCreateInfo, pAllocator,
    /// pSurface)`: the window acquired, then the host's
    /// `vkCreateWaylandSurfaceKHR` on its Wayland objects (D754 "Acquire").
    fn create_win32_surface<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let instance = a[0];
        if !self.read().registry.has_instance(instance) {
            return Err(CallError::Dispatch(DispatchError::UnknownHandle));
        }
        if !self.read().win32_instances.contains(&instance) {
            return Ok(vk_result(result::ERROR_EXTENSION_NOT_PRESENT));
        }
        let hwnd = mem.read_u64(a[1] + offset_of!(Win32SurfaceCreateInfo, hwnd) as u64)?;
        let window = match host.acquire_window(hwnd) {
            Ok(w) => w,
            Err(e) => return Ok(vk_result(e)),
        };
        let mut info = [0u8; size_of::<WaylandSurfaceCreateInfo>()];
        set_field_u32(&mut info, offset_of!(WaylandSurfaceCreateInfo, s_type), WAYLAND_SURFACE_CREATE_INFO_KHR);
        set_field_u64(&mut info, offset_of!(WaylandSurfaceCreateInfo, display), window.display);
        set_field_u64(&mut info, offset_of!(WaylandSurfaceCreateInfo, surface), window.surface);
        let host_info = scratch.put(&info);
        let out = scratch.alloc(8);
        let r = match self.call_named(host, instance, "vkCreateWaylandSurfaceKHR", &[instance, host_info, 0, out]) {
            Some(r) if r as i32 == result::SUCCESS => r,
            other => {
                host.release_window(window.token);
                return Ok(other.unwrap_or(vk_result(result::ERROR_EXTENSION_NOT_PRESENT)));
            }
        };
        let surface = scratch.read_u64(out)?;
        if mem.write_u64(a[3], surface).is_err() {
            self.call_named(host, instance, "vkDestroySurfaceKHR", &[instance, surface, 0]);
            host.release_window(window.token);
            return Err(CallError::Fault);
        }
        self.write().surfaces.insert(surface, Surface { instance, token: window.token });
        Ok(r)
    }

    /// `vkGetPhysicalDeviceWin32PresentationSupportKHR(physicalDevice,
    /// queueFamilyIndex)`: the host's Wayland support on SDL's display.
    fn win32_presentation_support<H: Host<Fn = F>>(&self, host: &H, a: &[u64; BLOCK_SLOTS]) -> Result<u64, CallError> {
        let instance = self.read().registry.instance_of(a[0]).ok_or(DispatchError::UnknownHandle)?;
        if !self.read().win32_instances.contains(&instance) {
            return Ok(0);
        }
        let display = host.wayland_display();
        if display == 0 {
            return Ok(0);
        }
        let name = "vkGetPhysicalDeviceWaylandPresentationSupportKHR";
        Ok(self.call_named(host, instance, name, &[a[0], a[1], display]).unwrap_or(0))
    }

    /// A capabilities query: stale is `VK_ERROR_SURFACE_LOST_KHR`; on
    /// success a Win32 surface's three extents are the window's.
    #[allow(clippy::too_many_arguments)]
    fn surface_capabilities<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        surface: u64,
        caps: u64,
    ) -> Result<u64, CallError> {
        if let Some(Err(e)) = self.window_of(host, surface) {
            return Ok(failed(command, e));
        }
        let r = self.forward(host, command, index, a)?;
        if r as i32 != result::SUCCESS {
            return Ok(r);
        }
        match self.window_of(host, surface) {
            None => Ok(r),
            Some(Err(e)) => Ok(vk_result(e)),
            Some(Ok(snapshot)) => {
                let e = win32::extents(&snapshot);
                write_extent(mem, caps + offset_of!(SurfaceCapabilities, current_extent) as u64, e.current)?;
                write_extent(mem, caps + offset_of!(SurfaceCapabilities, min_image_extent) as u64, e.min)?;
                write_extent(mem, caps + offset_of!(SurfaceCapabilities, max_image_extent) as u64, e.max)?;
                Ok(r)
            }
        }
    }

    /// `vkCreateSwapchainKHR` and `vkCreateSharedSwapchainsKHR`: each
    /// create info on a Win32 surface is checked against its window first
    /// (stale, or an extent that is not the window's), then its window is
    /// taken: a window has one swapchain that is not retired, whatever the
    /// instance (D949), and the driver never sees a second one, which a
    /// Wayland driver would put on the same `wl_surface`. Then the
    /// swapchains are recorded with the size generation they were made at.
    /// The create infos are in argument `slot`; the host gets a copy of them
    /// when one names `IMMEDIATE` and its surface lacks it (D1086).
    #[allow(clippy::too_many_arguments)]
    fn create_swapchains<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
        slot: usize,
        count: u32,
        out: u64,
    ) -> Result<u64, CallError> {
        const INFO: u64 = size_of::<SwapchainCreateInfo>() as u64;
        let (device, infos) = (a[0], a[slot]);
        // Grown as the infos are read: the guest picks `count`.
        let mut windows = Vec::new();
        let mut host_infos = Vec::new();
        let mut copied = false;
        for i in 0..u64::from(count) {
            let mut info = [0u8; size_of::<SwapchainCreateInfo>()];
            mem.read(infos + i * INFO, &mut info)?;
            let surface = field_u64(&info, offset_of!(SwapchainCreateInfo, surface));
            let token = self.read().surfaces.get(&surface).map(|s| s.token);
            let Some(token) = token else {
                windows.push(None);
                host_infos.extend_from_slice(&info);
                continue;
            };
            let Some(snapshot) = host.window_snapshot(token) else {
                return Ok(vk_result(result::ERROR_SURFACE_LOST_KHR));
            };
            let at = offset_of!(SwapchainCreateInfo, image_extent);
            let requested = win32::Extent {
                width: field_u32(&info, at + offset_of!(Extent2D, width)),
                height: field_u32(&info, at + offset_of!(Extent2D, height)),
            };
            let stale = match win32::check_swapchain_extent(requested, &snapshot) {
                Ok(fits) => !fits,
                Err(e) => return Ok(vk_result(e)),
            };
            let old = field_u64(&info, offset_of!(SwapchainCreateInfo, old_swapchain));
            let (immediate, fifo) = match self.host_swapchain_info(host, mem, scratch, device, token, &mut info)? {
                Ok(m) => m,
                Err(e) => return Ok(vk_result(e)),
            };
            copied |= immediate.stand_in.is_some() || fifo.is_some_and(|f| f.stand_in.is_some());
            host_infos.extend_from_slice(&info);
            let created_at = snapshot.size_generation;
            let made = Swapchain { device, token, created_at, immediate, fifo, dropped: false, stale };
            windows.push(Some((old, made)));
        }
        let mut block = *a;
        if copied {
            block[slot] = scratch.put(&host_infos);
        }
        let taken: Vec<(u64, u64)> = windows.iter().flatten().map(|&(old, s)| (s.token, old)).collect();
        if !self.write().take_windows(device, &taken) {
            return Ok(vk_result(result::ERROR_NATIVE_WINDOW_IN_USE_KHR));
        }
        let r = self.forward(host, command, index, &block);
        let handles = match r {
            Ok(r) if r as i32 == result::SUCCESS => Some(read_handles(mem, out, count as usize)),
            _ => None,
        };
        let mut s = self.write();
        let Some(Ok(handles)) = handles else {
            // Nothing made: the windows are free again. An `oldSwapchain`
            // is retired even so (the specification, vkCreateSwapchainKHR).
            for (token, _) in &taken {
                s.presenting.remove(token);
            }
            // A window held for this creation (D1031).
            let tokens = s.releasable();
            drop(s);
            for token in tokens {
                host.release_window(token);
            }
            return match handles {
                Some(Err(fault)) => Err(fault.into()),
                _ => r,
            };
        };
        let r = r?;
        for (handle, window) in handles.into_iter().zip(windows) {
            match window {
                Some((_, mut swapchain)) => {
                    if let Some(f) = &mut swapchain.fifo {
                        s.last_fifo += 1;
                        f.number = s.last_fifo;
                    }
                    s.swapchains.insert(handle, swapchain);
                    s.presenting.insert(swapchain.token, handle);
                }
                // A handle reused from a Win32 swapchain the program never
                // destroyed is not that swapchain.
                None => {
                    s.swapchains.remove(&handle);
                }
            }
        }
        Ok(r)
    }

    /// `vkQueuePresentKHR(queue, pPresentInfo)`: a swapchain on a Win32
    /// surface whose window went is `VK_ERROR_SURFACE_LOST_KHR` before the
    /// driver (D754 "Destroy"); otherwise the host presents, then each such
    /// swapchain whose window moved (or went meanwhile) turns its result
    /// into `VK_ERROR_OUT_OF_DATE_KHR` (or `VK_ERROR_SURFACE_LOST_KHR`).
    fn queue_present<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        command: &Command,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let info = a[1];
        let count = mem.read_u32(info + offset_of!(PresentInfo, swapchain_count) as u64)? as usize;
        let swapchains = read_handles(mem, mem.read_u64(info + offset_of!(PresentInfo, p_swapchains) as u64)?, count)?;
        let results = mem.read_u64(info + offset_of!(PresentInfo, p_results) as u64)?;
        let lost = |sc: u64| self.swapchain_window(host, sc) == Some(Err(result::ERROR_SURFACE_LOST_KHR));
        let stale: Vec<bool> = swapchains.iter().map(|&sc| lost(sc)).collect();
        if stale.contains(&true) {
            // Nothing is presented; the stale swapchains' results say why.
            let r = self.refuse_present(host, mem, scratch, a[0], info)?;
            if r < 0 {
                return Ok(vk_result(r));
            }
            if results != 0 {
                for (i, _) in stale.iter().enumerate().filter(|(_, s)| **s) {
                    let at = results + (i * size_of::<u32>()) as u64;
                    mem.write_u32(at, result::ERROR_SURFACE_LOST_KHR as u32)?;
                }
            }
            return Ok(vk_result(result::ERROR_SURFACE_LOST_KHR));
        }
        let mut block = *a;
        block[1] = match self.host_present_info(mem, scratch, info, &swapchains)? {
            Ok(info) => info,
            Err(e) => return Ok(vk_result(e)),
        };
        if !self.fifo_frames(host, mem, info, &swapchains)? {
            return self.drop_present(host, mem, scratch, a[0], info, &swapchains, results);
        }
        let tokens: Vec<u64> = {
            let s = self.read();
            swapchains.iter().filter_map(|h| s.swapchains.get(h)).map(|c| c.token).collect()
        };
        let r = host.presenting(&tokens, || self.forward(host, command, index, &block))? as i32;
        let windows: Vec<Option<Result<(), i32>>> =
            swapchains.iter().map(|&sc| self.swapchain_window(host, sc)).collect();
        if windows.iter().all(Option::is_none) {
            return Ok(vk_result(r));
        }
        let mut overall = r;
        // `count` swapchains were read above, so this is bounded by them.
        let mut per = vec![0u8; count * size_of::<u32>()];
        if results != 0 {
            mem.read(results, &mut per)?;
        }
        let (chunks, _) = per.as_chunks_mut::<{ size_of::<u32>() }>();
        for (slot, window) in chunks.iter_mut().zip(&windows) {
            let Some(window) = *window else { continue };
            let host_result = if results != 0 { i32::from_le_bytes(*slot) } else { r };
            let merged = win32::merge_present(host_result, window);
            *slot = merged.to_le_bytes();
            if merged < 0 && overall >= 0 {
                overall = merged;
            }
        }
        if results != 0 {
            mem.write(results, &per)?;
        }
        Ok(vk_result(overall))
    }

    /// `vkGetInstanceProcAddr`: the command's index plus 1, or 0 (NULL);
    /// the guest DLL answers its own thunk.
    fn get_instance_proc_addr<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        instance: u64,
        name: u64,
    ) -> Result<u64, CallError> {
        let name = String::from_utf8_lossy(&mem.read_cstr(name, NAME_SIZE)?).into_owned();
        let Some(index) = vk::command_index(&name) else { return Ok(0) };
        if instance == 0 {
            let global = GLOBAL_NAMES.contains(&name.as_str()) && host.instance_proc(0, &name).is_some();
            return Ok(if global { u64::from(index) + 1 } else { 0 });
        }
        if !self.read().registry.has_instance(instance) {
            return Err(CallError::Dispatch(DispatchError::UnknownHandle));
        }
        let command = &COMMANDS[usize::from(index)];
        let offered = match extensions::route(command) {
            _ if host.program32() && !extensions::converted_command(command) => false,
            Route::Hidden => false,
            Route::Win32Surface => self.read().win32_instances.contains(&instance),
            Route::DebugUtils => self.read().debug_instances.contains(&instance),
            Route::Host => host.instance_proc(instance, &name).is_some(),
            Route::Win32Handles => {
                external::host_command(&name).is_some_and(|h| host.instance_proc(instance, h).is_some())
            }
        };
        Ok(if offered { u64::from(index) + 1 } else { 0 })
    }

    /// `vkGetDeviceProcAddr`: device-level commands only.
    fn get_device_proc_addr<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        device: u64,
        name: u64,
    ) -> Result<u64, CallError> {
        let name = String::from_utf8_lossy(&mem.read_cstr(name, NAME_SIZE)?).into_owned();
        let Some(index) = vk::command_index(&name) else { return Ok(0) };
        let instance = self.read().registry.instance_of_device(device).ok_or(DispatchError::UnknownHandle)?;
        let command = &COMMANDS[usize::from(index)];
        let offered = command.dispatch.is_device_level()
            && match extensions::route(command) {
                _ if host.program32() && !extensions::converted_command(command) => false,
                Route::Host => host.device_proc(instance, device, &name).is_some(),
                // The host's counterpart, there when its extension is enabled.
                Route::Win32Handles => {
                    external::host_command(&name).is_some_and(|h| host.device_proc(instance, device, h).is_some())
                }
                Route::DebugUtils => self.read().debug_instances.contains(&instance),
                Route::Win32Surface | Route::Hidden => false,
            };
        Ok(if offered { u64::from(index) + 1 } else { 0 })
    }

    /// The instance extensions offered, asked of the host once.
    fn instance_extensions<H: Host<Fn = F>>(
        &self,
        host: &H,
        scratch: &mut dyn Scratch,
    ) -> Result<Vec<(String, u32)>, CallError> {
        if let Some(list) = &self.read().instance_extensions {
            return Ok(list.clone());
        }
        let f = host.instance_proc(0, "vkEnumerateInstanceExtensionProperties");
        let host_list = match f {
            Some(f) => host_extensions(scratch, |count, props| host.call(f, &[0, count, props], &[]) as u32 as i32)?,
            None => Vec::new(),
        };
        let names: Vec<&str> = host_list.iter().map(|(n, _)| n.as_str()).collect();
        let list = extensions::instance_extensions(&names);
        let offered = offer(&list, &host_list);
        let mut s = self.write();
        s.host_debug_utils = names.contains(&extensions::DEBUG_UTILS);
        s.instance_extensions = Some(offered.clone());
        Ok(offered)
    }

    /// A physical device's device extensions offered, asked once.
    fn device_extensions<H: Host<Fn = F>>(
        &self,
        host: &H,
        scratch: &mut dyn Scratch,
        index: u16,
        physical: u64,
    ) -> Result<Vec<(String, u32)>, CallError> {
        if let Some(list) = self.read().device_extensions.get(&physical) {
            return Ok(list.clone());
        }
        let f = self.read().registry.resolve(index, physical)?;
        let host_list =
            host_extensions(scratch, |count, props| host.call(f, &[physical, 0, count, props], &[]) as u32 as i32)?;
        let names: Vec<&str> = host_list.iter().map(|(n, _)| n.as_str()).collect();
        let mut list = extensions::device_extensions(&names);
        list.retain(|n| !host.program32() || extensions::converted(n));
        let offered = offer(&list, &host_list);
        self.write().device_extensions.insert(physical, offered.clone());
        Ok(offered)
    }

    /// `vkGetPhysicalDeviceProperties2`'s LUID (D825): on Windows the
    /// driver reports its adapter's LUID, which DXGI and D3DKMT know the
    /// adapter by; a Linux driver has none. When the guest chained
    /// `VkPhysicalDeviceIDProperties` or `VkPhysicalDeviceVulkan11Properties`
    /// and the host left the LUID invalid, the card's own LUID is written:
    /// the host is asked for the device's DRM node
    /// (`VK_EXT_physical_device_drm`), and the window system for that
    /// card's LUID. A device without a DRM node (a CPU device) keeps none.
    fn fill_luid<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        index: u16,
        physical: u64,
        props: u64,
    ) -> Result<(), CallError> {
        let next = |at: u64| mem.read_u64(at + offset_of!(BaseStructure, p_next) as u64);
        let mut at = next(props)?;
        let mut found = None;
        for _ in 0..64 {
            if at == 0 {
                break;
            }
            let ty = mem.read_u32(at + offset_of!(BaseStructure, s_type) as u64)?;
            if ty == STYPE_ID_PROPERTIES || ty == STYPE_VULKAN_1_1_PROPERTIES {
                found = Some(at);
                break;
            }
            at = next(at)?;
        }
        let Some(ids) = found else { return Ok(()) };
        let field = |off: usize| ids + off as u64;
        if mem.read_u32(field(offset_of!(PhysicalDeviceIdProperties, device_luid_valid)))? != 0 {
            return Ok(());
        }
        if let Some(l) = self.adapter_luid(host, scratch, index, physical)? {
            mem.write_u64(field(offset_of!(PhysicalDeviceIdProperties, device_luid)), l)?;
            mem.write_u32(field(offset_of!(PhysicalDeviceIdProperties, device_node_mask)), 1)?;
            mem.write_u32(field(offset_of!(PhysicalDeviceIdProperties, device_luid_valid)), 1)?;
        }
        Ok(())
    }

    /// The adapter LUID of `physical`'s card (D825), asked once; `index` is
    /// `vkGetPhysicalDeviceProperties2`'s, or its KHR name's.
    fn adapter_luid<H: Host<Fn = F>>(
        &self,
        host: &H,
        scratch: &mut dyn Scratch,
        index: u16,
        physical: u64,
    ) -> Result<Option<u64>, CallError> {
        if let Some(&l) = self.read().luids.get(&physical) {
            return Ok(l);
        }
        let l = self.drm_minor(host, scratch, index, physical)?.and_then(|m| host.adapter_luid(m));
        self.write().luids.insert(physical, l);
        Ok(l)
    }

    /// The DRM primary node's minor of `physical`, from the host driver;
    /// `None` without `VK_EXT_physical_device_drm` or a primary node.
    fn drm_minor<H: Host<Fn = F>>(
        &self,
        host: &H,
        scratch: &mut dyn Scratch,
        index: u16,
        physical: u64,
    ) -> Result<Option<u32>, CallError> {
        let Some(enumerate) = vk::command_index("vkEnumerateDeviceExtensionProperties") else { return Ok(None) };
        let e = self.read().registry.resolve(enumerate, physical)?;
        let list =
            host_extensions(scratch, |count, props| host.call(e, &[physical, 0, count, props], &[]) as u32 as i32)?;
        if !list.iter().any(|(n, _)| n == "VK_EXT_physical_device_drm") {
            return Ok(None);
        }
        let f = self.read().registry.resolve(index, physical)?;
        // Host scratch is written once, when it is made (`put`).
        let mut d = vec![0u8; size_of::<PhysicalDeviceDrmProperties>()];
        set_field_u32(&mut d, offset_of!(PhysicalDeviceDrmProperties, s_type), STYPE_DRM_PROPERTIES);
        let drm = scratch.put(&d);
        // sType, pNext and the 824 bytes of VkPhysicalDeviceProperties.
        let mut p = vec![0u8; PROPERTIES_2_SIZE];
        set_field_u32(&mut p, offset_of!(BaseStructure, s_type), STYPE_PROPERTIES_2);
        set_field_u64(&mut p, offset_of!(BaseStructure, p_next), drm);
        let props2 = scratch.put(&p);
        host.call(f, &[physical, props2], &[]);
        let field = |off: usize| drm + off as u64;
        if scratch.read_u32(field(offset_of!(PhysicalDeviceDrmProperties, has_primary)))? == 0 {
            return Ok(None);
        }
        Ok(u32::try_from(scratch.read_u64(field(offset_of!(PhysicalDeviceDrmProperties, primary_minor)))?).ok())
    }

    /// `vkCreateInstance(pCreateInfo, pAllocator, pInstance)`: the create
    /// info copied to host memory with the enabled extensions renamed, no
    /// layers, the callback structures out of its chain and no allocator.
    fn create_instance<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let mut info = [0u8; size_of::<InstanceCreateInfo>()];
        mem.read(a[0], &mut info)?;
        if field_u32(&info, offset_of!(InstanceCreateInfo, enabled_layer_count)) != 0 {
            return Ok(vk_result(result::ERROR_LAYER_NOT_PRESENT));
        }
        let guest_names = read_names(
            mem,
            field_u64(&info, offset_of!(InstanceCreateInfo, pp_enabled_extension_names)),
            field_u32(&info, offset_of!(InstanceCreateInfo, enabled_extension_count)),
        )?;
        let offered = self.instance_extensions(host, scratch)?;
        let offered_names: Vec<&str> = offered.iter().map(|(n, _)| n.as_str()).collect();
        let guest_refs: Vec<&str> = guest_names.iter().map(String::as_str).collect();
        let host_debug_utils = self.read().host_debug_utils;
        let host_names = match extensions::host_instance_list(&guest_refs, &offered_names, host_debug_utils) {
            Ok(n) => n,
            Err(e) => return Ok(vk_result(e)),
        };
        let chain = match copy_chain(mem, scratch, field_u64(&info, offset_of!(InstanceCreateInfo, p_next)))? {
            Ok(c) => c,
            Err(e) => return Ok(vk_result(e)),
        };
        let names = put_names(scratch, &host_names);
        let mut copy = info;
        set_field_u64(&mut copy, offset_of!(InstanceCreateInfo, p_next), chain);
        set_field_u32(&mut copy, offset_of!(InstanceCreateInfo, enabled_layer_count), 0);
        set_field_u64(&mut copy, offset_of!(InstanceCreateInfo, pp_enabled_layer_names), 0);
        set_field_u32(&mut copy, offset_of!(InstanceCreateInfo, enabled_extension_count), host_names.len() as u32);
        set_field_u64(&mut copy, offset_of!(InstanceCreateInfo, pp_enabled_extension_names), names);
        let host_info = scratch.put(&copy);
        let out = scratch.alloc(8);
        host.before_create();
        let Some(r) = self.call_named(host, 0, "vkCreateInstance", &[host_info, 0, out]) else {
            return Ok(vk_result(result::ERROR_INCOMPATIBLE_DRIVER));
        };
        if r as i32 != result::SUCCESS {
            return Ok(r);
        }
        let instance = scratch.read_u64(out)?;
        let table = Table::instance(|n| host.instance_proc(instance, n));
        let win32 = guest_refs.contains(&extensions::WIN32_SURFACE);
        {
            let mut s = self.write();
            s.registry.add_instance(instance, table);
            if win32 {
                s.win32_instances.insert(instance);
            }
            if guest_refs.contains(&extensions::DEBUG_UTILS) {
                s.debug_instances.insert(instance);
            }
        }
        if win32 {
            // SDL's display, fetched once (D754 "Win32 surface semantics").
            host.wayland_display();
        }
        if mem.write_u64(a[2], instance).is_err() {
            let surfaces = self.write().forget_instance(instance);
            debug_assert!(surfaces.is_empty(), "a new instance has no surfaces");
            if let Some(f) = host.instance_proc(instance, "vkDestroyInstance") {
                host.call(f, &[instance, 0], &[]);
            }
            return Err(CallError::Fault);
        }
        Ok(r)
    }

    /// `vkCreateDevice(physicalDevice, pCreateInfo, pAllocator, pDevice)`:
    /// only offered extensions, the callback structures out of the chain,
    /// no layers and no allocator.
    fn create_device<H: Host<Fn = F>>(
        &self,
        host: &H,
        mem: &dyn Memory,
        scratch: &mut dyn Scratch,
        index: u16,
        a: &[u64; BLOCK_SLOTS],
    ) -> Result<u64, CallError> {
        let physical = a[0];
        let instance = self.read().registry.instance_of(physical).ok_or(DispatchError::UnknownHandle)?;
        let mut info = [0u8; size_of::<DeviceCreateInfo>()];
        mem.read(a[1], &mut info)?;
        let guest_names = read_names(
            mem,
            field_u64(&info, offset_of!(DeviceCreateInfo, pp_enabled_extension_names)),
            field_u32(&info, offset_of!(DeviceCreateInfo, enabled_extension_count)),
        )?;
        let enumerate = vk::command_index("vkEnumerateDeviceExtensionProperties").expect("core command");
        let offered = self.device_extensions(host, scratch, enumerate, physical)?;
        let offered_names: Vec<&str> = offered.iter().map(|(n, _)| n.as_str()).collect();
        let guest_refs: Vec<&str> = guest_names.iter().map(String::as_str).collect();
        if let Err(e) = extensions::check_device_list(&guest_refs, &offered_names) {
            return Ok(vk_result(e));
        }
        let chain = match copy_chain(mem, scratch, field_u64(&info, offset_of!(DeviceCreateInfo, p_next)))? {
            Ok(c) => c,
            Err(e) => return Ok(vk_result(e)),
        };
        let mut copy = info;
        set_field_u64(&mut copy, offset_of!(DeviceCreateInfo, p_next), chain);
        set_field_u32(&mut copy, offset_of!(DeviceCreateInfo, enabled_layer_count), 0);
        set_field_u64(&mut copy, offset_of!(DeviceCreateInfo, pp_enabled_layer_names), 0);
        // The Win32 external-handle extensions are the host's fd ones (D938).
        if let Some(host_names) = extensions::host_device_list(&guest_refs) {
            let names = put_names(scratch, &host_names);
            set_field_u32(&mut copy, offset_of!(DeviceCreateInfo, enabled_extension_count), host_names.len() as u32);
            set_field_u64(&mut copy, offset_of!(DeviceCreateInfo, pp_enabled_extension_names), names);
        }
        let host_info = scratch.put(&copy);
        let out = scratch.alloc(8);
        let f = self.read().registry.resolve(index, physical)?;
        host.before_create();
        let r = self.raw(host, f, &COMMANDS[usize::from(index)], &block(&[physical, host_info, 0, out]));
        if r as i32 != result::SUCCESS {
            return Ok(r);
        }
        let device = scratch.read_u64(out)?;
        let table = Table::device(|n| host.device_proc(instance, device, n));
        // A device with Win32 external handles takes the gate for the
        // commands whose structures carry handle types (D938).
        let win32_handles = guest_refs.iter().any(|n| external::host_extension(n).is_some());
        let fns: Vec<(u16, F)> = (0..COMMANDS.len() as u16)
            .filter(|&i| direct(i))
            .filter(|&i| !(win32_handles && intercepts()[usize::from(i)].is_some_and(Intercept::per_device)))
            .filter_map(|i| Some((i, table.get(i)?)))
            .collect();
        {
            let mut s = self.write();
            s.registry.add_device(physical, device, table)?;
            s.physical_of.insert(device, physical);
        }
        if mem.write_u64(a[3], device).is_err() {
            let destroy = {
                let mut s = self.write();
                let f = s.registry.resolve(vk::command_index("vkDestroyDevice").expect("core command"), device);
                s.forget_device(device);
                f
            };
            if let Ok(f) = destroy {
                host.call(f, &[device, 0], &[]);
            }
            return Err(CallError::Fault);
        }
        host.publish_device(device, &fns);
        Ok(r)
    }
}

fn block(args: &[u64]) -> [u64; BLOCK_SLOTS] {
    let mut b = [0u64; BLOCK_SLOTS];
    b[..args.len()].copy_from_slice(args);
    b
}

/// `n` handles or pointers, an array of `u64`. The guest picks `n`, so the
/// array is read in chunks: what this allocates grows only with what was
/// read, and a count larger than the array faults on the array (D761).
fn read_handles(mem: &dyn Memory, addr: u64, n: usize) -> Result<Vec<u64>, Fault> {
    const CHUNK: usize = 512;
    let mut chunk = [0u8; CHUNK * size_of::<u64>()];
    let mut handles = Vec::new();
    let (mut at, mut left) = (addr, n);
    while left > 0 {
        let k = left.min(CHUNK);
        let bytes = &mut chunk[..k * size_of::<u64>()];
        mem.read(at, bytes)?;
        handles.extend(bytes.as_chunks::<{ size_of::<u64>() }>().0.iter().map(|c| u64::from_le_bytes(*c)));
        at = at.checked_add(bytes.len() as u64).ok_or(Fault)?;
        left -= k;
    }
    Ok(handles)
}

/// A `VkExtent2D` at `at`.
fn write_extent(mem: &dyn Memory, at: u64, e: win32::Extent) -> Result<(), Fault> {
    mem.write_u32(at + offset_of!(Extent2D, width) as u64, e.width)?;
    mem.write_u32(at + offset_of!(Extent2D, height) as u64, e.height)
}

/// `count` extension or layer names from an array of `const char*`.
fn read_names(mem: &dyn Memory, array: u64, count: u32) -> Result<Vec<String>, Fault> {
    // In chunks, so a count the guest got wrong faults on its array
    // before it costs memory.
    const CHUNK: u32 = 64;
    let mut names = Vec::new();
    let mut at = array;
    let mut left = count;
    while left > 0 {
        let n = left.min(CHUNK);
        for p in read_handles(mem, at, n as usize)? {
            names.push(String::from_utf8_lossy(&mem.read_cstr(p, NAME_SIZE)?).into_owned());
        }
        at += u64::from(n) * size_of::<u64>() as u64;
        left -= n;
    }
    Ok(names)
}

/// An array of `const char*` in scratch memory.
fn put_names(scratch: &mut dyn Scratch, names: &[&str]) -> u64 {
    let ptrs: Vec<u8> = names
        .iter()
        .flat_map(|n| {
            let mut s = n.as_bytes().to_vec();
            s.push(0);
            scratch.put(&s).to_le_bytes()
        })
        .collect();
    scratch.put(&ptrs)
}

const STYPE_PROPERTIES_2: u32 = 1_000_059_001;
/// `sizeof(VkPhysicalDeviceProperties2)` on x64.
const PROPERTIES_2_SIZE: usize = 840;
const STYPE_ID_PROPERTIES: u32 = 1_000_071_004;
const STYPE_VULKAN_1_1_PROPERTIES: u32 = 50;
const STYPE_DRM_PROPERTIES: u32 = 1_000_353_000;

fn clamp_version_at(mem: &dyn Memory, addr: u64) -> Result<(), Fault> {
    let v = mem.read_u32(addr)?;
    mem.write_u32(addr, version::clamp(v))
}

/// A host enumeration of `VkExtensionProperties` (count, then array,
/// again while `VK_INCOMPLETE`).
fn host_extensions(
    scratch: &mut dyn Scratch,
    mut enumerate: impl FnMut(u64, u64) -> i32,
) -> Result<Vec<(String, u32)>, CallError> {
    for _ in 0..4 {
        let count = scratch.alloc(4);
        if enumerate(count, 0) != result::SUCCESS {
            return Ok(Vec::new());
        }
        let n = scratch.read_u32(count)? as usize;
        let props = scratch.alloc(n * EXTENSION_PROPERTIES);
        let r = enumerate(count, props);
        if r == result::INCOMPLETE {
            continue;
        }
        if r != result::SUCCESS {
            return Ok(Vec::new());
        }
        let n = (scratch.read_u32(count)? as usize).min(n);
        let mut bytes = vec![0u8; n * EXTENSION_PROPERTIES];
        scratch.read(props, &mut bytes)?;
        return Ok(bytes
            .chunks(EXTENSION_PROPERTIES)
            .map(|p| {
                let end = p[..NAME_SIZE].iter().position(|&b| b == 0).unwrap_or(NAME_SIZE);
                let spec = field_u32(p, offset_of!(ExtensionProperties, spec_version));
                (String::from_utf8_lossy(&p[..end]).into_owned(), spec)
            })
            .collect());
    }
    Ok(Vec::new())
}

/// The offered names with the host's spec versions (`VK_KHR_win32_surface`
/// takes the registry's, 6, the Win32 external-handle ones theirs, 1, and
/// `VK_EXT_debug_utils` the loader's, 2, when the host has none).
fn offer(names: &[&str], host: &[(String, u32)]) -> Vec<(String, u32)> {
    names
        .iter()
        .map(|&n| {
            let spec = host
                .iter()
                .find(|(h, _)| h == n)
                .map(|(_, s)| *s)
                .or_else(|| external::spec_version(n))
                .or_else(|| (n == extensions::DEBUG_UTILS).then_some(extensions::DEBUG_UTILS_SPEC_VERSION))
                .unwrap_or(extensions::WIN32_SURFACE_SPEC_VERSION);
            (n.to_string(), spec)
        })
        .collect()
}

/// `vkEnumerate*ExtensionProperties`' answer to the guest.
fn write_extensions(mem: &dyn Memory, list: &[(String, u32)], count: u64, props: u64) -> Result<u64, CallError> {
    if props == 0 {
        mem.write_u32(count, list.len() as u32)?;
        return Ok(vk_result(result::SUCCESS));
    }
    let room = mem.read_u32(count)? as usize;
    let n = room.min(list.len());
    for (i, (name, spec)) in list.iter().take(n).enumerate() {
        let mut p = [0u8; EXTENSION_PROPERTIES];
        p[..name.len()].copy_from_slice(name.as_bytes());
        set_field_u32(&mut p, offset_of!(ExtensionProperties, spec_version), *spec);
        mem.write(props + (i * EXTENSION_PROPERTIES) as u64, &p)?;
    }
    mem.write_u32(count, n as u32)?;
    Ok(vk_result(if n < list.len() { result::INCOMPLETE } else { result::SUCCESS }))
}

/// A `pNext` chain without the structures that carry callbacks: the
/// chain's head as is when it has none; else its nodes up to the last
/// such structure copied to scratch memory without them, the rest still
/// the guest's. A structure of unknown size before a removed one is
/// `VK_ERROR_INITIALIZATION_FAILED`.
fn copy_chain(mem: &dyn Memory, scratch: &mut dyn Scratch, head: u64) -> Result<Result<u64, i32>, Fault> {
    let mut nodes = Vec::new();
    let mut p = head;
    while p != 0 {
        if nodes.len() == MAX_CHAIN {
            return Ok(Err(result::ERROR_INITIALIZATION_FAILED));
        }
        let st = mem.read_u32(p)?;
        nodes.push((p, st));
        p = mem.read_u64(p + offset_of!(BaseStructure, p_next) as u64)?;
    }
    let Some(last) = nodes.iter().rposition(|&(_, st)| stype::WITH_CALLBACKS.contains(&st)) else {
        return Ok(Ok(head));
    };
    let tail = nodes.get(last + 1).map_or(0, |&(addr, _)| addr);
    let mut copies = Vec::new();
    for &(addr, st) in &nodes[..last] {
        if stype::WITH_CALLBACKS.contains(&st) {
            continue;
        }
        let Some(s) = vk::structure(st) else { return Ok(Err(result::ERROR_INITIALIZATION_FAILED)) };
        let mut bytes = vec![0u8; s.size as usize];
        mem.read(addr, &mut bytes)?;
        copies.push(bytes);
    }
    // Link from the end: each copy points at the next one, the last at the
    // guest's tail.
    let mut next = tail;
    for bytes in copies.iter_mut().rev() {
        set_field_u64(bytes, offset_of!(BaseStructure, p_next), next);
        next = scratch.put(bytes);
    }
    Ok(Ok(next))
}

mod debug_utils;
mod fifo;
mod physical_devices;
mod present_modes;
mod win32_handles;

#[cfg(test)]
mod tests;
