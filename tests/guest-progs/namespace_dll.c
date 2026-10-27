// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
#include <windows.h>
BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance; (void)reason; (void)reserved;
    return TRUE;
}
__declspec(dllexport) int namespace_value(void) { return 97; }
