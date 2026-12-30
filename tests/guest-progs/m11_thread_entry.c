// level: kernel32-only
// link: m11_thread_entry_dll
// cflags: -ffreestanding -fno-builtin
//
// What the routines that Windows starts see of who called them (D1642): the
// exe's entry point, a thread's start routine, TLS callbacks and DllMain. For
// each, whether a search down from the return address in steps of 64 KB finds
// a module's header, the modules of the callers, and that no non-volatile
// register points to memory the process does not have. Exits with 5 if all is
// right.

#include "m11_thread_entry.h"

__declspec(dllimport) int thread_entry_dll(void);

static __thread int tls = 1;

__attribute__((used)) ULONG64 callback_body(const struct entry_state *s, void *module, ULONG64 reason) {
    (void)module;
    if ((DWORD)reason == DLL_PROCESS_ATTACH)
        look("exe callback, process attach", s, of_the_loader);
    if ((DWORD)reason == DLL_THREAD_ATTACH)
        look("exe callback, thread attach", s, of_the_loader);
    return 0;
}
__attribute__((used)) ULONG64 thread_body(const struct entry_state *s) {
    look("thread", s, of_a_thread);
    return 7;
}

NAKED_ENTRY(callback, callback_body);
NAKED_ENTRY(thread, thread_body);
NAKED_ENTRY(entry, main_body);
void NTAPI callback(PVOID, DWORD, PVOID);
DWORD WINAPI thread(void *);
K32_TLS_DIRECTORY(callback);

__attribute__((used)) ULONG64 main_body(const struct entry_state *s) {
    look("entry point", s, of_a_thread);
    item("DLL", "TLS variable", "set", thread_entry_dll() == tls);
    HANDLE t = CreateThread(NULL, 0, thread, NULL, 0, NULL);
    DWORD code = 0;
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    item("thread", "exit code is", "the routine's result", code == 7);
    return wrong ? 1 : 5;
}
