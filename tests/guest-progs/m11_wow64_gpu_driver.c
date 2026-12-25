// arch: x86
// level: kernel32-only
// link: advapi32 user32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 WoW64: the display driver identity in a 32-bit program,
// `m11_gpu_driver` built for x86: gdi32's D3DKMT adapter calls (D1171) and
// nvapi.dll in SysWOW64 only beside NVIDIA's driver (D1172).
#include "nocrt32.h"

#include "m11_gpu_driver.c"
