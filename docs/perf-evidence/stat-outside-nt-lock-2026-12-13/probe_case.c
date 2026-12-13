// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
// Probe (not a benchmark workload): does the NT layer's single lock limit
// broker calls from several threads? Each thread makes PER_THREAD calls of
// two kinds, at 1, 2, 4, 8 and 16 threads:
//   broker   GetFileAttributesA of one file: one broker call that takes the
//            NT-layer lock and runs a host stat under it;
//   control  GetCurrentThreadId: no broker call, no shared state;
//   close    CloseHandle of an invalid handle: a broker call with no host work.
// If broker throughput stops growing with threads while the control keeps
// growing, the lock (or the work under it) is the limit. Prints one line per
// case: threads, the wall-clock nanoseconds per call over all threads.

#include "k32.h"

#define PER_THREAD 20000
#define MAX_THREADS 16

static volatile int mode; // 0: broker stat, 1: control, 2: broker close (no host work)
static volatile LONG bad;

static DWORD WINAPI worker(LPVOID arg) {
    (void)arg;
    for (int i = 0; i < PER_THREAD; i++) {
        if (mode == 0) {
            if (GetFileAttributesA("PROBE_LOCK.DAT") == INVALID_FILE_ATTRIBUTES)
                InterlockedIncrement(&bad);
        } else if (mode == 2) {
            // An invalid handle: one broker call that fails in the handle table.
            if (CloseHandle((HANDLE)0x1234))
                InterlockedIncrement(&bad);
        } else {
            if (GetCurrentThreadId() == 0)
                InterlockedIncrement(&bad);
        }
    }
    return 0;
}

static void run_case(const char *name, int threads, LONGLONG frequency) {
    HANDLE h[MAX_THREADS];
    LARGE_INTEGER t0, t1;
    QueryPerformanceCounter(&t0);
    for (int i = 0; i < threads; i++) {
        h[i] = CreateThread(0, 0, worker, 0, 0, 0);
        if (!h[i]) {
            out("create-thread failed\n");
            ExitProcess(1);
        }
    }
    WaitForMultipleObjects(threads, h, TRUE, INFINITE);
    QueryPerformanceCounter(&t1);
    for (int i = 0; i < threads; i++)
        CloseHandle(h[i]);
    long long ticks = t1.QuadPart - t0.QuadPart;
    long long calls = (long long)threads * PER_THREAD;
    // Nanoseconds per call over all threads, and calls per second.
    long long ns = ticks * 1000000000LL / frequency / calls;
    long long per_s = calls * frequency / (ticks > 0 ? ticks : 1);
    out(name);
    out(" threads=");
    dec(threads);
    out(" ns_per_call=");
    dec(ns);
    out(" calls_per_s=");
    dec(per_s);
    out("\n");
}

void entry(void) {
    HANDLE f = CreateFileA("probe_lock.dat", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE || !CloseHandle(f)) {
        out("setup failed\n");
        ExitProcess(1);
    }
    LARGE_INTEGER freq;
    QueryPerformanceFrequency(&freq);
    int counts[] = {1, 2, 4, 8, 16};
    for (int c = 0; c < 5; c++) {
        mode = 0;
        run_case("broker ", counts[c], freq.QuadPart);
        mode = 1;
        run_case("control", counts[c], freq.QuadPart);
        mode = 2;
        run_case("close   ", counts[c], freq.QuadPart);
    }
    out("failures ");
    dec(bad);
    out("\n");
    DeleteFileA("probe_lock.dat");
    ExitProcess(0);
}
