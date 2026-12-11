// level: kernel32-only
// link: ntdll
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M11 (D799): m11_version_probe built with unwind tables, so the image has
// an exception directory (.pdata) as God of War (2018) has. It runs only
// the subsystem-10 variants, named "pdata-<variant>": native run
// 48656215886 saw the probe without .pdata refused (0xC000007B) with
// subsystem 10.0, and this tells whether .pdata changes that.

#define PROBE_PDATA 1
#include "m11_version_probe.c"
