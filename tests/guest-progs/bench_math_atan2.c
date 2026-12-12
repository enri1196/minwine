// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-atan2`: one ucrtbase `atan2` call, the binary64 workload D829 lacked. See bench_math.h.

#include "bench_math.h"

BENCH_MATH2("math-atan2", "atan2", double, -10.0, 10.0, -10.0, 10.0, -3.2, 3.2)
