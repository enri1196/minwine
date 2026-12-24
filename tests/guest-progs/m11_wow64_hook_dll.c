// arch: x86
// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00 -Wl,--kill-at
// link: user32
//
// hook_dll.c for i386: the module of m11_wow64_gl_exports's global hook
// (D1094). --kill-at: the exports have the names the program asks for.
#include "hook_dll.c"
