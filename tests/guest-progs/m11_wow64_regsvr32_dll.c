// level: kernel32-only
// arch: x86
// output: dll
// link: advapi32
// cflags: -ffreestanding -fno-builtin -Wl,--kill-at
//
// M11 WoW64 (D1139): `m11_regsvr32_dll` built for x86.

#include "m11_regsvr32_dll.c"
