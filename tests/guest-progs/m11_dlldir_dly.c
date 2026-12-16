// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M11 (D908): the DLL m11_dll_directory_probe and m11_dll_directory
// delay-load (-Wl,-delayload); they move it from beside them into the DLL
// directory they set, as Clair Obscur's libxell.dll sits in the directory
// its XeLL plugin passes to SetDllDirectoryW.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reason;
    (void)reserved;
    return TRUE;
}

__declspec(dllexport) int dd_dly(void) {
    return 99;
}
