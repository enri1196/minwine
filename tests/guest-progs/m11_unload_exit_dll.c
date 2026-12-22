// level: kernel32-only
// output: dll
// link: m11_exit_unload_dep
// cflags: -ffreestanding -fno-builtin
//
// D1078: the DLL of m11_unload_exit.exe. At process detach its DllMain takes
// a reference to itself and drops it, then ends the process if armed.

#include "k32.h"

__declspec(dllimport) int exit_unload_answer(void);

static int armed;

static void NTAPI callback(PVOID module, DWORD r, PVOID reserved) {
    (void)module;
    (void)reserved;
    if (r == DLL_PROCESS_DETACH)
        out("dll: tls callback detach\n");
}

K32_TLS_DIRECTORY(callback);

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    if (r != DLL_PROCESS_DETACH)
        return TRUE;
    out(reserved ? "dll: DllMain detach reserved=set\n" : "dll: DllMain detach reserved=null\n");
    HMODULE self = 0;
    if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, (LPCSTR)&armed, &self))
        FreeLibrary(self);
    check("dll: the handle is ours", self == instance);
    check("dll: dep still runs", exit_unload_answer() == 42);
    if (armed) {
        out("dll: ExitProcess\n");
        ExitProcess(9);
    }
    return TRUE;
}

__declspec(dllexport) void unload_exit_arm(void) {
    armed = 1;
}
