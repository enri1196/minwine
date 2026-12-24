// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m9_wasapi_hotplug.c in a 32-bit process (D1129): the notifications of a
// device that comes and goes, over the i686 mmdevapi.dll.
#include "m9_wasapi_hotplug.c"
