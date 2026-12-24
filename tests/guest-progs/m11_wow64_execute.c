// level: kernel32-only
// arch: x86
// link: user32 shell32 advapi32
//
// M11 WoW64 slice 5 (D1138): `m11_shell_execute` built for x86, whose
// SHELLEXECUTEINFOW is 60 bytes.

#include "m11_shell_execute.c"
_Static_assert(sizeof(SHELLEXECUTEINFOW) == 60, "the x86 layout");
