// level: kernel32-only
// arch: x86
// link: crypt32 advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 WoW64: DPAPI with the user's and the machine's keys (D1143),
// `m11_dpapi` built for x86.

#include "nocrt32.h"
#include "m11_dpapi.c"
