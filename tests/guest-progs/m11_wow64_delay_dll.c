// level: kernel32-only
// arch: x86
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M11 WoW64 (D1151): `m9_delay_present`, the DLL that m11_wow64_delayload
// delay-loads, built for x86.

#include "m9_delay_present.c"
