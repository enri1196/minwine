// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M4 exit criteria: a DLL loaded with LoadLibrary by k32_dllmain.exe and
// delay-loaded by k32_delay.exe. Its DllMain reports each call.

#include "k32.h"

__declspec(dllexport) int dyn_value = 7;

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    out("dyndll: DllMain reason ");
    dec(r);
    out(reserved ? " reserved=set\n" : " reserved=null\n");
    if (r == DLL_PROCESS_ATTACH) {
        SetLastError(0);
        result("dyndll: DisableThreadLibraryCalls", DisableThreadLibraryCalls(instance));
    }
    return TRUE;
}

__declspec(dllexport) int dyn_add(int a, int b) {
    return a + b + dyn_value;
}
