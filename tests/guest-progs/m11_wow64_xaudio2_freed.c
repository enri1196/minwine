// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m9_xaudio2_freed.c in a 32-bit process (D1185): a queued buffer freed while it
// plays.
#include "div64.h"

#include "m9_xaudio2_freed.c"
