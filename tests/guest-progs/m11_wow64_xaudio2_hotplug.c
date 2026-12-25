// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m9_xaudio2_hotplug.c in a 32-bit process (D1185): the device goes, the default
// moves.
#include "div64.h"

#include "m9_xaudio2_hotplug.c"
