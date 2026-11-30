// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
// D580 evidence, not a test (it was built from tests/guest-progs/ for the
// runs in README.md and removed): `cpu_probe <work_us> <ops>`. The main
// thread works `work_us` microseconds (QPC busy loop) between SendMessageW
// calls to a message-only window another thread owns; prints the wall time,
// the process's CPU time over the exchange, and its CPU time over a
// following idle half second, in microseconds.

#include "bench_window.h"

#define WM_STOP (WM_APP + 1)

static HWND window;
static HANDLE ready;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_STOP) {
        DestroyWindow(h);
        PostQuitMessage(0);
        return 1;
    }
    if (m == WM_APP)
        return (LRESULT)(w + 1);
    return DefWindowProcW(h, m, w, l);
}

static DWORD WINAPI owner(LPVOID arg) {
    (void)arg;
    window = bench_window(L"ZzCpuProbe", proc);
    SetEvent(ready);
    MSG msg;
    while (GetMessageW(&msg, 0, 0, 0) > 0)
        DispatchMessageW(&msg);
    return 0;
}

static ULONGLONG cpu_us(void) {
    FILETIME c, e, k, u;
    GetProcessTimes(GetCurrentProcess(), &c, &e, &k, &u);
    return (((ULONGLONG)k.dwHighDateTime << 32 | k.dwLowDateTime) + ((ULONGLONG)u.dwHighDateTime << 32 | u.dwLowDateTime))
           / 10;
}

static long long parse(const WCHAR **s) {
    long long v = 0;
    while (**s == L' ')
        (*s)++;
    while (**s >= L'0' && **s <= L'9')
        v = v * 10 + (*(*s)++ - L'0');
    return v;
}

void entry(void) {
    (void)&bench_report;
    const WCHAR *a = bench_args();
    long long work_us = parse(&a), ops = parse(&a);
    LONGLONG f = bench_frequency(), work = f * work_us / 1000000;
    ready = CreateEventA(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, owner, 0, 0, 0);
    WaitForSingleObject(ready, INFINITE);
    ULONGLONG c0 = cpu_us();
    LONGLONG s0 = bench_now();
    for (long long i = 0; i < ops; i++) {
        LONGLONG until = bench_now() + work;
        while (bench_now() < until) {
        }
        if (SendMessageW(window, WM_APP, (WPARAM)i, 0) != (LRESULT)(i + 1))
            bench_fail("send");
    }
    LONGLONG s1 = bench_now();
    ULONGLONG c1 = cpu_us();
    Sleep(500);
    ULONGLONG c2 = cpu_us();
    SendMessageW(window, WM_STOP, 0, 0);
    WaitForSingleObject(t, INFINITE);
    out("work_us=");
    dec(work_us);
    out(" wall_us=");
    dec((s1 - s0) * 1000000 / f);
    out(" cpu_us=");
    dec((long long)(c1 - c0));
    out(" idle_cpu_us=");
    dec((long long)(c2 - c1));
    out("\n");
    ExitProcess(0);
}
