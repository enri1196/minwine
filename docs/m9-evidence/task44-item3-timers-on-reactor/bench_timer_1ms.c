// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Task 44 item 3 measurement: frame pacing with a waitable timer. One
// synchronization timer set 1 ms out and waited for. The time per
// operation is 1 ms plus the mean lateness; an MWTIMER line adds the
// lateness median, p99 and maximum in microseconds. With IO_LOAD, a second
// thread keeps overlapped reads on the io_uring reactor meanwhile.

#include "bench.h"

#define OPERATIONS 500

static LONGLONG late[OPERATIONS];

#ifdef IO_LOAD
static volatile LONG stop;
static volatile LONG reads;
static unsigned char block[4096];

static DWORD WINAPI io_thread(void *unused) {
    (void)unused;
    HANDLE h = CreateFileA("bench_timer_io.dat", GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING,
                           FILE_FLAG_OVERLAPPED, 0);
    if (h == INVALID_HANDLE_VALUE)
        bench_fail("CreateFileA io");
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    for (DWORD off = 0; !stop; off = (off + 4096) % (16 * 4096)) {
        OVERLAPPED o = {0};
        o.Offset = off;
        o.hEvent = e;
        DWORD n = 0;
        if (!ReadFile(h, block, sizeof block, 0, &o) && GetLastError() != ERROR_IO_PENDING)
            bench_fail("ReadFile");
        if (!GetOverlappedResult(h, &o, &n, TRUE) || n != sizeof block)
            bench_fail("GetOverlappedResult");
        InterlockedIncrement(&reads);
    }
    CloseHandle(e);
    CloseHandle(h);
    return 0;
}
#endif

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
    LONGLONG frequency = bench_frequency();
#ifdef IO_LOAD
    static unsigned char data[16 * 4096];
    HANDLE w = CreateFileA("bench_timer_io.dat", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD written = 0;
    if (w == INVALID_HANDLE_VALUE || !WriteFile(w, data, sizeof data, &written, 0))
        bench_fail("setup");
    CloseHandle(w);
    HANDLE t = CreateThread(0, 0, io_thread, 0, 0, 0);
    while (reads < 100)
        Sleep(1);
#endif
    HANDLE timer = CreateWaitableTimerW(0, FALSE, 0);
    if (!timer)
        bench_fail("CreateWaitableTimerW");
    LARGE_INTEGER due;
    due.QuadPart = -10000;
    long long checked = 0;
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
#ifdef IO_LOAD
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    out("MWIOREADS ");
    dec(reads);
    out("\n");
#endif
    sort(late, OPERATIONS);
    out("MWTIMER p50=");
    dec(late[OPERATIONS / 2]);
    out(" p99=");
    dec(late[OPERATIONS * 99 / 100]);
    out(" max=");
    dec(late[OPERATIONS - 1]);
    out("\n");
#ifdef IO_LOAD
    bench_report("waitable-timer-1ms-io", OPERATIONS, frequency, start, last, checked);
#else
    bench_report("waitable-timer-1ms", OPERATIONS, frequency, start, last, checked);
#endif
}
