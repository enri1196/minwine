// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
// link: user32 gdi32
//
// m10_gl_exports.c for i386: HeapWalk's 28-byte entries, the hook
// procedures' structures and text, GetGlyphOutlineA and the ANSI display
// mode calls under WoW64 (D1131).
#include "crt32.h"
#include "m10_gl_exports.c"
