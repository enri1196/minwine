// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// The DLL of m11_thread_entry.c: its TLS callback and its DllMain say what
// they see of their caller.

#include "m11_thread_entry.h"

static __thread int tls = 1;

__attribute__((used)) ULONG64 callback_body(const struct entry_state *s, void *module, ULONG64 reason) {
    static const char *const names[] = {"dll callback, process detach", "dll callback, process attach",
                                        "dll callback, thread attach", "dll callback, thread detach"};
    (void)module;
    look(names[reason & 3], s, of_the_loader);
    return 0;
}
__attribute__((used)) ULONG64 main_body(const struct entry_state *s, void *module, ULONG64 reason) {
    static const char *const names[] = {"DllMain, process detach", "DllMain, process attach", "DllMain, thread attach",
                                        "DllMain, thread detach"};
    (void)module;
    look(names[reason & 3], s, of_the_loader);
    // The process's exit code is settled by now.
    if (!(DWORD)reason && wrong)
        TerminateProcess(GetCurrentProcess(), 1);
    return TRUE;
}

NAKED_ENTRY(callback, callback_body);
NAKED_ENTRY(DllMain, main_body);
void NTAPI callback(PVOID, DWORD, PVOID);
K32_TLS_DIRECTORY(callback);

__declspec(dllexport) int thread_entry_dll(void) {
    return tls;
}
