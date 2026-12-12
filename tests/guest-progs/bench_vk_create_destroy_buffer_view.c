// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `vk-create-destroy-buffer-view`: one vkCreateBufferView (an
// R32_UINT view of the whole buffer, result and handle checked) and its
// vkDestroyBufferView, both with a NULL pAllocator; the cost of a
// create/destroy pair. See bench_vk.h.

#include "bench_vk.h"

#define OPERATIONS 100000

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
    VkHandle buffer;
    unsigned format;
    unsigned long long offset;
    unsigned long long range;
} VkBufferViewCreateInfo;

typedef void (*PFN_Destroy)(VkHandle, VkHandle, const void *);

static VkBufferViewCreateInfo bvci;

void entry(void) {
    vk_buffer_usage = 0x20 | 0x4; // STORAGE_BUFFER, UNIFORM_TEXEL_BUFFER
    struct vk_bench b = vk_setup();
    PFN_Create create = (PFN_Create)need(b.gdpa, b.device, "vkCreateBufferView");
    PFN_Destroy destroy = (PFN_Destroy)need(b.gdpa, b.device, "vkDestroyBufferView");
    bvci.sType = 13;
    bvci.buffer = b.buffer;
    bvci.format = 98; // R32_UINT: uniform texel buffers must support it
    bvci.range = ~0ull;
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++) {
        VkHandle view = 0;
        if (create(b.device, &bvci, 0, &view) == 0 && view != 0)
            checked++;
        destroy(b.device, view, 0);
    }
    LONGLONG end = bench_now();
    bench_report("vk-create-destroy-buffer-view", OPERATIONS, frequency, start, end, checked);
}
