// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m9_mmdevice.c in a 32-bit process (D1129): the device enumerator, its
// property store and the notification client, over the i686 mmdevapi.dll.
#include "m9_mmdevice.c"
