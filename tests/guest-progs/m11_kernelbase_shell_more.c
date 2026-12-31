// level: crt
// cflags: -fms-extensions -Wno-unused-function
//
// More random calls than m11_kernelbase_shell_random.c makes when nothing is said, other
// ones, for a run on Windows (D1450).
#define SEED 2
#define CALLS 300
#include "m11_kernelbase_shell_random.c"
