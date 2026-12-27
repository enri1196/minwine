// arch: x86
// level: crt
// link: uxtheme gdi32 user32
// cflags: -Wl,--large-address-aware
//
// m11_uxtheme_edges.c in a 32-bit process with a 4 GB address space (D1357):
// its structures and outputs lie above 2 GB.
#include "m11_uxtheme_edges.c"
