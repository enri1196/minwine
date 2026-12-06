// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Task 44 row 3 idle probe: a process that leaves the io_uring reactor armed
// and goes idle. A synchronization waitable timer is set one hour out (an
// armed ring timeout under minwine, D722), and one overlapped 512-byte read
// is left pending on the empty server end of a byte-type named pipe (a ring
// poll, D284). Then the main thread waits 10 s on an event nobody sets, and
// the program checks that the read is still pending and the timer not
// signaled, cancels the read (it must complete as cancelled) and exits.
// It prints one MWBENCH line whose time is the idle wait (10 s) so the
// interleave script can run it; what matters is measured from outside: the
// process's CPU time and context switches during the idle period.

#include "bench.h"

void entry(void) {
    static const WCHAR name[] = L"\\\\.\\pipe\\minwine-probe-idle-armed";
    HANDLE server = CreateNamedPipeW(name, PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED,
                                     PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT, 1, 65536, 65536, 0, 0);
    if (server == INVALID_HANDLE_VALUE)
        bench_fail("CreateNamedPipeW");
    HANDLE client = CreateFileW(name, GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    if (client == INVALID_HANDLE_VALUE)
        bench_fail("CreateFileW");
    HANDLE timer = CreateWaitableTimerW(0, FALSE, 0);
    HANDLE never = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE done = CreateEventW(0, TRUE, FALSE, 0);
    if (!timer || !never || !done)
        bench_fail("setup");
    LARGE_INTEGER due;
    due.QuadPart = -36000000000LL; // one hour, relative
    if (!SetWaitableTimer(timer, &due, 0, 0, 0, FALSE))
        bench_fail("SetWaitableTimer");
    static unsigned char in[512];
    OVERLAPPED o = {0};
    o.hEvent = done;
    if (ReadFile(server, in, sizeof in, 0, &o) || GetLastError() != ERROR_IO_PENDING)
        bench_fail("the read did not pend");
    LONGLONG frequency = bench_frequency();
    LONGLONG start = bench_now();
    if (WaitForSingleObject(never, 10000) != WAIT_TIMEOUT)
        bench_fail("idle wait");
    LONGLONG end = bench_now();
    if (WaitForSingleObject(done, 0) != WAIT_TIMEOUT || WaitForSingleObject(timer, 0) != WAIT_TIMEOUT)
        bench_fail("something completed while idle");
    if (!CancelIoEx(server, &o))
        bench_fail("CancelIoEx");
    DWORD n = 0;
    if (GetOverlappedResult(server, &o, &n, TRUE) || GetLastError() != ERROR_OPERATION_ABORTED)
        bench_fail("the cancelled read");
    CancelWaitableTimer(timer);
    CloseHandle(client);
    CloseHandle(server);
    bench_report("idle-armed", 1, frequency, start, end, 1);
}
