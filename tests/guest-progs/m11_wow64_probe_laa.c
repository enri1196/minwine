// level: crt
// arch: x86
// link: advapi32
// cflags: -Wl,--large-address-aware
//
// m11_wow64_probe built with IMAGE_FILE_LARGE_ADDRESS_AWARE (D1106): the
// same source, so the two runs differ only in that flag.

#include "m11_wow64_probe.c"
