// arch: x86
// level: kernel32-only
// link: advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 WoW64: CreateFile3, CreateDirectory2, OpenFileById and their kind (D1120),
// `m11_k32_files2` built for x86 (D1154).

#include "nocrt32.h"
#include "m11_k32_files2.c"
