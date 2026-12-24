// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00 -DUNICODE
//
// M11 WoW64: files loaded for their resources (D1119),
// `m11_k32_datafile` built for x86 (D1154).

#include "nocrt32.h"
#include "m11_k32_datafile.c"
