// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
// Common benchmark `peek-message-empty`: PeekMessageW(PM_REMOVE) on the
// empty queue of a thread that owns a visible top-level window, as a game's
// message loop polls between frames. The window is shown and its first
// messages are drained before the batch. A message that arrives during the
// batch (the compositor's) is dispatched and not counted; one operation is
// one PeekMessageW that returned FALSE. An engine without a display (the CI
// smoke, Wine and Proton under `bench`) cannot make the window: the thread
// then owns a message-only window instead.

#include "bench_child.h"

#define OPERATIONS 1000000

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    return DefWindowProcW(h, m, w, l);
}

/// Dispatch whatever is queued; how many messages there were.
static int drain(void) {
    MSG msg;
    int n = 0;
    while (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE)) {
        DispatchMessageW(&msg);
        n++;
    }
    return n;
}

void entry(void) {
    static WNDCLASSW wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"MinwineBenchPeek";
    if (!RegisterClassW(&wc))
        bench_fail("RegisterClassW");
    HWND h = CreateWindowExW(0, wc.lpszClassName, L"minwine bench", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 320, 240,
                             0, 0, wc.hInstance, 0);
    if (!h)
        h = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, wc.hInstance, 0);
    if (!h)
        bench_fail("CreateWindowExW");
    // The show, the activation and the compositor's first configure.
    for (int i = 0; i < 20; i++) {
        drain();
        Sleep(10);
    }
    drain();
    LONGLONG frequency = bench_frequency();
    MSG msg;
    long long empty = 0;
    LONGLONG start = bench_now();
    while (empty < OPERATIONS) {
        if (PeekMessageW(&msg, 0, 0, 0, PM_REMOVE))
            DispatchMessageW(&msg);
        else
            empty++;
    }
    LONGLONG end = bench_now();
    if (!DestroyWindow(h))
        bench_fail("DestroyWindow");
    bench_report("peek-message-empty", OPERATIONS, frequency, start, end, empty);
}
