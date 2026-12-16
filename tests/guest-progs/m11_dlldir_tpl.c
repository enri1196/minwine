// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M11 (D908): the DLL m11_dll_directory_probe and m11_dll_directory copy
// under other names into the directories they search (the application
// directory, a DLL directory set with SetDllDirectory, the current
// directory) to see which copy a bare-name load finds. No DllMain.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reason;
    (void)reserved;
    return TRUE;
}

__declspec(dllexport) int dd_tag(void) {
    return 7;
}
