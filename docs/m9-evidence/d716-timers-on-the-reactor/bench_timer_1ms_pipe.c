// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// D716 measurement: frame pacing with a waitable timer while the io_uring
// reactor carries I/O. One synchronization timer set 1 ms out and waited
// for, 500 times, as bench_timer_1ms.c does. Meanwhile a reader thread keeps
// one overlapped 512-byte read in flight on the server end of a byte-type
// named pipe opened with FILE_FLAG_OVERLAPPED, and a writer thread feeds the
// client end with synchronous 512-byte writes, in lock step: it writes one
// chunk only after a read has returned ERROR_IO_PENDING, so the pipe is
// empty when each read is issued and every read waits on the io_uring
// reactor (a read of a pipe with data completes at once, and D392 serves
// cached regular-file reads on the calling thread). The time per operation
// is 1 ms plus the mean lateness; an MWTIMER line adds the lateness median,
// p99 and maximum in microseconds, MWIOREADS the reads completed during the
// timer loop and MWIOPENDED how many of all reads pended.

#include "bench.h"

#define OPERATIONS 500
#define CHUNK 512

static LONGLONG late[OPERATIONS];
static volatile LONG stop;
static volatile LONG reads, pended;
static HANDLE server_end, client_end, go;
static unsigned char in[CHUNK], chunk[CHUNK];

static DWORD WINAPI reader(void *unused) {
    (void)unused;
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    if (!e)
        bench_fail("CreateEventW");
    while (!stop) {
        OVERLAPPED o = {0};
        o.hEvent = e;
        DWORD n = 0;
        if (!ReadFile(server_end, in, sizeof in, 0, &o)) {
            if (GetLastError() != ERROR_IO_PENDING)
                bench_fail("ReadFile");
            pended++;
            SetEvent(go);
        }
        if (!GetOverlappedResult(server_end, &o, &n, TRUE) || n == 0)
            bench_fail("GetOverlappedResult");
        InterlockedIncrement(&reads);
    }
    CloseHandle(e);
    return 0;
}

static DWORD WINAPI writer(void *unused) {
    (void)unused;
    // One chunk per pended read, until the end of the run.
    for (;;) {
        if (WaitForSingleObject(go, 5000) != WAIT_OBJECT_0)
            bench_fail("writer wait");
        if (stop == 2)
            return 0;
        DWORD n = 0;
        if (!WriteFile(client_end, chunk, CHUNK, &n, 0) || n != CHUNK)
            bench_fail("WriteFile");
    }
}

static void sort(LONGLONG *v, int n) {
    for (int i = 1; i < n; i++) {
        LONGLONG x = v[i];
        int j = i - 1;
        while (j >= 0 && v[j] > x) {
            v[j + 1] = v[j];
            j--;
        }
        v[j + 1] = x;
    }
}

void entry(void) {
    static const WCHAR name[] = L"\\\\.\\pipe\\minwine-bench-timer-1ms-pipe";
    LONGLONG frequency = bench_frequency();
    server_end = CreateNamedPipeW(name, PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED,
                                  PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT, 1, 4096, 4096, 0, 0);
    if (server_end == INVALID_HANDLE_VALUE)
        bench_fail("CreateNamedPipeW");
    client_end = CreateFileW(name, GENERIC_WRITE, 0, 0, OPEN_EXISTING, 0, 0);
    if (client_end == INVALID_HANDLE_VALUE)
        bench_fail("CreateFileW");
    for (int i = 0; i < CHUNK; i++)
        chunk[i] = (unsigned char)i;
    go = CreateEventW(0, FALSE, FALSE, 0);
    if (!go)
        bench_fail("CreateEventW");
    HANDLE r = CreateThread(0, 0, reader, 0, 0, 0);
    HANDLE w = CreateThread(0, 0, writer, 0, 0, 0);
    if (!r || !w)
        bench_fail("CreateThread");
    while (reads < 100)
        Sleep(1);
    HANDLE timer = CreateWaitableTimerW(0, FALSE, 0);
    if (!timer)
        bench_fail("CreateWaitableTimerW");
    LARGE_INTEGER due;
    due.QuadPart = -10000;
    long long checked = 0;
    LONG reads_before = reads;
    LONGLONG start = bench_now(), last = start;
    for (int i = 0; i < OPERATIONS; i++) {
        LONGLONG before = bench_now();
        if (!SetWaitableTimer(timer, &due, 0, 0, 0, FALSE))
            bench_fail("SetWaitableTimer");
        if (WaitForSingleObject(timer, 5000) != WAIT_OBJECT_0)
            bench_fail("wait");
        LONGLONG now = bench_now();
        LONGLONG us = (now - before) * 1000000 / frequency - 1000;
        if (us < 0)
            bench_fail("early");
        late[i] = us;
        last = now;
        checked++;
    }
    LONG reads_during = reads - reads_before;
    stop = 1;
    if (WaitForSingleObject(r, 5000) != WAIT_OBJECT_0)
        bench_fail("reader end");
    stop = 2;
    SetEvent(go);
    if (WaitForSingleObject(w, 5000) != WAIT_OBJECT_0)
        bench_fail("writer end");
    out("MWIOREADS ");
    dec(reads_during);
    out("\nMWIOPENDED ");
    dec(pended);
    out(" of ");
    dec(reads);
    out("\n");
    sort(late, OPERATIONS);
    out("MWTIMER p50=");
    dec(late[OPERATIONS / 2]);
    out(" p99=");
    dec(late[OPERATIONS * 99 / 100]);
    out(" max=");
    dec(late[OPERATIONS - 1]);
    out("\n");
    bench_report("waitable-timer-1ms-pipe", OPERATIONS, frequency, start, last, checked);
}
