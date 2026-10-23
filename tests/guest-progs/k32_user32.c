// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
//
// M4 exit criterion: a program importing a user32 function it never calls
// runs to completion. minwine binds the import to a fail-closed thunk in a
// synthesized user32.dll (D54, D55); calling it would end the process with
// STATUS_NOT_IMPLEMENTED.

#include "k32.h"

void entry(void) {
    // Never true: the import is bound but not called.
    if (GetCommandLineA() == 0)
        MessageBoxA(0, "unreachable", "k32_user32", 0);
    check("user32: loaded", GetModuleHandleA("user32.dll") != 0);
    out("user32: done\n");
    ExitProcess(0);
}
