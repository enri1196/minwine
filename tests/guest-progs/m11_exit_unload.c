// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// D1077: FreeLibrary while the process exits. m11_exit_unload_dll.dll holds
// the last reference to itself, as libstdc++ does for a `thread_local`
// object's destructor, and drops it from its TLS callback at process detach.
// Its DllMain then drops the last reference to m11_exit_unload_dep.dll,
// whose own detach is still to come, and to k32_dyndll.dll, already
// detached. Each call succeeds, every DLL stays mapped, and each gets
// DLL_PROCESS_DETACH once. Before the exit, FreeLibrary unloads as ever.

#include "k32.h"

void entry(void) {
    HMODULE dep = LoadLibraryA("m11_exit_unload_dep.dll");
    check("exe: LoadLibrary dep", dep != 0);
    check("exe: FreeLibrary dep before the exit", FreeLibrary(dep));
    check("exe: dep still loaded", GetModuleHandleA("m11_exit_unload_dep.dll") != 0);

    // Detach runs in reverse: dyndll, then dll, then dep.
    dep = LoadLibraryA("m11_exit_unload_dep.dll");
    HMODULE dll = LoadLibraryA("m11_exit_unload_dll.dll");
    HMODULE dyn = LoadLibraryA("k32_dyndll.dll");
    check("exe: all loaded", dep != 0 && dll != 0 && dyn != 0);
    BOOL (*arm)(HMODULE, HMODULE) = (BOOL(*)(HMODULE, HMODULE))GetProcAddress(dll, "exit_unload_arm");
    check("exe: dll references itself", arm != 0 && arm(dep, dyn));
    check("exe: FreeLibrary dll", FreeLibrary(dll));
    check("exe: dll still loaded", GetModuleHandleA("m11_exit_unload_dll.dll") == dll);
    out("exe: exit\n");
    ExitProcess(3);
}
