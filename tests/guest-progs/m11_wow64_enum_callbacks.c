// level: kernel32-only
// arch: x86
// link: user32
// cflags: -ffreestanding -fno-builtin
//
// m11_enum_callbacks for 32-bit programs: there a procedure pops its own
// arguments, so a call with the wrong number of them shows.

#include "m11_enum_callbacks.c"
