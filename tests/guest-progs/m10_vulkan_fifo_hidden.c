// level: crt
// link: user32 gdi32
//
// M10, D1090: a Vulkan program of its own that presents with
// VK_PRESENT_MODE_FIFO_KHR goes on while its window is hidden or covered
// (m10_hidden.h has the checks). It does what the specification asks of a
// program: waits without a limit for an image, and on VK_ERROR_OUT_OF_DATE_KHR
// makes another FIFO swapchain from the old one.
//
//   check V-results    vkAcquireNextImageKHR and vkQueuePresentKHR give a
//                      success or VK_ERROR_OUT_OF_DATE_KHR, and pResults
//                      agrees; VK_ERROR_SURFACE_LOST_KHR once the window is
//                      destroyed
//   check V-semaphore  a present that is out of date has waited for its
//                      semaphore: the next frame signals the same one, and
//                      every submit is done within two seconds
//   check V-remade     no more than two swapchains made for each change of the
//                      window
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure count
// as the exit code. "observe" lines are numbers. It needs a Wayland display and
// a Vulkan driver that presents there.
//
// No Vulkan header: the types below are m10_vulkan_window.c's, written from the
// specification, for both widths.
#include <stdint.h>
#include <string.h>

#include "m10_hidden.h"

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
#define VK_ERROR_SURFACE_LOST_KHR (-1000000000)
#define VK_ERROR_OUT_OF_DATE_KHR (-1000001004)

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

typedef PFN_vkVoidFunction (VKAPI *GetProc)(VkDispatchable, const char *);
typedef VkResult (VKAPI *Create)(VkDispatchable, const void *, const void *, VkHandle *);
typedef void (VKAPI *Destroy)(VkDispatchable, VkHandle, const void *);
typedef VkResult (VKAPI *List)(VkDispatchable, VkHandle, uint32_t *, void *);
typedef VkResult (VKAPI *HandleOnly)(VkDispatchable);

static VkDispatchable instance, physical, device, queue, cb;
static VkHandle surface, swapchain, images[16], fence, done;
static uint32_t family;
static VkSwapchainCreateInfoKHR info;
static int made, lost;
static int most_made = 14; // seven changes, two each
static GetProc gipa, gdpa;

// The device's functions.
static Create create_swapchain, create_pool, create_fence, create_semaphore;
static Destroy destroy_swapchain, destroy_pool, destroy_fence, destroy_semaphore;
static List swapchain_images;
static VkResult (VKAPI *acquire)(VkDispatchable, VkHandle, uint64_t, VkHandle, VkHandle, uint32_t *);
static VkResult (VKAPI *queue_present)(VkDispatchable, const VkPresentInfoKHR *);
static VkResult (VKAPI *allocate)(VkDispatchable, const VkCommandBufferAllocateInfo *, VkDispatchable *);
static VkResult (VKAPI *begin)(VkDispatchable, const VkCommandBufferBeginInfo *);
static VkResult (VKAPI *submit)(VkDispatchable, uint32_t, const VkSubmitInfo *, VkHandle);
static VkResult (VKAPI *wait_fences)(VkDispatchable, uint32_t, const VkHandle *, uint32_t, uint64_t);
static VkResult (VKAPI *reset_fences)(VkDispatchable, uint32_t, const VkHandle *);
static HandleOnly end, idle;
static void (VKAPI *barrier)(VkDispatchable, uint32_t, uint32_t, uint32_t, uint32_t, const void *, uint32_t,
                             const void *, uint32_t, const VkImageMemoryBarrier *);
static void (VKAPI *clear)(VkDispatchable, VkHandle, uint32_t, const float *, uint32_t,
                           const VkImageSubresourceRange *);

#define INSTANCE(name) ((void *)gipa(instance, name))
#define DEVICE(var, name) check("load " name, (var = (void *)gdpa(device, name)) != NULL)

/// Another swapchain, from the one there is.
static int remake(void) {
    info.oldSwapchain = swapchain;
    VkResult r = create_swapchain(device, &info, NULL, &swapchain);
    if (info.oldSwapchain) {
        idle(device);
        destroy_swapchain(device, info.oldSwapchain, NULL);
        made++;
    }
    if (r == VK_ERROR_SURFACE_LOST_KHR)
        lost = 1;
    if (r != VK_SUCCESS) {
        swapchain = 0;
        return 0;
    }
    uint32_t n = 16;
    return swapchain_images(device, swapchain, &n, images) == VK_SUCCESS;
}

static int success(VkResult r) {
    return r == VK_SUCCESS || r == VK_SUBOPTIMAL_KHR;
}

static int wait_gpu(void) {
    int ok = wait_fences(device, 1, &fence, 1, 2000000000ull) == VK_SUCCESS;
    reset_fences(device, 1, &fence);
    return ok;
}

static int present(void) {
    static int frames;
    uint32_t i = 0;
    if (!swapchain)
        return 0;
    VkResult r = acquire(device, swapchain, UINT64_MAX, 0, fence, &i);
    if (r == VK_ERROR_OUT_OF_DATE_KHR)
        return remake();
    if (!success(r)) {
        lost = r == VK_ERROR_SURFACE_LOST_KHR;
        return 0;
    }
    int ok = wait_gpu();
    VkCommandBufferBeginInfo b = {ST_COMMAND_BUFFER_BEGIN_INFO, NULL, 1, NULL};
    begin(cb, &b);
    VkImageSubresourceRange range = {ASPECT_COLOR, 0, 1, 0, 1};
    VkImageMemoryBarrier to = {ST_IMAGE_MEMORY_BARRIER, NULL, 0, ACCESS_TRANSFER_WRITE, LAYOUT_UNDEFINED,
                               LAYOUT_TRANSFER_DST, QUEUE_FAMILY_IGNORED, QUEUE_FAMILY_IGNORED, images[i], range};
    barrier(cb, STAGE_TOP_OF_PIPE, STAGE_TRANSFER, 0, 0, NULL, 0, NULL, 1, &to);
    const float colour[4] = {(float)(frames++ & 1), 0, 1, 1};
    clear(cb, images[i], LAYOUT_TRANSFER_DST, colour, 1, &range);
    to.srcAccessMask = ACCESS_TRANSFER_WRITE;
    to.dstAccessMask = 0;
    to.oldLayout = LAYOUT_TRANSFER_DST;
    to.newLayout = LAYOUT_PRESENT_SRC;
    barrier(cb, STAGE_TRANSFER, STAGE_BOTTOM_OF_PIPE, 0, 0, NULL, 0, NULL, 1, &to);
    end(cb);
    VkSubmitInfo s = {ST_SUBMIT_INFO, NULL, 0, NULL, NULL, 1, &cb, 1, &done};
    ok = ok && submit(queue, 1, &s, fence) == VK_SUCCESS && wait_gpu();
    check("V-semaphore a submit is done", ok);
    VkResult one = 12345;
    VkPresentInfoKHR p = {ST_PRESENT_INFO_KHR, NULL, 1, &done, 1, &swapchain, &i, &one};
    r = queue_present(queue, &p);
    check("V-results pResults", one == r);
    if (r == VK_ERROR_OUT_OF_DATE_KHR)
        return ok && remake();
    return ok && success(r);
}

int main(void) {
    make_window("m10_vulkan_fifo_hidden");
    HMODULE dll = LoadLibraryA("vulkan-1.dll");
    gipa = (GetProc)(void *)GetProcAddress(dll, "vkGetInstanceProcAddr");
    check("vulkan-1.dll loads", gipa != NULL);
    if (fails)
        return fails;
    const char *instance_extensions[] = {"VK_KHR_surface", "VK_KHR_win32_surface"};
    VkApplicationInfo app = {ST_APPLICATION_INFO, NULL, "m10_vulkan_fifo_hidden", 1, "minwine", 1, 1u << 22 | 1u << 12};
    VkInstanceCreateInfo ii = {ST_INSTANCE_CREATE_INFO, NULL, 0, &app, 0, NULL, 2, instance_extensions};
    VkResult (VKAPI *create_instance)(const void *, const void *, VkDispatchable *) = INSTANCE("vkCreateInstance");
    check("vkCreateInstance", create_instance(&ii, NULL, &instance) == VK_SUCCESS);
    if (fails)
        return fails;
    VkWin32SurfaceCreateInfoKHR si = {ST_WIN32_SURFACE_CREATE_INFO_KHR, NULL, 0, GetModuleHandleA(NULL), window};
    Create create_surface = INSTANCE("vkCreateWin32SurfaceKHR");
    check("vkCreateWin32SurfaceKHR", create_surface(instance, &si, NULL, &surface) == VK_SUCCESS);
    uint32_t n = 1;
    VkResult (VKAPI *devices)(VkDispatchable, uint32_t *, VkDispatchable *) = INSTANCE("vkEnumeratePhysicalDevices");
    devices(instance, &n, &physical);
    check("a physical device", physical != 0);
    if (fails)
        return fails;
    VkQueueFamilyProperties families[16];
    n = 16;
    void (VKAPI *get_families)(VkDispatchable, uint32_t *, VkQueueFamilyProperties *) =
        INSTANCE("vkGetPhysicalDeviceQueueFamilyProperties");
    get_families(physical, &n, families);
    VkResult (VKAPI *supports)(VkDispatchable, uint32_t, VkHandle, uint32_t *) =
        INSTANCE("vkGetPhysicalDeviceSurfaceSupportKHR");
    for (family = 0; family < n; family++) {
        uint32_t yes = 0;
        if (supports(physical, family, surface, &yes) == VK_SUCCESS && yes &&
            (families[family].queueFlags & QUEUE_GRAPHICS))
            break;
    }
    check("a queue family that presents", family < n);
    VkSurfaceCapabilitiesKHR caps;
    VkResult (VKAPI *get_caps)(VkDispatchable, VkHandle, VkSurfaceCapabilitiesKHR *) =
        INSTANCE("vkGetPhysicalDeviceSurfaceCapabilitiesKHR");
    check("the surface's capabilities", get_caps(physical, surface, &caps) == VK_SUCCESS);
    VkSurfaceFormatKHR formats[64];
    n = 64;
    List get_formats = INSTANCE("vkGetPhysicalDeviceSurfaceFormatsKHR");
    check("a format", get_formats(physical, surface, &n, formats) == VK_SUCCESS && n > 0);

    const float priority = 1.0f;
    VkDeviceQueueCreateInfo qi = {ST_DEVICE_QUEUE_CREATE_INFO, NULL, 0, family, 1, &priority};
    const char *device_extensions[] = {"VK_KHR_swapchain"};
    VkDeviceCreateInfo di = {ST_DEVICE_CREATE_INFO, NULL, 0, 1, &qi, 0, NULL, 1, device_extensions, NULL};
    VkResult (VKAPI *create_device)(VkDispatchable, const void *, const void *, VkDispatchable *) =
        INSTANCE("vkCreateDevice");
    check("vkCreateDevice", create_device(physical, &di, NULL, &device) == VK_SUCCESS);
    if (fails)
        return fails;
    gdpa = INSTANCE("vkGetDeviceProcAddr");
    void (VKAPI *get_queue)(VkDispatchable, uint32_t, uint32_t, VkDispatchable *);
    void (VKAPI *destroy_device)(VkDispatchable, const void *);
    DEVICE(get_queue, "vkGetDeviceQueue");
    DEVICE(destroy_device, "vkDestroyDevice");
    DEVICE(create_swapchain, "vkCreateSwapchainKHR");
    DEVICE(create_pool, "vkCreateCommandPool");
    DEVICE(create_fence, "vkCreateFence");
    DEVICE(create_semaphore, "vkCreateSemaphore");
    DEVICE(destroy_swapchain, "vkDestroySwapchainKHR");
    DEVICE(destroy_pool, "vkDestroyCommandPool");
    DEVICE(destroy_fence, "vkDestroyFence");
    DEVICE(destroy_semaphore, "vkDestroySemaphore");
    DEVICE(swapchain_images, "vkGetSwapchainImagesKHR");
    DEVICE(acquire, "vkAcquireNextImageKHR");
    DEVICE(queue_present, "vkQueuePresentKHR");
    DEVICE(allocate, "vkAllocateCommandBuffers");
    DEVICE(begin, "vkBeginCommandBuffer");
    DEVICE(end, "vkEndCommandBuffer");
    DEVICE(submit, "vkQueueSubmit");
    DEVICE(wait_fences, "vkWaitForFences");
    DEVICE(reset_fences, "vkResetFences");
    DEVICE(idle, "vkDeviceWaitIdle");
    DEVICE(barrier, "vkCmdPipelineBarrier");
    DEVICE(clear, "vkCmdClearColorImage");
    if (fails)
        return fails;
    get_queue(device, family, 0, &queue);
    VkHandle pool = 0;
    // The pool's command buffers are reset by vkBeginCommandBuffer.
    VkCommandPoolCreateInfo pi = {ST_COMMAND_POOL_CREATE_INFO, NULL, 0x2, family};
    check("vkCreateCommandPool", create_pool(device, &pi, NULL, &pool) == VK_SUCCESS);
    VkCommandBufferAllocateInfo ci = {ST_COMMAND_BUFFER_ALLOCATE_INFO, NULL, pool, 0, 1};
    check("vkAllocateCommandBuffers", allocate(device, &ci, &cb) == VK_SUCCESS);
    VkSimpleCreateInfo fi = {ST_FENCE_CREATE_INFO, NULL, 0}, mi = {ST_SEMAPHORE_CREATE_INFO, NULL, 0};
    check("vkCreateFence", create_fence(device, &fi, NULL, &fence) == VK_SUCCESS);
    check("vkCreateSemaphore", create_semaphore(device, &mi, NULL, &done) == VK_SUCCESS);
    info = (VkSwapchainCreateInfoKHR){ST_SWAPCHAIN_CREATE_INFO_KHR,
                                      NULL,
                                      0,
                                      surface,
                                      caps.minImageCount,
                                      formats[0].format,
                                      formats[0].colorSpace,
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
                                      0};
    check("vkCreateSwapchainKHR", remake());
    if (fails)
        return fails;

    phases("m10_vulkan_fifo_hidden");

    // The changes: not drawn from the start, shown, hidden, shown, covered,
    // uncovered, hidden.
    printf("observe %d swapchains made after the first\n", made);
    check("V-remade", made <= most_made);
    check("V-results the surface is lost at the end", lost);
    idle(device);
    if (swapchain)
        destroy_swapchain(device, swapchain, NULL);
    destroy_semaphore(device, done, NULL);
    destroy_fence(device, fence, NULL);
    destroy_pool(device, pool, NULL);
    destroy_device(device, NULL);
    ((Destroy)INSTANCE("vkDestroySurfaceKHR"))(instance, surface, NULL);
    ((void (VKAPI *)(VkDispatchable, const void *))INSTANCE("vkDestroyInstance"))(instance, NULL);
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
