// level: crt
// link: user32 gdi32
//
// M11, D1317, self-checking (D49, oracle = no): pointer, touch and gesture
// functions as on a PC without a touch screen, DefRawInputProc, WinHelp, the
// shell window and PaintDesktop, by Microsoft Learn's pages. The errors Learn
// doesn't name are those of native run r2 (52106714478, D1419), on a machine
// without a touch screen or a mouse.
#define _WIN32_WINNT 0x0A00
#include "m11_b_p13.h"

BOOL WINAPI SetShellWindow(HWND);
BOOL WINAPI SetShellWindowEx(HWND, HWND);

static void refused(const char *what, int ok) {
    DWORD e = GetLastError();
    printf("observe %s: error %lu\n", what, e);
    check(what, !ok && e);
    SetLastError(0);
}
static void refused_with(const char *what, int ok, DWORD want) {
    DWORD e = GetLastError();
    refused(what, ok);
    is(what, e, want);
}
static DWORD WINAPI unregister(void *h) {
    SetLastError(0);
    return UnregisterTouchWindow(h) ? 0 : GetLastError();
}

static void pointers(HWND h) {
    UINT32 n = 99, m = 9;
    static char room[4096];
    RECT r;
    check("no pointer device is there", GetPointerDevices(&n, NULL) && n == 0);
    SetLastError(0);
    refused("GetPointerDevice", GetPointerDevice((HANDLE)4, (POINTER_DEVICE_INFO *)room));
    refused("GetPointerDeviceCursors", GetPointerDeviceCursors((HANDLE)4, &n, NULL));
    refused("GetPointerDeviceProperties", GetPointerDeviceProperties((HANDLE)4, &n, NULL));
    refused_with("GetPointerDeviceRects", GetPointerDeviceRects((HANDLE)4, &r, &r), ERROR_INVALID_PARAMETER);
    check("a window may wait for one", RegisterPointerDeviceNotifications(h, TRUE));
    n = 1;
    // The mouse's id. Run r2 has no error for it; the type is inferred.
    POINTER_INPUT_TYPE type = 0;
    check("GetPointerType", GetPointerType(1, &type));
    printf("observe pointer type: %d\n", (int)type);
    refused("GetPointerCursorId", GetPointerCursorId(1, &n));
    refused("GetPointerInfo", GetPointerInfo(1, (POINTER_INFO *)room));
    refused("GetPointerInfoHistory", GetPointerInfoHistory(1, &n, (POINTER_INFO *)room));
    refused("GetPointerFrameInfo", GetPointerFrameInfo(1, &n, (POINTER_INFO *)room));
    refused("GetPointerFrameInfoHistory", GetPointerFrameInfoHistory(1, &m, &n, (POINTER_INFO *)room));
    refused("GetPointerTouchInfo", GetPointerTouchInfo(1, (POINTER_TOUCH_INFO *)room));
    refused("GetPointerTouchInfoHistory", GetPointerTouchInfoHistory(1, &n, (POINTER_TOUCH_INFO *)room));
    refused("GetPointerFrameTouchInfo", GetPointerFrameTouchInfo(1, &n, (POINTER_TOUCH_INFO *)room));
    refused("GetPointerFrameTouchInfoHistory", GetPointerFrameTouchInfoHistory(1, &m, &n, (POINTER_TOUCH_INFO *)room));
    refused("GetPointerPenInfo", GetPointerPenInfo(1, (POINTER_PEN_INFO *)room));
    refused("GetPointerPenInfoHistory", GetPointerPenInfoHistory(1, &n, (POINTER_PEN_INFO *)room));
    refused("GetPointerFramePenInfo", GetPointerFramePenInfo(1, &n, (POINTER_PEN_INFO *)room));
    refused("GetPointerFramePenInfoHistory", GetPointerFramePenInfoHistory(1, &m, &n, (POINTER_PEN_INFO *)room));
    refused("GetPointerInputTransform", GetPointerInputTransform(1, 1, (INPUT_TRANSFORM *)room));
    refused_with("SkipPointerFrameMessages", SkipPointerFrameMessages(1), ERROR_ACCESS_DENIED);
    check("the mouse is no pointer", !IsMouseInPointerEnabled());
    // Learn: the first call succeeds and decides. minwine can only do FALSE.
    check("and may stay none", EnableMouseInPointer(FALSE) && !IsMouseInPointerEnabled());
    refused_with("EnableMouseInPointer(TRUE) after that", EnableMouseInPointer(TRUE), ERROR_ACCESS_DENIED);
}

static void touch(HWND h) {
    ULONG f = 77;
    check("a window is not for touch", !IsTouchWindow(h, &f) && f == 77);
    check("until it is registered", RegisterTouchWindow(h, TWF_WANTPALM) && IsTouchWindow(h, &f) && f == TWF_WANTPALM);
    check("the flags may be left out", IsTouchWindow(h, NULL));
    check("registered again it has the new flags", RegisterTouchWindow(h, 0) && IsTouchWindow(h, &f) && f == 0);
    DWORD e = 0;
    HANDLE t = CreateThread(NULL, 0, unregister, h, 0, NULL);
    WaitForSingleObject(t, 10000), GetExitCodeThread(t, &e), CloseHandle(t);
    is("another thread can't take it back", e, ERROR_ACCESS_DENIED);
    check("the window's can", UnregisterTouchWindow(h) && !IsTouchWindow(h, NULL));
    check("and twice", UnregisterTouchWindow(h));
    SetLastError(0);
    refused("IsTouchWindow of no window", IsTouchWindow((HWND)(LONG_PTR)0x7FFFFFF0, NULL));
}

static void gestures(HWND h) {
    HWND child = CreateWindowExW(0, L"STATIC", L"", WS_CHILD, 0, 0, 5, 5, h, NULL, NULL, NULL);
    GESTURECONFIG g[3] = {{GID_ZOOM, 9, 9}, {GID_ROTATE, 9, 9}, {GID_PAN, 9, 9}};
    UINT n = 3;
    check("gestures have a setting", GetGestureConfig(h, 0, 0, &n, g, sizeof g[0]));
    int none = 1;
    for (int i = 0; i < 3; i++) none &= !g[i].dwWant && !g[i].dwBlock;
    check("which is nothing at first", none);
    GESTURECONFIG s[2] = {{GID_PAN, GC_PAN | GC_PAN_WITH_SINGLE_FINGER_VERTICALLY, GC_PAN_WITH_GUTTER}, {GID_ZOOM, 0, GC_ZOOM}};
    check("it can be changed", SetGestureConfig(h, 0, 2, s, sizeof s[0]));
    check("and is read back", GetGestureConfig(h, 0, 0, &n, g, sizeof g[0]) && g[2].dwWant == s[0].dwWant &&
                                  g[2].dwBlock == s[0].dwBlock && g[0].dwWant == 0 && g[0].dwBlock == GC_ZOOM);
    g[0].dwID = GID_ZOOM, n = 1;
    check("a child has its parent's when asked", GetGestureConfig(child, 0, GCF_INCLUDE_ANCESTORS, &n, g, sizeof g[0]) &&
                                                     g[0].dwBlock == GC_ZOOM);
    GESTURECONFIG all = {0, 0, GC_ALLGESTURES};
    g[0].dwID = GID_ROTATE;
    check("all of them at once", SetGestureConfig(h, 0, 1, &all, sizeof all) && GetGestureConfig(h, 0, 0, &n, g, sizeof g[0]) &&
                                     g[0].dwWant == 0 && g[0].dwBlock == GC_ROTATE);
    check("a wrong size", !GetGestureConfig(h, 0, 0, &n, g, 11) && GetLastError() == ERROR_INVALID_PARAMETER);
    GESTURECONFIG two[2] = {{0, GC_ALLGESTURES, 0}, {GID_PAN, 1, 0}};
    SetLastError(0);
    refused("SetGestureConfig: 0 with another", SetGestureConfig(h, 0, 2, two, sizeof two[0]));
    check("SetGestureConfig: a reserved value", SetGestureConfig(h, 1, 1, &all, sizeof all));
    SetLastError(0);
    GESTUREINFO info = {0};
    check("a GESTUREINFO needs its size", !GetGestureInfo((HGESTUREINFO)4, &info) && GetLastError() == ERROR_INVALID_PARAMETER);
    info.cbSize = sizeof info;
    SetLastError(0);
    refused("GetGestureInfo", GetGestureInfo((HGESTUREINFO)4, &info));
    refused_with("GetGestureExtraArgs", GetGestureExtraArgs((HGESTUREINFO)4, 4, (BYTE *)&n), ERROR_NO_DATA);
    refused("CloseGestureInfoHandle", CloseGestureInfoHandle((HGESTUREINFO)4));
}

static void shell(HWND h) {
    MOUSEMOVEPOINT p = {1, 1, 0, 0}, out[64];
    SetLastError(0);
    check("no mouse history, no point", GetMouseMovePointsEx(sizeof p, &p, out, 64, GMMP_USE_DISPLAY_POINTS) == -1);
    // Run r2 had no access to the input desktop: error 5 here, and in 32 bits
    // before the number of points is looked at.
    printf("observe GetMouseMovePointsEx of no point: error %lu\n", GetLastError());
    refused("GetMouseMovePointsEx: 65 points", GetMouseMovePointsEx(sizeof p, &p, out, 65, GMMP_USE_DISPLAY_POINTS) != -1);
    // Without an error in 32 bits on Windows, or without a failure.
    int wrong = GetMouseMovePointsEx(3, &p, out, 1, GMMP_USE_DISPLAY_POINTS);
    if (sizeof(void *) == 8)
        refused("GetMouseMovePointsEx: a wrong size", wrong != -1);
    else
        minwine_own("GetMouseMovePointsEx: a wrong size", wrong == -1 && GetLastError());
    SetLastError(0);
    check("DefRawInputProc looks at the size", DefRawInputProc(NULL, 0, sizeof(RAWINPUTHEADER)) == 0);
    check("and only there", DefRawInputProc(NULL, 5, 1) == -1);
    // Windows has a program for it, which minwine has not: TRUE there.
    minwine_own("WinHelpW", !WinHelpW(h, L"p13.hlp", HELP_CONTENTS, 0));
    minwine_own("WinHelpA", !WinHelpA(h, "p13.hlp", HELP_CONTENTS, 0));
    check("no help to quit", WinHelpW(h, NULL, HELP_QUIT, 0));
    // The rest would touch the shell of a real desktop.
    if (GetShellWindow()) {
        printf("a shell runs: its window is left alone\n");
        return;
    }
    HWND other = CreateWindowExW(0, L"STATIC", L"", WS_OVERLAPPED, 0, 0, 5, 5, NULL, NULL, NULL, NULL);
    check("a program can be the shell", SetShellWindow(h) && GetShellWindow() == h);
    refused("SetShellWindowEx: a second", SetShellWindowEx(other, other));
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    HBITMAP b = CreateCompatibleBitmap(screen, 8, 8);
    SelectObject(dc, b);
    PatBlt(dc, 0, 0, 8, 8, WHITENESS);
    IntersectClipRect(dc, 0, 0, 4, 8);
    check("the desktop is painted", PaintDesktop(dc) && GetPixel(dc, 2, 2) == GetSysColor(COLOR_DESKTOP));
    SelectClipRgn(dc, NULL);
    is("in the clipping region only", GetPixel(dc, 6, 2), RGB(255, 255, 255));
    DeleteDC(dc), DeleteObject(b), ReleaseDC(NULL, screen);
    refused("PaintDesktop of no DC", PaintDesktop((HDC)4));
}

int main(void) {
    HWND h = CreateWindowExW(0, L"STATIC", L"p13", WS_OVERLAPPED, 0, 0, 50, 50, NULL, NULL, NULL, NULL);
    pointers(h);
    touch(h);
    gestures(h);
    shell(h);
    DestroyWindow(h);
    check("a shell window that is gone is none", !GetShellWindow() || FindWindowW(L"Shell_TrayWnd", NULL));
    printf("failures: %d\n", failures);
    return failures;
}
