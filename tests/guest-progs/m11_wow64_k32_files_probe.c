// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00 -DUNICODE
//
// M11 WoW64, observation only: kernel32's loading and file functions (D1158),
// `m11_k32_files_probe` built for x86, for a native run and minwine's own output.

#include "nocrt32.h"
#include "m11_k32_files_probe.c"
