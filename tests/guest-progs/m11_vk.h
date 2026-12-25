// The part of Vulkan the 32-bit Vulkan programs share (D1165 to D1167): the
// types, written from the specification, an instance, a device and a queue,
// and the checks. m11_wow64_vulkan_memory.c, m11_wow64_vulkan_threads.c.
#pragma once
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

#define VKAPI __stdcall
#define VK_ERROR_MEMORY_MAP_FAILED (-5)
#define VK_TIMEOUT 2
#define VK_WHOLE_SIZE (~0ull)

typedef int VkResult;
typedef uint64_t VkHandle;
// A dispatchable handle is a pointer.
typedef uintptr_t VkDispatchable;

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
    uint64_t allocationSize;
    uint32_t memoryTypeIndex;
} VkMemoryAllocateInfo;

// VkFenceCreateInfo, VkCommandPoolCreateInfo without its family.
typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    uint32_t queueFamilyIndex;
} VkSmallCreateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    VkHandle commandPool;
    uint32_t level;
    uint32_t commandBufferCount;
} VkCommandBufferAllocateInfo;

typedef VkResult(VKAPI *Create)(VkDispatchable, const void *, const void *, VkHandle *);
typedef void(VKAPI *Destroy)(VkDispatchable, VkHandle, const void *);
typedef void *(VKAPI *GetProc)(VkDispatchable, const char *);

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

static HMODULE dll;
static GetProc gipa, gdpa;
static VkDispatchable instance, physical, device, queue;
static uint32_t queue_family;
static VkPhysicalDeviceMemoryProperties memory;

static void *instance_command(const char *name) {
    void *f = gipa(instance, name);
    if (!f)
        check(name, 0);
    return f;
}

static void *device_command(const char *name) {
    void *f = gdpa(device, name);
    if (!f)
        check(name, 0);
    return f;
}

// The first physical device's first queue family; 0 on failure.
static int setup(void) {
    dll = LoadLibraryA("vulkan-1.dll");
    gipa = (GetProc)(void *)GetProcAddress(dll, "vkGetInstanceProcAddr");
    check("vulkan-1.dll loads", gipa != NULL);
    if (!gipa)
        return 0;
    VkApplicationInfo app = {0, NULL, "m11_wow64_vulkan", 1, "minwine", 1, 1u << 22 | 1u << 12};
    VkInstanceCreateInfo ii = {1, NULL, 0, &app, 0, NULL, 0, NULL};
    VkResult(VKAPI * create_instance)(const void *, const void *, VkDispatchable *) =
        instance_command("vkCreateInstance");
    check("vkCreateInstance", create_instance && create_instance(&ii, NULL, &instance) == 0 && instance);
    if (fails)
        return 0;
    gdpa = instance_command("vkGetDeviceProcAddr");
    VkResult(VKAPI * devices)(VkDispatchable, uint32_t *, VkDispatchable *) =
        instance_command("vkEnumeratePhysicalDevices");
    uint32_t n = 1;
    devices(instance, &n, &physical);
    check("a physical device", physical != 0);
    if (fails)
        return 0;
    static VkQueueFamilyProperties families[16];
    n = 16;
    void(VKAPI * families_of)(VkDispatchable, uint32_t *, VkQueueFamilyProperties *) =
        instance_command("vkGetPhysicalDeviceQueueFamilyProperties");
    families_of(physical, &n, families);
    void(VKAPI * memory_of)(VkDispatchable, VkPhysicalDeviceMemoryProperties *) =
        instance_command("vkGetPhysicalDeviceMemoryProperties");
    memory_of(physical, &memory);
    static const float priority = 1.0f;
    VkDeviceQueueCreateInfo qi = {2, NULL, 0, 0, 1, &priority};
    VkDeviceCreateInfo di = {3, NULL, 0, 1, &qi, 0, NULL, 0, NULL, NULL};
    VkResult(VKAPI * create_device)(VkDispatchable, const void *, const void *, VkDispatchable *) =
        instance_command("vkCreateDevice");
    check("vkCreateDevice", create_device(physical, &di, NULL, &device) == 0 && device);
    if (fails)
        return 0;
    void(VKAPI * get_queue)(VkDispatchable, uint32_t, uint32_t, VkDispatchable *) =
        device_command("vkGetDeviceQueue");
    get_queue(device, queue_family, 0, &queue);
    check("vkGetDeviceQueue", queue != 0);
    return !fails;
}

static void teardown(void) {
    void(VKAPI * destroy_device)(VkDispatchable, const void *) = device_command("vkDestroyDevice");
    destroy_device(device, NULL);
    void(VKAPI * destroy_instance)(VkDispatchable, const void *) = instance_command("vkDestroyInstance");
    destroy_instance(instance, NULL);
}
