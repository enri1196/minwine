// arch: x86
// level: kernel32-only
// link: winmm
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// m9_winmm.c in a 32-bit process (D1147): the time functions, the
// multimedia timers and the MIDI answers, over the i686 winmm.dll and
// mmdevapi.dll.
#include "div64.h"

#include "m9_winmm.c"
