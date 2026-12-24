// level: kernel32-only
// arch: x86
// cflags: -ffreestanding -fno-builtin -Wl,--nxcompat
//
// D1199: m11_wow64_dep_off.c with IMAGE_DLLCHARACTERISTICS_NX_COMPAT: data
// pages do not run.
#define DEP 1
#include "m11_wow64_dep_off.c"
