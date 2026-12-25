// A sparse buffer bound to memory imported with VK_EXT_external_memory_host,
// on a CPU device (llvmpipe). A native Linux program; no window, no minwine.
//
//   cc sparse_import.c -o sparse_import -lvulkan
//   ./sparse_import own       memory the driver allocates
//   ./sparse_import import    memory of the program's own pages
//
// The device fills two buffers of 64 KiB with 0x11111111 and 0x22222222; the
// memory bound to them is then read.
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <vulkan/vulkan.h>

#define CHECK(call)                             \
    do {                                        \
        VkResult r = (call);                    \
        if (r) {                                \
            printf("%s: %d\n", #call, r);       \
            return 1;                           \
        }                                       \
    } while (0)

int main(int argc, char **argv) {
    int import = argc > 1 && !strcmp(argv[1], "import");
    VkApplicationInfo app = {VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_3};
    VkInstanceCreateInfo ii = {VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app};
    VkInstance instance;
    CHECK(vkCreateInstance(&ii, NULL, &instance));
    uint32_t n = 8;
    VkPhysicalDevice all[8], physical = NULL;
    vkEnumeratePhysicalDevices(instance, &n, all);
    VkPhysicalDeviceProperties props;
    for (uint32_t i = 0; i < n && !physical; i++) {
        vkGetPhysicalDeviceProperties(all[i], &props);
        if (props.deviceType == VK_PHYSICAL_DEVICE_TYPE_CPU)
            physical = all[i];
    }
    if (!physical)
        return 1;
    VkPhysicalDeviceFeatures has, enabled = {.sparseBinding = VK_TRUE};
    vkGetPhysicalDeviceFeatures(physical, &has);
    printf("%s, sparseBinding %u\n", props.deviceName, has.sparseBinding);

    // Whether such a buffer can have such memory.
    VkPhysicalDeviceExternalBufferInfo what = {
        VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_BUFFER_INFO, NULL, VK_BUFFER_CREATE_SPARSE_BINDING_BIT,
        VK_BUFFER_USAGE_TRANSFER_DST_BIT, VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT};
    VkExternalBufferProperties can = {VK_STRUCTURE_TYPE_EXTERNAL_BUFFER_PROPERTIES};
    vkGetPhysicalDeviceExternalBufferProperties(physical, &what, &can);
    printf("a sparse buffer of a host allocation: importable %d\n",
           !!(can.externalMemoryProperties.externalMemoryFeatures & VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT));

    float priority = 1;
    const char *extension = "VK_EXT_external_memory_host";
    VkDeviceQueueCreateInfo qi = {VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueCount = 1,
                                  .pQueuePriorities = &priority};
    VkDeviceCreateInfo di = {VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1,
                             .pQueueCreateInfos = &qi, .enabledExtensionCount = 1,
                             .ppEnabledExtensionNames = &extension, .pEnabledFeatures = &enabled};
    VkDevice device;
    CHECK(vkCreateDevice(physical, &di, NULL, &device));
    VkQueue queue;
    vkGetDeviceQueue(device, 0, 0, &queue);
    VkCommandPoolCreateInfo pi = {VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
    VkCommandPool pool;
    CHECK(vkCreateCommandPool(device, &pi, NULL, &pool));
    VkCommandBufferAllocateInfo ci = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO, .commandPool = pool,
                                      .commandBufferCount = 1};
    VkCommandBuffer commands;
    CHECK(vkAllocateCommandBuffers(device, &ci, &commands));
    VkCommandBufferBeginInfo begin = {VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
    CHECK(vkBeginCommandBuffer(commands, &begin));

    volatile uint32_t *seen[2];
    for (int i = 0; i < 2; i++) {
        VkExternalMemoryBufferCreateInfo external = {
            VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_BUFFER_CREATE_INFO, NULL,
            VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT};
        VkBufferCreateInfo bi = {VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO, import ? &external : NULL,
                                 VK_BUFFER_CREATE_SPARSE_BINDING_BIT, 65536, VK_BUFFER_USAGE_TRANSFER_DST_BIT};
        VkBuffer buffer;
        CHECK(vkCreateBuffer(device, &bi, NULL, &buffer));
        VkMemoryRequirements needs;
        vkGetBufferMemoryRequirements(device, buffer, &needs);
        void *pages = mmap(NULL, needs.size, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
        VkImportMemoryHostPointerInfoEXT host = {
            VK_STRUCTURE_TYPE_IMPORT_MEMORY_HOST_POINTER_INFO_EXT, NULL,
            VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT, pages};
        VkMemoryAllocateInfo ai = {VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, import ? &host : NULL, needs.size, 0};
        VkDeviceMemory memory;
        CHECK(vkAllocateMemory(device, &ai, NULL, &memory));
        CHECK(vkMapMemory(device, memory, 0, VK_WHOLE_SIZE, 0, (void **)&seen[i]));
        VkSparseMemoryBind bind = {0, needs.size, memory, 0, 0};
        VkSparseBufferMemoryBindInfo of = {buffer, 1, &bind};
        VkBindSparseInfo si = {VK_STRUCTURE_TYPE_BIND_SPARSE_INFO, .bufferBindCount = 1, .pBufferBinds = &of};
        CHECK(vkQueueBindSparse(queue, 1, &si, VK_NULL_HANDLE));
        CHECK(vkQueueWaitIdle(queue));
        printf("buffer %d is bound\n", i);
        fflush(stdout);
        vkCmdFillBuffer(commands, buffer, 0, VK_WHOLE_SIZE, 0x11111111u * (i + 1));
    }
    CHECK(vkEndCommandBuffer(commands));
    VkSubmitInfo submit = {VK_STRUCTURE_TYPE_SUBMIT_INFO, .commandBufferCount = 1, .pCommandBuffers = &commands};
    CHECK(vkQueueSubmit(queue, 1, &submit, VK_NULL_HANDLE));
    CHECK(vkQueueWaitIdle(queue));
    printf("the memory has %08x %08x\n", seen[0][0], seen[1][0]);
    return seen[0][0] != 0x11111111 || seen[1][0] != 0x22222222;
}
