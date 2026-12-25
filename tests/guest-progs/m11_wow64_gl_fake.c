// arch: x86
// level: crt
// output: dll
// cflags: -Wl,--kill-at
//
// m10_gl_fake.c for x86, for m11_wow64_gl_swap_bracket (D1173). --kill-at: the
// exports have the names gdi32 asks for.
#include "m10_gl_fake.c"
