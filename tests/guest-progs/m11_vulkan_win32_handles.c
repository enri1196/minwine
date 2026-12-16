// level: crt
//
// M11, D938: Vulkan's Win32 external handles, served by minwine over the
// host driver's file descriptors. The program loads vulkan-1.dll at run
// time, as vkd3d-proton and DXVK do, and shares memory and a timeline
// semaphore between two Vulkan objects of one device through NT handles.
//
//   check W-offer     the device offers VK_KHR_external_memory_win32 and
//                     VK_KHR_external_semaphore_win32 (when the host has
//                     the fd ones: else the case says so and stops), never
//                     the fd ones; vkGetDeviceProcAddr answers their commands
//   check W-props     vkGetPhysicalDeviceExternalBufferProperties: an
//                     OPAQUE_WIN32 buffer is exportable and importable and
//                     compatible with the D3D types; a dma-buf is not
//                     supported (no features)
//   check W-memory    host-visible memory allocated exportable, named;
//                     vkGetMemoryWin32HandleKHR gives an NT handle; a second
//                     allocation imports it, and another imports by name;
//                     what one maps the others show; DuplicateHandle and
//                     CloseHandle on the handle; a handle of another object
//                     or none is VK_ERROR_INVALID_EXTERNAL_HANDLE
//   check W-kmt       the same through a KMT (global) handle, which is not
//                     an NT handle
//   check W-fence     a timeline semaphore exported as a D3D12 fence and
//                     imported into another: a value signalled on one
//                     (vkSignalSemaphore, and vkQueueSubmit with
//                     VkD3D12FenceSubmitInfoKHR) is the other's counter
//
// The Vulkan rules are the specification's ("doc"); the handles' NT side
// and the KMT values are minwine's (D938, "inferred"). No native run: a
// Windows driver's handles are its own. Self-checking (D49): "FAIL <what>"
// for each difference and the failure count as the exit code. The host
// needs a Vulkan driver with VK_KHR_external_memory_fd and
// VK_KHR_external_semaphore_fd (RADV, lavapipe).
//
// No Vulkan header: the types below are written from the specification,
// x86-64 only; every handle is a uint64_t.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef int32_t VkResult;
typedef uint64_t VkHandle;
typedef void (*PFN_vkVoidFunction)(void);

#define VK_SUCCESS 0
#define VK_ERROR_INVALID_EXTERNAL_HANDLE (-1000072003)
#define VK_MAKE_API_VERSION(variant, major, minor, patch)                                                            \
    ((((uint32_t)(variant)) << 29) | (((uint32_t)(major)) << 22) | (((uint32_t)(minor)) << 12) | ((uint32_t)(patch)))

enum {
    ST_APPLICATION_INFO = 0,
    ST_INSTANCE_CREATE_INFO = 1,
    ST_DEVICE_QUEUE_CREATE_INFO = 2,
    ST_DEVICE_CREATE_INFO = 3,
    ST_SUBMIT_INFO = 4,
    ST_MEMORY_ALLOCATE_INFO = 5,
    ST_SEMAPHORE_CREATE_INFO = 9,
    ST_PHYSICAL_DEVICE_EXTERNAL_BUFFER_INFO = 1000071002,
    ST_EXTERNAL_BUFFER_PROPERTIES = 1000071003,
    ST_EXPORT_MEMORY_ALLOCATE_INFO = 1000072002,
    ST_IMPORT_MEMORY_WIN32_HANDLE_INFO_KHR = 1000073000,
    ST_EXPORT_MEMORY_WIN32_HANDLE_INFO_KHR = 1000073001,
    ST_MEMORY_GET_WIN32_HANDLE_INFO_KHR = 1000073003,
    ST_EXPORT_SEMAPHORE_CREATE_INFO = 1000077000,
    ST_IMPORT_SEMAPHORE_WIN32_HANDLE_INFO_KHR = 1000078000,
    ST_D3D12_FENCE_SUBMIT_INFO_KHR = 1000078002,
    ST_SEMAPHORE_GET_WIN32_HANDLE_INFO_KHR = 1000078003,
    ST_PHYSICAL_DEVICE_TIMELINE_SEMAPHORE_FEATURES = 1000207000,
    ST_SEMAPHORE_TYPE_CREATE_INFO = 1000207002,
    ST_SEMAPHORE_SIGNAL_INFO = 1000207005,
};

// VkExternalMemoryHandleTypeFlagBits and the semaphore ones.
#define OPAQUE_WIN32 0x2u
#define OPAQUE_WIN32_KMT 0x4u
#define D3D11_TEXTURE 0x8u
#define D3D12_RESOURCE 0x40u
#define DMA_BUF 0x200u
#define D3D12_FENCE 0x8u
// VkExternalMemoryFeatureFlagBits.
#define EXPORTABLE 0x2u
#define IMPORTABLE 0x4u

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
    void *pNext;
    uint32_t timelineSemaphore;
} VkPhysicalDeviceTimelineSemaphoreFeatures;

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
    uint32_t usage;
    uint32_t handleType;
} VkPhysicalDeviceExternalBufferInfo;

typedef struct {
    uint32_t sType;
    void *pNext;
    uint32_t externalMemoryFeatures;
    uint32_t exportFromImportedHandleTypes;
    uint32_t compatibleHandleTypes;
} VkExternalBufferProperties;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint64_t allocationSize;
    uint32_t memoryTypeIndex;
} VkMemoryAllocateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t handleTypes;
} VkExportInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    const SECURITY_ATTRIBUTES *pAttributes;
    uint32_t dwAccess;
    const WCHAR *name;
} VkExportWin32HandleInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t handleType;
    HANDLE handle;
    const WCHAR *name;
} VkImportMemoryWin32HandleInfoKHR;

typedef struct {
    uint32_t sType;
    const void *pNext;
    VkHandle object;
    uint32_t handleType;
} VkGetWin32HandleInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t semaphoreType;
    uint64_t initialValue;
} VkSemaphoreTypeCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
} VkSemaphoreCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    VkHandle semaphore;
    uint32_t flags;
    uint32_t handleType;
    HANDLE handle;
    const WCHAR *name;
} VkImportSemaphoreWin32HandleInfoKHR;

typedef struct {
    uint32_t sType;
    const void *pNext;
    VkHandle semaphore;
    uint64_t value;
} VkSemaphoreSignalInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t waitSemaphoreValuesCount;
    const uint64_t *pWaitSemaphoreValues;
    uint32_t signalSemaphoreValuesCount;
    const uint64_t *pSignalSemaphoreValues;
} VkD3D12FenceSubmitInfoKHR;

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

typedef PFN_vkVoidFunction (*PFN_GetProcAddr)(VkHandle, const char *);
typedef VkResult (*PFN_CreateInstance)(const VkInstanceCreateInfo *, const void *, VkHandle *);
typedef void (*PFN_DestroyHandle)(VkHandle, const void *);
typedef VkResult (*PFN_EnumeratePhysicalDevices)(VkHandle, uint32_t *, VkHandle *);
typedef void (*PFN_GetPhysicalDeviceQueueFamilyProperties)(VkHandle, uint32_t *, VkQueueFamilyProperties *);
typedef void (*PFN_GetPhysicalDeviceMemoryProperties)(VkHandle, VkPhysicalDeviceMemoryProperties *);
typedef VkResult (*PFN_EnumerateDeviceExtensionProperties)(VkHandle, const char *, uint32_t *,
                                                           VkExtensionProperties *);
typedef void (*PFN_GetExternalBufferProperties)(VkHandle, const VkPhysicalDeviceExternalBufferInfo *,
                                                VkExternalBufferProperties *);
typedef VkResult (*PFN_CreateDevice)(VkHandle, const VkDeviceCreateInfo *, const void *, VkHandle *);
typedef void (*PFN_GetDeviceQueue)(VkHandle, uint32_t, uint32_t, VkHandle *);
typedef VkResult (*PFN_Create)(VkHandle, const void *, const void *, VkHandle *);
typedef void (*PFN_Destroy)(VkHandle, VkHandle, const void *);
typedef VkResult (*PFN_MapMemory)(VkHandle, VkHandle, uint64_t, uint64_t, uint32_t, void **);
typedef void (*PFN_UnmapMemory)(VkHandle, VkHandle);
typedef VkResult (*PFN_GetWin32Handle)(VkHandle, const VkGetWin32HandleInfo *, HANDLE *);
typedef VkResult (*PFN_ImportSemaphore)(VkHandle, const VkImportSemaphoreWin32HandleInfoKHR *);
typedef VkResult (*PFN_SignalSemaphore)(VkHandle, const VkSemaphoreSignalInfo *);
typedef VkResult (*PFN_GetCounterValue)(VkHandle, VkHandle, uint64_t *);
typedef VkResult (*PFN_QueueSubmit)(VkHandle, uint32_t, const VkSubmitInfo *, VkHandle);
typedef VkResult (*PFN_QueueWaitIdle)(VkHandle);

#define SIZE 65536

static int fails;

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

static int has_extension(const VkExtensionProperties *list, uint32_t n, const char *name) {
    for (uint32_t i = 0; i < n; i++) {
        if (strcmp(list[i].extensionName, name) == 0) {
            return 1;
        }
    }
    return 0;
}

#define LOAD(type, var, owner, gpa, name)                                                                              \
    type var = (type)(gpa)(owner, name);                                                                               \
    check("address of " name, var != NULL)

// The device and the commands the checks use.
static VkHandle device;
static uint32_t host_visible = UINT32_MAX;
static PFN_Create allocate_memory;
static PFN_Destroy free_memory;
static PFN_MapMemory map_memory;
static PFN_UnmapMemory unmap_memory;
static PFN_GetWin32Handle get_memory_handle;

// Memory allocated with `next` in its chain; 0 on failure (`*r` says why).
static VkHandle allocate(const void *next, VkResult *r) {
    VkMemoryAllocateInfo info = {ST_MEMORY_ALLOCATE_INFO, next, SIZE, host_visible};
    VkHandle memory = 0;
    *r = allocate_memory(device, &info, NULL, &memory);
    return *r == VK_SUCCESS ? memory : 0;
}

// Memory imported from `handle` or `name`; checks that it shows `word` at
// its start.
static VkHandle import_and_read(const char *what, uint32_t type, HANDLE handle, const WCHAR *name, uint32_t word) {
    VkImportMemoryWin32HandleInfoKHR import = {ST_IMPORT_MEMORY_WIN32_HANDLE_INFO_KHR, NULL, type, handle, name};
    VkResult r;
    VkHandle memory = allocate(&import, &r);
    printf("observe %s import %d\n", what, r);
    check(what, r == VK_SUCCESS && memory != 0);
    if (!memory) {
        return 0;
    }
    void *p = NULL;
    expect(what, map_memory(device, memory, 0, SIZE, 0, &p), VK_SUCCESS);
    if (p) {
        expect(what, *(volatile uint32_t *)p, word);
        unmap_memory(device, memory);
    }
    return memory;
}

static VkHandle import_semaphore(PFN_Create create_semaphore, PFN_ImportSemaphore import, uint32_t type,
                                 HANDLE handle, VkResult *r) {
    VkSemaphoreTypeCreateInfo timeline = {ST_SEMAPHORE_TYPE_CREATE_INFO, NULL, 1, 0};
    VkSemaphoreCreateInfo info = {ST_SEMAPHORE_CREATE_INFO, &timeline, 0};
    VkHandle s = 0;
    *r = create_semaphore(device, &info, NULL, &s);
    if (*r != VK_SUCCESS) {
        return 0;
    }
    VkImportSemaphoreWin32HandleInfoKHR i = {ST_IMPORT_SEMAPHORE_WIN32_HANDLE_INFO_KHR, NULL, s, 0, type, handle, NULL};
    *r = import(device, &i);
    return s;
}

int main(void) {
    HMODULE dll = LoadLibraryA("vulkan-1.dll");
    check("LoadLibraryA(vulkan-1.dll)", dll != NULL);
    if (!dll) {
        return fails;
    }
    PFN_GetProcAddr gipa = (PFN_GetProcAddr)GetProcAddress(dll, "vkGetInstanceProcAddr");
    PFN_GetProcAddr gdpa = (PFN_GetProcAddr)GetProcAddress(dll, "vkGetDeviceProcAddr");
    LOAD(PFN_CreateInstance, create_instance, 0, gipa, "vkCreateInstance");
    if (fails) {
        return fails;
    }
    VkApplicationInfo app = {ST_APPLICATION_INFO, NULL, "minwine", 1, NULL, 0, VK_MAKE_API_VERSION(0, 1, 2, 0)};
    VkInstanceCreateInfo info = {ST_INSTANCE_CREATE_INFO, NULL, 0, &app, 0, NULL, 0, NULL};
    VkHandle instance = 0;
    VkResult r = create_instance(&info, NULL, &instance);
    expect("vkCreateInstance", r, VK_SUCCESS);
    if (r != VK_SUCCESS) {
        printf("observe no Vulkan driver on the host\n");
        return fails;
    }
    LOAD(PFN_DestroyHandle, destroy_instance, instance, gipa, "vkDestroyInstance");
    LOAD(PFN_EnumeratePhysicalDevices, enumerate_physical_devices, instance, gipa, "vkEnumeratePhysicalDevices");
    LOAD(PFN_GetPhysicalDeviceQueueFamilyProperties, get_queue_families, instance, gipa,
         "vkGetPhysicalDeviceQueueFamilyProperties");
    LOAD(PFN_GetPhysicalDeviceMemoryProperties, get_memory_properties, instance, gipa,
         "vkGetPhysicalDeviceMemoryProperties");
    LOAD(PFN_EnumerateDeviceExtensionProperties, enumerate_device_extensions, instance, gipa,
         "vkEnumerateDeviceExtensionProperties");
    LOAD(PFN_GetExternalBufferProperties, get_buffer_properties, instance, gipa,
         "vkGetPhysicalDeviceExternalBufferProperties");
    LOAD(PFN_CreateDevice, create_device, instance, gipa, "vkCreateDevice");
    if (fails) {
        return fails;
    }
    uint32_t count = 1;
    VkHandle physical = 0;
    r = enumerate_physical_devices(instance, &count, &physical);
    check("a physical device", (r == VK_SUCCESS || r == 5) && physical != 0);
    if (!physical) {
        return fails;
    }

    // W-offer
    static VkExtensionProperties ext[512];
    uint32_t n = 512;
    r = enumerate_device_extensions(physical, NULL, &n, ext);
    check("W-offer vkEnumerateDeviceExtensionProperties", r == VK_SUCCESS || r == 5);
    int memory_win32 = has_extension(ext, n, "VK_KHR_external_memory_win32");
    int semaphore_win32 = has_extension(ext, n, "VK_KHR_external_semaphore_win32");
    printf("observe memory_win32 %d semaphore_win32 %d fence_win32 %d\n", memory_win32, semaphore_win32,
           has_extension(ext, n, "VK_KHR_external_fence_win32"));
    check("W-offer no fd extension", !has_extension(ext, n, "VK_KHR_external_memory_fd") &&
                                         !has_extension(ext, n, "VK_KHR_external_semaphore_fd"));
    if (!memory_win32 || !semaphore_win32) {
        printf("observe the host driver has no VK_KHR_external_memory_fd or semaphore_fd: nothing to share\n");
        destroy_instance(instance, NULL);
        return fails;
    }

    // W-props
    VkPhysicalDeviceExternalBufferInfo buffer_info = {ST_PHYSICAL_DEVICE_EXTERNAL_BUFFER_INFO, NULL, 0, 0x3,
                                                      OPAQUE_WIN32};
    VkExternalBufferProperties buffer_props = {ST_EXTERNAL_BUFFER_PROPERTIES, NULL, 0, 0, 0};
    get_buffer_properties(physical, &buffer_info, &buffer_props);
    printf("observe OPAQUE_WIN32 buffer features 0x%x compatible 0x%x\n", buffer_props.externalMemoryFeatures,
           buffer_props.compatibleHandleTypes);
    check("W-props an OPAQUE_WIN32 buffer is exportable and importable",
          (buffer_props.externalMemoryFeatures & (EXPORTABLE | IMPORTABLE)) == (EXPORTABLE | IMPORTABLE));
    check("W-props compatible with OPAQUE_WIN32 and D3D12_RESOURCE",
          (buffer_props.compatibleHandleTypes & (OPAQUE_WIN32 | D3D12_RESOURCE)) == (OPAQUE_WIN32 | D3D12_RESOURCE));
    check("W-props never the host's fd or dma-buf", (buffer_props.compatibleHandleTypes & (0x1 | DMA_BUF)) == 0);
    buffer_info.handleType = DMA_BUF;
    buffer_props.externalMemoryFeatures = 0x77;
    get_buffer_properties(physical, &buffer_info, &buffer_props);
    expect("W-props a dma-buf has no features", buffer_props.externalMemoryFeatures, 0);

    // The device: a queue, both extensions, timeline semaphores.
    static VkQueueFamilyProperties family[32];
    uint32_t families = 32;
    get_queue_families(physical, &families, family);
    static VkPhysicalDeviceMemoryProperties memory_props;
    get_memory_properties(physical, &memory_props);
    for (uint32_t i = 0; i < memory_props.memoryTypeCount && host_visible == UINT32_MAX; i++) {
        if ((memory_props.memoryTypes[i].propertyFlags & 0x6) == 0x6) {  // host-visible, coherent
            host_visible = i;
        }
    }
    check("a host-visible coherent memory type", host_visible != UINT32_MAX);
    float priority = 1.0f;
    VkDeviceQueueCreateInfo queue_info = {ST_DEVICE_QUEUE_CREATE_INFO, NULL, 0, 0, 1, &priority};
    VkPhysicalDeviceTimelineSemaphoreFeatures timeline = {ST_PHYSICAL_DEVICE_TIMELINE_SEMAPHORE_FEATURES, NULL, 1};
    const char *names[] = {"VK_KHR_external_memory_win32", "VK_KHR_external_semaphore_win32"};
    VkDeviceCreateInfo device_info = {ST_DEVICE_CREATE_INFO, &timeline, 0, 1, &queue_info, 0, NULL, 2, names, NULL};
    r = create_device(physical, &device_info, NULL, &device);
    expect("vkCreateDevice with the Win32 extensions", r, VK_SUCCESS);
    if (r != VK_SUCCESS || host_visible == UINT32_MAX) {
        destroy_instance(instance, NULL);
        return fails;
    }
    LOAD(PFN_DestroyHandle, destroy_device, device, gdpa, "vkDestroyDevice");
    LOAD(PFN_GetDeviceQueue, get_device_queue, device, gdpa, "vkGetDeviceQueue");
    allocate_memory = (PFN_Create)gdpa(device, "vkAllocateMemory");
    free_memory = (PFN_Destroy)gdpa(device, "vkFreeMemory");
    map_memory = (PFN_MapMemory)gdpa(device, "vkMapMemory");
    unmap_memory = (PFN_UnmapMemory)gdpa(device, "vkUnmapMemory");
    get_memory_handle = (PFN_GetWin32Handle)gdpa(device, "vkGetMemoryWin32HandleKHR");
    check("W-offer vkGetMemoryWin32HandleKHR", get_memory_handle != NULL);
    check("W-offer vkGetMemoryWin32HandlePropertiesKHR", gdpa(device, "vkGetMemoryWin32HandlePropertiesKHR") != NULL);
    check("W-offer vkGetMemoryFdKHR is NULL", gdpa(device, "vkGetMemoryFdKHR") == NULL);
    LOAD(PFN_GetWin32Handle, get_semaphore_handle, device, gdpa, "vkGetSemaphoreWin32HandleKHR");
    LOAD(PFN_ImportSemaphore, import_semaphore_handle, device, gdpa, "vkImportSemaphoreWin32HandleKHR");
    LOAD(PFN_Create, create_semaphore, device, gdpa, "vkCreateSemaphore");
    LOAD(PFN_Destroy, destroy_semaphore, device, gdpa, "vkDestroySemaphore");
    LOAD(PFN_SignalSemaphore, signal_semaphore, device, gdpa, "vkSignalSemaphore");
    LOAD(PFN_GetCounterValue, counter_value, device, gdpa, "vkGetSemaphoreCounterValue");
    LOAD(PFN_QueueSubmit, queue_submit, device, gdpa, "vkQueueSubmit");
    LOAD(PFN_QueueWaitIdle, queue_wait_idle, device, gdpa, "vkQueueWaitIdle");
    if (fails || !allocate_memory || !free_memory || !map_memory || !unmap_memory || !get_memory_handle) {
        destroy_device(device, NULL);
        destroy_instance(instance, NULL);
        return fails;
    }
    VkHandle queue = 0;
    get_device_queue(device, 0, 0, &queue);

    // W-memory
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    VkExportWin32HandleInfo export_win32 = {ST_EXPORT_MEMORY_WIN32_HANDLE_INFO_KHR, NULL, &sa, 0,
                                            L"minwine-vulkan-heap"};
    VkExportInfo export = {ST_EXPORT_MEMORY_ALLOCATE_INFO, &export_win32, OPAQUE_WIN32 | D3D12_RESOURCE};
    VkHandle shared = allocate(&export, &r);
    expect("W-memory vkAllocateMemory exportable", r, VK_SUCCESS);
    void *p = NULL;
    if (shared) {
        expect("W-memory vkMapMemory", map_memory(device, shared, 0, SIZE, 0, &p), VK_SUCCESS);
    }
    if (p) {
        *(volatile uint32_t *)p = 0x5EED1234;
    }
    HANDLE handle = NULL;
    VkGetWin32HandleInfo get = {ST_MEMORY_GET_WIN32_HANDLE_INFO_KHR, NULL, shared, OPAQUE_WIN32};
    expect("W-memory vkGetMemoryWin32HandleKHR", get_memory_handle(device, &get, &handle), VK_SUCCESS);
    check("W-memory an NT handle", handle != NULL && handle != INVALID_HANDLE_VALUE);
    DWORD flags = 0;
    check("W-memory GetHandleInformation", GetHandleInformation(handle, &flags));
    expect("W-memory the handle is inheritable (bInheritHandle)", flags & HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    HANDLE again = NULL;
    get.handleType = D3D12_RESOURCE;
    expect("W-memory a second handle, as a D3D12 resource", get_memory_handle(device, &get, &again), VK_SUCCESS);
    check("W-memory a new handle", again != NULL && again != handle);
    get.handleType = OPAQUE_WIN32_KMT;
    HANDLE none = NULL;
    check("W-memory a type not exported is refused", get_memory_handle(device, &get, &none) != VK_SUCCESS);
    HANDLE dup = NULL;
    check("W-memory DuplicateHandle",
          DuplicateHandle(GetCurrentProcess(), handle, GetCurrentProcess(), &dup, 0, FALSE, DUPLICATE_SAME_ACCESS));
    check("W-memory CloseHandle of the first", CloseHandle(handle));
    VkHandle imported = import_and_read("W-memory import from the duplicate", OPAQUE_WIN32, dup, NULL, 0x5EED1234);
    VkHandle by_name =
        import_and_read("W-memory import by name", D3D12_RESOURCE, NULL, L"Local\\minwine-vulkan-heap", 0x5EED1234);
    // A write through an import shows in the exporter's mapping.
    if (imported && p) {
        void *q = NULL;
        if (map_memory(device, imported, 0, SIZE, 0, &q) == VK_SUCCESS && q) {
            ((volatile uint32_t *)q)[1] = 0xC0FFEE;
            unmap_memory(device, imported);
        }
        expect("W-memory a write through the import", ((volatile uint32_t *)p)[1], 0xC0FFEE);
    }
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    VkImportMemoryWin32HandleInfoKHR bad = {ST_IMPORT_MEMORY_WIN32_HANDLE_INFO_KHR, NULL, OPAQUE_WIN32, event, NULL};
    allocate(&bad, &r);
    expect("W-memory an event's handle", r, VK_ERROR_INVALID_EXTERNAL_HANDLE);
    bad.handle = (HANDLE)(uintptr_t)0x7FFC;
    allocate(&bad, &r);
    expect("W-memory a handle that is not open", r, VK_ERROR_INVALID_EXTERNAL_HANDLE);
    bad.handle = NULL;
    bad.name = L"minwine-vulkan-absent";
    allocate(&bad, &r);
    expect("W-memory a name of nothing", r, VK_ERROR_INVALID_EXTERNAL_HANDLE);
    CloseHandle(event);
    check("W-memory CloseHandle of the duplicate", CloseHandle(dup));
    check("W-memory CloseHandle of the second", CloseHandle(again));

    // W-kmt
    VkExportInfo export_kmt = {ST_EXPORT_MEMORY_ALLOCATE_INFO, NULL, OPAQUE_WIN32_KMT};
    VkHandle global = allocate(&export_kmt, &r);
    expect("W-kmt vkAllocateMemory exportable", r, VK_SUCCESS);
    void *g = NULL;
    if (global && map_memory(device, global, 0, SIZE, 0, &g) == VK_SUCCESS && g) {
        *(volatile uint32_t *)g = 0x6106A1;
    }
    HANDLE kmt = NULL;
    VkGetWin32HandleInfo get_kmt = {ST_MEMORY_GET_WIN32_HANDLE_INFO_KHR, NULL, global, OPAQUE_WIN32_KMT};
    expect("W-kmt vkGetMemoryWin32HandleKHR", get_memory_handle(device, &get_kmt, &kmt), VK_SUCCESS);
    check("W-kmt a handle value", kmt != NULL);
    check("W-kmt not an NT handle", !GetHandleInformation(kmt, &flags));
    VkHandle kmt_import = import_and_read("W-kmt import", OPAQUE_WIN32_KMT, kmt, NULL, 0x6106A1);

    // W-fence
    VkExportInfo export_fence = {ST_EXPORT_SEMAPHORE_CREATE_INFO, NULL, D3D12_FENCE};
    VkSemaphoreTypeCreateInfo timeline_info = {ST_SEMAPHORE_TYPE_CREATE_INFO, &export_fence, 1, 0};
    VkSemaphoreCreateInfo semaphore_info = {ST_SEMAPHORE_CREATE_INFO, &timeline_info, 0};
    VkHandle fence = 0;
    expect("W-fence vkCreateSemaphore", create_semaphore(device, &semaphore_info, NULL, &fence), VK_SUCCESS);
    HANDLE fence_handle = NULL;
    VkGetWin32HandleInfo get_fence = {ST_SEMAPHORE_GET_WIN32_HANDLE_INFO_KHR, NULL, fence, D3D12_FENCE};
    expect("W-fence vkGetSemaphoreWin32HandleKHR", get_semaphore_handle(device, &get_fence, &fence_handle),
           VK_SUCCESS);
    VkHandle other = import_semaphore(create_semaphore, import_semaphore_handle, D3D12_FENCE, fence_handle, &r);
    expect("W-fence vkImportSemaphoreWin32HandleKHR", r, VK_SUCCESS);
    VkHandle refused =
        import_semaphore(create_semaphore, import_semaphore_handle, D3D12_FENCE, (HANDLE)(uintptr_t)0x7FFC, &r);
    expect("W-fence a handle that is not open", r, VK_ERROR_INVALID_EXTERNAL_HANDLE);
    if (fence && other) {
        VkSemaphoreSignalInfo signal = {ST_SEMAPHORE_SIGNAL_INFO, NULL, fence, 5};
        expect("W-fence vkSignalSemaphore", signal_semaphore(device, &signal), VK_SUCCESS);
        uint64_t value = 0;
        expect("W-fence vkGetSemaphoreCounterValue", counter_value(device, other, &value), VK_SUCCESS);
        expect("W-fence the import sees the value", (long long)value, 5);
        uint64_t nine = 9;
        VkD3D12FenceSubmitInfoKHR values = {ST_D3D12_FENCE_SUBMIT_INFO_KHR, NULL, 0, NULL, 1, &nine};
        VkSubmitInfo submit = {ST_SUBMIT_INFO, &values, 0, NULL, NULL, 0, NULL, 1, &fence};
        expect("W-fence vkQueueSubmit with VkD3D12FenceSubmitInfoKHR", queue_submit(queue, 1, &submit, 0),
               VK_SUCCESS);
        expect("W-fence vkQueueWaitIdle", queue_wait_idle(queue), VK_SUCCESS);
        expect("W-fence vkGetSemaphoreCounterValue after the submit", counter_value(device, other, &value),
               VK_SUCCESS);
        expect("W-fence the import sees the submitted value", (long long)value, 9);
    }
    check("W-fence CloseHandle", CloseHandle(fence_handle));

    // Teardown.
    destroy_semaphore(device, refused, NULL);
    destroy_semaphore(device, other, NULL);
    destroy_semaphore(device, fence, NULL);
    free_memory(device, kmt_import, NULL);
    if (g) {
        unmap_memory(device, global);
    }
    free_memory(device, global, NULL);
    free_memory(device, by_name, NULL);
    free_memory(device, imported, NULL);
    if (p) {
        unmap_memory(device, shared);
    }
    free_memory(device, shared, NULL);
    destroy_device(device, NULL);
    destroy_instance(instance, NULL);
    printf("done, %d failures\n", fails);
    return fails;
}
