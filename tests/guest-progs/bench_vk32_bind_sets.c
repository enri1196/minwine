// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `vk-bind-descriptor-sets-x86` (D1169): `vk-bind-descriptor-sets` in a 32-bit program.

#include "nocrt32.h"
#define BENCH_ID "vk-bind-descriptor-sets-x86"
#include "bench_vk_bind_sets.c"
