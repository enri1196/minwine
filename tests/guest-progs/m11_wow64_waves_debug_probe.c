// arch: x86
// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
// link: advapi32
//
// M11 WoW64, observation only: `m11_waves_debug_probe` built for x86. The two
// also debug each other, so both have to be in one folder.

#include "m11_waves_debug_probe.c"
