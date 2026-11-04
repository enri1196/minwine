// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 14 (D103, D164, D166): a marker DLL for vcrt_search.c, which
// copies it into its application directory as vcruntime140.dll and
// ucrtbase.dll. Its one export says which file the loader mapped.

#include "k32.h"

__declspec(dllexport) int minwine_marker(void) {
    return 0x4D41524B;
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reason;
    (void)reserved;
    return TRUE;
}
