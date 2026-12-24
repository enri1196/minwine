// arch: x86
// level: kernel32-only
// link: ws2_32 winhttp
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// t46_winhttp.c in a 32-bit process (D1148): the i686 winhttp.dll against
// the program's own loopback server.
#include "nocrt32.h"

#include "t46_winhttp.c"
