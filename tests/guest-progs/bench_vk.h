// The Vulkan command workloads (D827): one command recorded in a loop into
// one primary command buffer, on the first physical device with a graphics
// and compute queue family. vulkan-1.dll is loaded at run time and
// everything else found through vkGetInstanceProcAddr and
// vkGetDeviceProcAddr, as DXVK does. The buffer is ended, reset and begun
// again every BATCH commands (vkEndCommandBuffer's result checked), so the
// driver's memory stays bounded; that overhead is in the timing.
//
// The setup is a compute pipeline (m10_vulkan_headless's shader) bound
// with one storage-buffer descriptor set, so vkCmdDispatch and
// vkCmdBindDescriptorSets are valid; vkCmdSetViewport is dynamic state
// on a graphics-capable buffer. No Vulkan header: the types are from the
// specification, for both widths. Structures are
// statics (zeroed) filled field by field: no memset without a CRT.
//
// The device-command workloads (vk-reset-fences, vk-create-destroy-buffer-view,
// vk-write-resource-descriptors) time one device command, not a recording:
// they use the device, the buffer and the vk_* settings below, and need not
// begin the command buffer. A device the driver cannot create with the
// extensions or features a workload asks for fails as "unsupported".

#include "bench.h"

typedef int VkResult;
typedef unsigned long long VkHandle;
// A dispatchable handle is a pointer, 4 bytes in a 32-bit build (D1165), where
// the commands are __stdcall; x86-64 has one convention.
typedef SIZE_T VkDispatchable;
#define VKAPI __stdcall
typedef void(VKAPI *PFN_vkVoidFunction)(void);

#define BATCH 1000

typedef struct {
    unsigned sType;
    const void *pNext;
    const char *pApplicationName;
    unsigned applicationVersion;
    const char *pEngineName;
    unsigned engineVersion;
    unsigned apiVersion;
} VkApplicationInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    const VkApplicationInfo *pApplicationInfo;
    unsigned enabledLayerCount;
    const char *const *ppEnabledLayerNames;
    unsigned enabledExtensionCount;
    const char *const *ppEnabledExtensionNames;
} VkInstanceCreateInfo;

typedef struct {
    unsigned queueFlags;
    unsigned queueCount;
    unsigned timestampValidBits;
    unsigned minImageTransferGranularity[3];
} VkQueueFamilyProperties;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned queueFamilyIndex;
    unsigned queueCount;
    const float *pQueuePriorities;
} VkDeviceQueueCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned queueCreateInfoCount;
    const VkDeviceQueueCreateInfo *pQueueCreateInfos;
    unsigned enabledLayerCount;
    const char *const *ppEnabledLayerNames;
    unsigned enabledExtensionCount;
    const char *const *ppEnabledExtensionNames;
    const void *pEnabledFeatures;
} VkDeviceCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned long long size;
    unsigned usage;
    unsigned sharingMode;
    unsigned queueFamilyIndexCount;
    const unsigned *pQueueFamilyIndices;
} VkBufferCreateInfo;

typedef struct {
    unsigned long long size;
    unsigned long long alignment;
    unsigned memoryTypeBits;
} VkMemoryRequirements;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned long long allocationSize;
    unsigned memoryTypeIndex;
} VkMemoryAllocateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    SIZE_T codeSize;
    const unsigned *pCode;
} VkShaderModuleCreateInfo;

typedef struct {
    unsigned binding;
    unsigned descriptorType;
    unsigned descriptorCount;
    unsigned stageFlags;
    const VkHandle *pImmutableSamplers;
} VkDescriptorSetLayoutBinding;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned bindingCount;
    const VkDescriptorSetLayoutBinding *pBindings;
} VkDescriptorSetLayoutCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned setLayoutCount;
    const VkHandle *pSetLayouts;
    unsigned pushConstantRangeCount;
    const void *pPushConstantRanges;
} VkPipelineLayoutCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned stage;
    VkHandle module;
    const char *pName;
    const void *pSpecializationInfo;
} VkPipelineShaderStageCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    VkPipelineShaderStageCreateInfo stage;
    VkHandle layout;
    VkHandle basePipelineHandle;
    int basePipelineIndex;
} VkComputePipelineCreateInfo;

typedef struct {
    unsigned type;
    unsigned descriptorCount;
} VkDescriptorPoolSize;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned maxSets;
    unsigned poolSizeCount;
    const VkDescriptorPoolSize *pPoolSizes;
} VkDescriptorPoolCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    VkHandle descriptorPool;
    unsigned descriptorSetCount;
    const VkHandle *pSetLayouts;
} VkDescriptorSetAllocateInfo;

typedef struct {
    VkHandle buffer;
    unsigned long long offset;
    unsigned long long range;
} VkDescriptorBufferInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    VkHandle dstSet;
    unsigned dstBinding;
    unsigned dstArrayElement;
    unsigned descriptorCount;
    unsigned descriptorType;
    const void *pImageInfo;
    const VkDescriptorBufferInfo *pBufferInfo;
    const VkHandle *pTexelBufferView;
} VkWriteDescriptorSet;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    unsigned queueFamilyIndex;
} VkCommandPoolCreateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    VkHandle commandPool;
    unsigned level;
    unsigned commandBufferCount;
} VkCommandBufferAllocateInfo;

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    const void *pInheritanceInfo;
} VkCommandBufferBeginInfo;

typedef struct {
    float x, y, width, height, minDepth, maxDepth;
} VkViewport;

typedef struct {
    unsigned memoryTypeCount;
    struct {
        unsigned propertyFlags;
        unsigned heapIndex;
    } memoryTypes[32];
    unsigned memoryHeapCount;
    struct {
        unsigned long long size;
        unsigned flags;
    } memoryHeaps[16];
} VkPhysicalDeviceMemoryProperties;

typedef PFN_vkVoidFunction (VKAPI *PFN_GetProcAddr)(VkDispatchable, const char *);
typedef VkResult (VKAPI *PFN_CreateInstance)(const VkInstanceCreateInfo *, const void *, VkDispatchable *);
typedef VkResult (VKAPI *PFN_EnumeratePhysicalDevices)(VkDispatchable, unsigned *, VkDispatchable *);
typedef void (VKAPI *PFN_GetQueueFamilies)(VkDispatchable, unsigned *, VkQueueFamilyProperties *);
typedef void (VKAPI *PFN_GetMemoryProperties)(VkDispatchable, VkPhysicalDeviceMemoryProperties *);
typedef VkResult (VKAPI *PFN_CreateDevice)(VkDispatchable, const VkDeviceCreateInfo *, const void *,
                                           VkDispatchable *);
typedef VkResult (VKAPI *PFN_Create)(VkDispatchable, const void *, const void *, VkHandle *);
typedef void (VKAPI *PFN_GetBufferMemoryRequirements)(VkDispatchable, VkHandle, VkMemoryRequirements *);
typedef VkResult (VKAPI *PFN_BindBufferMemory)(VkDispatchable, VkHandle, VkHandle, unsigned long long);
typedef VkResult (VKAPI *PFN_CreateComputePipelines)(VkDispatchable, VkHandle, unsigned,
                                                     const VkComputePipelineCreateInfo *, const void *, VkHandle *);
typedef VkResult (VKAPI *PFN_AllocateDescriptorSets)(VkDispatchable, const VkDescriptorSetAllocateInfo *, VkHandle *);
typedef void (VKAPI *PFN_UpdateDescriptorSets)(VkDispatchable, unsigned, const VkWriteDescriptorSet *, unsigned,
                                               const void *);
typedef VkResult (VKAPI *PFN_AllocateCommandBuffers)(VkDispatchable, const VkCommandBufferAllocateInfo *,
                                                     VkDispatchable *);
typedef VkResult (VKAPI *PFN_BeginCommandBuffer)(VkDispatchable, const VkCommandBufferBeginInfo *);
typedef VkResult (VKAPI *PFN_EndCommandBuffer)(VkDispatchable);
typedef VkResult (VKAPI *PFN_ResetCommandBuffer)(VkDispatchable, unsigned);
typedef void (VKAPI *PFN_CmdBindPipeline)(VkDispatchable, unsigned, VkHandle);
typedef void (VKAPI *PFN_CmdBindDescriptorSets)(VkDispatchable, unsigned, VkHandle, unsigned, unsigned,
                                                const VkHandle *, unsigned, const unsigned *);
typedef void (VKAPI *PFN_CmdDispatch)(VkDispatchable, unsigned, unsigned, unsigned);
typedef void (VKAPI *PFN_CmdSetViewport)(VkDispatchable, unsigned, unsigned, const VkViewport *);

// m10_vulkan_headless's compute shader (SPIR-V 1.0):
//   layout(local_size_x = 1) in;
//   layout(set = 0, binding = 0) buffer B { uint data[]; };
//   void main() { uint i = gl_GlobalInvocationID.x; data[i] = i * 3 + 7; }
static const unsigned SHADER[] = {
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

static VkApplicationInfo app;
static VkInstanceCreateInfo ici;
static VkQueueFamilyProperties families[32];
static VkPhysicalDeviceMemoryProperties memory;
static VkDeviceQueueCreateInfo qci;
static VkDeviceCreateInfo dci;
static VkBufferCreateInfo bci;
static VkMemoryRequirements req;
static VkMemoryAllocateInfo mai;
static VkShaderModuleCreateInfo smci;
static VkDescriptorSetLayoutBinding binding;
static VkDescriptorSetLayoutCreateInfo dslci;
static VkPipelineLayoutCreateInfo plci;
static VkComputePipelineCreateInfo cpci;
static VkDescriptorPoolSize pool_size;
static VkDescriptorPoolCreateInfo dpci;
static VkDescriptorSetAllocateInfo dsai;
static VkDescriptorBufferInfo dbi;
static VkWriteDescriptorSet write;
static VkCommandPoolCreateInfo cpi;
static VkCommandBufferAllocateInfo cbai;
static VkCommandBufferBeginInfo begin_info;
static VkViewport viewport;

// What a workload may set before vk_setup: the API version's minor number,
// the device's extensions and feature chain, the buffer's usage and its
// memory allocation's chain.
static unsigned vk_api_minor = 1;
static const void *vk_device_next;
static const char *const *vk_device_extensions;
static unsigned vk_device_extension_count;
static unsigned vk_buffer_usage = 0x20; // STORAGE_BUFFER
static const void *vk_memory_next;

/// What a workload records: the command buffer and everything bound.
struct vk_bench {
    VkDispatchable cb, instance, physical, device;
    VkHandle layout, set_layout, set, pipeline, buffer, memory;
    PFN_GetProcAddr gipa, gdpa;
    PFN_BeginCommandBuffer begin;
    PFN_EndCommandBuffer end;
    PFN_ResetCommandBuffer reset;
    PFN_CmdBindPipeline bind_pipeline;
    PFN_CmdBindDescriptorSets bind_sets;
    PFN_CmdDispatch dispatch;
    PFN_CmdSetViewport set_viewport;
};

static PFN_vkVoidFunction need(PFN_GetProcAddr get, VkDispatchable h, const char *name) {
    PFN_vkVoidFunction f = get(h, name);
    if (!f)
        bench_fail(name);
    return f;
}

static void vk_check(VkResult r, const char *what) {
    if (r != 0)
        bench_fail(what);
}

/// Instance, device, pipeline and a command buffer in the recording state.
static struct vk_bench vk_setup(void) {
    struct vk_bench b;
    HMODULE dll = LoadLibraryA("vulkan-1.dll");
    if (!dll)
        bench_fail("LoadLibrary(vulkan-1.dll)");
    PFN_GetProcAddr gipa = (PFN_GetProcAddr)(void *)GetProcAddress(dll, "vkGetInstanceProcAddr");
    if (!gipa)
        bench_fail("vkGetInstanceProcAddr");
    app.sType = 0;
    app.apiVersion = (1u << 22) | (vk_api_minor << 12);
    ici.sType = 1;
    ici.pApplicationInfo = &app;
    VkDispatchable instance = 0;
    vk_check(((PFN_CreateInstance)need(gipa, 0, "vkCreateInstance"))(&ici, 0, &instance), "vkCreateInstance");
    VkDispatchable physical[16];
    unsigned count = 16;
    VkResult r = ((PFN_EnumeratePhysicalDevices)need(gipa, instance, "vkEnumeratePhysicalDevices"))(instance, &count,
                                                                                                     physical);
    if ((r != 0 && r != 5) || count == 0)
        bench_fail("vkEnumeratePhysicalDevices");
    PFN_GetQueueFamilies families_of =
        (PFN_GetQueueFamilies)need(gipa, instance, "vkGetPhysicalDeviceQueueFamilyProperties");
    VkDispatchable pd = 0;
    unsigned family = 0;
    for (unsigned d = 0; d < count && !pd; d++) {
        unsigned n = 32;
        families_of(physical[d], &n, families);
        for (unsigned f = 0; f < n; f++) {
            if ((families[f].queueFlags & 3) == 3) {
                pd = physical[d];
                family = f;
                break;
            }
        }
    }
    if (!pd)
        bench_fail("no graphics and compute queue family");
    static const float priority = 1.0f;
    qci.sType = 2;
    qci.queueFamilyIndex = family;
    qci.queueCount = 1;
    qci.pQueuePriorities = &priority;
    dci.sType = 3;
    dci.queueCreateInfoCount = 1;
    dci.pQueueCreateInfos = &qci;
    dci.pNext = vk_device_next;
    dci.enabledExtensionCount = vk_device_extension_count;
    dci.ppEnabledExtensionNames = vk_device_extensions;
    VkDispatchable device = 0;
    r = ((PFN_CreateDevice)need(gipa, instance, "vkCreateDevice"))(pd, &dci, 0, &device);
    if (r == -7 || r == -8) // EXTENSION_NOT_PRESENT, FEATURE_NOT_PRESENT
        bench_fail("unsupported: vkCreateDevice without an extension or feature the workload needs");
    vk_check(r, "vkCreateDevice");
    PFN_GetProcAddr gdpa = (PFN_GetProcAddr)need(gipa, instance, "vkGetDeviceProcAddr");

    // A storage buffer in any memory type it allows.
    bci.sType = 12;
    bci.size = 256;
    bci.usage = vk_buffer_usage;
    VkHandle buffer = 0;
    vk_check(((PFN_Create)need(gdpa, device, "vkCreateBuffer"))(device, &bci, 0, &buffer), "vkCreateBuffer");
    ((PFN_GetBufferMemoryRequirements)need(gdpa, device, "vkGetBufferMemoryRequirements"))(device, buffer, &req);
    ((PFN_GetMemoryProperties)need(gipa, instance, "vkGetPhysicalDeviceMemoryProperties"))(pd, &memory);
    unsigned type = 0;
    while (type < memory.memoryTypeCount && !(req.memoryTypeBits & (1u << type)))
        type++;
    mai.sType = 5;
    mai.allocationSize = req.size;
    mai.memoryTypeIndex = type;
    mai.pNext = vk_memory_next;
    VkHandle mem = 0;
    vk_check(((PFN_Create)need(gdpa, device, "vkAllocateMemory"))(device, &mai, 0, &mem), "vkAllocateMemory");
    vk_check(((PFN_BindBufferMemory)need(gdpa, device, "vkBindBufferMemory"))(device, buffer, mem, 0),
             "vkBindBufferMemory");

    // The pipeline and its descriptor set.
    smci.sType = 16;
    smci.codeSize = sizeof SHADER;
    smci.pCode = SHADER;
    VkHandle module = 0;
    vk_check(((PFN_Create)need(gdpa, device, "vkCreateShaderModule"))(device, &smci, 0, &module),
             "vkCreateShaderModule");
    binding.descriptorType = 7; // STORAGE_BUFFER
    binding.descriptorCount = 1;
    binding.stageFlags = 0x20; // COMPUTE
    dslci.sType = 32;
    dslci.bindingCount = 1;
    dslci.pBindings = &binding;
    VkHandle set_layout = 0;
    vk_check(((PFN_Create)need(gdpa, device, "vkCreateDescriptorSetLayout"))(device, &dslci, 0, &set_layout),
             "vkCreateDescriptorSetLayout");
    plci.sType = 30;
    plci.setLayoutCount = 1;
    plci.pSetLayouts = &set_layout;
    vk_check(((PFN_Create)need(gdpa, device, "vkCreatePipelineLayout"))(device, &plci, 0, &b.layout),
             "vkCreatePipelineLayout");
    cpci.sType = 29;
    cpci.stage.sType = 18;
    cpci.stage.stage = 0x20;
    cpci.stage.module = module;
    cpci.stage.pName = "main";
    cpci.layout = b.layout;
    cpci.basePipelineIndex = -1;
    vk_check(((PFN_CreateComputePipelines)need(gdpa, device, "vkCreateComputePipelines"))(device, 0, 1, &cpci, 0,
                                                                                           &b.pipeline),
             "vkCreateComputePipelines");
    pool_size.type = 7;
    pool_size.descriptorCount = 1;
    dpci.sType = 33;
    dpci.maxSets = 1;
    dpci.poolSizeCount = 1;
    dpci.pPoolSizes = &pool_size;
    VkHandle pool = 0;
    vk_check(((PFN_Create)need(gdpa, device, "vkCreateDescriptorPool"))(device, &dpci, 0, &pool),
             "vkCreateDescriptorPool");
    dsai.sType = 34;
    dsai.descriptorPool = pool;
    dsai.descriptorSetCount = 1;
    dsai.pSetLayouts = &set_layout;
    vk_check(((PFN_AllocateDescriptorSets)need(gdpa, device, "vkAllocateDescriptorSets"))(device, &dsai, &b.set),
             "vkAllocateDescriptorSets");
    dbi.buffer = buffer;
    dbi.range = ~0ull;
    write.sType = 35;
    write.dstSet = b.set;
    write.descriptorCount = 1;
    write.descriptorType = 7;
    write.pBufferInfo = &dbi;
    ((PFN_UpdateDescriptorSets)need(gdpa, device, "vkUpdateDescriptorSets"))(device, 1, &write, 0, 0);

    // One command buffer, recording.
    cpi.sType = 39;
    cpi.flags = 2; // RESET_COMMAND_BUFFER
    cpi.queueFamilyIndex = family;
    VkHandle cmd_pool = 0;
    vk_check(((PFN_Create)need(gdpa, device, "vkCreateCommandPool"))(device, &cpi, 0, &cmd_pool),
             "vkCreateCommandPool");
    cbai.sType = 40;
    cbai.commandPool = cmd_pool;
    cbai.commandBufferCount = 1;
    vk_check(((PFN_AllocateCommandBuffers)need(gdpa, device, "vkAllocateCommandBuffers"))(device, &cbai, &b.cb),
             "vkAllocateCommandBuffers");
    b.begin = (PFN_BeginCommandBuffer)need(gdpa, device, "vkBeginCommandBuffer");
    b.end = (PFN_EndCommandBuffer)need(gdpa, device, "vkEndCommandBuffer");
    b.reset = (PFN_ResetCommandBuffer)need(gdpa, device, "vkResetCommandBuffer");
    b.bind_pipeline = (PFN_CmdBindPipeline)need(gdpa, device, "vkCmdBindPipeline");
    b.bind_sets = (PFN_CmdBindDescriptorSets)need(gdpa, device, "vkCmdBindDescriptorSets");
    b.dispatch = (PFN_CmdDispatch)need(gdpa, device, "vkCmdDispatch");
    b.set_viewport = (PFN_CmdSetViewport)need(gdpa, device, "vkCmdSetViewport");
    begin_info.sType = 42;
    begin_info.flags = 1; // ONE_TIME_SUBMIT
    viewport.width = 1280.0f;
    viewport.height = 720.0f;
    viewport.maxDepth = 1.0f;
    b.instance = instance;
    b.physical = pd;
    b.device = device;
    b.buffer = buffer;
    b.set_layout = set_layout;
    b.memory = mem;
    b.gipa = gipa;
    b.gdpa = gdpa;
    return b;
}

/// Begin the buffer with the pipeline and its set bound.
__attribute__((unused)) static void vk_begin(const struct vk_bench *b) {
    vk_check(b->begin(b->cb, &begin_info), "vkBeginCommandBuffer");
    b->bind_pipeline(b->cb, 1, b->pipeline); // COMPUTE
    b->bind_sets(b->cb, 1, b->layout, 0, 1, &b->set, 0, 0);
}

/// End the buffer (checked) and reset it for the next batch: the batch's
/// commands count as checked.
__attribute__((unused)) static long long vk_rebegin(const struct vk_bench *b, long long batch) {
    vk_check(b->end(b->cb), "vkEndCommandBuffer");
    vk_check(b->reset(b->cb, 0), "vkResetCommandBuffer");
    vk_begin(b);
    return batch;
}
