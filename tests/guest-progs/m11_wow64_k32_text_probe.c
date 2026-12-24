// arch: x86
// level: crt
// cflags: -D_WIN32_WINNT=0x0A00 -DPSAPI_VERSION=2
//
// M11 WoW64, observation only: its text and process status functions (D1159),
// `m11_k32_text_probe` built for x86, for a native run and minwine's own output.

#include "m11_k32_text_probe.c"
