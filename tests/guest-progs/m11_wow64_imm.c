// arch: x86
// level: crt
// link: imm32 user32
// cflags: -Wl,--large-address-aware
//
// D1354: m11_imm.c in a 32-bit process, with its structures above 2 GB.
#include "m11_imm.c"
