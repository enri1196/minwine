// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// D1077: the DLL of m11_exit_unload.exe that frees DLLs at process detach:
// itself from its TLS callback, then two others from its DllMain.

#include "k32.h"

static HMODULE self, later, earlier;

static void NTAPI callback(PVOID module, DWORD r, PVOID reserved) {
    (void)module;
    (void)reserved;
    if (r != DLL_PROCESS_DETACH)
        return;
    out("dll: tls callback detach\n");
    // The last reference: an unload here would unmap this code.
    check("dll: FreeLibrary itself", FreeLibrary(self));
    check("dll: itself still loaded", GetModuleHandleA("m11_exit_unload_dll.dll") == self);
}

K32_TLS_DIRECTORY(callback);

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance;
    if (r != DLL_PROCESS_DETACH)
        return TRUE;
    out(reserved ? "dll: DllMain detach reserved=set\n" : "dll: DllMain detach reserved=null\n");
    int (*answer)(void) = (int (*)(void))GetProcAddress(later, "exit_unload_answer");
    check("dll: FreeLibrary of a DLL not detached yet", FreeLibrary(later));
    check("dll: its code still runs", answer != 0 && answer() == 42);
    int (*add)(int, int) = (int (*)(int, int))GetProcAddress(earlier, "dyn_add");
    check("dll: FreeLibrary of a DLL detached already", FreeLibrary(earlier));
    check("dll: its code still runs", add != 0 && add(1, 2) == 10);
    return TRUE;
}

/// Take a reference to this DLL, and keep the DLLs to free at detach:
/// `a` detaches after this one, `b` before it.
__declspec(dllexport) BOOL exit_unload_arm(HMODULE a, HMODULE b) {
    later = a;
    earlier = b;
    return GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, (LPCSTR)&self, &self);
}
