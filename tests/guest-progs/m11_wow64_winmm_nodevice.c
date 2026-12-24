// arch: x86
// level: kernel32-only
// link: winmm
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// m9_winmm_nodevice.c in a 32-bit process (D1147): winmm with no audio
// device, over the i686 winmm.dll and mmdevapi.dll.
#include "m9_winmm_nodevice.c"
