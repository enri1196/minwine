// level: kernel32-only
// output: dll
// rc: m11_absent_dll.rc
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1215): the DLL m11_absent_replaced.exe installs in System32 under the
// name of an absent DLL (D735). It has a version resource and one function.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance;
    (void)r;
    (void)reserved;
    return TRUE;
}

__declspec(dllexport) int absent_value(void) {
    return 28;
}
