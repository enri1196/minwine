// level: crt
// link: gdi32 user32
// cflags: -fms-extensions
//
// The checks of m11_gdi32_races.c that are minwine's own promise (D1468).
#define STRICT 1
#include "m11_gdi32_races.c"
