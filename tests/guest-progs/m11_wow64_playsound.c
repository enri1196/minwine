// arch: x86
// level: kernel32-only
// rc: m9_playsound.rc
// link: winmm advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// m9_playsound.c in a 32-bit process (D1129): PlaySound and sndPlaySound
// over waveOut, over the i686 winmm.dll and mmdevapi.dll.
#define PLAYSOUND_APP L"m11_wow64_playsound"
#include "div64.h"

#include "m9_playsound.c"
