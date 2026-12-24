// level: kernel32-only
// arch: x86
// link: crypt32 wintrust advapi32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 WoW64 slice 5 (D1137): `m11_crypt_verify_message` built for x86, whose
// crypt32 structures are its own (CRYPT_VERIFY_MESSAGE_PARA 20 bytes there).

#include "nocrt32.h"

#include "m11_crypt_verify_message.c"
