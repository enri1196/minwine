// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `vk-reset-fences`: vkResetFences(device, 1, &fence) on an
// unsignalled fence, result checked; the cost of one device command that
// does not block, from the application through vulkan-1.dll to the driver.
// See bench_vk.h.

#include "bench_vk.h"

#define OPERATIONS 200000

typedef struct {
    unsigned sType;
    const void *pNext;
    unsigned flags;
} VkFenceCreateInfo;

typedef VkResult (*PFN_ResetFences)(VkHandle, unsigned, const VkHandle *);

static VkFenceCreateInfo fci;

void entry(void) {
    struct vk_bench b = vk_setup();
    fci.sType = 8;
    VkHandle fence = 0;
    vk_check(((PFN_Create)need(b.gdpa, b.device, "vkCreateFence"))(b.device, &fci, 0, &fence), "vkCreateFence");
    PFN_ResetFences reset = (PFN_ResetFences)need(b.gdpa, b.device, "vkResetFences");
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS; i++)
        checked += reset(b.device, 1, &fence) == 0;
    LONGLONG end = bench_now();
    bench_report("vk-reset-fences", OPERATIONS, frequency, start, end, checked);
}
