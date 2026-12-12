// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Benchmark `math-atan2f` (D829): one ucrtbase `atan2f` call. See bench_math.h.

#include "bench_math.h"

BENCH_MATH2("math-atan2f", "atan2f", float, -10.0, 10.0, -10.0, 10.0, -3.2, 3.2)
