// level: crt
// link: user32
//
// M11, D1317, self-checking (D49, oracle = no): GetMouseMovePointsEx and
// BlockInput with moves the program injects into its own window, by Microsoft
// Learn's pages and native run r2 (D1419). "observe" lines show what neither
// settles. It injects nothing unless its own window has the foreground.
//
// Windows Server's runner, which has no mouse, finds no point of the history,
// although the window saw the moves: the program takes that on a server.
#define _WIN32_WINNT 0x0A00
#include "m11_b_p13.h"

static HWND window;
static int moves;
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_MOUSEMOVE) moves++;
    return DefWindowProcW(h, m, wp, lp);
}
static UINT to(int x, int y, ULONG_PTR extra) {
    INPUT i = {INPUT_MOUSE};
    int cx = GetSystemMetrics(SM_CXSCREEN), cy = GetSystemMetrics(SM_CYSCREEN);
    i.mi.dx = (x * 65536 + 65535) / cx, i.mi.dy = (y * 65536 + 65535) / cy;
    i.mi.dwFlags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, i.mi.dwExtraInfo = extra;
    return SendInput(1, &i, sizeof i);
}
static DWORD WINAPI elsewhere(void *arg) {
    int *r = arg;
    SetLastError(0);
    r[0] = BlockInput(FALSE), r[1] = GetLastError();
    r[2] = to(r[4], r[5], 0), r[3] = GetLastError();
    return 0;
}
static DWORD WINAPI blocks_and_ends(void *arg) {
    *(int *)arg = BlockInput(TRUE);
    return 0;
}

int main(void) {
    WNDCLASSW c = {.lpfnWndProc = proc, .lpszClassName = L"p13 input", .hInstance = GetModuleHandleW(NULL)};
    RegisterClassW(&c);
    window = CreateWindowExW(0, c.lpszClassName, L"p13 input", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 40, 40, 400, 300, NULL, NULL,
                             c.hInstance, NULL);
    SetForegroundWindow(window);
    int shown = 0;
    for (int i = 0; i < 50 && !(shown = GetForegroundWindow() == window && GetFocus() == window); i++) run_for(100, NULL);
    check("the window is in front", shown);
    if (!shown) return 1;
    run_for(500, NULL);

    POINT o = {60, 60};
    ClientToScreen(window, &o);
    for (int i = 0; i < 5; i++) {
        if (to(o.x + 10 * i, o.y + i, 0x500 + i) != 1) check("a move is injected", 0);
        run_for(30, NULL);
    }
    check("the window saw moves", moves > 0);
    POINT p;
    GetCursorPos(&p);
    printf("observe the last point: %ld %ld from the one asked for\n", p.x - o.x - 40, p.y - o.y - 4);
    MOUSEMOVEPOINT at = {p.x & 0xFFFF, p.y & 0xFFFF, 0, 0}, out[64];
    SetLastError(0);
    int n = GetMouseMovePointsEx(sizeof at, &at, out, 64, GMMP_USE_DISPLAY_POINTS);
    OSVERSIONINFOEXW server = {sizeof server, .wProductType = VER_NT_WORKSTATION};
    if (n == -1 && GetLastError() == ERROR_POINT_NOT_FOUND &&
        !VerifyVersionInfoW(&server, VER_PRODUCT_TYPE, VerSetConditionMask(0, VER_PRODUCT_TYPE, VER_EQUAL))) {
        printf("observe: this server has no history of the mouse\n");
        goto block;
    }
    check("the history has the moves", n >= 5 && n <= 64);
    check("the given point first", n > 0 && out[0].x == at.x && out[0].y == at.y);
    int walked = n >= 5, timed = n >= 5, i = 0;
    // The compositor's own motion may stand between the injected ones.
    for (int want = 4; want >= 0 && walked; want--) {
        while (i < n && out[i].dwExtraInfo != (ULONG_PTR)(0x500 + want)) i++;
        walked = i < n;
    }
    for (int j = 1; j < n; j++) timed &= (int)(out[j - 1].time - out[j].time) >= 0;
    check("then the older ones, with their extra information", walked);
    check("with their times", timed);
    is("as many as asked", GetMouseMovePointsEx(sizeof at, &at, out, 2, GMMP_USE_DISPLAY_POINTS), 2);
    at.time = out[0].time + 100000;
    SetLastError(0);
    check("a time that is not there", GetMouseMovePointsEx(sizeof at, &at, out, 2, GMMP_USE_DISPLAY_POINTS) == -1);
    printf("observe its error: %lu\n", GetLastError());
    at.time = 0;
    n = GetMouseMovePointsEx(sizeof at, &at, out, 1, GMMP_USE_HIGH_RESOLUTION_POINTS);
    int cx = GetSystemMetrics(SM_CXVIRTUALSCREEN), left = GetSystemMetrics(SM_XVIRTUALSCREEN);
    int back = (int)((long long)out[0].x * cx / 65536) + left;
    check("in high resolution too", n == 1 && back >= p.x - 1 && back <= p.x + 1);

block:
    SetLastError(0);
    int blocked = BlockInput(TRUE);
    printf("observe BlockInput: %d, error %lu\n", blocked, blocked ? 0 : GetLastError());
    if (blocked) {
        check("a second block fails", !BlockInput(TRUE));
        int r[6] = {9, 9, 9, 9, o.x + 90, o.y + 90};
        HANDLE t = CreateThread(NULL, 0, elsewhere, r, 0, NULL);
        WaitForSingleObject(t, 10000), CloseHandle(t);
        is("another thread can't unblock", r[0], 0);
        check("which sets no error", !r[1]);
        check("its SendInput says that all went in", r[2] == 1 && !r[3]);
        run_for(50, NULL);
        GetCursorPos(&p);
        check("nor move the mouse", p.x != o.x + 90 || p.y != o.y + 90);
        is("the blocking thread can", to(o.x + 20, o.y + 20, 0), 1);
        run_for(50, NULL);
        GetCursorPos(&p);
        check("and the mouse is there", abs(p.x - o.x - 20) <= 1 && abs(p.y - o.y - 20) <= 1);
        check("it unblocks", BlockInput(FALSE));
        int other = 0;
        t = CreateThread(NULL, 0, blocks_and_ends, &other, 0, NULL);
        WaitForSingleObject(t, 10000), CloseHandle(t);
        run_for(100, NULL);
        check("a thread that ends takes its block with it", other && BlockInput(TRUE) && BlockInput(FALSE));
    }
    DestroyWindow(window);
    printf("failures: %d\n", failures);
    return failures;
}
