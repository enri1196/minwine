// level: kernel32-only
// arch: x86
// link: advapi32
// cflags: -ffreestanding -fno-builtin
//
// M11 WoW64 (D1139): `m11_regsvr32` built for x86, with the file system
// redirection off, as Inno Setup runs the 64-bit regsvr32.

#include "m11_regsvr32.c"
