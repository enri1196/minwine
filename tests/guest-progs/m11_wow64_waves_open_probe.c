// arch: x86
// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
// link: gdi32 user32 ole32 oleaut32 uuid advapi32
//
// M11 WoW64, observation only: `m11_waves_open_probe` built for x86.

#include "m11_waves_open_probe.c"
