// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `vk-dispatch` (D827): one vkCmdDispatch(cb, 1, 1, 1) recorded into a
// primary command buffer; the cost of one Vulkan command from the
// application through vulkan-1.dll to the driver. See bench_vk.h.

#include "bench_vk.h"

#ifndef BENCH_ID
#define BENCH_ID "vk-dispatch"
#endif
#define OPERATIONS 200000

void entry(void) {
    struct vk_bench b = vk_setup();
    vk_begin(&b);
    LONGLONG frequency = bench_frequency();
    long long checked = 0;
    LONGLONG start = bench_now();
    for (int i = 0; i < OPERATIONS / BATCH; i++) {
        for (int k = 0; k < BATCH; k++)
            b.dispatch(b.cb, 1, 1, 1);
        checked += vk_rebegin(&b, BATCH);
    }
    LONGLONG end = bench_now();
    bench_report(BENCH_ID, OPERATIONS, frequency, start, end, checked);
}
