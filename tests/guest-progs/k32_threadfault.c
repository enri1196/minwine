// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M7: an unhandled access violation in a second thread, while the main
// thread waits for it, ends the process with the exception's code. As on
// Windows, the process gets no DLL_PROCESS_DETACH: the TLS callback, which
// sees every attach and detach, reports none.

#include "k32.h"

static void NTAPI on_tls(PVOID module, DWORD reason, PVOID reserved) {
    (void)module;
    (void)reserved;
    static const char *names[] = {"process detach\n", "process attach\n", "thread attach\n", "thread detach\n"};
    if (reason < 4)
        out(names[reason]);
}

K32_TLS_DIRECTORY(on_tls);

__attribute__((noinline)) static void fault(void) {
    *(volatile int *)16 = 1;
}

static DWORD WINAPI worker(LPVOID p) {
    (void)p;
    out("worker faults\n");
    fault();
    out("unreachable\n");
    return 0;
}

int entry(void) {
    out("main starts the worker\n");
    HANDLE t = CreateThread(0, 0, worker, 0, 0, 0);
    WaitForSingleObject(t, INFINITE);
    out("unreachable\n");
    return 0;
}
