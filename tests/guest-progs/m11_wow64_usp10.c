// arch: x86
// level: kernel32-only
// link: usp10 gdi32 user32
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// t46_usp10.c in a 32-bit process (D1148): the i686 usp10.dll's functions.
#include "crt32.h"

#include "t46_usp10.c"
