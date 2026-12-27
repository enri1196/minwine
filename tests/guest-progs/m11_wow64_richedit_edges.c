// level: crt
// arch: x86
// link: user32 gdi32
// cflags: -Wl,--large-address-aware
//
// m11_richedit_edges in a 32-bit process, with its memory above 2 GB (D1355).

#include "m11_richedit_edges.c"
