// level: kernel32-only
// link: user32
// M11 (D1314): DPI hosting, the dialogs' behaviour on a DPI change, a
// process's DPI, and the physical point functions.
//
// Self-checking. The scenarios come from the functions' pages on Microsoft
// Learn: previous values, invalid values, a window that keeps what its thread
// had, the error Learn names.

#include "m11_b_p12.h"

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }

static HWND make(void) {
    return CreateWindowExW(WS_EX_TOOLWINDOW, L"P12Dpi", L"", WS_POPUP, 10, 20, 60, 40, NULL, NULL, GetModuleHandleW(NULL), NULL);
}

static DWORD WINAPI other(void *p) { return *(DPI_HOSTING_BEHAVIOR *)p = GetThreadDpiHostingBehavior(); }

static void hosting(void) {
    DPI_HOSTING_BEHAVIOR seen = DPI_HOSTING_BEHAVIOR_MIXED;
    HWND before = make();
    check("a thread starts with the default", GetThreadDpiHostingBehavior() == DPI_HOSTING_BEHAVIOR_DEFAULT);
    check("mixed, the default before", SetThreadDpiHostingBehavior(DPI_HOSTING_BEHAVIOR_MIXED) == DPI_HOSTING_BEHAVIOR_DEFAULT);
    check("mixed is set", GetThreadDpiHostingBehavior() == DPI_HOSTING_BEHAVIOR_MIXED);
    check("an invalid value", SetThreadDpiHostingBehavior(7) == DPI_HOSTING_BEHAVIOR_INVALID);
    check("changes nothing", GetThreadDpiHostingBehavior() == DPI_HOSTING_BEHAVIOR_MIXED);
    HWND mixed = make();
    HANDLE t = CreateThread(NULL, 0, other, &seen, 0, NULL);
    WaitForSingleObject(t, 10000);
    CloseHandle(t);
    check("another thread has the default", seen == DPI_HOSTING_BEHAVIOR_DEFAULT);
    check("back, mixed before", SetThreadDpiHostingBehavior(DPI_HOSTING_BEHAVIOR_DEFAULT) == DPI_HOSTING_BEHAVIOR_MIXED);
    check("a window made before", GetWindowDpiHostingBehavior(before) == DPI_HOSTING_BEHAVIOR_DEFAULT);
    check("a window made under mixed keeps it", GetWindowDpiHostingBehavior(mixed) == DPI_HOSTING_BEHAVIOR_MIXED);
    check("no window", GetWindowDpiHostingBehavior(NULL) == DPI_HOSTING_BEHAVIOR_INVALID);
    DestroyWindow(before);
    DestroyWindow(mixed);
}

static void dialogs(void) {
    HWND h = make();
    check("dialog, nothing at first", GetDialogDpiChangeBehavior(h) == 0);
    check("dialog, set two", SetDialogDpiChangeBehavior(h, DDC_DISABLE_ALL | DDC_DISABLE_RESIZE, DDC_DISABLE_ALL | DDC_DISABLE_RESIZE));
    check("dialog, the mask limits the change", SetDialogDpiChangeBehavior(h, DDC_DISABLE_ALL, DDC_DISABLE_CONTROL_RELAYOUT));
    check("dialog, what is left", GetDialogDpiChangeBehavior(h) == DDC_DISABLE_RESIZE);
    FAILS("dialog, no window", SetDialogDpiChangeBehavior(NULL, 1, 1), ERROR_INVALID_HANDLE);
    FAILS("dialog, no window to ask", GetDialogDpiChangeBehavior(NULL), ERROR_INVALID_HANDLE);
    check("control, set", SetDialogControlDpiChangeBehavior(h, DCDC_DISABLE_FONT_UPDATE | DCDC_DISABLE_RELAYOUT, DCDC_DISABLE_RELAYOUT));
    check("control, kept apart from the dialog's", GetDialogControlDpiChangeBehavior(h) == DCDC_DISABLE_RELAYOUT && GetDialogDpiChangeBehavior(h) == DDC_DISABLE_RESIZE);
    FAILS("control, no window", SetDialogControlDpiChangeBehavior(NULL, 1, 1), ERROR_INVALID_HANDLE);
    DestroyWindow(h);
}

static void process(void) {
    DPI_AWARENESS_CONTEXT mine = GetDpiAwarenessContextForProcess(GetCurrentProcess());
    check("the process's DPI for NULL is the system's", GetSystemDpiForProcess(NULL) == GetDpiForSystem());
    check("NULL is this process", AreDpiAwarenessContextsEqual(GetDpiAwarenessContextForProcess(NULL), mine));
    check("a thread without its own has the process's", AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), mine));
    DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
    DPI_AWARENESS_CONTEXT now = GetDpiAwarenessContextForProcess(GetCurrentProcess());
    check("a thread's context is not the process's", AreDpiAwarenessContextsEqual(now, mine));
    UINT dpi = GetSystemDpiForProcess(GetCurrentProcess());
    check("96 for an unaware process", GetAwarenessFromDpiAwarenessContext(mine) != DPI_AWARENESS_UNAWARE || dpi == 96);
    check("some DPI for any", dpi >= 96);
    SetThreadDpiAwarenessContext(old);
    HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    check("a real handle of this process", GetSystemDpiForProcess(h) == dpi);
    CloseHandle(h);
    check("a handle of no process", !GetSystemDpiForProcess((HANDLE)(ULONG_PTR)0x7FFC));
}

static void points(void) {
    HWND h = make();
    POINT p = {5, 6}, outside = {500, 6}, back = {5, 6};
    check("logical to physical", LogicalToPhysicalPoint(h, &p) && p.x == 5 && p.y == 6);
    check("physical to logical", PhysicalToLogicalPoint(h, &back) && back.x == 5 && back.y == 6);
    check("a point outside the client area", !LogicalToPhysicalPoint(h, &outside) && !PhysicalToLogicalPoint(h, &outside));
    SetWindowPos(h, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    check("a window without a size", !LogicalToPhysicalPoint(h, &p) && !PhysicalToLogicalPoint(h, &p));
    check("no window", !LogicalToPhysicalPoint(NULL, &p) && !PhysicalToLogicalPoint(NULL, &p));
    check("a hidden window is at no point", WindowFromPhysicalPoint((POINT){12, 22}) != h);
    DestroyWindow(h);

    h = make();
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    ShowWindow(h, SW_SHOWNOACTIVATE);
    POINT in = {5, 5};
    ClientToScreen(h, &in);
    HWND logical = WindowFromPoint(in);
    check("a per-monitor thread's points are physical", logical == h && WindowFromPhysicalPoint(in) == h);
    DestroyWindow(h);
}

// The DPI_AWARENESS_CONTEXT_* values are small negative numbers in both widths.
static void pseudo(void) {
    static const LONG_PTR all[] = {-1, -2, -3, -4, -5};
    BOOL valid = TRUE, set = TRUE, equal = TRUE;
    for (int i = 0; i < 5; i++) {
        DPI_AWARENESS_CONTEXT c = (DPI_AWARENESS_CONTEXT)all[i];
        valid &= IsValidDpiAwarenessContext(c);
        DPI_AWARENESS_CONTEXT old = SetThreadDpiAwarenessContext(c), now = GetThreadDpiAwarenessContext();
        set &= old && AreDpiAwarenessContextsEqual(now, c) && GetAwarenessFromDpiAwarenessContext(now) == GetAwarenessFromDpiAwarenessContext(c);
        for (int j = 0; j < 5; j++) equal &= AreDpiAwarenessContextsEqual(c, (DPI_AWARENESS_CONTEXT)all[j]) == (i == j);
        SetThreadDpiAwarenessContext(old);
    }
    check("the five contexts are valid", valid && !IsValidDpiAwarenessContext((DPI_AWARENESS_CONTEXT)(LONG_PTR)-6));
    check("a thread takes each", set);
    check("no two are equal", equal);
    check("their awareness", GetAwarenessFromDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == DPI_AWARENESS_PER_MONITOR_AWARE &&
                                 GetAwarenessFromDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE) == DPI_AWARENESS_UNAWARE);
    FAILS("no context", SetThreadDpiAwarenessContext(NULL), ERROR_INVALID_PARAMETER);
    HRESULT(WINAPI * ask)(HANDLE, int *) = (void *)GetProcAddress(LoadLibraryA("shcore.dll"), "GetProcessDpiAwareness");
    int mine = -1, null = -2;
    check("shcore knows the current process's pseudo-handle", ask && ask(GetCurrentProcess(), &mine) == S_OK && ask(NULL, &null) == S_OK && mine == null);
}

// Last: the process's awareness is set once.
static void process_set(void) {
    BOOL first = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    check("the process takes one", first && AreDpiAwarenessContextsEqual(GetDpiAwarenessContextForProcess(NULL), DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
    FAILS("once", SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE), ERROR_ACCESS_DENIED);
}

void entry(void) {
    begin();
    reg(L"P12Dpi", proc);
    process();
    hosting();
    dialogs();
    points();
    pseudo();
    process_set();
    end();
}
