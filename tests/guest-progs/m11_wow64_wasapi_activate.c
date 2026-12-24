// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -Wno-c23-extensions -D_WIN32_WINNT=0x0A00
//
// m9_wasapi_activate.c in a 32-bit process (D1129):
// ActivateAudioInterfaceAsync and its completion handler, over the i686
// mmdevapi.dll.
#include "m9_wasapi_activate.c"
