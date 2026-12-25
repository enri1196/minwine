// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m9_xaudio2.c in a 32-bit process (D1185), over the i686 xaudio2_9.dll: the
// packed 32-bit structures, the program's callbacks inside a pass, effects and
// X3DAudio.
#include "div64.h"

#include "m9_xaudio2.c"
