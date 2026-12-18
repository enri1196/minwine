// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// D968: the DLL whose export m11_tls_iat.exe's TLS callback array holds
// through the exe's IAT. The loader binds the exe's imports and initializes
// this DLL before it reads the exe's callback array, whose first entry is
// this export's address by then. Packed executables use this (God of War
// Ragnarok's PS PC SDK starts PsPcSdkAppMgr.exe, whose callback array is
// the IAT of its only import, preloader.dll).

#include "k32.h"

static int attached;

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance;
    (void)reserved;
    if (r == DLL_PROCESS_ATTACH) {
        attached = 1;
        out("dll: DllMain attach\n");
    }
    return TRUE;
}

// The exe's TLS callback: only the attach reasons print, because Windows
// calls an exe's callbacks at process detach and the pinned Wine does not
// (D55).
__declspec(dllexport) void NTAPI tls_iat_hook(PVOID module, DWORD r, PVOID reserved) {
    if (r != DLL_PROCESS_ATTACH && r != DLL_THREAD_ATTACH)
        return;
    out("dll: hook reason ");
    dec(r);
    out(reserved ? " reserved=set" : " reserved=null");
    out(module == GetModuleHandleA(0) ? " module=exe" : " module=other");
    out(attached ? " after-dllmain\n" : " before-dllmain\n");
}
