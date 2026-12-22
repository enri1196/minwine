// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// D1078: each DLL gets DLL_PROCESS_DETACH once, whatever its detach does.
// m11_unload_exit_dll.dll is the only holder of m11_exit_unload_dep.dll.
// First FreeLibrary unloads both, while the DLL's DllMain takes a reference
// to itself and drops it. Then the same unload ends the process from inside
// that DllMain: the shutdown detaches the dependency, whose turn had not
// come, and not the DLL again.

#include "k32.h"

void entry(void) {
    HMODULE dll = LoadLibraryA("m11_unload_exit_dll.dll");
    check("exe: LoadLibrary", dll != 0);
    check("exe: FreeLibrary", FreeLibrary(dll));
    check("exe: dll still loaded", GetModuleHandleA("m11_unload_exit_dll.dll") != 0);
    check("exe: dep still loaded", GetModuleHandleA("m11_exit_unload_dep.dll") != 0);

    dll = LoadLibraryA("m11_unload_exit_dll.dll");
    void (*arm)(void) = (void (*)(void))GetProcAddress(dll, "unload_exit_arm");
    check("exe: loaded again", arm != 0);
    if (arm)
        arm();
    FreeLibrary(dll);
    out("exe: not reached\n");
    ExitProcess(1);
}
