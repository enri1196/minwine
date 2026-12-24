// arch: x86
// level: kernel32-only
// link: setupapi
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m11_setupapi.c in a 32-bit process (D1148): the i686 setupapi.dll's device
// sets, with x86's cbSize values.
#include "div64.h"

#include "m11_setupapi.c"
