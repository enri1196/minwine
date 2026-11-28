// level: kernel32-only
// link: minwine_user32
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions -D_WIN32_WINNT=0x0A00 -DM9_MOUSE_CONTROLS
//
// M9 Task 28 (D449): the m9_mouse_raw fixture's controls replay as an exe of
// its own (case m9_mouse_controls). It is m9_mouse_raw.c built with
// M9_MOUSE_CONTROLS, which runs `controls` without an argument: the native
// Windows runner starts every program with no arguments, so the replay can
// have a native run of its own. `m9_mouse_raw.exe controls` does the same.

#include "m9_mouse_raw.c"
