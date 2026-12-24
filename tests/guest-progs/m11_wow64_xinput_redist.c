// arch: x86
// level: kernel32-only
// link: advapi32 version
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// m11_xinput_redist.c in a 32-bit process (D1133), over the i686 xinput1_1.dll to xinput1_3.dll.
#include "m11_xinput_redist.c"
