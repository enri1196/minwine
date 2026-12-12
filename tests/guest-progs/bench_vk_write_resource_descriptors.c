// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `vk-write-resource-descriptors`: one
// vkWriteResourceDescriptorsEXT (VK_EXT_descriptor_heap) writing a
// storage-buffer descriptor for the setup's buffer into host memory, result
// checked; the descriptor write vkd3d-proton makes for D3D12 descriptor
// heaps. Vulkan 1.4, with the descriptorHeap and bufferDeviceAddress
// features. A driver without the extension fails as "unsupported". See
// bench_vk.h.

#include "bench_vk.h"

#define OPERATIONS 200000

typedef struct {
    unsigned sType;
    void *pNext;
    unsigned descriptorHeap;
    unsigned descriptorHeapCaptureReplay;
} VkPhysicalDeviceDescriptorHeapFeaturesEXT;

typedef struct {
    unsigned sType;
    void *pNext;
    unsigned bufferDeviceAddress;
    unsigned bufferDeviceAddressCaptureReplay;
    unsigned bufferDeviceAddressMultiDevice;
} VkPhysicalDeviceBufferDeviceAddressFeatures;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned deviceMask;
} VkMemoryAllocateFlagsInfo;

typedef struct {
    unsigned sType;
    void *pNext;
    unsigned long long samplerHeapAlignment, resourceHeapAlignment, maxSamplerHeapSize, maxResourceHeapSize;
    unsigned long long minSamplerHeapReservedRange, minSamplerHeapReservedRangeWithEmbedded;
    unsigned long long minResourceHeapReservedRange, samplerDescriptorSize, imageDescriptorSize;
    unsigned long long bufferDescriptorSize, samplerDescriptorAlignment, imageDescriptorAlignment;
    unsigned long long bufferDescriptorAlignment, maxPushDataSize, imageCaptureReplayOpaqueDataSize;
    unsigned maxDescriptorHeapEmbeddedSamplers, samplerYcbcrConversionCount;
    unsigned sparseDescriptorHeaps, protectedDescriptorHeaps;
} VkPhysicalDeviceDescriptorHeapPropertiesEXT;

typedef struct {
    unsigned sType;
    void *pNext;
    unsigned char properties[1024]; // VkPhysicalDeviceProperties, with room
} VkPhysicalDeviceProperties2;

typedef struct {
    unsigned sType;
    const void *pNext;
    VkHandle buffer;
} VkBufferDeviceAddressInfo;

typedef struct {
    unsigned long long address;
    unsigned long long size;
} VkDeviceAddressRangeEXT;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned type;
    const VkDeviceAddressRangeEXT *pAddressRange; // VkResourceDescriptorDataEXT
} VkResourceDescriptorInfoEXT;

typedef struct {
    void *address;
    unsigned long long size;
} VkHostAddressRangeEXT;

typedef void (*PFN_GetProperties2)(VkHandle, VkPhysicalDeviceProperties2 *);
typedef unsigned long long (*PFN_GetBufferDeviceAddress)(VkHandle, const VkBufferDeviceAddressInfo *);
typedef VkResult (*PFN_WriteResourceDescriptors)(VkHandle, unsigned, const VkResourceDescriptorInfoEXT *,
                                                 const VkHostAddressRangeEXT *);

static VkPhysicalDeviceDescriptorHeapFeaturesEXT heap_features;
static VkPhysicalDeviceBufferDeviceAddressFeatures address_features;
static VkMemoryAllocateFlagsInfo allocate_flags;
static VkPhysicalDeviceDescriptorHeapPropertiesEXT heap_properties;
static VkPhysicalDeviceProperties2 properties;
static VkBufferDeviceAddressInfo bdai;
static VkDeviceAddressRangeEXT range;
static VkResourceDescriptorInfoEXT info;
static VkHostAddressRangeEXT host;
static unsigned char descriptor[256] __attribute__((aligned(64)));
static const char *const extensions[] = {"VK_EXT_descriptor_heap"};

void entry(void) {
    vk_api_minor = 4;
    heap_features.sType = 1000135009;
    heap_features.descriptorHeap = 1;
    heap_features.pNext = &address_features;
    address_features.sType = 1000257000;
    address_features.bufferDeviceAddress = 1;
    vk_device_next = &heap_features;
    vk_device_extensions = extensions;
    vk_device_extension_count = 1;
    vk_buffer_usage = 0x20 | 0x20000; // STORAGE_BUFFER, SHADER_DEVICE_ADDRESS
    allocate_flags.sType = 1000060000;
    allocate_flags.flags = 2; // DEVICE_ADDRESS
    vk_memory_next = &allocate_flags;
    struct vk_bench b = vk_setup();

    properties.sType = 1000059001;
    properties.pNext = &heap_properties;
    heap_properties.sType = 1000135008;
    ((PFN_GetProperties2)need(b.gipa, b.instance, "vkGetPhysicalDeviceProperties2"))(b.physical, &properties);
    unsigned long long size = heap_properties.bufferDescriptorSize;
    if (size == 0 || size > sizeof descriptor)
        bench_fail("bufferDescriptorSize");
    bdai.sType = 1000244001;
    bdai.buffer = b.buffer;
    range.address =
        ((PFN_GetBufferDeviceAddress)need(b.gdpa, b.device, "vkGetBufferDeviceAddress"))(b.device, &bdai);
    if (range.address == 0)
        bench_fail("vkGetBufferDeviceAddress");
    range.size = 256;
    info.sType = 1000135002;
    info.type = 7; // STORAGE_BUFFER
    info.pAddressRange = &range;
    host.address = descriptor;
    host.size = size;
    PFN_WriteResourceDescriptors write_descriptors =
        (PFN_WriteResourceDescriptors)need(b.gdpa, b.device, "vkWriteResourceDescriptorsEXT");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++)
        checked += write_descriptors(b.device, 1, &info, &host) == 0;
    LONGLONG end = bench_now();
    bench_report("vk-write-resource-descriptors", OPERATIONS, frequency, start, end, checked);
}
