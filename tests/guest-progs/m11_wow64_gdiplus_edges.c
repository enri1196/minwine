// arch: x86
// level: crt
// link: gdiplus gdi32 user32
// cflags: -Wl,--large-address-aware
//
// m11_gdiplus_edges.c in a 32-bit process with a 4 GB address space (D1356):
// its structures, strings and outputs lie above 2 GB.
#include "m11_gdiplus_edges.c"
