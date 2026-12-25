// level: kernel32-only
// arch: x86
// output: dll
// link: ntdll
// cflags: -ffreestanding -fno-builtin
//
// M11, D1167: `m11_b_p04_dll`, the DLL m11_b_p04_loader_checks_x86 loads,
// built for x86.

#include "m11_b_p04_dll.c"
