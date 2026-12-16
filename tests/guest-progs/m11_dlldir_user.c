// level: kernel32-only
// output: dll
// link: m11_dlldir_dep
// cflags: -ffreestanding -fno-builtin
//
// M11 (D908): a DLL beside the program whose static import,
// m11_dlldir_dep.dll, only the DLL directory holds: it loads only when the
// loader searches that directory for the imports of a DLL loaded after
// SetDllDirectory.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reason;
    (void)reserved;
    return TRUE;
}

__declspec(dllimport) int dd_dep(void);

__declspec(dllexport) int dd_user(void) {
    return dd_dep() + 1;
}
