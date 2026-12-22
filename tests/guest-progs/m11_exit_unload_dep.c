// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// D1077: a DLL m11_exit_unload_dll.dll frees while the process exits, before
// this one's own detach. It reports each DllMain call.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance;
    out("dep: DllMain reason ");
    dec(r);
    out(reserved ? " reserved=set\n" : " reserved=null\n");
    return TRUE;
}

__declspec(dllexport) int exit_unload_answer(void) {
    return 42;
}
