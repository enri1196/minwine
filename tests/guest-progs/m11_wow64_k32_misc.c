// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 WoW64: small kernel32 functions of the gap list (D1121, D1122),
// `m11_k32_misc` built for x86 (D1154).

#include "nocrt32.h"
#include "m11_k32_misc.c"
