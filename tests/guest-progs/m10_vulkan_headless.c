// level: crt
//
// M10, D754 slices 2 and 3: vulkan-1.dll without a window, on whatever Vulkan
// driver the host has (lavapipe on a host without a GPU). The program loads
// vulkan-1.dll at run time, as SDL, volk and DXVK do, and finds everything
// else through vkGetInstanceProcAddr and vkGetDeviceProcAddr.
//
//   check V-load      vulkan-1.dll loads; its vkGetInstanceProcAddr and
//                     vkGetDeviceProcAddr are exports
//   check V-global    vkGetInstanceProcAddr(NULL, ...) answers the global
//                     commands with the DLL's own exports and NULL for the
//                     rest; the version is 1.1 or more and at most the
//                     registry's 1.4.363 (D763)
//   check V-filter    no layers; a layer's extensions are
//                     VK_ERROR_LAYER_NOT_PRESENT; no platform surface but
//                     Win32's is offered (VK_KHR_win32_surface only beside
//                     VK_KHR_surface); VK_EXT_debug_utils is, whatever the
//                     host has (D1086); vkCreateInstance refuses a layer and
//                     an extension it does not offer
//   check V-instance  vkCreateInstance with VK_EXT_debug_utils, and with a
//                     debug messenger in pNext that minwine takes out of the
//                     chain (D754): its callback is never called
//   check V-physical  vkEnumeratePhysicalDevices (and VK_INCOMPLETE),
//                     groups, properties (version clamped, 1 and 2), queue
//                     families, memory properties
//   check V-device    vkCreateDevice with a compute queue; an extension not
//                     offered is refused; vkGetDeviceProcAddr answers device
//                     commands only
//   check V-compute   a storage buffer in host-visible memory, a compute
//                     pipeline from the SPIR-V below, a descriptor set, a
//                     command buffer, a fence: the shader writes
//                     data[i] = 3 * i + 7, which the mapped memory shows
//   check V-float     vkCmdSetLineWidth and vkCmdSetDepthBias record float
//                     arguments (Win64 xmm1..xmm3) without harm; observed
//                     only through the dispatch that follows
//   check V-debug     VK_EXT_debug_utils (D1086): objects of the host's (the
//                     device, the buffer, the queue) get a name and a tag,
//                     a queue and a command buffer labels; two messengers of
//                     minwine's own are created, named, submitted to and
//                     destroyed, and never fire. The commands are NULL on an
//                     instance without the extension
//   check V-handle    a handle minwine does not know fails with the
//                     failure value of the command's return kind:
//                     VK_ERROR_UNKNOWN for a VkResult, VK_FALSE for a
//                     VkBool32 (minwine's rule, D761: Vulkan leaves an
//                     invalid handle undefined)
//   check V-teardown  everything destroyed in order; a second instance
//                     after the first is gone, with VK_KHR_win32_surface
//                     when it is offered: vkCreateWin32SurfaceKHR on a NULL
//                     window is VK_ERROR_INITIALIZATION_FAILED (D754
//                     "Acquire"; the windowed case m10_vulkan_window covers
//                     the rest)
//
// The rules are D754's: "doc" ones from the Vulkan specification, the
// filtering and the bad handle minwine's own ("inferred"). Values that
// depend on the host's driver are printed as "observe" lines. No native run
// (Windows' loader has layers and its own version), so no goldens: the case
// is self-checking (D49), "FAIL <what>" for each difference and the failure
// count as the exit code. The host needs a Vulkan driver: without one
// vkCreateInstance is VK_ERROR_INCOMPATIBLE_DRIVER and V-instance fails.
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
#define VK_INCOMPLETE 5
#define VK_ERROR_INITIALIZATION_FAILED (-3)
#define VK_ERROR_LAYER_NOT_PRESENT (-6)
#define VK_ERROR_EXTENSION_NOT_PRESENT (-7)
#define VK_ERROR_UNKNOWN (-13)
#define VK_WHOLE_SIZE (~0ull)

#define VK_MAKE_API_VERSION(variant, major, minor, patch)                                                            \
    ((((uint32_t)(variant)) << 29) | (((uint32_t)(major)) << 22) | (((uint32_t)(minor)) << 12) | ((uint32_t)(patch)))
#define VK_API_VERSION_MAJOR(v) (((uint32_t)(v) >> 22) & 0x7f)
#define VK_API_VERSION_MINOR(v) (((uint32_t)(v) >> 12) & 0x3ff)
#define VK_API_VERSION_PATCH(v) ((uint32_t)(v) & 0xfff)

enum {
    ST_APPLICATION_INFO = 0,
    ST_INSTANCE_CREATE_INFO = 1,
    ST_DEVICE_QUEUE_CREATE_INFO = 2,
    ST_DEVICE_CREATE_INFO = 3,
    ST_SUBMIT_INFO = 4,
    ST_MEMORY_ALLOCATE_INFO = 5,
    ST_FENCE_CREATE_INFO = 8,
    ST_BUFFER_CREATE_INFO = 12,
    ST_SHADER_MODULE_CREATE_INFO = 16,
    ST_PIPELINE_SHADER_STAGE_CREATE_INFO = 18,
    ST_COMPUTE_PIPELINE_CREATE_INFO = 29,
    ST_PIPELINE_LAYOUT_CREATE_INFO = 30,
    ST_DESCRIPTOR_SET_LAYOUT_CREATE_INFO = 32,
    ST_DESCRIPTOR_POOL_CREATE_INFO = 33,
    ST_DESCRIPTOR_SET_ALLOCATE_INFO = 34,
    ST_WRITE_DESCRIPTOR_SET = 35,
    ST_COMMAND_POOL_CREATE_INFO = 39,
    ST_COMMAND_BUFFER_ALLOCATE_INFO = 40,
    ST_COMMAND_BUFFER_BEGIN_INFO = 42,
    ST_MEMORY_BARRIER = 46,
    ST_PHYSICAL_DEVICE_PROPERTIES_2 = 1000059001,
    ST_PHYSICAL_DEVICE_GROUP_PROPERTIES = 1000070000,
    ST_WIN32_SURFACE_CREATE_INFO_KHR = 1000009000,
    ST_DEBUG_UTILS_OBJECT_NAME_INFO_EXT = 1000128000,
    ST_DEBUG_UTILS_OBJECT_TAG_INFO_EXT = 1000128001,
    ST_DEBUG_UTILS_LABEL_EXT = 1000128002,
    ST_DEBUG_UTILS_MESSENGER_CALLBACK_DATA_EXT = 1000128003,
    ST_DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT = 1000128004,
};

typedef struct {
    char extensionName[256];
    uint32_t specVersion;
} VkExtensionProperties;

typedef struct {
    char layerName[256];
    uint32_t specVersion;
    uint32_t implementationVersion;
    char description[256];
} VkLayerProperties;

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
    uint32_t messageSeverity;
    uint32_t messageType;
    void *pfnUserCallback;
    void *pUserData;
} VkDebugUtilsMessengerCreateInfoEXT;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t objectType;
    uint64_t objectHandle;
    const char *pObjectName;
} VkDebugUtilsObjectNameInfoEXT;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t objectType;
    uint64_t objectHandle;
    uint64_t tagName;
    size_t tagSize;
    const void *pTag;
} VkDebugUtilsObjectTagInfoEXT;

typedef struct {
    uint32_t sType;
    const void *pNext;
    const char *pLabelName;
    float color[4];
} VkDebugUtilsLabelEXT;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    const char *pMessageIdName;
    int32_t messageIdNumber;
    const char *pMessage;
    uint32_t queueLabelCount;
    const VkDebugUtilsLabelEXT *pQueueLabels;
    uint32_t cmdBufLabelCount;
    const VkDebugUtilsLabelEXT *pCmdBufLabels;
    uint32_t objectCount;
    const VkDebugUtilsObjectNameInfoEXT *pObjects;
} VkDebugUtilsMessengerCallbackDataEXT;

// VkPhysicalDeviceProperties: its head, then the limits and sparse
// properties this program does not read (824 bytes in all).
typedef union {
    struct {
        uint32_t apiVersion;
        uint32_t driverVersion;
        uint32_t vendorID;
        uint32_t deviceID;
        uint32_t deviceType;
        char deviceName[256];
        uint8_t pipelineCacheUUID[16];
    } head;
    uint64_t whole[103];
} VkPhysicalDeviceProperties;

typedef struct {
    uint32_t sType;
    void *pNext;
    VkPhysicalDeviceProperties properties;
} VkPhysicalDeviceProperties2;

typedef struct {
    uint32_t sType;
    void *pNext;
    uint32_t physicalDeviceCount;
    VkDispatchable physicalDevices[32];
    uint32_t subsetAllocation;
} VkPhysicalDeviceGroupProperties;

typedef struct {
    uint32_t queueFlags;
    uint32_t queueCount;
    uint32_t timestampValidBits;
    uint32_t minImageTransferGranularity[3];
} VkQueueFamilyProperties;

typedef struct {
    uint32_t memoryTypeCount;
    struct {
        uint32_t propertyFlags;
        uint32_t heapIndex;
    } memoryTypes[32];
    uint32_t memoryHeapCount;
    struct {
        uint64_t size;
        uint32_t flags;
    } memoryHeaps[16];
} VkPhysicalDeviceMemoryProperties;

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
    uint64_t size;
    uint32_t usage;
    uint32_t sharingMode;
    uint32_t queueFamilyIndexCount;
    const uint32_t *pQueueFamilyIndices;
} VkBufferCreateInfo;

typedef struct {
    uint64_t size;
    uint64_t alignment;
    uint32_t memoryTypeBits;
} VkMemoryRequirements;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint64_t allocationSize;
    uint32_t memoryTypeIndex;
} VkMemoryAllocateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    size_t codeSize;
    const uint32_t *pCode;
} VkShaderModuleCreateInfo;

typedef struct {
    uint32_t binding;
    uint32_t descriptorType;
    uint32_t descriptorCount;
    uint32_t stageFlags;
    const VkHandle *pImmutableSamplers;
} VkDescriptorSetLayoutBinding;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    uint32_t bindingCount;
    const VkDescriptorSetLayoutBinding *pBindings;
} VkDescriptorSetLayoutCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    uint32_t setLayoutCount;
    const VkHandle *pSetLayouts;
    uint32_t pushConstantRangeCount;
    const void *pPushConstantRanges;
} VkPipelineLayoutCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    uint32_t stage;
    VkHandle module;
    const char *pName;
    const void *pSpecializationInfo;
} VkPipelineShaderStageCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    VkPipelineShaderStageCreateInfo stage;
    VkHandle layout;
    VkHandle basePipelineHandle;
    int32_t basePipelineIndex;
} VkComputePipelineCreateInfo;

typedef struct {
    uint32_t type;
    uint32_t descriptorCount;
} VkDescriptorPoolSize;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    uint32_t maxSets;
    uint32_t poolSizeCount;
    const VkDescriptorPoolSize *pPoolSizes;
} VkDescriptorPoolCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    VkHandle descriptorPool;
    uint32_t descriptorSetCount;
    const VkHandle *pSetLayouts;
} VkDescriptorSetAllocateInfo;

typedef struct {
    VkHandle buffer;
    uint64_t offset;
    uint64_t range;
} VkDescriptorBufferInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    VkHandle dstSet;
    uint32_t dstBinding;
    uint32_t dstArrayElement;
    uint32_t descriptorCount;
    uint32_t descriptorType;
    const void *pImageInfo;
    const VkDescriptorBufferInfo *pBufferInfo;
    const VkHandle *pTexelBufferView;
} VkWriteDescriptorSet;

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
    uint32_t srcAccessMask;
    uint32_t dstAccessMask;
} VkMemoryBarrier;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
} VkFenceCreateInfo;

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

typedef PFN_vkVoidFunction (VKAPI *PFN_GetProcAddr)(VkDispatchable, const char *);
typedef VkResult (VKAPI *PFN_EnumerateInstanceVersion)(uint32_t *);
typedef VkResult (VKAPI *PFN_EnumerateInstanceExtensionProperties)(const char *, uint32_t *, VkExtensionProperties *);
typedef VkResult (VKAPI *PFN_EnumerateInstanceLayerProperties)(uint32_t *, VkLayerProperties *);
typedef VkResult (VKAPI *PFN_CreateInstance)(const VkInstanceCreateInfo *, const void *, VkDispatchable *);
typedef void (VKAPI *PFN_DestroyHandle)(VkDispatchable, const void *);
typedef VkResult (VKAPI *PFN_EnumeratePhysicalDevices)(VkDispatchable, uint32_t *, VkDispatchable *);
typedef VkResult (VKAPI *PFN_EnumeratePhysicalDeviceGroups)(VkDispatchable, uint32_t *,
                                                            VkPhysicalDeviceGroupProperties *);
typedef void (VKAPI *PFN_GetPhysicalDeviceProperties)(VkDispatchable, VkPhysicalDeviceProperties *);
typedef void (VKAPI *PFN_GetPhysicalDeviceProperties2)(VkDispatchable, VkPhysicalDeviceProperties2 *);
typedef uint32_t (VKAPI *PFN_Win32PresentationSupport)(VkDispatchable, uint32_t);
typedef void (VKAPI *PFN_GetPhysicalDeviceQueueFamilyProperties)(VkDispatchable, uint32_t *, VkQueueFamilyProperties *);
typedef void (VKAPI *PFN_GetPhysicalDeviceMemoryProperties)(VkDispatchable, VkPhysicalDeviceMemoryProperties *);
typedef VkResult (VKAPI *PFN_EnumerateDeviceExtensionProperties)(VkDispatchable, const char *, uint32_t *,
                                                                 VkExtensionProperties *);
typedef VkResult (VKAPI *PFN_EnumerateDeviceLayerProperties)(VkDispatchable, uint32_t *, VkLayerProperties *);
typedef VkResult (VKAPI *PFN_CreateDevice)(VkDispatchable, const VkDeviceCreateInfo *, const void *, VkDispatchable *);
typedef void (VKAPI *PFN_GetDeviceQueue)(VkDispatchable, uint32_t, uint32_t, VkDispatchable *);
typedef VkResult (VKAPI *PFN_Create)(VkDispatchable, const void *, const void *, VkHandle *);
typedef void (VKAPI *PFN_Destroy)(VkDispatchable, VkHandle, const void *);
typedef void (VKAPI *PFN_GetBufferMemoryRequirements)(VkDispatchable, VkHandle, VkMemoryRequirements *);
typedef VkResult (VKAPI *PFN_BindBufferMemory)(VkDispatchable, VkHandle, VkHandle, uint64_t);
typedef VkResult (VKAPI *PFN_MapMemory)(VkDispatchable, VkHandle, uint64_t, uint64_t, uint32_t, void **);
typedef void (VKAPI *PFN_UnmapMemory)(VkDispatchable, VkHandle);
typedef VkResult (VKAPI *PFN_CreateComputePipelines)(VkDispatchable, VkHandle, uint32_t,
                                                     const VkComputePipelineCreateInfo *, const void *, VkHandle *);
typedef VkResult (VKAPI *PFN_AllocateDescriptorSets)(VkDispatchable, const VkDescriptorSetAllocateInfo *, VkHandle *);
typedef void (VKAPI *PFN_UpdateDescriptorSets)(VkDispatchable, uint32_t, const VkWriteDescriptorSet *, uint32_t,
                                               const void *);
typedef VkResult (VKAPI *PFN_AllocateCommandBuffers)(VkDispatchable, const VkCommandBufferAllocateInfo *,
                                                     VkDispatchable *);
typedef void (VKAPI *PFN_FreeCommandBuffers)(VkDispatchable, VkHandle, uint32_t, const VkDispatchable *);
typedef VkResult (VKAPI *PFN_BeginCommandBuffer)(VkDispatchable, const VkCommandBufferBeginInfo *);
typedef VkResult (VKAPI *PFN_EndCommandBuffer)(VkDispatchable);
typedef void (VKAPI *PFN_CmdBindPipeline)(VkDispatchable, uint32_t, VkHandle);
typedef void (VKAPI *PFN_CmdBindDescriptorSets)(VkDispatchable, uint32_t, VkHandle, uint32_t, uint32_t,
                                                const VkHandle *, uint32_t, const uint32_t *);
typedef void (VKAPI *PFN_CmdDispatch)(VkDispatchable, uint32_t, uint32_t, uint32_t);
typedef void (VKAPI *PFN_CmdPipelineBarrier)(VkDispatchable, uint32_t, uint32_t, uint32_t, uint32_t,
                                             const VkMemoryBarrier *, uint32_t, const void *, uint32_t, const void *);
typedef void (VKAPI *PFN_CmdSetLineWidth)(VkDispatchable, float);
typedef void (VKAPI *PFN_CmdSetDepthBias)(VkDispatchable, float, float, float);
typedef VkResult (VKAPI *PFN_QueueSubmit)(VkDispatchable, uint32_t, const VkSubmitInfo *, VkHandle);
typedef VkResult (VKAPI *PFN_WaitForFences)(VkDispatchable, uint32_t, const VkHandle *, uint32_t, uint64_t);
typedef VkResult (VKAPI *PFN_HandleOnly)(VkDispatchable);
typedef VkResult (VKAPI *PFN_GetFenceStatus)(VkDispatchable, VkHandle);
typedef VkResult (VKAPI *PFN_SetDebugUtilsObject)(VkDispatchable, const void *);
typedef void (VKAPI *PFN_BeginLabel)(VkDispatchable, const VkDebugUtilsLabelEXT *);
typedef void (VKAPI *PFN_EndLabel)(VkDispatchable);
typedef void (VKAPI *PFN_SubmitDebugUtilsMessage)(VkDispatchable, uint32_t, uint32_t,
                                                  const VkDebugUtilsMessengerCallbackDataEXT *);

// The compute shader, SPIR-V 1.0, assembled by hand:
//   layout(local_size_x = 1) in;
//   layout(set = 0, binding = 0) buffer B { uint data[]; };
//   void main() { uint i = gl_GlobalInvocationID.x; data[i] = i * 3 + 7; }
static const uint32_t SHADER[] = {
    0x07230203, 0x00010000, 0x00000000, 0x00000017, 0x00000000, 0x00020011, 0x00000001, 0x0003000e, 0x00000000,
    0x00000001, 0x0006000f, 0x00000005, 0x00000001, 0x6e69616d, 0x00000000, 0x00000002, 0x00060010, 0x00000001,
    0x00000011, 0x00000001, 0x00000001, 0x00000001, 0x00040047, 0x00000002, 0x0000000b, 0x0000001c, 0x00040047,
    0x00000003, 0x00000006, 0x00000004, 0x00050048, 0x00000004, 0x00000000, 0x00000023, 0x00000000, 0x00030047,
    0x00000004, 0x00000003, 0x00040047, 0x00000005, 0x00000022, 0x00000000, 0x00040047, 0x00000005, 0x00000021,
    0x00000000, 0x00020013, 0x00000006, 0x00030021, 0x00000007, 0x00000006, 0x00040015, 0x00000008, 0x00000020,
    0x00000000, 0x00040017, 0x00000009, 0x00000008, 0x00000003, 0x00040020, 0x0000000a, 0x00000001, 0x00000009,
    0x0004003b, 0x0000000a, 0x00000002, 0x00000001, 0x00040020, 0x0000000b, 0x00000001, 0x00000008, 0x0003001d,
    0x00000003, 0x00000008, 0x0003001e, 0x00000004, 0x00000003, 0x00040020, 0x0000000c, 0x00000002, 0x00000004,
    0x0004003b, 0x0000000c, 0x00000005, 0x00000002, 0x00040020, 0x0000000d, 0x00000002, 0x00000008, 0x0004002b,
    0x00000008, 0x0000000e, 0x00000000, 0x0004002b, 0x00000008, 0x0000000f, 0x00000003, 0x0004002b, 0x00000008,
    0x00000010, 0x00000007, 0x00050036, 0x00000006, 0x00000001, 0x00000000, 0x00000007, 0x000200f8, 0x00000011,
    0x00050041, 0x0000000b, 0x00000012, 0x00000002, 0x0000000e, 0x0004003d, 0x00000008, 0x00000013, 0x00000012,
    0x00050084, 0x00000008, 0x00000014, 0x00000013, 0x0000000f, 0x00050080, 0x00000008, 0x00000015, 0x00000014,
    0x00000010, 0x00060041, 0x0000000d, 0x00000016, 0x00000005, 0x0000000e, 0x00000013, 0x0003003e, 0x00000016,
    0x00000015, 0x000100fd, 0x00010038,
};

#define ELEMENTS 64

static int fails;
static volatile LONG callback_calls;

static void expect(const char *what, long long got, long long want) {
    if (got != want) {
        printf("FAIL %s got %lld want %lld\n", what, got, want);
        fails++;
    }
}

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

static uint32_t VKAPI debug_callback(uint32_t severity, uint32_t types, const void *data, void *user) {
    (void)severity, (void)types, (void)data, (void)user;
    InterlockedIncrement(&callback_calls);
    return 0;
}

static int has_extension(const VkExtensionProperties *list, uint32_t n, const char *name) {
    for (uint32_t i = 0; i < n; i++) {
        if (strcmp(list[i].extensionName, name) == 0) {
            return 1;
        }
    }
    return 0;
}

// The platform-specific extensions minwine never offers (D754's filter;
// the KHR Win32 external-handle ones are served since D938, the NV one
// is not).
static const char *const NOT_OFFERED[] = {
    "VK_KHR_wayland_surface",          "VK_KHR_xlib_surface",           "VK_KHR_xcb_surface",
    "VK_EXT_debug_marker",             "VK_EXT_debug_report",           "VK_KHR_external_memory_fd",
    "VK_KHR_external_semaphore_fd",    "VK_KHR_external_fence_fd",      "VK_EXT_full_screen_exclusive",
    "VK_NV_external_memory_win32",     "VK_EXT_acquire_xlib_display",   "VK_EXT_device_memory_report",
};

static void check_not_offered(const char *what, const VkExtensionProperties *list, uint32_t n) {
    for (size_t i = 0; i < sizeof NOT_OFFERED / sizeof NOT_OFFERED[0]; i++) {
        if (has_extension(list, n, NOT_OFFERED[i])) {
            printf("FAIL %s offers %s\n", what, NOT_OFFERED[i]);
            fails++;
        }
    }
}

#define LOAD(type, var, owner, gpa, name)                                                                              \
    type var = (type)(gpa)(owner, name);                                                                               \
    check("address of " name, var != NULL)

int main(void) {
    // V-load
    HMODULE dll = LoadLibraryA("vulkan-1.dll");
    check("V-load LoadLibraryA(vulkan-1.dll)", dll != NULL);
    if (!dll) {
        return fails;
    }
    PFN_GetProcAddr gipa = (PFN_GetProcAddr)GetProcAddress(dll, "vkGetInstanceProcAddr");
    PFN_GetProcAddr gdpa = (PFN_GetProcAddr)GetProcAddress(dll, "vkGetDeviceProcAddr");
    check("V-load vkGetInstanceProcAddr export", gipa != NULL);
    check("V-load vkGetDeviceProcAddr export", gdpa != NULL);
    if (!gipa || !gdpa) {
        return fails;
    }

    // V-global
    static const char *const globals[] = {"vkEnumerateInstanceVersion", "vkEnumerateInstanceExtensionProperties",
                                          "vkEnumerateInstanceLayerProperties", "vkCreateInstance"};
    for (size_t i = 0; i < sizeof globals / sizeof globals[0]; i++) {
        PFN_vkVoidFunction f = gipa(0, globals[i]);
        if (f == NULL || (FARPROC)f != GetProcAddress(dll, globals[i])) {
            printf("FAIL V-global vkGetInstanceProcAddr(NULL, %s) %p is not the export %p\n", globals[i], (void *)f,
                   (void *)GetProcAddress(dll, globals[i]));
            fails++;
        }
    }
    check("V-global vkGetInstanceProcAddr(NULL, itself)", (uintptr_t)gipa(0, "vkGetInstanceProcAddr") == (uintptr_t)gipa);
    check("V-global NULL for an instance command", gipa(0, "vkEnumeratePhysicalDevices") == NULL);
    check("V-global NULL for a device command", gipa(0, "vkCmdDispatch") == NULL);
    check("V-global NULL for an unknown name", gipa(0, "vkNotACommand") == NULL);
    check("V-global NULL for an empty name", gipa(0, "") == NULL);

    PFN_EnumerateInstanceVersion enumerate_version =
        (PFN_EnumerateInstanceVersion)gipa(0, "vkEnumerateInstanceVersion");
    PFN_EnumerateInstanceExtensionProperties enumerate_instance_extensions =
        (PFN_EnumerateInstanceExtensionProperties)gipa(0, "vkEnumerateInstanceExtensionProperties");
    PFN_EnumerateInstanceLayerProperties enumerate_instance_layers =
        (PFN_EnumerateInstanceLayerProperties)gipa(0, "vkEnumerateInstanceLayerProperties");
    PFN_CreateInstance create_instance = (PFN_CreateInstance)gipa(0, "vkCreateInstance");
    if (!enumerate_version || !enumerate_instance_extensions || !enumerate_instance_layers || !create_instance) {
        return fails;
    }
    uint32_t version = 0;
    expect("V-global vkEnumerateInstanceVersion", enumerate_version(&version), VK_SUCCESS);
    printf("observe instance version %u.%u.%u\n", VK_API_VERSION_MAJOR(version), VK_API_VERSION_MINOR(version),
           VK_API_VERSION_PATCH(version));
    check("V-global instance version at least 1.1", version >= VK_MAKE_API_VERSION(0, 1, 1, 0));
    check("V-global instance version at most 1.4.363", version <= VK_MAKE_API_VERSION(0, 1, 4, 363));

    // V-filter
    uint32_t layers = 99;
    expect("V-filter vkEnumerateInstanceLayerProperties", enumerate_instance_layers(&layers, NULL), VK_SUCCESS);
    expect("V-filter layer count", layers, 0);
    uint32_t n = 0;
    expect("V-filter a layer's extensions",
           enumerate_instance_extensions("VK_LAYER_KHRONOS_validation", &n, NULL), VK_ERROR_LAYER_NOT_PRESENT);
    n = 0;
    expect("V-filter instance extension count", enumerate_instance_extensions(NULL, &n, NULL), VK_SUCCESS);
    static VkExtensionProperties ext[512];
    check("V-filter instance extensions fit", n <= 512);
    if (n > 0 && n <= 512) {
        uint32_t short_count = n - 1;
        expect("V-filter a short instance extension array", enumerate_instance_extensions(NULL, &short_count, ext),
               VK_INCOMPLETE);
        expect("V-filter the short count", short_count, n - 1);
    }
    expect("V-filter instance extensions", enumerate_instance_extensions(NULL, &n, ext), VK_SUCCESS);
    for (uint32_t i = 0; i < n; i++) {
        printf("observe instance extension %s %u\n", ext[i].extensionName, ext[i].specVersion);
    }
    check_not_offered("V-filter instance extensions", ext, n);
    check("V-filter VK_EXT_debug_utils is offered", has_extension(ext, n, "VK_EXT_debug_utils"));
    int win32_offered = has_extension(ext, n, "VK_KHR_win32_surface");
    printf("observe VK_KHR_win32_surface offered %d\n", win32_offered);
    check("V-filter VK_KHR_win32_surface only beside VK_KHR_surface",
          !win32_offered || has_extension(ext, n, "VK_KHR_surface"));
    VkApplicationInfo app = {ST_APPLICATION_INFO, NULL, "m10_vulkan_headless", 1, "minwine", 1,
                             VK_MAKE_API_VERSION(0, 1, 1, 0)};
    VkDispatchable instance = 0;
    {
        const char *layer = "VK_LAYER_KHRONOS_validation";
        VkInstanceCreateInfo info = {ST_INSTANCE_CREATE_INFO, NULL, 0, &app, 1, &layer, 0, NULL};
        expect("V-filter vkCreateInstance with a layer", create_instance(&info, NULL, &instance),
               VK_ERROR_LAYER_NOT_PRESENT);
        const char *wayland = "VK_KHR_wayland_surface";
        VkInstanceCreateInfo info2 = {ST_INSTANCE_CREATE_INFO, NULL, 0, &app, 0, NULL, 1, &wayland};
        expect("V-filter vkCreateInstance with VK_KHR_wayland_surface", create_instance(&info2, NULL, &instance),
               VK_ERROR_EXTENSION_NOT_PRESENT);
        expect("V-filter no instance made", (long long)instance, 0);
    }

    // V-instance
    VkDebugUtilsMessengerCreateInfoEXT messenger = {ST_DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT, NULL, 0, 0x1111, 0x7,
                                                    (void *)debug_callback, NULL};
    const char *debug_utils = "VK_EXT_debug_utils";
    VkInstanceCreateInfo info = {ST_INSTANCE_CREATE_INFO, &messenger, 0, &app, 0, NULL, 1, &debug_utils};
    VkResult r = create_instance(&info, NULL, &instance);
    expect("V-instance vkCreateInstance", r, VK_SUCCESS);
    if (r != VK_SUCCESS || instance == 0) {
        printf("observe no Vulkan driver on the host\n");
        return fails;
    }
    check("V-instance the guest's create info is unchanged", info.pNext == &messenger && messenger.pNext == NULL);
    check("V-instance vkGetInstanceProcAddr(instance, vkCreateWin32SurfaceKHR) is NULL when not enabled",
          gipa(instance, "vkCreateWin32SurfaceKHR") == NULL);
    check("V-instance vkGetInstanceProcAddr(instance, vkCreateWaylandSurfaceKHR) is NULL",
          gipa(instance, "vkCreateWaylandSurfaceKHR") == NULL);
    check("V-instance a device command through the instance is the export",
          (FARPROC)gipa(instance, "vkCmdDispatch") == GetProcAddress(dll, "vkCmdDispatch"));

    LOAD(PFN_DestroyHandle, destroy_instance, instance, gipa, "vkDestroyInstance");
    LOAD(PFN_EnumeratePhysicalDevices, enumerate_physical_devices, instance, gipa, "vkEnumeratePhysicalDevices");
    LOAD(PFN_EnumeratePhysicalDeviceGroups, enumerate_groups, instance, gipa, "vkEnumeratePhysicalDeviceGroups");
    LOAD(PFN_GetPhysicalDeviceProperties, get_properties, instance, gipa, "vkGetPhysicalDeviceProperties");
    LOAD(PFN_GetPhysicalDeviceProperties2, get_properties2, instance, gipa, "vkGetPhysicalDeviceProperties2");
    LOAD(PFN_GetPhysicalDeviceQueueFamilyProperties, get_queue_families, instance, gipa,
         "vkGetPhysicalDeviceQueueFamilyProperties");
    LOAD(PFN_GetPhysicalDeviceMemoryProperties, get_memory_properties, instance, gipa,
         "vkGetPhysicalDeviceMemoryProperties");
    LOAD(PFN_EnumerateDeviceExtensionProperties, enumerate_device_extensions, instance, gipa,
         "vkEnumerateDeviceExtensionProperties");
    LOAD(PFN_EnumerateDeviceLayerProperties, enumerate_device_layers, instance, gipa,
         "vkEnumerateDeviceLayerProperties");
    LOAD(PFN_CreateDevice, create_device, instance, gipa, "vkCreateDevice");
    if (fails) {
        return fails;
    }

    // V-physical
    uint32_t count = 0;
    expect("V-physical device count", enumerate_physical_devices(instance, &count, NULL), VK_SUCCESS);
    check("V-physical at least one device", count >= 1);
    VkDispatchable devices[16] = {0};
    if (count > 1) {
        uint32_t one = 1;
        expect("V-physical a short device array", enumerate_physical_devices(instance, &one, devices),
               VK_INCOMPLETE);
        expect("V-physical the short count", one, 1);
    }
    if (count > 16) {
        count = 16;
    }
    r = enumerate_physical_devices(instance, &count, devices);
    check("V-physical vkEnumeratePhysicalDevices", r == VK_SUCCESS || r == VK_INCOMPLETE);
    if (count == 0) {
        return fails;
    }
    VkDispatchable physical = devices[0];
    uint32_t groups = 0;
    expect("V-physical group count", enumerate_groups(instance, &groups, NULL), VK_SUCCESS);
    check("V-physical at least one group", groups >= 1);
    static VkPhysicalDeviceGroupProperties group[8];
    for (int i = 0; i < 8; i++) {
        group[i].sType = ST_PHYSICAL_DEVICE_GROUP_PROPERTIES;
    }
    if (groups > 8) {
        groups = 8;
    }
    r = enumerate_groups(instance, &groups, group);
    check("V-physical vkEnumeratePhysicalDeviceGroups", r == VK_SUCCESS || r == VK_INCOMPLETE);
    int found = 0;
    for (uint32_t g = 0; g < groups; g++) {
        for (uint32_t i = 0; i < group[g].physicalDeviceCount && i < 32; i++) {
            found |= group[g].physicalDevices[i] == physical;
        }
    }
    check("V-physical the first device is in a group", found);

    static VkPhysicalDeviceProperties props;
    get_properties(physical, &props);
    printf("observe device %s type %u api %u.%u.%u vendor 0x%x\n", props.head.deviceName, props.head.deviceType,
           VK_API_VERSION_MAJOR(props.head.apiVersion), VK_API_VERSION_MINOR(props.head.apiVersion),
           VK_API_VERSION_PATCH(props.head.apiVersion), props.head.vendorID);
    check("V-physical device name", props.head.deviceName[0] != 0);
    check("V-physical device version at least 1.1", props.head.apiVersion >= VK_MAKE_API_VERSION(0, 1, 1, 0));
    check("V-physical device version at most 1.4.363", props.head.apiVersion <= VK_MAKE_API_VERSION(0, 1, 4, 363));
    static VkPhysicalDeviceProperties2 props2;
    props2.sType = ST_PHYSICAL_DEVICE_PROPERTIES_2;
    get_properties2(physical, &props2);
    expect("V-physical properties2 version", props2.properties.head.apiVersion, props.head.apiVersion);
    check("V-physical properties2 name", strcmp(props2.properties.head.deviceName, props.head.deviceName) == 0);

    uint32_t families = 0;
    get_queue_families(physical, &families, NULL);
    check("V-physical queue families", families >= 1);
    static VkQueueFamilyProperties family[32];
    if (families > 32) {
        families = 32;
    }
    get_queue_families(physical, &families, family);
    uint32_t compute_family = UINT32_MAX;
    for (uint32_t i = 0; i < families; i++) {
        if ((family[i].queueFlags & 2) && compute_family == UINT32_MAX) {  // VK_QUEUE_COMPUTE_BIT
            compute_family = i;
        }
    }
    check("V-physical a compute queue family", compute_family != UINT32_MAX);
    static VkPhysicalDeviceMemoryProperties memory;
    get_memory_properties(physical, &memory);
    check("V-physical memory types", memory.memoryTypeCount >= 1 && memory.memoryTypeCount <= 32);
    if (compute_family == UINT32_MAX || fails) {
        return fails;
    }

    // V-device
    uint32_t device_layers = 99;
    expect("V-device vkEnumerateDeviceLayerProperties", enumerate_device_layers(physical, &device_layers, NULL),
           VK_SUCCESS);
    expect("V-device layer count", device_layers, 0);
    n = 0;
    expect("V-device extension count", enumerate_device_extensions(physical, NULL, &n, NULL), VK_SUCCESS);
    if (n > 512) {
        n = 512;
    }
    r = enumerate_device_extensions(physical, NULL, &n, ext);
    check("V-device vkEnumerateDeviceExtensionProperties", r == VK_SUCCESS || r == VK_INCOMPLETE);
    printf("observe %u device extensions\n", n);
    check_not_offered("V-device device extensions", ext, n);
    float priority = 1.0f;
    VkDeviceQueueCreateInfo queue_info = {ST_DEVICE_QUEUE_CREATE_INFO, NULL, 0, compute_family, 1, &priority};
    VkDispatchable device = 0;
    {
        const char *fd = "VK_KHR_external_memory_fd";
        VkDeviceCreateInfo bad = {ST_DEVICE_CREATE_INFO, NULL, 0, 1, &queue_info, 0, NULL, 1, &fd, NULL};
        expect("V-device vkCreateDevice with VK_KHR_external_memory_fd", create_device(physical, &bad, NULL, &device),
               VK_ERROR_EXTENSION_NOT_PRESENT);
    }
    VkDeviceCreateInfo device_info = {ST_DEVICE_CREATE_INFO, NULL, 0, 1, &queue_info, 0, NULL, 0, NULL, NULL};
    r = create_device(physical, &device_info, NULL, &device);
    expect("V-device vkCreateDevice", r, VK_SUCCESS);
    if (r != VK_SUCCESS) {
        destroy_instance(instance, NULL);
        return fails;
    }
    check("V-device vkGetDeviceProcAddr is NULL for vkCreateInstance", gdpa(device, "vkCreateInstance") == NULL);
    check("V-device vkGetDeviceProcAddr is NULL for an instance command",
          gdpa(device, "vkEnumeratePhysicalDevices") == NULL);
    check("V-device vkGetDeviceProcAddr is NULL for an unknown name", gdpa(device, "vkNotACommand") == NULL);
    check("V-device vkGetDeviceProcAddr(vkCmdDispatch) is the export",
          (FARPROC)gdpa(device, "vkCmdDispatch") == GetProcAddress(dll, "vkCmdDispatch"));
    check("V-device vkGetDeviceProcAddr(itself)", (uintptr_t)gdpa(device, "vkGetDeviceProcAddr") == (uintptr_t)gdpa);

    LOAD(PFN_DestroyHandle, destroy_device, device, gdpa, "vkDestroyDevice");
    LOAD(PFN_GetDeviceQueue, get_device_queue, device, gdpa, "vkGetDeviceQueue");
    LOAD(PFN_Create, create_buffer, device, gdpa, "vkCreateBuffer");
    LOAD(PFN_Destroy, destroy_buffer, device, gdpa, "vkDestroyBuffer");
    LOAD(PFN_GetBufferMemoryRequirements, get_buffer_requirements, device, gdpa, "vkGetBufferMemoryRequirements");
    LOAD(PFN_Create, allocate_memory, device, gdpa, "vkAllocateMemory");
    LOAD(PFN_Destroy, free_memory, device, gdpa, "vkFreeMemory");
    LOAD(PFN_BindBufferMemory, bind_buffer_memory, device, gdpa, "vkBindBufferMemory");
    LOAD(PFN_MapMemory, map_memory, device, gdpa, "vkMapMemory");
    LOAD(PFN_UnmapMemory, unmap_memory, device, gdpa, "vkUnmapMemory");
    LOAD(PFN_Create, create_shader_module, device, gdpa, "vkCreateShaderModule");
    LOAD(PFN_Destroy, destroy_shader_module, device, gdpa, "vkDestroyShaderModule");
    LOAD(PFN_Create, create_set_layout, device, gdpa, "vkCreateDescriptorSetLayout");
    LOAD(PFN_Destroy, destroy_set_layout, device, gdpa, "vkDestroyDescriptorSetLayout");
    LOAD(PFN_Create, create_pipeline_layout, device, gdpa, "vkCreatePipelineLayout");
    LOAD(PFN_Destroy, destroy_pipeline_layout, device, gdpa, "vkDestroyPipelineLayout");
    LOAD(PFN_CreateComputePipelines, create_compute_pipelines, device, gdpa, "vkCreateComputePipelines");
    LOAD(PFN_Destroy, destroy_pipeline, device, gdpa, "vkDestroyPipeline");
    LOAD(PFN_Create, create_descriptor_pool, device, gdpa, "vkCreateDescriptorPool");
    LOAD(PFN_Destroy, destroy_descriptor_pool, device, gdpa, "vkDestroyDescriptorPool");
    LOAD(PFN_AllocateDescriptorSets, allocate_descriptor_sets, device, gdpa, "vkAllocateDescriptorSets");
    LOAD(PFN_UpdateDescriptorSets, update_descriptor_sets, device, gdpa, "vkUpdateDescriptorSets");
    LOAD(PFN_Create, create_command_pool, device, gdpa, "vkCreateCommandPool");
    LOAD(PFN_Destroy, destroy_command_pool, device, gdpa, "vkDestroyCommandPool");
    LOAD(PFN_AllocateCommandBuffers, allocate_command_buffers, device, gdpa, "vkAllocateCommandBuffers");
    LOAD(PFN_FreeCommandBuffers, free_command_buffers, device, gdpa, "vkFreeCommandBuffers");
    LOAD(PFN_BeginCommandBuffer, begin_command_buffer, device, gdpa, "vkBeginCommandBuffer");
    LOAD(PFN_EndCommandBuffer, end_command_buffer, device, gdpa, "vkEndCommandBuffer");
    LOAD(PFN_CmdBindPipeline, cmd_bind_pipeline, device, gdpa, "vkCmdBindPipeline");
    LOAD(PFN_CmdBindDescriptorSets, cmd_bind_descriptor_sets, device, gdpa, "vkCmdBindDescriptorSets");
    LOAD(PFN_CmdDispatch, cmd_dispatch, device, gdpa, "vkCmdDispatch");
    LOAD(PFN_CmdPipelineBarrier, cmd_pipeline_barrier, device, gdpa, "vkCmdPipelineBarrier");
    LOAD(PFN_CmdSetLineWidth, cmd_set_line_width, device, gdpa, "vkCmdSetLineWidth");
    LOAD(PFN_CmdSetDepthBias, cmd_set_depth_bias, device, gdpa, "vkCmdSetDepthBias");
    LOAD(PFN_Create, create_fence, device, gdpa, "vkCreateFence");
    LOAD(PFN_Destroy, destroy_fence, device, gdpa, "vkDestroyFence");
    LOAD(PFN_GetFenceStatus, get_fence_status, device, gdpa, "vkGetFenceStatus");
    LOAD(PFN_QueueSubmit, queue_submit, device, gdpa, "vkQueueSubmit");
    LOAD(PFN_WaitForFences, wait_for_fences, device, gdpa, "vkWaitForFences");
    LOAD(PFN_HandleOnly, device_wait_idle, device, gdpa, "vkDeviceWaitIdle");
    if (fails) {
        return fails;
    }
    VkDispatchable queue = 0;
    get_device_queue(device, compute_family, 0, &queue);
    check("V-device vkGetDeviceQueue", queue != 0);

    // V-compute
    VkBufferCreateInfo buffer_info = {ST_BUFFER_CREATE_INFO, NULL, 0, ELEMENTS * 4, 0x20 /* STORAGE_BUFFER */, 0, 0,
                                      NULL};
    VkHandle buffer = 0;
    expect("V-compute vkCreateBuffer", create_buffer(device, &buffer_info, NULL, &buffer), VK_SUCCESS);
    VkMemoryRequirements req = {0};
    get_buffer_requirements(device, buffer, &req);
    check("V-compute buffer requirements", req.size >= ELEMENTS * 4 && req.memoryTypeBits != 0);
    uint32_t type = UINT32_MAX;
    for (uint32_t i = 0; i < memory.memoryTypeCount && type == UINT32_MAX; i++) {
        uint32_t want = 0x2 | 0x4;  // HOST_VISIBLE | HOST_COHERENT
        if ((req.memoryTypeBits & (1u << i)) && (memory.memoryTypes[i].propertyFlags & want) == want) {
            type = i;
        }
    }
    check("V-compute a host-visible coherent memory type", type != UINT32_MAX);
    if (type == UINT32_MAX) {
        return fails;
    }
    VkMemoryAllocateInfo alloc = {ST_MEMORY_ALLOCATE_INFO, NULL, req.size, type};
    VkHandle mem = 0;
    expect("V-compute vkAllocateMemory", allocate_memory(device, &alloc, NULL, &mem), VK_SUCCESS);
    expect("V-compute vkBindBufferMemory", bind_buffer_memory(device, buffer, mem, 0), VK_SUCCESS);
    uint32_t *data = NULL;
    expect("V-compute vkMapMemory", map_memory(device, mem, 0, VK_WHOLE_SIZE, 0, (void **)&data), VK_SUCCESS);
    check("V-compute a mapped pointer", data != NULL);
    if (!data) {
        return fails;
    }
    for (int i = 0; i < ELEMENTS; i++) {
        data[i] = 0xdeadbeef;
    }

    VkShaderModuleCreateInfo shader_info = {ST_SHADER_MODULE_CREATE_INFO, NULL, 0, sizeof SHADER, SHADER};
    VkHandle shader = 0;
    expect("V-compute vkCreateShaderModule", create_shader_module(device, &shader_info, NULL, &shader), VK_SUCCESS);
    VkDescriptorSetLayoutBinding binding = {0, 7 /* STORAGE_BUFFER */, 1, 0x20 /* COMPUTE */, NULL};
    VkDescriptorSetLayoutCreateInfo set_layout_info = {ST_DESCRIPTOR_SET_LAYOUT_CREATE_INFO, NULL, 0, 1, &binding};
    VkHandle set_layout = 0;
    expect("V-compute vkCreateDescriptorSetLayout", create_set_layout(device, &set_layout_info, NULL, &set_layout),
           VK_SUCCESS);
    VkPipelineLayoutCreateInfo layout_info = {ST_PIPELINE_LAYOUT_CREATE_INFO, NULL, 0, 1, &set_layout, 0, NULL};
    VkHandle layout = 0;
    expect("V-compute vkCreatePipelineLayout", create_pipeline_layout(device, &layout_info, NULL, &layout),
           VK_SUCCESS);
    VkComputePipelineCreateInfo pipeline_info = {
        ST_COMPUTE_PIPELINE_CREATE_INFO,
        NULL,
        0,
        {ST_PIPELINE_SHADER_STAGE_CREATE_INFO, NULL, 0, 0x20 /* COMPUTE */, shader, "main", NULL},
        layout,
        0,
        -1};
    VkHandle pipeline = 0;
    expect("V-compute vkCreateComputePipelines",
           create_compute_pipelines(device, 0, 1, &pipeline_info, NULL, &pipeline), VK_SUCCESS);
    VkDescriptorPoolSize pool_size = {7, 1};
    VkDescriptorPoolCreateInfo pool_info = {ST_DESCRIPTOR_POOL_CREATE_INFO, NULL, 0, 1, 1, &pool_size};
    VkHandle descriptor_pool = 0;
    expect("V-compute vkCreateDescriptorPool", create_descriptor_pool(device, &pool_info, NULL, &descriptor_pool),
           VK_SUCCESS);
    VkDescriptorSetAllocateInfo set_info = {ST_DESCRIPTOR_SET_ALLOCATE_INFO, NULL, descriptor_pool, 1, &set_layout};
    VkHandle set = 0;
    expect("V-compute vkAllocateDescriptorSets", allocate_descriptor_sets(device, &set_info, &set), VK_SUCCESS);
    VkDescriptorBufferInfo buffer_desc = {buffer, 0, VK_WHOLE_SIZE};
    VkWriteDescriptorSet write = {ST_WRITE_DESCRIPTOR_SET, NULL, set, 0, 0, 1, 7, NULL, &buffer_desc, NULL};
    update_descriptor_sets(device, 1, &write, 0, NULL);

    VkCommandPoolCreateInfo command_pool_info = {ST_COMMAND_POOL_CREATE_INFO, NULL, 0, compute_family};
    VkHandle command_pool = 0;
    expect("V-compute vkCreateCommandPool", create_command_pool(device, &command_pool_info, NULL, &command_pool),
           VK_SUCCESS);
    VkCommandBufferAllocateInfo cb_info = {ST_COMMAND_BUFFER_ALLOCATE_INFO, NULL, command_pool, 0, 1};
    VkDispatchable cb = 0;
    expect("V-compute vkAllocateCommandBuffers", allocate_command_buffers(device, &cb_info, &cb), VK_SUCCESS);
    VkCommandBufferBeginInfo begin = {ST_COMMAND_BUFFER_BEGIN_INFO, NULL, 1 /* ONE_TIME_SUBMIT */, NULL};
    expect("V-compute vkBeginCommandBuffer", begin_command_buffer(cb, &begin), VK_SUCCESS);
    // V-float: the family also does graphics on every driver this case
    // meets (lavapipe's one family); the state is never used.
    if (family[compute_family].queueFlags & 1) {  // VK_QUEUE_GRAPHICS_BIT
        cmd_set_line_width(cb, 1.0f);
        cmd_set_depth_bias(cb, 0.0f, 0.0f, 0.5f);
    } else {
        printf("observe V-float skipped: the compute family has no graphics\n");
    }
    cmd_bind_pipeline(cb, 1 /* COMPUTE */, pipeline);
    cmd_bind_descriptor_sets(cb, 1, layout, 0, 1, &set, 0, NULL);
    cmd_dispatch(cb, ELEMENTS, 1, 1);
    VkMemoryBarrier barrier = {ST_MEMORY_BARRIER, NULL, 0x40 /* SHADER_WRITE */, 0x2000 /* HOST_READ */};
    cmd_pipeline_barrier(cb, 0x800 /* COMPUTE_SHADER */, 0x4000 /* HOST */, 0, 1, &barrier, 0, NULL, 0, NULL);
    expect("V-compute vkEndCommandBuffer", end_command_buffer(cb), VK_SUCCESS);
    VkFenceCreateInfo fence_info = {ST_FENCE_CREATE_INFO, NULL, 0};
    VkHandle fence = 0;
    expect("V-compute vkCreateFence", create_fence(device, &fence_info, NULL, &fence), VK_SUCCESS);
    VkSubmitInfo submit = {ST_SUBMIT_INFO, NULL, 0, NULL, NULL, 1, &cb, 0, NULL};
    expect("V-compute vkQueueSubmit", queue_submit(queue, 1, &submit, fence), VK_SUCCESS);
    expect("V-compute vkWaitForFences", wait_for_fences(device, 1, &fence, 1, 10000000000ull), VK_SUCCESS);
    expect("V-compute vkGetFenceStatus", get_fence_status(device, fence), VK_SUCCESS);
    int wrong = 0;
    for (int i = 0; i < ELEMENTS; i++) {
        if (data[i] != (uint32_t)(3 * i + 7)) {
            if (wrong++ < 4) {
                printf("FAIL V-compute data[%d] got 0x%x want %d\n", i, data[i], 3 * i + 7);
            }
        }
    }
    if (wrong) {
        printf("FAIL V-compute %d of %d elements wrong\n", wrong, ELEMENTS);
        fails++;
    }
    check("V-compute no debug callback", callback_calls == 0);

    // V-debug
    static const char *const debug_commands[] = {
        "vkCreateDebugUtilsMessengerEXT", "vkDestroyDebugUtilsMessengerEXT", "vkSubmitDebugUtilsMessageEXT",
        "vkSetDebugUtilsObjectNameEXT",   "vkSetDebugUtilsObjectTagEXT",     "vkCmdBeginDebugUtilsLabelEXT",
        "vkCmdEndDebugUtilsLabelEXT",     "vkCmdInsertDebugUtilsLabelEXT",   "vkQueueBeginDebugUtilsLabelEXT",
        "vkQueueEndDebugUtilsLabelEXT",   "vkQueueInsertDebugUtilsLabelEXT",
    };
    {
        LOAD(PFN_Create, create_messenger, instance, gipa, "vkCreateDebugUtilsMessengerEXT");
        LOAD(PFN_Destroy, destroy_messenger, instance, gipa, "vkDestroyDebugUtilsMessengerEXT");
        LOAD(PFN_SubmitDebugUtilsMessage, submit_message, instance, gipa, "vkSubmitDebugUtilsMessageEXT");
        LOAD(PFN_SetDebugUtilsObject, set_name, instance, gipa, "vkSetDebugUtilsObjectNameEXT");
        LOAD(PFN_SetDebugUtilsObject, set_tag, device, gdpa, "vkSetDebugUtilsObjectTagEXT");
        LOAD(PFN_BeginLabel, cmd_begin, device, gdpa, "vkCmdBeginDebugUtilsLabelEXT");
        LOAD(PFN_BeginLabel, cmd_insert, device, gdpa, "vkCmdInsertDebugUtilsLabelEXT");
        LOAD(PFN_EndLabel, cmd_end, device, gdpa, "vkCmdEndDebugUtilsLabelEXT");
        LOAD(PFN_BeginLabel, queue_begin, device, gdpa, "vkQueueBeginDebugUtilsLabelEXT");
        LOAD(PFN_BeginLabel, queue_insert, device, gdpa, "vkQueueInsertDebugUtilsLabelEXT");
        LOAD(PFN_EndLabel, queue_end, device, gdpa, "vkQueueEndDebugUtilsLabelEXT");
        if (fails) {
            return fails;
        }
        check("V-debug vkGetDeviceProcAddr is NULL for vkCreateDebugUtilsMessengerEXT",
              gdpa(device, "vkCreateDebugUtilsMessengerEXT") == NULL);
        VkHandle first = 0, other = 0;
        expect("V-debug vkCreateDebugUtilsMessengerEXT", create_messenger(instance, &messenger, NULL, &first),
               VK_SUCCESS);
        expect("V-debug a second messenger", create_messenger(instance, &messenger, NULL, &other), VK_SUCCESS);
        check("V-debug two messengers, two handles", first != 0 && other != 0 && first != other);

        // VkObjectType: DEVICE 3, QUEUE 4, BUFFER 9, the messenger's.
        const struct {
            const char *what;
            uint32_t type;
            uint64_t handle;
        } objects[] = {
            {"the device", 3, device}, {"the queue", 4, queue}, {"the buffer", 9, buffer},
            {"a messenger", 1000128000, first},
        };
        for (size_t i = 0; i < sizeof objects / sizeof objects[0]; i++) {
            VkDebugUtilsObjectNameInfoEXT name = {ST_DEBUG_UTILS_OBJECT_NAME_INFO_EXT, NULL, objects[i].type,
                                                  objects[i].handle, objects[i].what};
            VkDebugUtilsObjectTagInfoEXT tag = {ST_DEBUG_UTILS_OBJECT_TAG_INFO_EXT, NULL, objects[i].type,
                                                objects[i].handle, 7, 4, "tag"};
            VkResult named = set_name(device, &name), tagged = set_tag(device, &tag);
            if (named != VK_SUCCESS || tagged != VK_SUCCESS) {
                printf("FAIL V-debug %s: name %d tag %d\n", objects[i].what, named, tagged);
                fails++;
            }
        }

        VkDebugUtilsLabelEXT label = {ST_DEBUG_UTILS_LABEL_EXT, NULL, "a label", {1.0f, 0.5f, 0.0f, 1.0f}};
        VkDispatchable labelled = 0;
        expect("V-debug a command buffer", allocate_command_buffers(device, &cb_info, &labelled), VK_SUCCESS);
        expect("V-debug vkBeginCommandBuffer", begin_command_buffer(labelled, &begin), VK_SUCCESS);
        cmd_begin(labelled, &label);
        cmd_insert(labelled, &label);
        cmd_end(labelled);
        expect("V-debug vkEndCommandBuffer", end_command_buffer(labelled), VK_SUCCESS);
        queue_begin(queue, &label);
        submit.pCommandBuffers = &labelled;
        expect("V-debug vkQueueSubmit", queue_submit(queue, 1, &submit, 0), VK_SUCCESS);
        queue_insert(queue, &label);
        queue_end(queue);
        expect("V-debug vkDeviceWaitIdle", device_wait_idle(device), VK_SUCCESS);
        free_command_buffers(device, command_pool, 1, &labelled);

        VkDebugUtilsMessengerCallbackDataEXT message = {ST_DEBUG_UTILS_MESSENGER_CALLBACK_DATA_EXT};
        message.pMessageIdName = "m10";
        message.pMessage = "a message of the program's own";
        submit_message(instance, 0x1000 /* ERROR */, 1 /* GENERAL */, &message);
        check("V-debug a messenger does not fire", callback_calls == 0);
        destroy_messenger(instance, first, NULL);
        destroy_messenger(instance, other, NULL);
        destroy_messenger(instance, 0, NULL);
    }

    // V-handle
    {
        PFN_vkVoidFunction raw = gdpa(device, "vkDeviceWaitIdle");
        PFN_HandleOnly wait_idle = (PFN_HandleOnly)raw;
        // A device command reads its handle's first word (the loader's
        // dispatch key) in vulkan-1.dll, so the unknown device is readable
        // memory with a key no device has; an unreadable one faults there.
        static const uint64_t not_a_device[2] = {0x1234567800ull, 0};
        expect("V-handle an unknown device", wait_idle((VkDispatchable)not_a_device), VK_ERROR_UNKNOWN);
        uint32_t c = 0;
        expect("V-handle an unknown instance", enumerate_physical_devices((VkDispatchable)0x1234567800ull, &c, NULL),
               VK_ERROR_UNKNOWN);
    }

    // V-teardown
    expect("V-teardown vkDeviceWaitIdle", device_wait_idle(device), VK_SUCCESS);
    unmap_memory(device, mem);
    destroy_fence(device, fence, NULL);
    free_command_buffers(device, command_pool, 1, &cb);
    destroy_command_pool(device, command_pool, NULL);
    destroy_descriptor_pool(device, descriptor_pool, NULL);
    destroy_pipeline(device, pipeline, NULL);
    destroy_pipeline_layout(device, layout, NULL);
    destroy_set_layout(device, set_layout, NULL);
    destroy_shader_module(device, shader, NULL);
    destroy_buffer(device, buffer, NULL);
    free_memory(device, mem, NULL);
    destroy_device(device, NULL);
    expect("V-teardown the device is gone", device_wait_idle(device),
           VK_ERROR_UNKNOWN);
    destroy_instance(instance, NULL);
    uint32_t c = 0;
    expect("V-teardown the instance is gone", enumerate_physical_devices(instance, &c, NULL),
           VK_ERROR_UNKNOWN);
    VkDispatchable second = 0;
    const char *win32 = "VK_KHR_win32_surface";
    info.pNext = NULL;
    info.enabledExtensionCount = 0;
    if (win32_offered) {
        info.enabledExtensionCount = 1;
        info.ppEnabledExtensionNames = &win32;
    }
    expect("V-teardown a second instance", create_instance(&info, NULL, &second), VK_SUCCESS);
    if (second) {
        c = 0;
        expect("V-teardown its devices", enumerate_physical_devices(second, &c, NULL), VK_SUCCESS);
        check("V-teardown its device count", c >= 1);
        for (size_t i = 0; i < sizeof debug_commands / sizeof debug_commands[0]; i++) {
            if (gipa(second, debug_commands[i]) != NULL) {
                printf("FAIL V-debug %s without VK_EXT_debug_utils\n", debug_commands[i]);
                fails++;
            }
        }
        if (win32_offered) {
            PFN_vkVoidFunction raw = gipa(second, "vkCreateWin32SurfaceKHR");
            check("V-teardown vkCreateWin32SurfaceKHR once enabled",
                  raw != NULL && (FARPROC)raw == GetProcAddress(dll, "vkCreateWin32SurfaceKHR"));
            PFN_Create create_surface = (PFN_Create)raw;
            // VkWin32SurfaceCreateInfoKHR: sType, pNext, flags, hinstance, hwnd.
            struct {
                uint32_t sType;
                const void *pNext;
                uint32_t flags;
                HINSTANCE hinstance;
                HWND hwnd;
            } surface_info = {ST_WIN32_SURFACE_CREATE_INFO_KHR, NULL, 0, GetModuleHandleA(NULL), NULL};
            VkHandle surface = 0;
            if (create_surface) {
                expect("V-teardown vkCreateWin32SurfaceKHR on no window",
                       create_surface(second, &surface_info, NULL, &surface), VK_ERROR_INITIALIZATION_FAILED);
            }
            PFN_Win32PresentationSupport support =
                (PFN_Win32PresentationSupport)gipa(second, "vkGetPhysicalDeviceWin32PresentationSupportKHR");
            check("V-handle vkGetPhysicalDeviceWin32PresentationSupportKHR once enabled", support != NULL);
            if (support) {
                check("V-handle a VkBool32 command on an unknown handle is VK_FALSE",
                      support((VkDispatchable)0x1234567800ull, 0) == 0);
            }
        }
        destroy_instance(second, NULL);
    }
    check("V-teardown no debug callback", callback_calls == 0);
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
