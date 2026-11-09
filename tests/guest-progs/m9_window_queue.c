// level: kernel32-only
// link: minwine_user32
// cflags: -ffreestanding -fno-builtin -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
// M9 Task 04 window queue probe: finds where the stray 0x60 message comes from. It
// repeats the window steps of m9_window.c (create, show, sleep, post, dispatch) and
// prints the head of the thread queue after each step, then drains the queue. Each
// scenario runs on its own thread, so it has its own queue. One scenario shows the
// window and one leaves it hidden. Nothing is asserted: the probe only records.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>

static const WCHAR cls[] = L"MinwineQueueProbe";
static HINSTANCE inst;

// The same close handling as m9_window.c: a WM_CLOSE with wParam 0 is ignored, one with
// wParam 1 destroys the window and posts a quit.
static LRESULT CALLBACK wndproc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_CLOSE) {
        if (w == 1) {
            DestroyWindow(h);
            PostQuitMessage(37);
        }
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

static void out(const char *s) {
    DWORD n = 0;
    unsigned len = 0;
    while (s[len]) len++;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, len, &n, 0);
}

static void hexw(unsigned long long v) {
    char b[16];
    for (int k = 0; k < 16; k++) b[k] = "0123456789abcdef"[(v >> (60 - 4 * k)) & 15];
    DWORD n = 0;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), b, 16, &n, 0);
}

static void show_msg(const MSG *m) {
    out(" msg=");
    hexw(m->message);
    out(" hwnd=");
    hexw((unsigned long long)m->hwnd);
    out(" w=");
    hexw(m->wParam);
    out(" l=");
    hexw(m->lParam);
}

static void tag(const char *step) {
    MSG m;
    out("  ");
    out(step);
    out(":");
    if (PeekMessageW(&m, 0, 0, 0, PM_NOREMOVE)) {
        out(" head");
        show_msg(&m);
    } else {
        out(" queue empty");
    }
    out("\n");
}

static void drain(void) {
    MSG m;
    int k = 0;
    while (k < 32 && PeekMessageW(&m, 0, 0, 0, PM_REMOVE)) {
        out("  drain");
        show_msg(&m);
        out("\n");
        k++;
    }
    out("  drained=");
    hexw((unsigned long long)k);
    out("\n");
}

static DWORD WINAPI scenario(void *arg) {
    int show = (int)(uintptr_t)arg;
    MSG m;
    out(show ? "scenario: shown window\n" : "scenario: hidden window\n");
    tag("0 start");
    HWND h = CreateWindowExW(0, cls, L"minwine window queue probe", WS_OVERLAPPEDWINDOW, 100, 100, 640, 400, 0, 0, inst, 0);
    tag("1 created");
    if (show) ShowWindow(h, SW_SHOW);
    tag(show ? "2 shown" : "2 not shown");
    Sleep(1500);
    tag("3 after 1.5 s");
    PostMessageW(h, WM_APP + 1, 0x1234567887654321ULL, 0);
    tag("4 posted WM_APP+1 to the window");
    if (PeekMessageW(&m, h, WM_APP + 1, WM_APP + 1, PM_REMOVE)) DispatchMessageW(&m);
    tag("5 dispatched WM_APP+1");
    PostMessageW(0, WM_APP + 2, 7, 8);
    tag("6 posted WM_APP+2 to the thread");
    PeekMessageW(&m, (HWND)-1, WM_APP + 2, WM_APP + 2, PM_REMOVE);
    tag("7 removed WM_APP+2");
    out("  queue after the window steps:\n");
    drain();
    PostMessageW(h, WM_CLOSE, 0, 0);
    if (PeekMessageW(&m, h, WM_CLOSE, WM_CLOSE, PM_REMOVE)) DispatchMessageW(&m);
    tag("8 close requested, ignored");
    PostMessageW(h, WM_CLOSE, 1, 0);
    if (PeekMessageW(&m, h, WM_CLOSE, WM_CLOSE, PM_REMOVE)) DispatchMessageW(&m);
    tag("9 close accepted, window destroyed");
    drain();
    return 0;
}

void entry(void) {
    inst = GetModuleHandleW(0);
    WNDCLASSEXW wc = {0};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = wndproc;
    wc.hInstance = inst;
    wc.lpszClassName = cls;
    if (!RegisterClassExW(&wc)) {
        out("register failed\n");
        ExitProcess(1);
    }
    for (int show = 1; show >= 0; show--) {
        HANDLE t = CreateThread(0, 0, scenario, (void *)(uintptr_t)show, 0, 0);
        if (!t) {
            out("thread create failed\n");
            ExitProcess(1);
        }
        WaitForSingleObject(t, 10000);
        CloseHandle(t);
    }
    out("m9 window queue probe: end\n");
    ExitProcess(0);
}
