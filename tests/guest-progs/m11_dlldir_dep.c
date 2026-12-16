// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M11 (D908): the static import of m11_dlldir_user.dll. The programs that
// use it (m11_dll_directory_probe, m11_dll_directory) move it from beside
// them into the DLL directory they set, so that only that directory holds
// it.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reason;
    (void)reserved;
    return TRUE;
}

__declspec(dllexport) int dd_dep(void) {
    return 41;
}
