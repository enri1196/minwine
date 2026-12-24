// level: kernel32-only
// arch: x86
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M11 WoW64: pipes, overlapped and not (D1125),
// `m9_pipes` built for x86.

#include "nocrt32.h"
#include "m9_pipes.c"
