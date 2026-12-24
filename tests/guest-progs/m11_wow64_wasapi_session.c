// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m9_wasapi_session.c in a 32-bit process (D1147): the session's volume,
// control and events, over the i686 mmdevapi.dll.
#include "m9_wasapi_session.c"
