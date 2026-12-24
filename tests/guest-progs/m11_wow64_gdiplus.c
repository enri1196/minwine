// arch: x86
// level: kernel32-only
// link: gdiplus gdi32 user32
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// t46_gdiplus.c in a 32-bit process (D1130): the i686 gdiplus.dll's flat API.
#include "crt32.h"

#include "t46_gdiplus.c"
