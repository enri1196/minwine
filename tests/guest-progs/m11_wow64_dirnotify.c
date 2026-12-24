// level: kernel32-only
// arch: x86
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M11 WoW64: directory change notifications (D1143),
// `m9_dirnotify` built for x86.

#include "nocrt32.h"
#include "m9_dirnotify.c"
