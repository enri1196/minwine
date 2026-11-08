// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
// Explicit gui-wayland profile; never part of default console validation.
#define M9_VIDEO
#include "m9_callback_abi.c"
