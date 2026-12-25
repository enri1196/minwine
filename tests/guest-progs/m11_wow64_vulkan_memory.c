// arch: x86
// level: crt
//
// M11, D1166 to D1168 and D1179: Vulkan's mapped memory and handles in a 32-bit
// process, on whatever driver the host has.
//
//   exports   the DLL's exports have their undecorated names; the version is
//             1.1 or more; a name no command has is NULL; no device extension
//             for video, which has no conversion, is offered (rule, D1168)
//   maps      a mapping is an address of the program: committed, read and
//             write, MEM_MAPPED (rule: no Windows run shows the type), which
//             VirtualFree refuses and VirtualAlloc does not take; the offset
//             of a map is in the address; what was written is there in the
//             next mapping
//   leaks     10,000 maps and unmaps, of whole objects and of parts, leave
//             the free address space as it was; so do freeing mapped memory
//             and destroying a device with memory left, and maps of 64 KiB of
//             a 64 MiB object (D1168)
//   full      without address space vkMapMemory is VK_ERROR_MEMORY_MAP_FAILED
//             or, where memory takes its range when allocated,
//             vkAllocateMemory fails; with space again both work (rule)
//   sparse    where the driver has no placed maps, memory is the program's own
//             pages and nothing of sparse memory is offered or taken (rule,
//             D1179); where sparse binding is offered, it works: what the
//             device writes to two sparse buffers is in the memory bound to
//             them
//   shared    memory exported as an opaque handle is imported with the size
//             it was allocated with, a page's multiple or not, and is the
//             same memory; a driver without the extension skips it
//   handles   a queue is the same at each look; a command buffer that was
//             freed is another when allocated next
//
// Self-checking (oracle = no). No addresses are printed.
#include "m11_vk.h"

static Create allocate_memory;
static Destroy free_memory;
static VkResult(VKAPI *map)(VkDispatchable, VkHandle, uint64_t, uint64_t, uint32_t, void **);
static void(VKAPI *unmap)(VkDispatchable, VkHandle);

// The free bytes of the address space, and the largest free range's.
static uint64_t free_bytes(void) {
    uint64_t sum = 0;
    MEMORY_BASIC_INFORMATION i;
    for (char *at = NULL; VirtualQuery(at, &i, sizeof i) == sizeof i; at = (char *)i.BaseAddress + i.RegionSize) {
        if (i.State == MEM_FREE)
            sum += i.RegionSize;
        if ((uintptr_t)i.BaseAddress + i.RegionSize < (uintptr_t)i.BaseAddress)
            break;
    }
    return sum;
}

static uint32_t coherent_type(void) {
    for (uint32_t t = 0; t < memory.memoryTypeCount; t++)
        if ((memory.memoryTypes[t].propertyFlags & 6) == 6)
            return t;
    return 0;
}

static VkHandle allocate(uint64_t size) {
    VkMemoryAllocateInfo info = {5, NULL, size, coherent_type()};
    VkHandle m = 0;
    return allocate_memory(device, &info, NULL, &m) == 0 ? m : 0;
}

static struct {
    char name[256];
    uint32_t version;
} extensions[1024];
static uint32_t extension_count;

static int offered(const char *name) {
    for (uint32_t i = 0; i < extension_count; i++)
        if (!strcmp(extensions[i].name, name))
            return 1;
    return 0;
}

static void exports(void) {
    VkResult(VKAPI * version)(uint32_t *) = (void *)GetProcAddress(dll, "vkEnumerateInstanceVersion");
    uint32_t v = 0;
    check("vkEnumerateInstanceVersion", version && version(&v) == 0 && v >= (1u << 22 | 1u << 12));
    check("vkGetInstanceProcAddr answers the export", gipa(0, "vkEnumerateInstanceVersion") == (void *)version);
    check("no such command", gipa(instance, "vkNoSuchCommand") == NULL && gdpa(device, "vkNoSuchCommand") == NULL);
    check("no decorated export", GetProcAddress(dll, "vkCreateInstance@12") == NULL);
    // Commands of extensions that only minwine enabled.
    uint32_t n = 1024;
    VkResult(VKAPI * list)(VkDispatchable, const char *, uint32_t *, void *) =
        instance_command("vkEnumerateDeviceExtensionProperties");
    int listed = list(physical, NULL, &n, extensions) == 0 && n > 0, video = 0;
    extension_count = listed ? n : 0;
    for (uint32_t i = 0; i < extension_count; i++)
        video |= strstr(extensions[i].name, "_video_") != NULL;
    check("no video extension (rule)", listed && !video);
    check("nor its commands (rule)", gipa(instance, "vkGetPhysicalDeviceVideoCapabilitiesKHR") == NULL);
    check("vkMapMemory2KHR is not the program's", gdpa(device, "vkMapMemory2KHR") == NULL);
}

static void maps(void) {
    VkHandle m = allocate(0x23000);
    check("vkAllocateMemory", m != 0);
    char *p = NULL;
    check("vkMapMemory", map(device, m, 0, VK_WHOLE_SIZE, 0, (void **)&p) == 0 && p);
    if (!p)
        return;
    MEMORY_BASIC_INFORMATION i;
    check("VirtualQuery of a mapping", VirtualQuery(p + 0x1000, &i, sizeof i) == sizeof i && i.State == MEM_COMMIT &&
                                           i.Protect == PAGE_READWRITE && i.AllocationBase == (void *)p);
    check("its type (rule)", i.Type == MEM_MAPPED);
    check("VirtualFree refuses it", !VirtualFree(p, 0, MEM_RELEASE));
    check("VirtualAlloc does not take it", VirtualAlloc(p, 0x1000, MEM_RESERVE, PAGE_READWRITE) == NULL);
    for (int k = 0; k < 0x23000; k += 4)
        *(int *)(p + k) = k * 7;
    unmap(device, m);
    char *q = NULL;
    // An offset that is no multiple of anything the driver asks for.
    check("vkMapMemory at an offset", map(device, m, 0x1234, 0x2100, 0, (void **)&q) == 0 && q);
    int same = q != NULL;
    for (int k = 0; same && k < 0x2100; k += 4)
        same = *(int *)(q + k) == (0x1234 + k) * 7;
    check("what was written is there", same);
    unmap(device, m);
    check("an unmapped range is free or another's",
          VirtualQuery(p, &i, sizeof i) == sizeof i && (i.State == MEM_FREE || i.AllocationBase != (void *)p ||
                                                        i.Type == MEM_MAPPED));
    free_memory(device, m, NULL);
}

static void leaks(void) {
    VkHandle m = allocate(0x40000);
    char *p = NULL;
    map(device, m, 0, VK_WHOLE_SIZE, 0, (void **)&p);
    unmap(device, m);
    uint64_t before = free_bytes();
    int ok = 1;
    for (int i = 0; ok && i < 10000; i++) {
        uint64_t offset = i % 2 ? 0 : (i % 61) * 0x1010ull;
        ok = map(device, m, offset, i % 2 ? VK_WHOLE_SIZE : 0x100, 0, (void **)&p) == 0;
        if (ok) {
            *(volatile int *)p = i;
            unmap(device, m);
        }
    }
    check("10,000 maps", ok);
    uint64_t after = free_bytes();
    check("their address space is free again", before == after);
    if (before != after)
        printf("  %u KiB before, %u KiB after\n", (unsigned)(before >> 10), (unsigned)(after >> 10));
    free_memory(device, m, NULL);
    before = free_bytes();
    for (int i = 0; ok && i < 200; i++) {
        VkHandle n = allocate(0x10000);
        ok = n && map(device, n, 0, VK_WHOLE_SIZE, 0, (void **)&p) == 0;
        free_memory(device, n, NULL);
    }
    after = free_bytes();
    check("freeing mapped memory", ok);
    check("frees its address space", before == after);
    before = free_bytes();
    VkHandle large = allocate(0x4000000);
    uint64_t allocated = free_bytes();
    ok = large != 0;
    for (int i = 0; ok && i < 100; i++) {
        ok = map(device, large, i * 0x90000ull, 0x10000, 0, (void **)&p) == 0;
        if (ok) {
            p[0] = p[0xFFFF] = (char)i;
            unmap(device, large);
        }
    }
    check("64 KiB at a time of 64 MiB", ok);
    check("each gives back what it took", free_bytes() == allocated);
    free_memory(device, large, NULL);
    check("and the object the rest", free_bytes() == before);
}

static void full(void) {
    enum { SIZE = 0x100000 };
    static void *taken[0x10000];
    int n = 0;
    VkHandle m = allocate(SIZE);
    check("vkAllocateMemory with address space left", m != 0);
    if (!m)
        return;
    // Every free range of the size or more, largest first.
    for (SIZE_T size = 0x40000000; size >= SIZE / 2; size /= 2)
        for (void *p; n < 0x10000 && (p = VirtualAlloc(NULL, size, MEM_RESERVE, PAGE_NOACCESS)); n++)
            taken[n] = p;
    char *p = NULL;
    VkResult r = map(device, m, 0, VK_WHOLE_SIZE, 0, (void **)&p);
    VkHandle other = 0;
    if (r == 0) {
        unmap(device, m);
        other = allocate(SIZE);
    }
    check("no address space left (rule)", r == VK_ERROR_MEMORY_MAP_FAILED || (r == 0 && !other));
    while (n)
        VirtualFree(taken[--n], 0, MEM_RELEASE);
    check("and there again", map(device, m, 0, VK_WHOLE_SIZE, 0, (void **)&p) == 0);
    unmap(device, m);
    free_memory(device, m, NULL);
    if (other)
        free_memory(device, other, NULL);
}

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t flags;
    uint64_t size;
    uint32_t usage, sharingMode, queueFamilyIndexCount;
    const uint32_t *pQueueFamilyIndices;
} VkBufferCreateInfo;

typedef struct {
    uint64_t resourceOffset, size;
    VkHandle memory;
    uint64_t memoryOffset;
    uint32_t flags;
} VkSparseMemoryBind;

typedef struct {
    VkHandle buffer;
    uint32_t bindCount;
    const VkSparseMemoryBind *pBinds;
} VkSparseBufferMemoryBindInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t waitSemaphoreCount;
    const VkHandle *pWaitSemaphores;
    uint32_t bufferBindCount;
    const VkSparseBufferMemoryBindInfo *pBufferBinds;
    uint32_t imageOpaqueBindCount;
    const void *pImageOpaqueBinds;
    uint32_t imageBindCount;
    const void *pImageBinds;
    uint32_t signalSemaphoreCount;
    const VkHandle *pSignalSemaphores;
} VkBindSparseInfo;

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
    uint32_t features[55];
} VkPhysicalDeviceFeatures2;

// sparseBinding to sparseResidencyAliased.
enum { SPARSE_FIRST = 44, SPARSE_END = 53 };

// A device of its own; `device` is what the helpers use.
static VkResult another_device(const void *features, uint32_t names, const char *const *name, uint32_t family) {
    static const float priority = 1.0f;
    VkDeviceQueueCreateInfo qi = {2, NULL, 0, family, 1, &priority};
    VkDeviceCreateInfo di = {3, NULL, 0, 1, &qi, 0, NULL, names, name, features};
    VkResult(VKAPI * create)(VkDispatchable, const void *, const void *, VkDispatchable *) =
        instance_command("vkCreateDevice");
    return create(physical, &di, NULL, &device);
}

static void destroy_device(void) {
    ((void(VKAPI *)(VkDispatchable, const void *))device_command("vkDestroyDevice"))(device, NULL);
}

// The device fills two sparse buffers, each with memory of its own.
static void sparse_buffers(uint32_t family) {
    VkDispatchable q = 0, cb = 0;
    ((void(VKAPI *)(VkDispatchable, uint32_t, uint32_t, VkDispatchable *))device_command("vkGetDeviceQueue"))(
        device, family, 0, &q);
    VkSmallCreateInfo pi = {39, NULL, 0, family};
    VkHandle pool = 0;
    ((Create)device_command("vkCreateCommandPool"))(device, &pi, NULL, &pool);
    VkCommandBufferAllocateInfo bi = {40, NULL, pool, 0, 1};
    ((VkResult(VKAPI *)(VkDispatchable, const void *, VkDispatchable *))device_command("vkAllocateCommandBuffers"))(
        device, &bi, &cb);
    VkSmallCreateInfo begin = {42, NULL, 0, 0};
    ((VkResult(VKAPI *)(VkDispatchable, const void *))device_command("vkBeginCommandBuffer"))(cb, &begin);
    void(VKAPI * fill)(VkDispatchable, VkHandle, uint64_t, uint64_t, uint32_t) = device_command("vkCmdFillBuffer");
    VkResult(VKAPI * bind)(VkDispatchable, uint32_t, const VkBindSparseInfo *, VkHandle) =
        device_command("vkQueueBindSparse");
    VkResult(VKAPI * idle)(VkDispatchable) = device_command("vkDeviceWaitIdle");
    enum { SIZE = 0x10000 };
    VkHandle buffers[2] = {0}, memories[2] = {0};
    volatile uint32_t *p[2] = {0};
    int ok = q && cb && fill && bind;
    for (int i = 0; ok && i < 2; i++) {
        VkBufferCreateInfo info = {12, NULL, 1, SIZE, 2, 0, 0, NULL};
        ok &= ((Create)device_command("vkCreateBuffer"))(device, &info, NULL, &buffers[i]) == 0;
        memories[i] = allocate(SIZE);
        ok &= memories[i] && map(device, memories[i], 0, VK_WHOLE_SIZE, 0, (void **)&p[i]) == 0;
        VkSparseMemoryBind b = {0, SIZE, memories[i], 0, 0};
        VkSparseBufferMemoryBindInfo of = {buffers[i], 1, &b};
        VkBindSparseInfo all = {7, NULL, 0, NULL, 1, &of, 0, NULL, 0, NULL, 0, NULL};
        ok = ok && bind(q, 1, &all, 0) == 0 && idle(device) == 0;
        if (ok)
            fill(cb, buffers[i], 0, VK_WHOLE_SIZE, 0x11111111u * (i + 1));
    }
    check("two sparse buffers have memory", ok);
    VkResult end = ((VkResult(VKAPI *)(VkDispatchable))device_command("vkEndCommandBuffer"))(cb);
    VkSubmitInfo submit = {4, NULL, 0, NULL, NULL, 1, &cb, 0, NULL};
    ok = ok && end == 0 &&
         ((VkResult(VKAPI *)(VkDispatchable, uint32_t, const void *, VkHandle))device_command("vkQueueSubmit"))(
             q, 1, &submit, 0) == 0 &&
         idle(device) == 0;
    for (int i = 0; ok && i < 2; i++)
        for (int k = 0; k < SIZE / 4; k += 64)
            ok &= p[i][k] == 0x11111111u * (i + 1);
    check("what the device wrote is in it", ok);
    for (int i = 0; i < 2; i++) {
        ((Destroy)device_command("vkDestroyBuffer"))(device, buffers[i], NULL);
        free_memory(device, memories[i], NULL);
    }
    ((Destroy)device_command("vkDestroyCommandPool"))(device, pool, NULL);
}

static void sparse(void) {
    static uint32_t features[55];
    ((void(VKAPI *)(VkDispatchable, uint32_t *))instance_command("vkGetPhysicalDeviceFeatures"))(physical, features);
    static VkPhysicalDeviceFeatures2 features2 = {1000059000};
    ((void(VKAPI *)(VkDispatchable, void *))instance_command("vkGetPhysicalDeviceFeatures2"))(physical, &features2);
    check("the same features twice", !memcmp(features, features2.features, sizeof features));
    int any = 0;
    for (int i = SPARSE_FIRST; i < SPARSE_END; i++)
        any |= features[i] != 0;
    static VkQueueFamilyProperties families[16];
    uint32_t n = 16, family = ~0u;
    ((void(VKAPI *)(VkDispatchable, uint32_t *, VkQueueFamilyProperties *))instance_command(
        "vkGetPhysicalDeviceQueueFamilyProperties"))(physical, &n, families);
    // One that also fills buffers: graphics, compute or transfer.
    for (uint32_t i = 0; i < n && family == ~0u; i++)
        if (families[i].queueFlags & 8 && families[i].queueFlags & 7)
            family = i;
    VkResult(VKAPI * image)(VkDispatchable, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, void *) =
        instance_command("vkGetPhysicalDeviceImageFormatProperties");
    uint64_t properties[4];
    // VK_FORMAT_R8G8B8A8_UNORM, 2D, optimal, sampled.
    check("an image format", image(physical, 37, 1, 0, 4, 0, properties) == 0);
    VkResult sparse_image = image(physical, 37, 1, 0, 4, 1, properties);
    uint32_t formats = 9;
    ((void(VKAPI *)(VkDispatchable, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t *, void *))
         instance_command("vkGetPhysicalDeviceSparseImageFormatProperties"))(physical, 37, 1, 1, 4, 0, &formats, NULL);
    VkDispatchable first = device;
    static uint32_t binding[55];
    binding[SPARSE_FIRST] = 1;
    VkResult made = another_device(binding, 0, NULL, family == ~0u ? queue_family : family);
    int placed = offered("VK_EXT_map_memory_placed");
    printf("  placed maps: %s, sparse binding: %s\n", placed ? "yes" : "no", features[SPARSE_FIRST] ? "yes" : "no");
    if (!placed) {
        check("no sparse feature (rule)", !any);
        check("no sparse queue (rule)", family == ~0u);
        check("no sparse format (rule)", formats == 0 && sparse_image == -11);
    }
    if (features[SPARSE_FIRST]) {
        check("a device with sparse binding", made == 0);
        if (made == 0 && family != ~0u)
            sparse_buffers(family);
    } else {
        check("sparse binding is refused", made == -8);
    }
    if (made == 0)
        destroy_device();
    device = first;
}

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t handleTypes;
} VkExportMemoryAllocateInfo;

typedef struct {
    uint32_t sType;
    const void *pNext;
    VkHandle memory;
    uint32_t handleType;
} VkMemoryGetWin32HandleInfoKHR;

typedef struct {
    uint32_t sType;
    const void *pNext;
    uint32_t handleType;
    HANDLE handle;
    const wchar_t *name;
} VkImportMemoryWin32HandleInfoKHR;

static void shared(void) {
    static const char *const names[] = {"VK_KHR_external_memory_win32"};
    if (!offered(names[0])) {
        printf("  no %s\n", names[0]);
        return;
    }
    VkDispatchable first = device;
    check("a device with VK_KHR_external_memory_win32", another_device(NULL, 1, names, queue_family) == 0);
    VkResult(VKAPI * handle_of)(VkDispatchable, const void *, HANDLE *) = device_command("vkGetMemoryWin32HandleKHR");
    int opaque = 2, placed = offered("VK_EXT_map_memory_placed");
    for (uint64_t size = 5000; handle_of && size <= 0x10000; size += 0x10000 - 5000) {
        VkExportMemoryAllocateInfo export = {1000072002, NULL, opaque};
        VkMemoryAllocateInfo info = {5, &export, size, coherent_type()};
        VkHandle m = 0, again = 0;
        HANDLE h = NULL;
        VkResult r = allocate_memory(device, &info, NULL, &m);
        VkMemoryGetWin32HandleInfoKHR get = {1000073003, NULL, m, opaque};
        if (r == 0)
            r = handle_of(device, &get, &h);
        VkImportMemoryWin32HandleInfoKHR import = {1000073000, NULL, opaque, h, NULL};
        info.pNext = &import;
        if (r == 0)
            r = allocate_memory(device, &info, NULL, &again);
        printf("  %u bytes:\n", (unsigned)size);
        check("exported and imported", r == 0);
        volatile uint32_t *p = NULL, *q = NULL;
        VkResult pr = map(device, m, 0, VK_WHOLE_SIZE, 0, (void **)&p);
        VkResult qr = map(device, again, 0, VK_WHOLE_SIZE, 0, (void **)&q);
        if (placed) {
            check("both are mapped", pr == 0 && qr == 0);
            if (pr == 0 && qr == 0) {
                p[0] = 0x12345678, p[size / 4 - 1] = 0x9ABCDEF0;
                check("they are one memory", q[0] == 0x12345678 && q[size / 4 - 1] == 0x9ABCDEF0);
            }
        } else {
            check("a map of shared memory fails (rule)",
                  pr == VK_ERROR_MEMORY_MAP_FAILED && qr == VK_ERROR_MEMORY_MAP_FAILED);
        }
        free_memory(device, m, NULL);
        free_memory(device, again, NULL);
        CloseHandle(h);
    }
    destroy_device();
    device = first;
}

static void handles(void) {
    void(VKAPI * get_queue)(VkDispatchable, uint32_t, uint32_t, VkDispatchable *) =
        device_command("vkGetDeviceQueue");
    VkDispatchable again = 0;
    get_queue(device, queue_family, 0, &again);
    check("a queue is the same again", again == queue);
    VkSmallCreateInfo pi = {39, NULL, 0, queue_family};
    VkHandle pool = 0;
    check("vkCreateCommandPool", ((Create)device_command("vkCreateCommandPool"))(device, &pi, NULL, &pool) == 0);
    VkResult(VKAPI * allocate_buffers)(VkDispatchable, const VkCommandBufferAllocateInfo *, VkDispatchable *) =
        device_command("vkAllocateCommandBuffers");
    void(VKAPI * free_buffers)(VkDispatchable, VkHandle, uint32_t, const VkDispatchable *) =
        device_command("vkFreeCommandBuffers");
    VkResult(VKAPI * reset)(VkDispatchable, uint32_t) = device_command("vkResetCommandBuffer");
    VkCommandBufferAllocateInfo bi = {40, NULL, pool, 0, 3};
    VkDispatchable a[3] = {0}, b[3] = {0};
    check("vkAllocateCommandBuffers", allocate_buffers(device, &bi, a) == 0 && a[0] && a[1] && a[2] &&
                                          a[0] != a[1] && a[1] != a[2] && a[0] != a[2]);
    free_buffers(device, pool, 3, a);
    check("a freed command buffer is unknown (rule)", reset(a[0], 0) < 0);
    check("other command buffers", allocate_buffers(device, &bi, b) == 0 && b[0] != a[0] && b[1] != a[1]);
    ((Destroy)device_command("vkDestroyCommandPool"))(device, pool, NULL);
    check("its command buffers went with the pool (rule)", reset(b[0], 0) < 0);
}

int main(void) {
    if (!setup())
        return fails;
    allocate_memory = device_command("vkAllocateMemory");
    free_memory = device_command("vkFreeMemory");
    map = device_command("vkMapMemory");
    unmap = device_command("vkUnmapMemory");
    if (fails)
        return fails;
    exports();
    maps();
    leaks();
    full();
    sparse();
    shared();
    handles();
    uint64_t before = free_bytes();
    char *p;
    VkHandle m = allocate(0x4000000);
    int mapped = map(device, m, 0, VK_WHOLE_SIZE, 0, (void **)&p) == 0;
    uint64_t with = free_bytes();
    teardown();
    check("a destroyed device's address space is free", mapped && with < before && free_bytes() >= before);
    printf("%s: %d failure(s)\n", fails ? "FAIL" : "ok", fails);
    return fails;
}
