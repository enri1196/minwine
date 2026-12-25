// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `vk-dispatch-x86` (D1169): `vk-dispatch` in a 32-bit program.

#include "nocrt32.h"
#define BENCH_ID "vk-dispatch-x86"
#include "bench_vk_dispatch.c"
