// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 WoW64: older Windows versions' kernel32 functions (D1121),
// `m11_k32_legacy` built for x86 (D1154).

#include "nocrt32.h"
#include "m11_k32_legacy.c"
