// level: kernel32-only
// link: ntdll
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 (D799): m11_version_probe built with unwind tables, so the image has
// an exception directory (.pdata) as God of War (2018) has. It runs only
// the subsystem-10 variants, named "pdata-<variant>": native run
// 48656215886 saw the probe without .pdata refused (0xC000007B) with
// subsystem 10.0, and this tells whether .pdata changes that. D806's
// one-field variants (load config, NET_RUN_FROM_SWAP, linker 14.16, 4 MiB
// reserve, CheckSum) run here too.

#define PROBE_PDATA 1
#include "m11_version_probe.c"
