// arch: x86
// level: crt
// link: ole32
// cflags: -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m11_xaudio2_wma.c in a 32-bit process (D1602): the i686 xaudio2_9.dll,
// wmadmod.dll and mfplat.dll; the host decodes.
#include "m11_xaudio2_wma.c"
