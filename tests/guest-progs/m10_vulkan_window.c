// level: crt
// link: user32 gdi32
//
// M10, D754 slice 3: a Vulkan swapchain on a Win32 window, as a game makes
// one. The program loads vulkan-1.dll at run time, creates a window, a
// VK_KHR_win32_surface surface on it and a swapchain, clears and presents
// frames, resizes the window and destroys it while the surface holds it.
//
//   check W-instance  VK_KHR_win32_surface is offered beside VK_KHR_surface
//                     and an instance enables both; its two commands are the
//                     DLL's exports
//   check W-acquire   vkCreateWin32SurfaceKHR refuses a child window and no
//                     window (VK_ERROR_INITIALIZATION_FAILED, D754
//                     "Acquire") and accepts the top-level window; a second
//                     surface on it shares the acquisition, and destroying
//                     it leaves the first working
//   check W-support   a queue family that can present: the Win32 query and
//                     vkGetPhysicalDeviceSurfaceSupportKHR agree
//   check W-caps      currentExtent, minImageExtent and maxImageExtent are
//                     the window's client size (the specification, "Win32
//                     Platform"); FIFO and IMMEDIATE are among the present
//                     modes, whatever the compositor has (D1086)
//   check W-swapchain an imageExtent of (0, 0) is VK_ERROR_OUT_OF_DATE_KHR;
//                     one that is not the window's makes a swapchain that is
//                     out of date at its first acquire (D1096, inferred), and
//                     hands the window over to one of the window's size
//   check W-present   five frames cleared to a colour and presented
//                     (VK_SUCCESS or VK_SUBOPTIMAL_KHR)
//   check W-resize    SetWindowPos to a new client size: once the window
//                     has it, the swapchain is VK_ERROR_OUT_OF_DATE_KHR and
//                     the extents are the new size; a new swapchain (with
//                     oldSwapchain, and IMMEDIATE) presents again, and its
//                     create info is as the program wrote it
//   check W-destroy   DestroyWindow while the surface holds the window: the
//                     HWND is gone at once and every surface call is
//                     VK_ERROR_SURFACE_LOST_KHR (D754 "Destroy"); the
//                     swapchain and the surface are destroyed without harm
//   check W-teardown  everything destroyed; a second window can be acquired
//                     and released again
//
// The rules are D754's, from the Vulkan specification ("doc") or inferred
// from what Windows' drivers do. Values that depend on the host's driver
// and compositor are printed as "observe" lines. Self-checking (D49):
// "FAIL <what>" for each difference and the failure count as the exit
// code. It needs a Wayland display and a Vulkan driver that presents there.
//
// No Vulkan header: the types below are written from the specification
// (registry 1.3.275), for both widths.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef int32_t VkResult;
typedef uint64_t VkHandle;
// A dispatchable handle (instance, physical device, device, queue, command
// buffer) is a pointer, 4 bytes in the 32-bit build (D1165).
typedef uintptr_t VkDispatchable;
// The 32-bit DLL's commands are __stdcall; x86-64 has one convention.
#define VKAPI __stdcall
typedef void (VKAPI *PFN_vkVoidFunction)(void);

#define VK_SUCCESS 0
#define VK_SUBOPTIMAL_KHR 1000001003
#define VK_ERROR_INITIALIZATION_FAILED (-3)
#define VK_ERROR_SURFACE_LOST_KHR (-1000000000)
#define VK_ERROR_OUT_OF_DATE_KHR (-1000001004)
#define PRESENT_MODE_IMMEDIATE 0
#define VK_MAKE_API_VERSION(variant, major, minor, patch)                                                            \
    ((((uint32_t)(variant)) << 29) | (((uint32_t)(major)) << 22) | (((uint32_t)(minor)) << 12) | ((uint32_t)(patch)))

enum {
    ST_APPLICATION_INFO = 0,
    ST_INSTANCE_CREATE_INFO = 1,
    ST_DEVICE_QUEUE_CREATE_INFO = 2,
    ST_DEVICE_CREATE_INFO = 3,
    ST_SUBMIT_INFO = 4,
    ST_FENCE_CREATE_INFO = 8,
    ST_SEMAPHORE_CREATE_INFO = 9,
    ST_COMMAND_POOL_CREATE_INFO = 39,
    ST_COMMAND_BUFFER_ALLOCATE_INFO = 40,
    ST_COMMAND_BUFFER_BEGIN_INFO = 42,
    ST_IMAGE_MEMORY_BARRIER = 45,
    ST_SWAPCHAIN_CREATE_INFO_KHR = 1000001000,
    ST_PRESENT_INFO_KHR = 1000001001,
    ST_WIN32_SURFACE_CREATE_INFO_KHR = 1000009000,
};

#define LAYOUT_UNDEFINED 0
#define LAYOUT_TRANSFER_DST 7
#define LAYOUT_PRESENT_SRC 1000001002
#define STAGE_TOP_OF_PIPE 0x1
#define STAGE_TRANSFER 0x1000
#define STAGE_BOTTOM_OF_PIPE 0x2000
#define ACCESS_TRANSFER_WRITE 0x1000
#define QUEUE_GRAPHICS 0x1
#define ASPECT_COLOR 0x1
#define USAGE_TRANSFER_DST 0x2
#define COMPOSITE_ALPHA_OPAQUE 0x1
#define PRESENT_MODE_FIFO 2
#define QUEUE_FAMILY_IGNORED (~0u)

typedef struct {
    char extensionName[256];
    uint32_t specVersion;
} VkExtensionProperties;

typedef struct {
    uint32_t sType;
    const void *pNext;
    const char *pApplicationName;
    uint32_t applicationVersion;
    const char *pEngineName;
    uint32_t engineVersion;
    uint32_t apiVersion;
} VkApplicationInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    const VkApplicationInfo *pApplicationInfo;
    uint32_t enabledLayerCount;
    const char *const *ppEnabledLayerNames;
    uint32_t enabledExtensionCount;
    const char *const *ppEnabledExtensionNames;
} VkInstanceCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    HINSTANCE hinstance;
    HWND hwnd;
} VkWin32SurfaceCreateInfoKHR;

typedef struct {
    uint32_t width, height;
} VkExtent2D;

typedef struct {
    uint32_t minImageCount;
    uint32_t maxImageCount;
    VkExtent2D currentExtent;
    VkExtent2D minImageExtent;
    VkExtent2D maxImageExtent;
    uint32_t maxImageArrayLayers;
    uint32_t supportedTransforms;
    uint32_t currentTransform;
    uint32_t supportedCompositeAlpha;
    uint32_t supportedUsageFlags;
} VkSurfaceCapabilitiesKHR;

typedef struct {
    uint32_t format;
    uint32_t colorSpace;
} VkSurfaceFormatKHR;

typedef struct {
    uint32_t queueFlags;
    uint32_t queueCount;
    uint32_t timestampValidBits;
    uint32_t minImageTransferGranularity[3];
} VkQueueFamilyProperties;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    uint32_t queueFamilyIndex;
    uint32_t queueCount;
    const float *pQueuePriorities;
} VkDeviceQueueCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    uint32_t queueCreateInfoCount;
    const VkDeviceQueueCreateInfo *pQueueCreateInfos;
    uint32_t enabledLayerCount;
    const char *const *ppEnabledLayerNames;
    uint32_t enabledExtensionCount;
    const char *const *ppEnabledExtensionNames;
    const void *pEnabledFeatures;
} VkDeviceCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    VkHandle surface;
    uint32_t minImageCount;
    uint32_t imageFormat;
    uint32_t imageColorSpace;
    VkExtent2D imageExtent;
    uint32_t imageArrayLayers;
    uint32_t imageUsage;
    uint32_t imageSharingMode;
    uint32_t queueFamilyIndexCount;
    const uint32_t *pQueueFamilyIndices;
    uint32_t preTransform;
    uint32_t compositeAlpha;
    uint32_t presentMode;
    uint32_t clipped;
    VkHandle oldSwapchain;
} VkSwapchainCreateInfoKHR;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    uint32_t queueFamilyIndex;
} VkCommandPoolCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    VkHandle commandPool;
    uint32_t level;
    uint32_t commandBufferCount;
} VkCommandBufferAllocateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    const void *pInheritanceInfo;
} VkCommandBufferBeginInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
} VkSimpleCreateInfo;

typedef struct {
    uint32_t aspectMask;
    uint32_t baseMipLevel;
    uint32_t levelCount;
    uint32_t baseArrayLayer;
    uint32_t layerCount;
} VkImageSubresourceRange;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t srcAccessMask;
    uint32_t dstAccessMask;
    uint32_t oldLayout;
    uint32_t newLayout;
    uint32_t srcQueueFamilyIndex;
    uint32_t dstQueueFamilyIndex;
    VkHandle image;
    VkImageSubresourceRange subresourceRange;
} VkImageMemoryBarrier;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t waitSemaphoreCount;
    const VkHandle *pWaitSemaphores;
    const uint32_t *pWaitDstStageMask;
    uint32_t commandBufferCount;
    const VkDispatchable *pCommandBuffers;
    uint32_t signalSemaphoreCount;
    const VkHandle *pSignalSemaphores;
} VkSubmitInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t waitSemaphoreCount;
    const VkHandle *pWaitSemaphores;
    uint32_t swapchainCount;
    const VkHandle *pSwapchains;
    const uint32_t *pImageIndices;
    VkResult *pResults;
} VkPresentInfoKHR;

typedef PFN_vkVoidFunction (VKAPI *PFN_GetProcAddr)(VkDispatchable, const char *);
typedef VkResult (VKAPI *PFN_EnumerateInstanceExtensionProperties)(const char *, uint32_t *, VkExtensionProperties *);
typedef VkResult (VKAPI *PFN_CreateInstance)(const VkInstanceCreateInfo *, const void *, VkDispatchable *);
typedef void (VKAPI *PFN_DestroyHandle)(VkDispatchable, const void *);
typedef VkResult (VKAPI *PFN_Create)(VkDispatchable, const void *, const void *, VkHandle *);
typedef void (VKAPI *PFN_Destroy)(VkDispatchable, VkHandle, const void *);
typedef VkResult (VKAPI *PFN_EnumeratePhysicalDevices)(VkDispatchable, uint32_t *, VkDispatchable *);
typedef void (VKAPI *PFN_GetQueueFamilies)(VkDispatchable, uint32_t *, VkQueueFamilyProperties *);
typedef uint32_t (VKAPI *PFN_Win32PresentationSupport)(VkDispatchable, uint32_t);
typedef VkResult (VKAPI *PFN_SurfaceSupport)(VkDispatchable, uint32_t, VkHandle, uint32_t *);
typedef VkResult (VKAPI *PFN_SurfaceCapabilities)(VkDispatchable, VkHandle, VkSurfaceCapabilitiesKHR *);
typedef VkResult (VKAPI *PFN_SurfaceList)(VkDispatchable, VkHandle, uint32_t *, void *);
typedef VkResult (VKAPI *PFN_CreateDevice)(VkDispatchable, const VkDeviceCreateInfo *, const void *, VkDispatchable *);
typedef void (VKAPI *PFN_GetDeviceQueue)(VkDispatchable, uint32_t, uint32_t, VkDispatchable *);
typedef VkResult (VKAPI *PFN_GetSwapchainImages)(VkDispatchable, VkHandle, uint32_t *, VkHandle *);
typedef VkResult (VKAPI *PFN_AcquireNextImage)(VkDispatchable, VkHandle, uint64_t, VkHandle, VkHandle, uint32_t *);
typedef VkResult (VKAPI *PFN_QueuePresent)(VkDispatchable, const VkPresentInfoKHR *);
typedef VkResult (VKAPI *PFN_AllocateCommandBuffers)(VkDispatchable, const VkCommandBufferAllocateInfo *,
                                                     VkDispatchable *);
typedef VkResult (VKAPI *PFN_BeginCommandBuffer)(VkDispatchable, const VkCommandBufferBeginInfo *);
typedef VkResult (VKAPI *PFN_HandleOnly)(VkDispatchable);
typedef VkResult (VKAPI *PFN_ResetCommandBuffer)(VkDispatchable, uint32_t);
typedef void (VKAPI *PFN_CmdPipelineBarrier)(VkDispatchable, uint32_t, uint32_t, uint32_t, uint32_t, const void *,
                                             uint32_t, const void *, uint32_t, const VkImageMemoryBarrier *);
typedef void (VKAPI *PFN_CmdClearColorImage)(VkDispatchable, VkHandle, uint32_t, const float *, uint32_t,
                                             const VkImageSubresourceRange *);
typedef VkResult (VKAPI *PFN_QueueSubmit)(VkDispatchable, uint32_t, const VkSubmitInfo *, VkHandle);
typedef VkResult (VKAPI *PFN_WaitForFences)(VkDispatchable, uint32_t, const VkHandle *, uint32_t, uint64_t);
typedef VkResult (VKAPI *PFN_ResetFences)(VkDispatchable, uint32_t, const VkHandle *);

static int fails;

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

static void expect(const char *what, long long got, long long want) {
    if (got != want) {
        printf("FAIL %s: %lld, expected %lld\n", what, got, want);
        fails++;
    }
}

static int has_extension(const VkExtensionProperties *list, uint32_t n, const char *name) {
    for (uint32_t i = 0; i < n; i++) {
        if (strcmp(list[i].extensionName, name) == 0) {
            return 1;
        }
    }
    return 0;
}

#define LOAD(type, var, owner, gpa, name)                                                                              \
    type var = (type)gpa(owner, name);                                                                                 \
    check("load " name, var != NULL)

/// Dispatches the thread's messages for about `ms` milliseconds.
static void pump(DWORD ms) {
    DWORD start = GetTickCount();
    do {
        MSG msg;
        while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
        }
        Sleep(10);
    } while (GetTickCount() - start < ms);
}

static LRESULT CALLBACK window_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    return DefWindowProcA(hwnd, msg, wp, lp);
}

static HWND make_window(int width, int height) {
    RECT r = {0, 0, width, height};
    AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE);
    HWND hwnd = CreateWindowExA(0, "m10_vulkan_window", "m10_vulkan_window", WS_OVERLAPPEDWINDOW, CW_USEDEFAULT,
                                CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, NULL, NULL,
                                GetModuleHandleA(NULL), NULL);
    if (hwnd) {
        ShowWindow(hwnd, SW_SHOW);
        pump(300);
    }
    return hwnd;
}

static VkExtent2D client_size(HWND hwnd) {
    RECT r = {0};
    GetClientRect(hwnd, &r);
    VkExtent2D e = {(uint32_t)(r.right - r.left), (uint32_t)(r.bottom - r.top)};
    return e;
}

// The device's functions, once loaded.
static PFN_AcquireNextImage acquire_next_image;
static PFN_QueuePresent queue_present;
static PFN_ResetCommandBuffer reset_command_buffer;
static PFN_BeginCommandBuffer begin_command_buffer;
static PFN_HandleOnly end_command_buffer;
static PFN_CmdPipelineBarrier cmd_pipeline_barrier;
static PFN_CmdClearColorImage cmd_clear_color_image;
static PFN_QueueSubmit queue_submit;
static PFN_WaitForFences wait_for_fences;
static PFN_ResetFences reset_fences;
static PFN_HandleOnly queue_wait_idle;

/// One frame: acquire, clear the image to `rgba`, present. The first
/// result that is not a success, or VK_SUCCESS.
static VkResult frame(VkDispatchable device, VkDispatchable queue, VkHandle swapchain, const VkHandle *images,
                      VkDispatchable cb, VkHandle fence, VkHandle done, const float *rgba, VkResult *present_result) {
    uint32_t index = 0;
    VkResult r = acquire_next_image(device, swapchain, 2000000000ull, 0, fence, &index);
    if (r != VK_SUCCESS && r != VK_SUBOPTIMAL_KHR) {
        return r;
    }
    wait_for_fences(device, 1, &fence, 1, 2000000000ull);
    reset_fences(device, 1, &fence);
    reset_command_buffer(cb, 0);
    VkCommandBufferBeginInfo begin = {ST_COMMAND_BUFFER_BEGIN_INFO, NULL, 1, NULL};
    begin_command_buffer(cb, &begin);
    VkImageSubresourceRange range = {ASPECT_COLOR, 0, 1, 0, 1};
    VkImageMemoryBarrier to_dst = {ST_IMAGE_MEMORY_BARRIER, NULL, 0, ACCESS_TRANSFER_WRITE, LAYOUT_UNDEFINED,
                                   LAYOUT_TRANSFER_DST, QUEUE_FAMILY_IGNORED, QUEUE_FAMILY_IGNORED, images[index],
                                   range};
    cmd_pipeline_barrier(cb, STAGE_TOP_OF_PIPE, STAGE_TRANSFER, 0, 0, NULL, 0, NULL, 1, &to_dst);
    cmd_clear_color_image(cb, images[index], LAYOUT_TRANSFER_DST, rgba, 1, &range);
    VkImageMemoryBarrier to_present = {ST_IMAGE_MEMORY_BARRIER, NULL, ACCESS_TRANSFER_WRITE, 0, LAYOUT_TRANSFER_DST,
                                       LAYOUT_PRESENT_SRC, QUEUE_FAMILY_IGNORED, QUEUE_FAMILY_IGNORED, images[index],
                                       range};
    cmd_pipeline_barrier(cb, STAGE_TRANSFER, STAGE_BOTTOM_OF_PIPE, 0, 0, NULL, 0, NULL, 1, &to_present);
    end_command_buffer(cb);
    VkSubmitInfo submit = {ST_SUBMIT_INFO, NULL, 0, NULL, NULL, 1, &cb, 1, &done};
    r = queue_submit(queue, 1, &submit, fence);
    if (r != VK_SUCCESS) {
        return r;
    }
    wait_for_fences(device, 1, &fence, 1, 2000000000ull);
    reset_fences(device, 1, &fence);
    *present_result = 12345;
    VkPresentInfoKHR present = {ST_PRESENT_INFO_KHR, NULL, 1, &done, 1, &swapchain, &index, present_result};
    r = queue_present(queue, &present);
    queue_wait_idle(queue);
    return r;
}

int main(void) {
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = window_proc;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "m10_vulkan_window";
    wc.hbrBackground = (HBRUSH)GetStockObject(GRAY_BRUSH);
    check("register the window class", RegisterClassA(&wc) != 0);

    HMODULE dll = LoadLibraryA("vulkan-1.dll");
    check("W-instance vulkan-1.dll loads", dll != NULL);
    if (!dll) {
        return fails;
    }
    PFN_GetProcAddr gipa = (PFN_GetProcAddr)GetProcAddress(dll, "vkGetInstanceProcAddr");
    check("W-instance vkGetInstanceProcAddr", gipa != NULL);
    if (!gipa) {
        return fails;
    }

    // W-instance
    PFN_EnumerateInstanceExtensionProperties enumerate_instance_extensions =
        (PFN_EnumerateInstanceExtensionProperties)gipa(0, "vkEnumerateInstanceExtensionProperties");
    PFN_CreateInstance create_instance = (PFN_CreateInstance)gipa(0, "vkCreateInstance");
    static VkExtensionProperties ext[512];
    uint32_t n = 512;
    expect("W-instance instance extensions", enumerate_instance_extensions(NULL, &n, ext), VK_SUCCESS);
    int win32 = has_extension(ext, n, "VK_KHR_win32_surface");
    check("W-instance VK_KHR_win32_surface offered", win32);
    check("W-instance VK_KHR_surface offered", has_extension(ext, n, "VK_KHR_surface"));
    if (!win32) {
        printf("observe no Wayland surface support on the host\n");
        return fails;
    }
    const char *instance_extensions[] = {"VK_KHR_surface", "VK_KHR_win32_surface"};
    VkApplicationInfo app = {ST_APPLICATION_INFO, NULL, "m10_vulkan_window", 1, "minwine", 1,
                             VK_MAKE_API_VERSION(0, 1, 1, 0)};
    VkInstanceCreateInfo instance_info = {ST_INSTANCE_CREATE_INFO, NULL, 0, &app, 0, NULL, 2, instance_extensions};
    VkDispatchable instance = 0;
    VkResult r = create_instance(&instance_info, NULL, &instance);
    expect("W-instance vkCreateInstance", r, VK_SUCCESS);
    if (r != VK_SUCCESS) {
        return fails;
    }
    PFN_vkVoidFunction raw = gipa(instance, "vkCreateWin32SurfaceKHR");
    check("W-instance vkCreateWin32SurfaceKHR is the export",
          raw != NULL && (FARPROC)raw == GetProcAddress(dll, "vkCreateWin32SurfaceKHR"));
    PFN_Create create_win32_surface = (PFN_Create)raw;
    raw = gipa(instance, "vkGetPhysicalDeviceWin32PresentationSupportKHR");
    check("W-instance vkGetPhysicalDeviceWin32PresentationSupportKHR is the export",
          raw != NULL && (FARPROC)raw == GetProcAddress(dll, "vkGetPhysicalDeviceWin32PresentationSupportKHR"));
    PFN_Win32PresentationSupport win32_presentation_support = (PFN_Win32PresentationSupport)raw;
    LOAD(PFN_DestroyHandle, destroy_instance, instance, gipa, "vkDestroyInstance");
    LOAD(PFN_Destroy, destroy_surface, instance, gipa, "vkDestroySurfaceKHR");
    LOAD(PFN_EnumeratePhysicalDevices, enumerate_physical_devices, instance, gipa, "vkEnumeratePhysicalDevices");
    LOAD(PFN_GetQueueFamilies, get_queue_families, instance, gipa, "vkGetPhysicalDeviceQueueFamilyProperties");
    LOAD(PFN_SurfaceSupport, surface_support, instance, gipa, "vkGetPhysicalDeviceSurfaceSupportKHR");
    LOAD(PFN_SurfaceCapabilities, surface_capabilities, instance, gipa, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    LOAD(PFN_SurfaceList, surface_formats, instance, gipa, "vkGetPhysicalDeviceSurfaceFormatsKHR");
    LOAD(PFN_SurfaceList, surface_present_modes, instance, gipa, "vkGetPhysicalDeviceSurfacePresentModesKHR");
    LOAD(PFN_CreateDevice, create_device, instance, gipa, "vkCreateDevice");
    LOAD(PFN_GetProcAddr, gdpa, instance, gipa, "vkGetDeviceProcAddr");
    if (fails) {
        return fails;
    }

    // W-acquire
    HWND hwnd = make_window(640, 480);
    check("W-acquire CreateWindowExA", hwnd != NULL);
    HWND child = CreateWindowExA(0, "m10_vulkan_window", "child", WS_CHILD | WS_VISIBLE, 0, 0, 100, 100, hwnd, NULL,
                                 GetModuleHandleA(NULL), NULL);
    check("W-acquire a child window", child != NULL);
    VkWin32SurfaceCreateInfoKHR surface_info = {ST_WIN32_SURFACE_CREATE_INFO_KHR, NULL, 0, GetModuleHandleA(NULL),
                                                child};
    VkHandle surface = 0;
    expect("W-acquire a child window is refused", create_win32_surface(instance, &surface_info, NULL, &surface),
           VK_ERROR_INITIALIZATION_FAILED);
    surface_info.hwnd = NULL;
    expect("W-acquire no window is refused", create_win32_surface(instance, &surface_info, NULL, &surface),
           VK_ERROR_INITIALIZATION_FAILED);
    surface_info.hwnd = hwnd;
    r = create_win32_surface(instance, &surface_info, NULL, &surface);
    expect("W-acquire vkCreateWin32SurfaceKHR", r, VK_SUCCESS);
    if (r != VK_SUCCESS || surface == 0) {
        destroy_instance(instance, NULL);
        return fails;
    }
    VkHandle second_surface = 0;
    expect("W-acquire a second surface on the window",
           create_win32_surface(instance, &surface_info, NULL, &second_surface), VK_SUCCESS);
    destroy_surface(instance, second_surface, NULL);

    // W-support
    VkDispatchable physical = 0;
    uint32_t count = 1;
    r = enumerate_physical_devices(instance, &count, &physical);
    check("W-support a physical device", (r == VK_SUCCESS || r == 5) && physical != 0);
    VkQueueFamilyProperties families[16];
    uint32_t family_count = 16;
    get_queue_families(physical, &family_count, families);
    uint32_t family = QUEUE_FAMILY_IGNORED;
    for (uint32_t i = 0; i < family_count; i++) {
        uint32_t supported = 0;
        expect("W-support vkGetPhysicalDeviceSurfaceSupportKHR", surface_support(physical, i, surface, &supported),
               VK_SUCCESS);
        uint32_t win32_supported = win32_presentation_support(physical, i);
        printf("observe queue family %u flags 0x%x surface %u win32 %u\n", i, families[i].queueFlags, supported,
               win32_supported);
        check("W-support the Win32 query agrees with the surface's", !supported == !win32_supported);
        if (supported && (families[i].queueFlags & QUEUE_GRAPHICS) && family == QUEUE_FAMILY_IGNORED) {
            family = i;
        }
    }
    check("W-support a graphics queue family that presents", family != QUEUE_FAMILY_IGNORED);
    if (family == QUEUE_FAMILY_IGNORED) {
        destroy_surface(instance, surface, NULL);
        destroy_instance(instance, NULL);
        return fails;
    }

    // W-caps
    VkSurfaceCapabilitiesKHR caps;
    expect("W-caps vkGetPhysicalDeviceSurfaceCapabilitiesKHR", surface_capabilities(physical, surface, &caps),
           VK_SUCCESS);
    VkExtent2D client = client_size(hwnd);
    printf("observe client %ux%u images %u..%u usage 0x%x alpha 0x%x\n", client.width, client.height,
           caps.minImageCount, caps.maxImageCount, caps.supportedUsageFlags, caps.supportedCompositeAlpha);
    check("W-caps currentExtent is the client size",
          caps.currentExtent.width == client.width && caps.currentExtent.height == client.height);
    check("W-caps minImageExtent is the client size",
          caps.minImageExtent.width == client.width && caps.minImageExtent.height == client.height);
    check("W-caps maxImageExtent is the client size",
          caps.maxImageExtent.width == client.width && caps.maxImageExtent.height == client.height);
    check("W-caps transfer destination usage", (caps.supportedUsageFlags & USAGE_TRANSFER_DST) != 0);
    check("W-caps opaque composite alpha", (caps.supportedCompositeAlpha & COMPOSITE_ALPHA_OPAQUE) != 0);
    VkSurfaceFormatKHR formats[64];
    uint32_t format_count = 64;
    expect("W-caps formats", surface_formats(physical, surface, &format_count, formats), VK_SUCCESS);
    check("W-caps a format", format_count > 0);
    uint32_t modes[16];
    uint32_t mode_count = 16;
    expect("W-caps present modes", surface_present_modes(physical, surface, &mode_count, modes), VK_SUCCESS);
    int fifo = 0;
    int immediate = 0;
    for (uint32_t i = 0; i < mode_count; i++) {
        printf("observe present mode %u\n", modes[i]);
        fifo |= modes[i] == PRESENT_MODE_FIFO;
        immediate += modes[i] == PRESENT_MODE_IMMEDIATE;
    }
    check("W-caps IMMEDIATE, once", immediate == 1);
    check("W-caps FIFO (always supported)", fifo);
    if (format_count == 0) {
        format_count = 1;
        formats[0].format = 44; // VK_FORMAT_B8G8R8A8_UNORM
        formats[0].colorSpace = 0;
    }
    printf("observe format %u colour space %u\n", formats[0].format, formats[0].colorSpace);

    // The device.
    const float priority = 1.0f;
    VkDeviceQueueCreateInfo queue_info = {ST_DEVICE_QUEUE_CREATE_INFO, NULL, 0, family, 1, &priority};
    const char *device_extensions[] = {"VK_KHR_swapchain"};
    VkDeviceCreateInfo device_info = {ST_DEVICE_CREATE_INFO, NULL, 0, 1, &queue_info, 0, NULL, 1, device_extensions,
                                      NULL};
    VkDispatchable device = 0;
    r = create_device(physical, &device_info, NULL, &device);
    expect("W-swapchain vkCreateDevice with VK_KHR_swapchain", r, VK_SUCCESS);
    if (r != VK_SUCCESS) {
        destroy_surface(instance, surface, NULL);
        destroy_instance(instance, NULL);
        return fails;
    }
    LOAD(PFN_DestroyHandle, destroy_device, device, gdpa, "vkDestroyDevice");
    LOAD(PFN_GetDeviceQueue, get_device_queue, device, gdpa, "vkGetDeviceQueue");
    LOAD(PFN_Create, create_swapchain, device, gdpa, "vkCreateSwapchainKHR");
    LOAD(PFN_Destroy, destroy_swapchain, device, gdpa, "vkDestroySwapchainKHR");
    LOAD(PFN_GetSwapchainImages, get_swapchain_images, device, gdpa, "vkGetSwapchainImagesKHR");
    LOAD(PFN_Create, create_command_pool, device, gdpa, "vkCreateCommandPool");
    LOAD(PFN_Destroy, destroy_command_pool, device, gdpa, "vkDestroyCommandPool");
    LOAD(PFN_AllocateCommandBuffers, allocate_command_buffers, device, gdpa, "vkAllocateCommandBuffers");
    LOAD(PFN_Create, create_fence, device, gdpa, "vkCreateFence");
    LOAD(PFN_Destroy, destroy_fence, device, gdpa, "vkDestroyFence");
    LOAD(PFN_Create, create_semaphore, device, gdpa, "vkCreateSemaphore");
    LOAD(PFN_Destroy, destroy_semaphore, device, gdpa, "vkDestroySemaphore");
    LOAD(PFN_HandleOnly, device_wait_idle, device, gdpa, "vkDeviceWaitIdle");
    acquire_next_image = (PFN_AcquireNextImage)gdpa(device, "vkAcquireNextImageKHR");
    queue_present = (PFN_QueuePresent)gdpa(device, "vkQueuePresentKHR");
    reset_command_buffer = (PFN_ResetCommandBuffer)gdpa(device, "vkResetCommandBuffer");
    begin_command_buffer = (PFN_BeginCommandBuffer)gdpa(device, "vkBeginCommandBuffer");
    end_command_buffer = (PFN_HandleOnly)gdpa(device, "vkEndCommandBuffer");
    cmd_pipeline_barrier = (PFN_CmdPipelineBarrier)gdpa(device, "vkCmdPipelineBarrier");
    cmd_clear_color_image = (PFN_CmdClearColorImage)gdpa(device, "vkCmdClearColorImage");
    queue_submit = (PFN_QueueSubmit)gdpa(device, "vkQueueSubmit");
    wait_for_fences = (PFN_WaitForFences)gdpa(device, "vkWaitForFences");
    reset_fences = (PFN_ResetFences)gdpa(device, "vkResetFences");
    queue_wait_idle = (PFN_HandleOnly)gdpa(device, "vkQueueWaitIdle");
    check("W-swapchain the frame commands load",
          acquire_next_image && queue_present && reset_command_buffer && begin_command_buffer && end_command_buffer &&
              cmd_pipeline_barrier && cmd_clear_color_image && queue_submit && wait_for_fences && reset_fences &&
              queue_wait_idle);
    if (fails) {
        return fails;
    }
    VkDispatchable queue = 0;
    get_device_queue(device, family, 0, &queue);
    VkCommandPoolCreateInfo pool_info = {ST_COMMAND_POOL_CREATE_INFO, NULL, 0x2, family};
    VkHandle pool = 0;
    expect("W-swapchain vkCreateCommandPool", create_command_pool(device, &pool_info, NULL, &pool), VK_SUCCESS);
    VkCommandBufferAllocateInfo cb_info = {ST_COMMAND_BUFFER_ALLOCATE_INFO, NULL, pool, 0, 1};
    VkDispatchable cb = 0;
    expect("W-swapchain vkAllocateCommandBuffers", allocate_command_buffers(device, &cb_info, &cb), VK_SUCCESS);
    VkSimpleCreateInfo fence_info = {ST_FENCE_CREATE_INFO, NULL, 0};
    VkHandle fence = 0;
    expect("W-swapchain vkCreateFence", create_fence(device, &fence_info, NULL, &fence), VK_SUCCESS);
    VkSimpleCreateInfo semaphore_info = {ST_SEMAPHORE_CREATE_INFO, NULL, 0};
    VkHandle done = 0;
    expect("W-swapchain vkCreateSemaphore", create_semaphore(device, &semaphore_info, NULL, &done), VK_SUCCESS);

    // W-swapchain
    uint32_t image_count = caps.minImageCount + 1;
    if (caps.maxImageCount != 0 && image_count > caps.maxImageCount) {
        image_count = caps.maxImageCount;
    }
    VkSwapchainCreateInfoKHR sc_info = {ST_SWAPCHAIN_CREATE_INFO_KHR,
                                        NULL,
                                        0,
                                        surface,
                                        image_count,
                                        formats[0].format,
                                        formats[0].colorSpace,
                                        {0, 0},
                                        1,
                                        USAGE_TRANSFER_DST,
                                        0,
                                        0,
                                        NULL,
                                        caps.currentTransform,
                                        COMPOSITE_ALPHA_OPAQUE,
                                        PRESENT_MODE_FIFO,
                                        1,
                                        0};
    VkHandle swapchain = 0;
    expect("W-swapchain an extent of (0, 0)", create_swapchain(device, &sc_info, NULL, &swapchain),
           VK_ERROR_OUT_OF_DATE_KHR);
    sc_info.imageExtent.width = client.width + 16;
    sc_info.imageExtent.height = client.height;
    VkHandle stale = 0;
    r = create_swapchain(device, &sc_info, NULL, &stale);
    expect("W-swapchain an extent that is not the window's", r, VK_SUCCESS);
    if (r == VK_SUCCESS) {
        uint32_t index = 0;
        expect("W-swapchain its first acquire is out of date",
               acquire_next_image(device, stale, 0, 0, fence, &index), VK_ERROR_OUT_OF_DATE_KHR);
    }
    sc_info.imageExtent = client;
    sc_info.oldSwapchain = stale;
    r = create_swapchain(device, &sc_info, NULL, &swapchain);
    expect("W-swapchain vkCreateSwapchainKHR", r, VK_SUCCESS);
    destroy_swapchain(device, stale, NULL);
    VkHandle images[16];
    uint32_t got_images = 16;
    if (r == VK_SUCCESS) {
        expect("W-swapchain images", get_swapchain_images(device, swapchain, &got_images, images), VK_SUCCESS);
        printf("observe %u swapchain images\n", got_images);
    }

    // W-present
    const float colours[5][4] = {
        {1, 0, 0, 1}, {0, 1, 0, 1}, {0, 0, 1, 1}, {1, 1, 0, 1}, {0, 1, 1, 1},
    };
    for (int i = 0; r == VK_SUCCESS && i < 5; i++) {
        VkResult per = 0;
        VkResult f = frame(device, queue, swapchain, images, cb, fence, done, colours[i], &per);
        check("W-present a frame", f == VK_SUCCESS || f == VK_SUBOPTIMAL_KHR);
        check("W-present its pResults", per == VK_SUCCESS || per == VK_SUBOPTIMAL_KHR);
        pump(50);
    }

    // W-resize
    RECT wr = {0, 0, 800, 560};
    AdjustWindowRect(&wr, WS_OVERLAPPEDWINDOW, FALSE);
    SetWindowPos(hwnd, NULL, 0, 0, wr.right - wr.left, wr.bottom - wr.top, SWP_NOMOVE | SWP_NOZORDER);
    VkExtent2D resized = client;
    for (int i = 0; i < 100; i++) {
        pump(20);
        resized = client_size(hwnd);
        surface_capabilities(physical, surface, &caps);
        if (caps.currentExtent.width == resized.width && caps.currentExtent.height == resized.height &&
            (resized.width != client.width || resized.height != client.height)) {
            break;
        }
    }
    printf("observe resized client %ux%u extent %ux%u\n", resized.width, resized.height, caps.currentExtent.width,
           caps.currentExtent.height);
    if (resized.width == client.width && resized.height == client.height) {
        printf("observe the compositor kept the size: no resize checks\n");
    } else if (r == VK_SUCCESS) {
        check("W-resize the extents are the new size",
              caps.currentExtent.width == resized.width && caps.currentExtent.height == resized.height);
        uint32_t index = 0;
        expect("W-resize vkAcquireNextImageKHR is out of date",
               acquire_next_image(device, swapchain, 0, 0, fence, &index), VK_ERROR_OUT_OF_DATE_KHR);
        sc_info.imageExtent = caps.currentExtent;
        sc_info.oldSwapchain = swapchain;
        sc_info.presentMode = PRESENT_MODE_IMMEDIATE;
        VkHandle next = 0;
        r = create_swapchain(device, &sc_info, NULL, &next);
        expect("W-resize a new swapchain with IMMEDIATE", r, VK_SUCCESS);
        check("W-resize its create info is unchanged", sc_info.presentMode == PRESENT_MODE_IMMEDIATE);
        destroy_swapchain(device, swapchain, NULL);
        swapchain = next;
        if (r == VK_SUCCESS) {
            got_images = 16;
            get_swapchain_images(device, swapchain, &got_images, images);
            VkResult per = 0;
            VkResult f = frame(device, queue, swapchain, images, cb, fence, done, colours[0], &per);
            check("W-resize a frame at the new size", f == VK_SUCCESS || f == VK_SUBOPTIMAL_KHR);
        }
    }

    // W-destroy
    device_wait_idle(device);
    check("W-destroy DestroyWindow", DestroyWindow(hwnd));
    check("W-destroy the HWND is gone at once", !IsWindow(hwnd));
    expect("W-destroy capabilities", surface_capabilities(physical, surface, &caps), VK_ERROR_SURFACE_LOST_KHR);
    format_count = 64;
    expect("W-destroy formats", surface_formats(physical, surface, &format_count, formats),
           VK_ERROR_SURFACE_LOST_KHR);
    uint32_t supported = 0;
    expect("W-destroy support", surface_support(physical, family, surface, &supported), VK_ERROR_SURFACE_LOST_KHR);
    if (r == VK_SUCCESS) {
        uint32_t index = 0;
        expect("W-destroy vkAcquireNextImageKHR", acquire_next_image(device, swapchain, 0, 0, fence, &index),
               VK_ERROR_SURFACE_LOST_KHR);
        VkHandle lost = 0;
        sc_info.oldSwapchain = swapchain;
        expect("W-destroy vkCreateSwapchainKHR", create_swapchain(device, &sc_info, NULL, &lost),
               VK_ERROR_SURFACE_LOST_KHR);
        destroy_swapchain(device, swapchain, NULL);
    }
    destroy_surface(instance, surface, NULL);
    pump(100);

    // W-teardown: a second window, acquired and released.
    HWND again = make_window(320, 240);
    check("W-teardown a second window", again != NULL);
    surface_info.hwnd = again;
    VkHandle surface2 = 0;
    expect("W-teardown its surface", create_win32_surface(instance, &surface_info, NULL, &surface2), VK_SUCCESS);
    expect("W-teardown its capabilities", surface_capabilities(physical, surface2, &caps), VK_SUCCESS);
    VkExtent2D small = client_size(again);
    check("W-teardown its extent", caps.currentExtent.width == small.width && caps.currentExtent.height == small.height);
    destroy_surface(instance, surface2, NULL);
    pump(100);
    check("W-teardown the window is still there after its surface", IsWindow(again));
    DestroyWindow(again);
    destroy_semaphore(device, done, NULL);
    destroy_fence(device, fence, NULL);
    destroy_command_pool(device, pool, NULL);
    destroy_device(device, NULL);
    destroy_instance(instance, NULL);
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
