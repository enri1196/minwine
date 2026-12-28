// level: crt
// link: advapi32 user32
// cflags: -fms-extensions
//
// The checks of m11_shlwapi_races.c where Windows does less than minwine promises, or that
// Windows cannot be asked (D1467).
#define STRICT 1
#include "m11_shlwapi_races.c"
