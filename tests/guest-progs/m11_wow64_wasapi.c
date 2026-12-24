// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m9_wasapi.c in a 32-bit process (D1129): IAudioClient's shared mode, its
// render client, clock and stream volume, over the i686 mmdevapi.dll.
#include "div64.h"

#include "m9_wasapi.c"
