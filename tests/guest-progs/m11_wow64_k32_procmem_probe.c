// arch: x86
// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11 WoW64, observation only: its process and memory functions (D1156, D1157),
// `m11_k32_procmem_probe` built for x86, for a native run and minwine's own output.

#include "m11_k32_procmem_probe.c"
