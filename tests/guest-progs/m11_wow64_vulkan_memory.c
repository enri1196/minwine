// arch: x86
// level: crt
//
// M11, D1166 to D1168: Vulkan's mapped memory and handles in a 32-bit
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

static void exports(void) {
    VkResult(VKAPI * version)(uint32_t *) = (void *)GetProcAddress(dll, "vkEnumerateInstanceVersion");
    uint32_t v = 0;
    check("vkEnumerateInstanceVersion", version && version(&v) == 0 && v >= (1u << 22 | 1u << 12));
    check("vkGetInstanceProcAddr answers the export", gipa(0, "vkEnumerateInstanceVersion") == (void *)version);
    check("no such command", gipa(instance, "vkNoSuchCommand") == NULL && gdpa(device, "vkNoSuchCommand") == NULL);
    check("no decorated export", GetProcAddress(dll, "vkCreateInstance@12") == NULL);
    // Commands of extensions that only minwine enabled.
    static struct {
        char name[256];
        uint32_t version;
    } offered[1024];
    uint32_t n = 1024;
    VkResult(VKAPI * extensions)(VkDispatchable, const char *, uint32_t *, void *) =
        instance_command("vkEnumerateDeviceExtensionProperties");
    int listed = extensions(physical, NULL, &n, offered) == 0 && n > 0, video = 0;
    for (uint32_t i = 0; listed && i < n; i++)
        video |= strstr(offered[i].name, "_video_") != NULL;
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
