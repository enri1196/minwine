// arch: x86
// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m10_gl_zink.c in a 32-bit process (D1149): the i686 opengl32.dll and
// libgallium_wgl.dll of the pinned Mesa.
#include "nocrt32.h"

#include "m10_gl_zink.c"
