// arch: x86
// level: kernel32-only
// abi: msvc
// link: vcruntime140_seh
// cflags: -fstack-protector-all
//
// m11_wow64_seh.c with stack cookies: the encoded scope tables of
// `_except_handler4_common` (D1150).
#define SEH4 1
#include "m11_wow64_seh.c"
