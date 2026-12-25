// level: crt
// link: user32
//
// M11, D1206: DefWindowProc's WM_SYSCOMMAND for SC_MINIMIZE, SC_MAXIMIZE and
// SC_RESTORE shows the window as ShowWindow does, and a program that handles
// the command itself keeps its window as it is. A window that sizes itself from
// the WM_ACTIVATEAPP of its own restore, as DXVK's fullscreen window does, is
// restored and has the size it asked for.
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure
// count as the exit code. `watch <ms>` checks what no test can by itself: the
// window minimizes when the focus leaves it, as a fullscreen game does, and
// every change of its state is printed. Take the focus away and give it back:
// the window is restored.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

static int failures, keep, watch, sizing, sized, restores;

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_SYSCOMMAND) {
        restores += (w & 0xFFF0) == SC_RESTORE;
        if (keep)
            return 0;
    }
    if (m == WM_ACTIVATEAPP && watch) {
        printf("WM_ACTIVATEAPP %d\n", (int)w);
        if (!w)
            ShowWindow(h, SW_MINIMIZE);
    }
    if (m == WM_ACTIVATEAPP && w && sizing) {
        sized++;
        SetWindowPos(h, NULL, 0, 0, 400, 300, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    return DefWindowProcA(h, m, w, l);
}

static void pump(void) {
    MSG m;
    while (PeekMessageA(&m, NULL, 0, 0, PM_REMOVE))
        DispatchMessageA(&m);
}

int main(int argc, char **argv) {
    WNDCLASSA wc = {.lpfnWndProc = proc, .hInstance = GetModuleHandleA(NULL), .lpszClassName = "m11_syscommand"};
    RegisterClassA(&wc);
    HWND h = CreateWindowExA(0, wc.lpszClassName, "m11_syscommand_show", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 320,
                             240, NULL, NULL, wc.hInstance, NULL);
    if (!h) {
        printf("FAIL no window\n");
        return 1;
    }
    pump();
    if (argc > 2 && !strcmp(argv[1], "watch")) {
        watch = 1;
        DWORD start = GetTickCount();
        int last = -1;
        while (GetTickCount() - start < strtoul(argv[2], NULL, 10)) {
            pump();
            if (IsIconic(h) != last) {
                last = IsIconic(h);
                printf("minimized: %d, SC_RESTORE seen: %d\n", last, restores);
                fflush(stdout);
            }
            Sleep(10);
        }
        return 0;
    }
    check("SC_MINIMIZE answers 0", SendMessageA(h, WM_SYSCOMMAND, SC_MINIMIZE, 0) == 0);
    check("SC_MINIMIZE minimizes", IsIconic(h));
    check("SC_RESTORE answers 0", SendMessageA(h, WM_SYSCOMMAND, SC_RESTORE, 0) == 0);
    check("SC_RESTORE restores a minimized window", !IsIconic(h) && !IsZoomed(h));
    SendMessageA(h, WM_SYSCOMMAND, SC_MAXIMIZE, 0);
    check("SC_MAXIMIZE maximizes", IsZoomed(h) && !IsIconic(h));
    SendMessageA(h, WM_SYSCOMMAND, SC_MINIMIZE, 0);
    SendMessageA(h, WM_SYSCOMMAND, SC_RESTORE, 0);
    check("SC_RESTORE goes back to maximized", IsZoomed(h) && !IsIconic(h));
    // The low four bits are the system's own.
    SendMessageA(h, WM_SYSCOMMAND, SC_RESTORE | 2, 0);
    check("SC_RESTORE restores a maximized window", !IsZoomed(h) && !IsIconic(h));
    ShowWindow(h, SW_MINIMIZE);
    check("the only window is active no more", GetActiveWindow() != h);
    sizing = 1;
    SendMessageA(h, WM_SYSCOMMAND, SC_RESTORE, 0);
    sizing = 0;
    RECT r;
    GetWindowRect(h, &r);
    check("WM_ACTIVATEAPP comes with the restore", sized == 1);
    check("sized while it is activated: restored", !IsIconic(h) && GetActiveWindow() == h);
    check("sized while it is activated: the size asked", r.right - r.left == 400 && r.bottom - r.top == 300);
    keep = 1;
    SendMessageA(h, WM_SYSCOMMAND, SC_MINIMIZE, 0);
    check("a program that handles the command keeps its window", !IsIconic(h));
    DestroyWindow(h);
    printf("%d failure(s)\n", failures);
    return failures;
}
