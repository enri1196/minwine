// Shared by the window-message benchmarks: message-only windows (a parent
// of HWND_MESSAGE), which need no display.

#include "bench_child.h"

/// A message-only window of a class registered here.
static HWND bench_window(const WCHAR *cls, WNDPROC proc) {
    static WNDCLASSW wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = cls;
    if (!RegisterClassW(&wc))
        bench_fail("RegisterClassW");
    HWND h = CreateWindowExW(0, cls, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, 0, wc.hInstance, 0);
    if (!h)
        bench_fail("CreateWindowExW");
    return h;
}
