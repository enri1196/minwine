// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `vk-draws-x86` (D1169): `vk-draws` in a 32-bit program.

#include "nocrt32.h"
#define BENCH_ID "vk-draws-x86"
#include "bench_vk_draws.c"
