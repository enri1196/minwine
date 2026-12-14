// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
// Probe (not a benchmark workload): does the runtime's single desktop lock
// limit window work done by several threads that share nothing? Each thread
// has its own message-only window and queue and makes PER_THREAD operations
// of one kind, at 1, 2, 4, 8 and 16 threads:
//   post     PostMessageW to its own window, then PeekMessageW(PM_REMOVE)
//            and DispatchMessageW of it: one message through its own queue;
//   peek     PeekMessageW(PM_NOREMOVE) of its empty queue;
//   atom     GlobalFindAtomW of an atom added at start (kernel32, no queue);
//   control  GetCurrentThreadId: no call into the runtime, no shared state.
// On Windows the threads' queues are independent. If post or peek stops
// growing with threads while the control keeps growing, the shared lock is
// the limit. One line per case: threads, wall-clock nanoseconds per
// operation over all threads, operations per second.

#include "k32.h"

#define PER_THREAD 20000
#define MAX_THREADS 16

static volatile int mode;
static volatile LONG bad;
static volatile LONG ready;
static HANDLE go;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_APP)
        return 0;
    return DefWindowProcW(h, m, w, l);
}

static DWORD WINAPI worker(LPVOID arg) {
    (void)arg;
    HWND h = CreateWindowExW(0, L"MinwineProbeDesk", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, GetModuleHandleW(0), 0);
    if (!h)
        InterlockedIncrement(&bad);
    MSG msg;
    // The queue exists before the timed part.
    PeekMessageW(&msg, 0, 0, 0, PM_NOREMOVE);
    InterlockedIncrement(&ready);
    WaitForSingleObject(go, INFINITE);
    for (int i = 0; i < PER_THREAD; i++) {
        if (mode == 0) {
            if (!PostMessageW(h, WM_APP, (WPARAM)i, 0) || !PeekMessageW(&msg, h, WM_APP, WM_APP, PM_REMOVE) ||
                msg.wParam != (WPARAM)i)
                InterlockedIncrement(&bad);
            DispatchMessageW(&msg);
        } else if (mode == 1) {
            if (PeekMessageW(&msg, 0, 0, 0, PM_NOREMOVE))
                InterlockedIncrement(&bad);
        } else if (mode == 2) {
            if (!GlobalFindAtomW(L"MinwineProbeAtom"))
                InterlockedIncrement(&bad);
        } else {
            if (GetCurrentThreadId() == 0)
                InterlockedIncrement(&bad);
        }
    }
    if (h && !DestroyWindow(h))
        InterlockedIncrement(&bad);
    return 0;
}

static void run_case(const char *name, int threads, LONGLONG frequency) {
    HANDLE h[MAX_THREADS];
    LARGE_INTEGER t0, t1;
    ready = 0;
    ResetEvent(go);
    for (int i = 0; i < threads; i++) {
        h[i] = CreateThread(0, 0, worker, 0, 0, 0);
        if (!h[i]) {
            out("create-thread failed\n");
            ExitProcess(1);
        }
    }
    while (ready < threads)
        Sleep(1);
    QueryPerformanceCounter(&t0);
    SetEvent(go);
    WaitForMultipleObjects(threads, h, TRUE, INFINITE);
    QueryPerformanceCounter(&t1);
    for (int i = 0; i < threads; i++)
        CloseHandle(h[i]);
    long long ticks = t1.QuadPart - t0.QuadPart;
    long long calls = (long long)threads * PER_THREAD;
    long long ns = ticks * 1000000000LL / frequency / calls;
    long long per_s = calls * frequency / (ticks > 0 ? ticks : 1);
    out(name);
    out(" threads=");
    dec(threads);
    out(" ns_per_op=");
    dec(ns);
    out(" ops_per_s=");
    dec(per_s);
    out("\n");
}

void entry(void) {
    static WNDCLASSW wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"MinwineProbeDesk";
    ATOM atom = GlobalAddAtomW(L"MinwineProbeAtom");
    go = CreateEventW(0, TRUE, FALSE, 0);
    if (!RegisterClassW(&wc) || !atom || !go) {
        out("setup failed\n");
        ExitProcess(1);
    }
    LARGE_INTEGER freq;
    QueryPerformanceFrequency(&freq);
    int counts[] = {1, 2, 4, 8, 16};
    const char *names[] = {"post   ", "peek   ", "atom   ", "control"};
    for (int c = 0; c < 5; c++)
        for (int m = 0; m < 4; m++) {
            mode = m;
            run_case(names[m], counts[c], freq.QuadPart);
        }
    out("failures ");
    dec(bad);
    out("\n");
    GlobalDeleteAtom(atom);
    ExitProcess(0);
}
