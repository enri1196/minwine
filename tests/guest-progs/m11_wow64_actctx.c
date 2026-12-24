// arch: x86
// level: kernel32-only
// link: ntdll
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m9_actctx.c for i386 (D1153): the manifest of a 32-bit process, its code
// page, version answer and Common Controls, and CreateActCtxW's structures
// with 4-byte pointers.
#include "nocrt32.h"
#include "m9_actctx.c"
