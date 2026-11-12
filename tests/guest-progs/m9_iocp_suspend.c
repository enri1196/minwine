// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 12 (D270): what SuspendThread does to a completion port's active
// thread count, observed natively. The docs do not say whether a thread that
// was released with a packet, and is then suspended while it is still
// runnable, counts as active on the port.
//
// Concurrency value 1. A holder thread takes packet 1 and then spins, so it
// is runnable and not waiting on anything. The main thread suspends it while
// it holds the port's only slot, then posts packet 2 and a second waiter asks
// for it with a short timeout. The holder is resumed and stopped, and a third
// waiter asks for packet 2 with a short timeout.
//
// The checks settle only what the documentation settles: the holder gets
// packet 1 with its key, and packet 2 is delivered exactly once, to the
// second or the third waiter, with its key. Whether the suspended holder
// blocks the second waiter is printed as an "observe" line and never fails.
// The program prints "m9 iocp suspend: pass" (or "fail") and exits with the
// number of failures.

#include "k32.h"

#define LIMIT_MS 5000
#define SHORT_MS 1000

static int failures;
static HANDLE port, held;
static volatile LONG stop;
static int got[4];
static ULONG_PTR key_of[4];

static void fail(const char *what, long long detail) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(detail);
    out("\n");
    failures++;
}

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
}

static DWORD WINAPI holder(LPVOID p) {
    DWORD n = 0;
    ULONG_PTR key = 0;
    OVERLAPPED *ov = 0;
    got[1] = GetQueuedCompletionStatus(port, &n, &key, &ov, LIMIT_MS) ? 1 : 0;
    key_of[1] = key;
    SetEvent(held);
    while (!stop)
        ;
    return 0;
}

static DWORD WINAPI second(LPVOID p) {
    DWORD n = 0;
    ULONG_PTR key = 0;
    OVERLAPPED *ov = 0;
    got[2] = GetQueuedCompletionStatus(port, &n, &key, &ov, SHORT_MS) ? 1 : 0;
    key_of[2] = key;
    return 0;
}

static DWORD WINAPI third(LPVOID p) {
    DWORD n = 0;
    ULONG_PTR key = 0;
    OVERLAPPED *ov = 0;
    got[3] = GetQueuedCompletionStatus(port, &n, &key, &ov, SHORT_MS) ? 1 : 0;
    key_of[3] = key;
    return 0;
}

void entry(void) {
    port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 1);
    held = CreateEventA(NULL, TRUE, FALSE, NULL);
    if (!port || !held) {
        fail("setup", GetLastError());
        ExitProcess(1);
    }
    PostQueuedCompletionStatus(port, 0, 1, NULL);
    HANDLE t1 = CreateThread(0, 0, holder, 0, 0, 0);
    if (WaitForSingleObject(held, LIMIT_MS) != WAIT_OBJECT_0)
        fail("holder", 0);
    if (!got[1] || key_of[1] != 1)
        fail("holder packet", (long long)key_of[1]);
    if (SuspendThread(t1) == (DWORD)-1)
        fail("suspend", GetLastError());

    PostQueuedCompletionStatus(port, 0, 2, NULL);
    HANDLE t2 = CreateThread(0, 0, second, 0, 0, 0);
    WaitForSingleObject(t2, LIMIT_MS);
    CloseHandle(t2);
    observe("suspended-holder-blocks-second-waiter", got[2] ? 0 : 1);

    ResumeThread(t1);
    stop = 1;
    WaitForSingleObject(t1, LIMIT_MS);
    HANDLE t3 = CreateThread(0, 0, third, 0, 0, 0);
    WaitForSingleObject(t3, LIMIT_MS);
    CloseHandle(t3);

    if (got[2] + got[3] != 1)
        fail("packet 2 delivered once", got[2] + got[3]);
    if (got[2] && key_of[2] != 2)
        fail("second waiter key", (long long)key_of[2]);
    if (got[3] && key_of[3] != 2)
        fail("third waiter key", (long long)key_of[3]);
    observe("packet-2-went-to-third-waiter", got[3]);

    out(failures ? "m9 iocp suspend: fail\n" : "m9 iocp suspend: pass\n");
    ExitProcess(failures);
}
