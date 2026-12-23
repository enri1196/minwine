// level: kernel32-only
// arch: x86
// link: crypt32 advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 WoW64 slice 5 (D1119): `m11_cert_stores` built for x86, whose
// crypt32 structures are its own (CERT_CONTEXT 20 bytes there, CERT_INFO 112).

#include "nocrt32.h"

#include "m11_cert_stores.c"
