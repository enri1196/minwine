// arch: x86
// level: kernel32-only
// link: ws2_32 winhttp
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m11_winhttp_options.c in a 32-bit process (D1130), over the i686 winhttp.dll.
#include "nocrt32.h"

#include "m11_winhttp_options.c"
