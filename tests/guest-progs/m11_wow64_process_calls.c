// level: kernel32-only
// arch: x86
// link: advapi32 ntdll
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 WoW64: the calls whose structures or arguments hold pointers, sizes or
// handles (D1143),
// `m11_process_calls` built for x86.

#include "m11_process_calls.c"
