// level: kernel32-only
// link: k32_exitdll
// cflags: -ffreestanding -fno-builtin
//
// M6 exit criterion: process exit with threads running (D72). Threads wait
// forever on an event, spin, sleep forever, and allocate and free in a
// loop when the main thread calls ExitProcess: they are stopped, the DLLs
// get DLL_PROCESS_DETACH on the main thread (k32_exitdll.dll uses the
// heap there), and the process ends with the main thread's code.

#include "k32.h"

__declspec(dllimport) int exitdll_ready(void);

static HANDLE never;
static volatile LONG started;
static volatile int spin;

static DWORD WINAPI waits(LPVOID p) {
    (void)p;
    InterlockedIncrement(&started);
    WaitForSingleObject(never, INFINITE);
    return 1;
}

static DWORD WINAPI spins(LPVOID p) {
    (void)p;
    InterlockedIncrement(&started);
    for (;;)
        spin++;
}

static DWORD WINAPI sleeps(LPVOID p) {
    (void)p;
    InterlockedIncrement(&started);
    Sleep(INFINITE);
    return 1;
}

static DWORD WINAPI churns(LPVOID p) {
    (void)p;
    InterlockedIncrement(&started);
    for (;;) {
        void *b = HeapAlloc(GetProcessHeap(), 0, 100);
        HeapFree(GetProcessHeap(), 0, b);
    }
}

void entry(void) {
    check("dll ready", exitdll_ready());
    never = CreateEventA(0, TRUE, FALSE, 0);
    LPTHREAD_START_ROUTINE kinds[4] = {waits, spins, sleeps, churns};
    for (int i = 0; i < 8; i++)
        CloseHandle(CreateThread(0, 0, kinds[i % 4], 0, 0, 0));
    while (started < 8)
        Sleep(1);
    Sleep(20);
    out("exiting with threads running\n");
    ExitProcess(9);
}
