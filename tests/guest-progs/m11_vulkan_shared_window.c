// level: crt
// link: user32 gdi32
//
// M11, D949: several Vulkan surfaces and swapchains on one Win32 window at
// once, as a game over vkd3d-proton makes them (each D3D12 device has its
// own VkInstance; a swapchain of one may still live while the next is
// made, and a swapchain is rebuilt with oldSwapchain on a present thread).
// The program loads vulkan-1.dll at run time and makes one window.
//
//   check S-two       two instances, a surface on each on the one window and
//                     a device on each; a swapchain on the first presents;
//                     a swapchain on the second while the first's lives is
//                     VK_ERROR_NATIVE_WINDOW_IN_USE_KHR, and the first still
//                     presents
//   check S-handover  the first swapchain destroyed, the second instance's
//                     is made and presents; the first's is now in use
//   check S-recreate  the second swapchain rebuilt with oldSwapchain: the
//                     new one presents
//   check S-same      another surface on the window from the second
//                     instance: a swapchain on it is in use too
//   check S-release   the second instance gone, the first makes a swapchain
//                     again and presents; everything destroyed, the window
//                     is still there
//
// The rule is the Vulkan specification's (vkCreateSwapchainKHR: a native
// window already associated with a swapchain gives
// VK_ERROR_NATIVE_WINDOW_IN_USE_KHR), D949; Windows' drivers were not
// observed. Under minwine a second swapchain would reach the same
// wl_surface, which a Wayland compositor refuses (D949).
// Values that depend on the host's driver and compositor are "observe"
// lines. Self-checking (D49): "FAIL <what>" for each difference and the
// failure count as the exit code. Needs a Wayland display and a Vulkan
// driver that presents there.
//
// No Vulkan header: the types below are written from the specification
// (registry 1.3.275), x86-64 only; every handle is a uint64_t.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef int32_t VkResult;
typedef uint64_t VkHandle;
typedef void (*PFN_vkVoidFunction)(void);

#define VK_SUCCESS 0
#define VK_SUBOPTIMAL_KHR 1000001003
#define VK_ERROR_INITIALIZATION_FAILED (-3)
#define VK_ERROR_SURFACE_LOST_KHR (-1000000000)
#define VK_ERROR_OUT_OF_DATE_KHR (-1000001004)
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
    const VkHandle *pCommandBuffers;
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

typedef PFN_vkVoidFunction (*PFN_GetProcAddr)(VkHandle, const char *);
typedef VkResult (*PFN_EnumerateInstanceExtensionProperties)(const char *, uint32_t *, VkExtensionProperties *);
typedef VkResult (*PFN_CreateInstance)(const VkInstanceCreateInfo *, const void *, VkHandle *);
typedef void (*PFN_DestroyHandle)(VkHandle, const void *);
typedef VkResult (*PFN_Create)(VkHandle, const void *, const void *, VkHandle *);
typedef void (*PFN_Destroy)(VkHandle, VkHandle, const void *);
typedef VkResult (*PFN_EnumeratePhysicalDevices)(VkHandle, uint32_t *, VkHandle *);
typedef void (*PFN_GetQueueFamilies)(VkHandle, uint32_t *, VkQueueFamilyProperties *);
typedef uint32_t (*PFN_Win32PresentationSupport)(VkHandle, uint32_t);
typedef VkResult (*PFN_SurfaceSupport)(VkHandle, uint32_t, VkHandle, uint32_t *);
typedef VkResult (*PFN_SurfaceCapabilities)(VkHandle, VkHandle, VkSurfaceCapabilitiesKHR *);
typedef VkResult (*PFN_SurfaceList)(VkHandle, VkHandle, uint32_t *, void *);
typedef VkResult (*PFN_CreateDevice)(VkHandle, const VkDeviceCreateInfo *, const void *, VkHandle *);
typedef void (*PFN_GetDeviceQueue)(VkHandle, uint32_t, uint32_t, VkHandle *);
typedef VkResult (*PFN_GetSwapchainImages)(VkHandle, VkHandle, uint32_t *, VkHandle *);
typedef VkResult (*PFN_AcquireNextImage)(VkHandle, VkHandle, uint64_t, VkHandle, VkHandle, uint32_t *);
typedef VkResult (*PFN_QueuePresent)(VkHandle, const VkPresentInfoKHR *);
typedef VkResult (*PFN_AllocateCommandBuffers)(VkHandle, const VkCommandBufferAllocateInfo *, VkHandle *);
typedef VkResult (*PFN_BeginCommandBuffer)(VkHandle, const VkCommandBufferBeginInfo *);
typedef VkResult (*PFN_HandleOnly)(VkHandle);
typedef VkResult (*PFN_ResetCommandBuffer)(VkHandle, uint32_t);
typedef void (*PFN_CmdPipelineBarrier)(VkHandle, uint32_t, uint32_t, uint32_t, uint32_t, const void *, uint32_t,
                                       const void *, uint32_t, const VkImageMemoryBarrier *);
typedef void (*PFN_CmdClearColorImage)(VkHandle, VkHandle, uint32_t, const float *, uint32_t,
                                       const VkImageSubresourceRange *);
typedef VkResult (*PFN_QueueSubmit)(VkHandle, uint32_t, const VkSubmitInfo *, VkHandle);
typedef VkResult (*PFN_WaitForFences)(VkHandle, uint32_t, const VkHandle *, uint32_t, uint64_t);
typedef VkResult (*PFN_ResetFences)(VkHandle, uint32_t, const VkHandle *);

#define VK_ERROR_NATIVE_WINDOW_IN_USE_KHR (-1000000001)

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

static PFN_GetProcAddr gipa;

/// One instance with a surface on the window, a device and its frame
/// objects, and a swapchain.
typedef struct {
    const char *name;
    VkHandle instance, surface, physical, device, queue, pool, cb, fence, done, swapchain;
    uint32_t family, format, colour_space, transform, image_count;
    VkExtent2D extent;
    VkHandle images[16];
    uint32_t got_images;
    PFN_DestroyHandle destroy_instance;
    PFN_Create create_win32_surface;
    PFN_Destroy destroy_surface;
    PFN_SurfaceCapabilities surface_capabilities;
    PFN_DestroyHandle destroy_device;
    PFN_Create create_swapchain;
    PFN_Destroy destroy_swapchain;
    PFN_GetSwapchainImages get_swapchain_images;
    PFN_Destroy destroy_command_pool, destroy_fence, destroy_semaphore;
    PFN_HandleOnly device_wait_idle;
    PFN_AcquireNextImage acquire_next_image;
    PFN_QueuePresent queue_present;
    PFN_ResetCommandBuffer reset_command_buffer;
    PFN_BeginCommandBuffer begin_command_buffer;
    PFN_HandleOnly end_command_buffer;
    PFN_CmdPipelineBarrier cmd_pipeline_barrier;
    PFN_CmdClearColorImage cmd_clear_color_image;
    PFN_QueueSubmit queue_submit;
    PFN_WaitForFences wait_for_fences;
    PFN_ResetFences reset_fences;
    PFN_HandleOnly queue_wait_idle;
} Chain;

static char what[256];

static const char *say(const Chain *c, const char *text) {
    snprintf(what, sizeof what, "%s %s", c->name, text);
    return what;
}

/// The instance, the surface on `hwnd`, the device and the frame objects.
static int open_chain(Chain *c, HWND hwnd) {
    PFN_CreateInstance create_instance = (PFN_CreateInstance)gipa(0, "vkCreateInstance");
    const char *instance_extensions[] = {"VK_KHR_surface", "VK_KHR_win32_surface"};
    VkApplicationInfo app = {ST_APPLICATION_INFO, NULL, "m11_vulkan_shared_window", 1, "minwine", 1,
                             VK_MAKE_API_VERSION(0, 1, 1, 0)};
    VkInstanceCreateInfo instance_info = {ST_INSTANCE_CREATE_INFO, NULL, 0, &app, 0, NULL, 2, instance_extensions};
    VkResult r = create_instance(&instance_info, NULL, &c->instance);
    expect(say(c, "vkCreateInstance"), r, VK_SUCCESS);
    if (r != VK_SUCCESS) {
        return 0;
    }
    VkHandle i = c->instance;
    c->destroy_instance = (PFN_DestroyHandle)gipa(i, "vkDestroyInstance");
    c->create_win32_surface = (PFN_Create)gipa(i, "vkCreateWin32SurfaceKHR");
    c->destroy_surface = (PFN_Destroy)gipa(i, "vkDestroySurfaceKHR");
    c->surface_capabilities = (PFN_SurfaceCapabilities)gipa(i, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    PFN_EnumeratePhysicalDevices enumerate_physical_devices =
        (PFN_EnumeratePhysicalDevices)gipa(i, "vkEnumeratePhysicalDevices");
    PFN_GetQueueFamilies get_queue_families = (PFN_GetQueueFamilies)gipa(i, "vkGetPhysicalDeviceQueueFamilyProperties");
    PFN_SurfaceSupport surface_support = (PFN_SurfaceSupport)gipa(i, "vkGetPhysicalDeviceSurfaceSupportKHR");
    PFN_SurfaceList surface_formats = (PFN_SurfaceList)gipa(i, "vkGetPhysicalDeviceSurfaceFormatsKHR");
    PFN_CreateDevice create_device = (PFN_CreateDevice)gipa(i, "vkCreateDevice");
    PFN_GetProcAddr gdpa = (PFN_GetProcAddr)gipa(i, "vkGetDeviceProcAddr");
    check(say(c, "the instance commands load"),
          c->destroy_instance && c->create_win32_surface && c->destroy_surface && c->surface_capabilities &&
              enumerate_physical_devices && get_queue_families && surface_support && surface_formats &&
              create_device && gdpa);
    if (fails) {
        return 0;
    }
    VkWin32SurfaceCreateInfoKHR surface_info = {ST_WIN32_SURFACE_CREATE_INFO_KHR, NULL, 0, GetModuleHandleA(NULL),
                                                hwnd};
    r = c->create_win32_surface(i, &surface_info, NULL, &c->surface);
    expect(say(c, "vkCreateWin32SurfaceKHR"), r, VK_SUCCESS);
    if (r != VK_SUCCESS) {
        return 0;
    }
    uint32_t count = 1;
    r = enumerate_physical_devices(i, &count, &c->physical);
    check(say(c, "a physical device"), (r == VK_SUCCESS || r == 5) && c->physical != 0);
    VkQueueFamilyProperties families[16];
    uint32_t family_count = 16;
    get_queue_families(c->physical, &family_count, families);
    c->family = QUEUE_FAMILY_IGNORED;
    for (uint32_t f = 0; f < family_count && c->family == QUEUE_FAMILY_IGNORED; f++) {
        uint32_t supported = 0;
        surface_support(c->physical, f, c->surface, &supported);
        if (supported && (families[f].queueFlags & QUEUE_GRAPHICS)) {
            c->family = f;
        }
    }
    check(say(c, "a graphics queue family that presents"), c->family != QUEUE_FAMILY_IGNORED);
    VkSurfaceFormatKHR formats[64];
    uint32_t format_count = 64;
    surface_formats(c->physical, c->surface, &format_count, formats);
    c->format = format_count ? formats[0].format : 44;
    c->colour_space = format_count ? formats[0].colorSpace : 0;
    if (c->family == QUEUE_FAMILY_IGNORED) {
        return 0;
    }
    const float priority = 1.0f;
    VkDeviceQueueCreateInfo queue_info = {ST_DEVICE_QUEUE_CREATE_INFO, NULL, 0, c->family, 1, &priority};
    const char *device_extensions[] = {"VK_KHR_swapchain"};
    VkDeviceCreateInfo device_info = {ST_DEVICE_CREATE_INFO, NULL, 0, 1, &queue_info, 0, NULL, 1, device_extensions,
                                      NULL};
    r = create_device(c->physical, &device_info, NULL, &c->device);
    expect(say(c, "vkCreateDevice"), r, VK_SUCCESS);
    if (r != VK_SUCCESS) {
        return 0;
    }
    VkHandle d = c->device;
    c->destroy_device = (PFN_DestroyHandle)gdpa(d, "vkDestroyDevice");
    PFN_GetDeviceQueue get_device_queue = (PFN_GetDeviceQueue)gdpa(d, "vkGetDeviceQueue");
    c->create_swapchain = (PFN_Create)gdpa(d, "vkCreateSwapchainKHR");
    c->destroy_swapchain = (PFN_Destroy)gdpa(d, "vkDestroySwapchainKHR");
    c->get_swapchain_images = (PFN_GetSwapchainImages)gdpa(d, "vkGetSwapchainImagesKHR");
    PFN_Create create_command_pool = (PFN_Create)gdpa(d, "vkCreateCommandPool");
    c->destroy_command_pool = (PFN_Destroy)gdpa(d, "vkDestroyCommandPool");
    PFN_AllocateCommandBuffers allocate_command_buffers = (PFN_AllocateCommandBuffers)gdpa(d, "vkAllocateCommandBuffers");
    PFN_Create create_fence = (PFN_Create)gdpa(d, "vkCreateFence");
    c->destroy_fence = (PFN_Destroy)gdpa(d, "vkDestroyFence");
    PFN_Create create_semaphore = (PFN_Create)gdpa(d, "vkCreateSemaphore");
    c->destroy_semaphore = (PFN_Destroy)gdpa(d, "vkDestroySemaphore");
    c->device_wait_idle = (PFN_HandleOnly)gdpa(d, "vkDeviceWaitIdle");
    c->acquire_next_image = (PFN_AcquireNextImage)gdpa(d, "vkAcquireNextImageKHR");
    c->queue_present = (PFN_QueuePresent)gdpa(d, "vkQueuePresentKHR");
    c->reset_command_buffer = (PFN_ResetCommandBuffer)gdpa(d, "vkResetCommandBuffer");
    c->begin_command_buffer = (PFN_BeginCommandBuffer)gdpa(d, "vkBeginCommandBuffer");
    c->end_command_buffer = (PFN_HandleOnly)gdpa(d, "vkEndCommandBuffer");
    c->cmd_pipeline_barrier = (PFN_CmdPipelineBarrier)gdpa(d, "vkCmdPipelineBarrier");
    c->cmd_clear_color_image = (PFN_CmdClearColorImage)gdpa(d, "vkCmdClearColorImage");
    c->queue_submit = (PFN_QueueSubmit)gdpa(d, "vkQueueSubmit");
    c->wait_for_fences = (PFN_WaitForFences)gdpa(d, "vkWaitForFences");
    c->reset_fences = (PFN_ResetFences)gdpa(d, "vkResetFences");
    c->queue_wait_idle = (PFN_HandleOnly)gdpa(d, "vkQueueWaitIdle");
    check(say(c, "the device commands load"),
          c->destroy_device && get_device_queue && c->create_swapchain && c->destroy_swapchain &&
              c->get_swapchain_images && create_command_pool && c->destroy_command_pool && allocate_command_buffers &&
              create_fence && c->destroy_fence && create_semaphore && c->destroy_semaphore && c->device_wait_idle &&
              c->acquire_next_image && c->queue_present && c->reset_command_buffer && c->begin_command_buffer &&
              c->end_command_buffer && c->cmd_pipeline_barrier && c->cmd_clear_color_image && c->queue_submit &&
              c->wait_for_fences && c->reset_fences && c->queue_wait_idle);
    if (fails) {
        return 0;
    }
    get_device_queue(d, c->family, 0, &c->queue);
    VkCommandPoolCreateInfo pool_info = {ST_COMMAND_POOL_CREATE_INFO, NULL, 0x2, c->family};
    expect(say(c, "vkCreateCommandPool"), create_command_pool(d, &pool_info, NULL, &c->pool), VK_SUCCESS);
    VkCommandBufferAllocateInfo cb_info = {ST_COMMAND_BUFFER_ALLOCATE_INFO, NULL, c->pool, 0, 1};
    expect(say(c, "vkAllocateCommandBuffers"), allocate_command_buffers(d, &cb_info, &c->cb), VK_SUCCESS);
    VkSimpleCreateInfo fence_info = {ST_FENCE_CREATE_INFO, NULL, 0};
    expect(say(c, "vkCreateFence"), create_fence(d, &fence_info, NULL, &c->fence), VK_SUCCESS);
    VkSimpleCreateInfo semaphore_info = {ST_SEMAPHORE_CREATE_INFO, NULL, 0};
    expect(say(c, "vkCreateSemaphore"), create_semaphore(d, &semaphore_info, NULL, &c->done), VK_SUCCESS);
    return !fails;
}

/// A swapchain on `surface` at the window's size, replacing `old` when not
/// 0. The VkResult.
static VkResult make_swapchain(Chain *c, VkHandle surface, VkHandle old, VkHandle *out) {
    VkSurfaceCapabilitiesKHR caps;
    VkResult r = c->surface_capabilities(c->physical, surface, &caps);
    if (r != VK_SUCCESS) {
        return r;
    }
    uint32_t image_count = caps.minImageCount + 1;
    if (caps.maxImageCount != 0 && image_count > caps.maxImageCount) {
        image_count = caps.maxImageCount;
    }
    VkSwapchainCreateInfoKHR sc_info = {ST_SWAPCHAIN_CREATE_INFO_KHR,
                                        NULL,
                                        0,
                                        surface,
                                        image_count,
                                        c->format,
                                        c->colour_space,
                                        caps.currentExtent,
                                        1,
                                        USAGE_TRANSFER_DST,
                                        0,
                                        0,
                                        NULL,
                                        caps.currentTransform,
                                        COMPOSITE_ALPHA_OPAQUE,
                                        PRESENT_MODE_FIFO,
                                        1,
                                        old};
    return c->create_swapchain(c->device, &sc_info, NULL, out);
}

/// `frames` frames on `swapchain` cleared to `rgba` and presented: 1 when
/// all succeed.
static int present(Chain *c, VkHandle swapchain, const float *rgba, int frames) {
    VkHandle images[16];
    uint32_t got = 16;
    if (c->get_swapchain_images(c->device, swapchain, &got, images) != VK_SUCCESS) {
        return 0;
    }
    for (int i = 0; i < frames; i++) {
        uint32_t index = 0;
        VkResult r = c->acquire_next_image(c->device, swapchain, 2000000000ull, 0, c->fence, &index);
        if (r != VK_SUCCESS && r != VK_SUBOPTIMAL_KHR) {
            printf("observe %s acquire %d\n", c->name, r);
            return 0;
        }
        c->wait_for_fences(c->device, 1, &c->fence, 1, 2000000000ull);
        c->reset_fences(c->device, 1, &c->fence);
        c->reset_command_buffer(c->cb, 0);
        VkCommandBufferBeginInfo begin = {ST_COMMAND_BUFFER_BEGIN_INFO, NULL, 1, NULL};
        c->begin_command_buffer(c->cb, &begin);
        VkImageSubresourceRange range = {ASPECT_COLOR, 0, 1, 0, 1};
        VkImageMemoryBarrier to_dst = {ST_IMAGE_MEMORY_BARRIER, NULL, 0, ACCESS_TRANSFER_WRITE, LAYOUT_UNDEFINED,
                                       LAYOUT_TRANSFER_DST, QUEUE_FAMILY_IGNORED, QUEUE_FAMILY_IGNORED, images[index],
                                       range};
        c->cmd_pipeline_barrier(c->cb, STAGE_TOP_OF_PIPE, STAGE_TRANSFER, 0, 0, NULL, 0, NULL, 1, &to_dst);
        c->cmd_clear_color_image(c->cb, images[index], LAYOUT_TRANSFER_DST, rgba, 1, &range);
        VkImageMemoryBarrier to_present = {ST_IMAGE_MEMORY_BARRIER, NULL, ACCESS_TRANSFER_WRITE, 0,
                                           LAYOUT_TRANSFER_DST, LAYOUT_PRESENT_SRC, QUEUE_FAMILY_IGNORED,
                                           QUEUE_FAMILY_IGNORED, images[index], range};
        c->cmd_pipeline_barrier(c->cb, STAGE_TRANSFER, STAGE_BOTTOM_OF_PIPE, 0, 0, NULL, 0, NULL, 1, &to_present);
        c->end_command_buffer(c->cb);
        VkSubmitInfo submit = {ST_SUBMIT_INFO, NULL, 0, NULL, NULL, 1, &c->cb, 1, &c->done};
        r = c->queue_submit(c->queue, 1, &submit, c->fence);
        if (r != VK_SUCCESS) {
            printf("observe %s submit %d\n", c->name, r);
            return 0;
        }
        c->wait_for_fences(c->device, 1, &c->fence, 1, 2000000000ull);
        c->reset_fences(c->device, 1, &c->fence);
        VkResult per = 12345;
        VkPresentInfoKHR info = {ST_PRESENT_INFO_KHR, NULL, 1, &c->done, 1, &swapchain, &index, &per};
        r = c->queue_present(c->queue, &info);
        c->queue_wait_idle(c->queue);
        if ((r != VK_SUCCESS && r != VK_SUBOPTIMAL_KHR) || (per != VK_SUCCESS && per != VK_SUBOPTIMAL_KHR)) {
            printf("observe %s present %d %d\n", c->name, r, per);
            return 0;
        }
        pump(30);
    }
    return 1;
}

static void close_chain(Chain *c) {
    if (c->device) {
        c->device_wait_idle(c->device);
        if (c->swapchain) {
            c->destroy_swapchain(c->device, c->swapchain, NULL);
        }
        c->destroy_semaphore(c->device, c->done, NULL);
        c->destroy_fence(c->device, c->fence, NULL);
        c->destroy_command_pool(c->device, c->pool, NULL);
        c->destroy_device(c->device, NULL);
    }
    if (c->surface) {
        c->destroy_surface(c->instance, c->surface, NULL);
    }
    if (c->instance) {
        c->destroy_instance(c->instance, NULL);
    }
    memset(c, 0, sizeof *c);
}

int main(void) {
    WNDCLASSA wc = {0};
    wc.lpfnWndProc = window_proc;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.lpszClassName = "m11_vulkan_shared_window";
    wc.hbrBackground = (HBRUSH)GetStockObject(GRAY_BRUSH);
    check("register the window class", RegisterClassA(&wc) != 0);
    HMODULE dll = LoadLibraryA("vulkan-1.dll");
    check("vulkan-1.dll loads", dll != NULL);
    if (!dll) {
        return fails;
    }
    gipa = (PFN_GetProcAddr)GetProcAddress(dll, "vkGetInstanceProcAddr");
    check("vkGetInstanceProcAddr", gipa != NULL);
    if (!gipa) {
        return fails;
    }
    RECT rect = {0, 0, 640, 480};
    AdjustWindowRect(&rect, WS_OVERLAPPEDWINDOW, FALSE);
    HWND hwnd = CreateWindowExA(0, "m11_vulkan_shared_window", "m11_vulkan_shared_window", WS_OVERLAPPEDWINDOW,
                                CW_USEDEFAULT, CW_USEDEFAULT, rect.right - rect.left, rect.bottom - rect.top, NULL,
                                NULL, GetModuleHandleA(NULL), NULL);
    check("CreateWindowExA", hwnd != NULL);
    if (!hwnd) {
        return fails;
    }
    ShowWindow(hwnd, SW_SHOW);
    pump(300);

    static const float red[4] = {1, 0, 0, 1}, green[4] = {0, 1, 0, 1}, blue[4] = {0, 0, 1, 1},
                       yellow[4] = {1, 1, 0, 1};
    static Chain a, b;
    a.name = "first instance";
    b.name = "second instance";

    // S-two
    if (!open_chain(&a, hwnd) || !open_chain(&b, hwnd)) {
        close_chain(&b);
        close_chain(&a);
        DestroyWindow(hwnd);
        printf("FAIL: %d failure(s)\n", fails);
        return fails;
    }
    expect("S-two first vkCreateSwapchainKHR", make_swapchain(&a, a.surface, 0, &a.swapchain), VK_SUCCESS);
    if (a.swapchain) {
        check("S-two first presents", present(&a, a.swapchain, red, 3));
    }
    VkHandle refused = 0;
    expect("S-two a second swapchain on the window", make_swapchain(&b, b.surface, 0, &refused),
           VK_ERROR_NATIVE_WINDOW_IN_USE_KHR);
    check("S-two no handle for it", refused == 0);
    if (a.swapchain) {
        check("S-two first presents after", present(&a, a.swapchain, red, 2));
    }

    // S-handover
    a.device_wait_idle(a.device);
    if (a.swapchain) {
        a.destroy_swapchain(a.device, a.swapchain, NULL);
        a.swapchain = 0;
    }
    expect("S-handover second vkCreateSwapchainKHR", make_swapchain(&b, b.surface, 0, &b.swapchain), VK_SUCCESS);
    if (b.swapchain) {
        check("S-handover second presents", present(&b, b.swapchain, green, 3));
    }
    refused = 0;
    expect("S-handover the first is in use now", make_swapchain(&a, a.surface, 0, &refused),
           VK_ERROR_NATIVE_WINDOW_IN_USE_KHR);

    // S-recreate
    if (b.swapchain) {
        b.device_wait_idle(b.device);
        VkHandle next = 0;
        VkResult r = make_swapchain(&b, b.surface, b.swapchain, &next);
        expect("S-recreate vkCreateSwapchainKHR with oldSwapchain", r, VK_SUCCESS);
        b.destroy_swapchain(b.device, b.swapchain, NULL);
        b.swapchain = next;
        if (r == VK_SUCCESS) {
            check("S-recreate the new swapchain presents", present(&b, b.swapchain, blue, 3));
        }
    }

    // S-same
    VkWin32SurfaceCreateInfoKHR surface_info = {ST_WIN32_SURFACE_CREATE_INFO_KHR, NULL, 0, GetModuleHandleA(NULL),
                                                hwnd};
    VkHandle third = 0;
    expect("S-same vkCreateWin32SurfaceKHR", b.create_win32_surface(b.instance, &surface_info, NULL, &third),
           VK_SUCCESS);
    if (third) {
        refused = 0;
        expect("S-same a swapchain on it", make_swapchain(&b, third, 0, &refused), VK_ERROR_NATIVE_WINDOW_IN_USE_KHR);
        b.destroy_surface(b.instance, third, NULL);
    }
    if (b.swapchain) {
        check("S-same the second still presents", present(&b, b.swapchain, green, 2));
    }

    // S-release
    close_chain(&b);
    pump(100);
    expect("S-release first vkCreateSwapchainKHR again", make_swapchain(&a, a.surface, 0, &a.swapchain), VK_SUCCESS);
    if (a.swapchain) {
        check("S-release the first presents again", present(&a, a.swapchain, yellow, 3));
    }
    close_chain(&a);
    pump(100);
    check("S-release the window is still there", IsWindow(hwnd));
    DestroyWindow(hwnd);
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
