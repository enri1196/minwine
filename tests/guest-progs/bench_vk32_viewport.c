// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `vk-set-viewport-x86` (D1169): `vk-set-viewport` in a 32-bit program.

#include "nocrt32.h"
#define BENCH_ID "vk-set-viewport-x86"
#include "bench_vk_viewport.c"
