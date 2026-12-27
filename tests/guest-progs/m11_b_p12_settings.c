// level: kernel32-only
// link: user32 gdi32 advapi32
// M11 (D1314): system colours, the caret's rate, swapped buttons, DragDetect,
// layout and rotation preferences, touch feedback and proximity,
// CalculatePopupWindowPosition, GetGuiResources, FlashWindow and some calls
// that only phnt or winuser.h declares.
//
// Self-checking. The scenarios come from each function's page on Microsoft
// Learn; AllowForegroundActivation and EndDeferWindowPosEx from phnt,
// SetMessageQueue from winuser.h. The error codes are inferred, and so is what
// DragDetect answers without a pressed button. Native run r2 (52106714478,
// D1419) answered some of them otherwise: those are marked as minwine's own.
// It pressed no button, its pointer being over another window.

#include "m11_b_p12.h"

static HWND window;
static int changed, painted, downs[2], captions[4], caption_count;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_SYSCOLORCHANGE: changed++; break;
    case WM_ERASEBKGND: painted++; break;
    case WM_LBUTTONDOWN: downs[0]++; return 0;
    case WM_RBUTTONDOWN: downs[1]++; return 0;
    case WM_NCACTIVATE:
        if (caption_count < 4) captions[caption_count++] = (int)w;
        break;
    }
    return DefWindowProcW(h, m, w, l);
}

static void pump(DWORD ms) {
    MSG m;
    for (DWORD start = GetTickCount(); GetTickCount() - start < ms; Sleep(1))
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
}

static void colours(void) {
    INT which[3] = {COLOR_WINDOW, 99, COLOR_HIGHLIGHT};
    COLORREF to[3] = {RGB(1, 2, 3), RGB(9, 9, 9), RGB(4, 5, 6)}, old[3];
    HBRUSH brush = GetSysColorBrush(COLOR_WINDOW);
    LOGBRUSH l;
    old[0] = GetSysColor(COLOR_WINDOW), old[2] = GetSysColor(COLOR_HIGHLIGHT), old[1] = 0;
    changed = painted = 0;
    check("SetSysColors", SetSysColors(3, which, to));
    check("GetSysColor has the new colours", GetSysColor(COLOR_WINDOW) == to[0] && GetSysColor(COLOR_HIGHLIGHT) == to[2]);
    check("the brush keeps its handle", GetSysColorBrush(COLOR_WINDOW) == brush);
    check("and has the new colour", GetObjectW(brush, sizeof l, &l) && l.lbColor == to[0]);
    check("the window hears of it", changed == 1);
    UpdateWindow(window);
    check("and is painted again", painted > 0);
    HDC dc = GetDC(window);
    RECT r = {0, 0, 5, 5};
    FillRect(dc, &r, (HBRUSH)(COLOR_HIGHLIGHT + 1));
    check("COLOR_HIGHLIGHT + 1 fills with it", GetPixel(dc, 2, 2) == to[2]);
    ReleaseDC(window, dc);
    check("back again", SetSysColors(3, which, old) && GetSysColor(COLOR_WINDOW) == old[0]);
    OWN_FAILS("no arrays", SetSysColors(1, NULL, to), ERROR_INVALID_PARAMETER);
}

static void rates(void) {
    UINT old = GetCaretBlinkTime();
    check("SetCaretBlinkTime", SetCaretBlinkTime(200) && GetCaretBlinkTime() == 200);
    check("no blinking", SetCaretBlinkTime(INFINITE) && GetCaretBlinkTime() == INFINITE);
    check("a caret that does not blink", CreateCaret(window, NULL, 2, 10) && ShowCaret(window) && DestroyCaret());
    check("the old rate", SetCaretBlinkTime(old) && GetCaretBlinkTime() == old);
}

static void layout(void) {
    DWORD l = 7;
    ORIENTATION_PREFERENCE o = 7;
    AR_STATE s = 0;
    check("the layout is left to right", GetProcessDefaultLayout(&l) && l == 0);
    check("LAYOUT_RTL", SetProcessDefaultLayout(LAYOUT_RTL) && GetProcessDefaultLayout(&l) && l == LAYOUT_RTL);
    HWND top = CreateWindowExW(0, L"P12Settings", L"", WS_POPUP, 0, 0, 5, 5, NULL, NULL, NULL, NULL);
    HWND owned = CreateWindowExW(0, L"P12Settings", L"", WS_POPUP, 0, 0, 5, 5, window, NULL, NULL, NULL);
    check("a window without an owner takes it", GetWindowLongW(top, GWL_EXSTYLE) & WS_EX_LAYOUTRTL);
    check("an owned one does not", !(GetWindowLongW(owned, GWL_EXSTYLE) & WS_EX_LAYOUTRTL));
    DestroyWindow(top);
    DestroyWindow(owned);
    check("and back", SetProcessDefaultLayout(0) && GetProcessDefaultLayout(&l) && l == 0);
    OWN_FAILS("no such layout", SetProcessDefaultLayout(2), ERROR_INVALID_PARAMETER);
    OWN_FAILS("nowhere to put it", GetProcessDefaultLayout(NULL), ERROR_INVALID_PARAMETER);

    check("no rotation preference", GetDisplayAutoRotationPreferences(&o) && o == ORIENTATION_PREFERENCE_NONE);
    check("two preferences", SetDisplayAutoRotationPreferences(ORIENTATION_PREFERENCE_LANDSCAPE | ORIENTATION_PREFERENCE_PORTRAIT));
    check("are kept", GetDisplayAutoRotationPreferences(&o) && o == 3);
    FAILS("no such orientation", SetDisplayAutoRotationPreferences(0x10), ERROR_INVALID_PARAMETER);
    minwine_own("the rotation state", GetAutoRotationState(&s) && (s & AR_NOT_SUPPORTED));
}

static void feedback(void) {
    HWND child = CreateWindowExW(0, L"P12Settings", L"", WS_CHILD, 0, 0, 5, 5, window, NULL, NULL, NULL);
    BOOL v = 7, off = FALSE, on = TRUE;
    UINT32 n = sizeof v;
    // What is in the buffer after FALSE is not documented, and not what was
    // there before (run r2).
    check("feedback is not configured", !GetWindowFeedbackSetting(window, FEEDBACK_TOUCH_TAP, 0, &n, &v));
    check("turned off", SetWindowFeedbackSetting(window, FEEDBACK_TOUCH_TAP, 0, sizeof off, &off));
    check("is answered", GetWindowFeedbackSetting(window, FEEDBACK_TOUCH_TAP, 0, &n, &v) && !v && n == sizeof v);
    check("another kind is not", !GetWindowFeedbackSetting(window, FEEDBACK_PEN_TAP, 0, &n, &v));
    check("nor is the child", !GetWindowFeedbackSetting(child, FEEDBACK_TOUCH_TAP, 0, &n, &v));
    check("but with its parents", GetWindowFeedbackSetting(child, FEEDBACK_TOUCH_TAP, GWFS_INCLUDE_ANCESTORS, &n, &v) && !v);
    check("the child's own comes first", SetWindowFeedbackSetting(child, FEEDBACK_TOUCH_TAP, 0, sizeof on, &on) &&
          GetWindowFeedbackSetting(child, FEEDBACK_TOUCH_TAP, GWFS_INCLUDE_ANCESTORS, &n, &v) && v == TRUE);
    check("reset", SetWindowFeedbackSetting(window, FEEDBACK_TOUCH_TAP, 0, 0, NULL) &&
          !GetWindowFeedbackSetting(window, FEEDBACK_TOUCH_TAP, 0, &n, &v));
    OWN_FAILS("no such feedback", SetWindowFeedbackSetting(window, 12, 0, sizeof on, &on), ERROR_INVALID_PARAMETER);
    FAILS("reserved flags", SetWindowFeedbackSetting(window, FEEDBACK_PEN_TAP, 1, sizeof on, &on), ERROR_INVALID_PARAMETER);
    FAILS("another size", SetWindowFeedbackSetting(window, FEEDBACK_PEN_TAP, 0, 2, &on), ERROR_INVALID_PARAMETER);
    FAILS("feedback for no window", SetWindowFeedbackSetting(NULL, FEEDBACK_PEN_TAP, 0, sizeof on, &on), ERROR_INVALID_WINDOW_HANDLE);
    DestroyWindow(child);
}

static void proximity(void) {
    typedef BOOL(WINAPI * Rect)(const RECT *, const TOUCH_HIT_TESTING_INPUT *, TOUCH_HIT_TESTING_PROXIMITY_EVALUATION *);
    typedef BOOL(WINAPI * Polygon)(UINT32, const POINT *, const TOUCH_HIT_TESTING_INPUT *,
                                   TOUCH_HIT_TESTING_PROXIMITY_EVALUATION *);
    Rect rect = USER32(Rect, "EvaluateProximityToRect");
    Polygon polygon = USER32(Polygon, "EvaluateProximityToPolygon");
    static TOUCH_HIT_TESTING_INPUT in = {1, {100, 100}, {80, 80, 120, 120}, {80, 80, 120, 120}, 0};
    TOUCH_HIT_TESTING_PROXIMITY_EVALUATION a, b;
    RECT over = {90, 90, 200, 200}, near_ = {105, 90, 200, 200}, far_ = {115, 90, 200, 200}, off = {300, 300, 400, 400};
    static const POINT corners[3] = {{110, 100}, {200, 50}, {200, 150}};
    check("a control under the touch", rect(&over, &in, &a) && a.score == TOUCH_HIT_TESTING_PROXIMITY_CLOSEST);
    check("leaves the point", a.adjustedPoint.x == 100 && a.adjustedPoint.y == 100);
    check("two controls beside it", rect(&near_, &in, &a) && rect(&far_, &in, &b));
    check("the nearer one scores better", a.score > TOUCH_HIT_TESTING_PROXIMITY_CLOSEST && a.score < b.score);
    check("the point moves into it", PtInRect(&near_, a.adjustedPoint) && PtInRect(&far_, b.adjustedPoint));
    minwine_own("one that the contact misses", rect(&off, &in, &a) && a.score == TOUCH_HIT_TESTING_PROXIMITY_FARTHEST);
    minwine_own("a polygon", polygon(3, corners, &in, &a) && a.score > TOUCH_HIT_TESTING_PROXIMITY_CLOSEST &&
          a.score < TOUCH_HIT_TESTING_PROXIMITY_FARTHEST && a.adjustedPoint.x == 110 && a.adjustedPoint.y == 100);
    OWN_FAILS("two corners are no polygon", polygon(2, corners, &in, &a), ERROR_INVALID_PARAMETER);
    OWN_FAILS("no input", rect(&over, NULL, &a), ERROR_INVALID_PARAMETER);
}

static BOOL is(const RECT *r, int l, int t, int right, int b) {
    return r->left == l && r->top == t && r->right == right && r->bottom == b;
}

static void popup(void) {
    MONITORINFO mi;
    mi.cbSize = sizeof mi;
    GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY), &mi);
    int x = mi.rcWork.left + 200, y = mi.rcWork.top + 200;
    POINT at = {x, y}, corner = {mi.rcWork.right - 1, mi.rcWork.bottom - 1};
    SIZE size = {60, 40};
    RECT out_, button = {x - 10, y - 10, x + 30, y + 15};
    check("to the right of and below the point", CalculatePopupWindowPosition(&at, &size, 0, NULL, &out_) && is(&out_, x, y, x + 60, y + 40));
    check("centred", CalculatePopupWindowPosition(&at, &size, TPM_CENTERALIGN | TPM_VCENTERALIGN, NULL, &out_) &&
          is(&out_, x - 30, y - 20, x + 30, y + 20));
    check("to the left and above", CalculatePopupWindowPosition(&at, &size, TPM_RIGHTALIGN | TPM_BOTTOMALIGN, NULL, &out_) &&
          is(&out_, x - 60, y - 40, x, y));
    check("whole in the corner of the screen", CalculatePopupWindowPosition(&corner, &size, 0, NULL, &out_) &&
          is(&out_, mi.rcWork.right - 60, mi.rcWork.bottom - 40, mi.rcWork.right, mi.rcWork.bottom));
    // Run r2 refuted the two the other way round; that they are these is
    // inferred.
    check("off a rectangle, keeping its row", CalculatePopupWindowPosition(&at, &size, 0, &button, &out_) &&
          out_.top == y && out_.left >= button.right);
    check("off a rectangle, keeping its column", CalculatePopupWindowPosition(&at, &size, TPM_VERTICAL, &button, &out_) &&
          out_.left == x && out_.top >= button.bottom);
    OWN_FAILS("no anchor", CalculatePopupWindowPosition(NULL, &size, 0, NULL, &out_), ERROR_INVALID_PARAMETER);
}

static void resources(void) {
    HANDLE me = GetCurrentProcess();
    DWORD gdi = GetGuiResources(me, GR_GDIOBJECTS), user = GetGuiResources(me, GR_USEROBJECTS);
    HBRUSH b = CreateSolidBrush(1);
    HMENU m = CreateMenu();
    check("a GDI object more", GetGuiResources(me, GR_GDIOBJECTS) == gdi + 1);
    check("a USER object more", GetGuiResources(me, GR_USEROBJECTS) == user + 1);
    DeleteObject(b);
    DestroyMenu(m);
    minwine_own("both gone", GetGuiResources(me, GR_GDIOBJECTS) == gdi && GetGuiResources(me, GR_USEROBJECTS) == user);
    // A window's DCs go with it, a child's too.
    HWND parent = CreateWindowExW(0, L"STATIC", L"", WS_POPUP | WS_VISIBLE, 0, 0, 40, 40, NULL, NULL, NULL, NULL);
    ReleaseDC(parent, GetDC(parent));
    gdi = GetGuiResources(me, GR_GDIOBJECTS);
    BOOL drawn = TRUE;
    for (int i = 0; i < 20; i++) {
        HWND child = CreateWindowExW(0, L"STATIC", L"c", WS_CHILD | WS_VISIBLE, 0, 0, 20, 20, i & 1 ? parent : HWND_MESSAGE, NULL, NULL, NULL);
        HDC dc = GetDC(child);
        drawn &= dc != NULL;
        if (i & 2) ReleaseDC(child, dc);
        UpdateWindow(child);
        DestroyWindow(child);
        drawn &= !GetDeviceCaps(dc, BITSPIXEL);
    }
    check("a child's DCs go with it", drawn && GetGuiResources(me, GR_GDIOBJECTS) == gdi);
    DestroyWindow(parent);
    check("the most of them", GetGuiResources(me, 2) >= gdi + 1 && GetGuiResources(me, 4) >= user + 1);
    OWN_FAILS("no such kind", GetGuiResources(me, 3), ERROR_INVALID_PARAMETER);
    OWN_FAILS("no process", GetGuiResources(NULL, 0), ERROR_INVALID_HANDLE);
}

static void flash(void) {
    BOOL active = GetActiveWindow() == window;
    caption_count = 0;
    // Windows' third answer is the second one again, in both widths, so its
    // window does not go from one state to the other at each call (run r2); no
    // rule was found that gives all five answers of both.
    check("FlashWindow tells the state before", !!FlashWindow(window, TRUE) == active);
    check("and the other one now", !!FlashWindow(window, TRUE) == !active);
    minwine_own("once more", !!FlashWindow(window, TRUE) == active);
    minwine_own("and back to the window's own", !!FlashWindow(window, FALSE) == !active);
    minwine_own("where it was", !!FlashWindow(window, FALSE) == active);
    minwine_own("the caption was told", caption_count == 4 && captions[0] == !active && captions[1] == active &&
          captions[2] == !active && captions[3] == active);
    OWN_FAILS("no window", FlashWindow(NULL, TRUE), ERROR_INVALID_WINDOW_HANDLE);
}

static void declared(void) {
    typedef BOOL(WINAPI * Allow)(void);
    typedef BOOL(WINAPI * End)(HDWP, BOOL);
    typedef BOOL(WINAPI * Queue)(int);
    typedef BOOL(WINAPI * Impersonate)(HWND, HWND);
    // Windows' answer depends on who has the foreground: run r2 has TRUE in one
    // width and FALSE in the other.
    minwine_own("AllowForegroundActivation", USER32(Allow, "AllowForegroundActivation")());
    check("SetMessageQueue", USER32(Queue, "SetMessageQueue")(96));
    HWND child = CreateWindowExW(0, L"P12Settings", L"", WS_CHILD, 0, 0, 5, 5, window, NULL, NULL, NULL);
    HDWP d = DeferWindowPos(BeginDeferWindowPos(1), child, NULL, 7, 8, 20, 30, SWP_NOZORDER | SWP_NOACTIVATE);
    RECT r;
    check("EndDeferWindowPosEx", USER32(End, "EndDeferWindowPosEx")(d, FALSE));
    GetWindowRect(child, &r);
    MapWindowPoints(NULL, window, (POINT *)&r, 2);
    check("moves the windows", is(&r, 7, 8, 27, 38));
    check("no windows to move", !USER32(End, "EndDeferWindowPosEx")(NULL, FALSE));
    DestroyWindow(child);

    HANDLE t = NULL;
    Impersonate as = USER32(Impersonate, "ImpersonateDdeClientWindow");
    check("no token of the thread's", !OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &t));
    check("ImpersonateDdeClientWindow", as(window, window));
    minwine_own("gives it one", OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &t) && CloseHandle(t));
    check("that RevertToSelf takes", RevertToSelf() && !OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &t));
    FAILS("no client window", as(NULL, window), ERROR_INVALID_WINDOW_HANDLE);
}

// What minwine cannot do says so. Windows locks the session here, and draws.
static void refused(void) {
    typedef BOOL(WINAPI * Lock)(void);
    RECT a = {0, 0, 10, 10}, b = {20, 20, 90, 90};
    OWN_FAILS("LockWorkStation", USER32(Lock, "LockWorkStation")(), ERROR_NOT_SUPPORTED);
    FAILS("SoundSentry", SoundSentry(), ERROR_NOT_SUPPORTED);
    OWN_FAILS("DrawAnimatedRects", DrawAnimatedRects(window, IDANI_CAPTION, &a, &b), ERROR_NOT_SUPPORTED);
    OWN_FAILS("no rectangles", DrawAnimatedRects(window, IDANI_CAPTION, NULL, &b), ERROR_INVALID_PARAMETER);
}

static HANDLE dragged;

/// Moves the pointer out of the drag rectangle until the main thread has seen
/// it: a move of the display's own pointer can take the place of one still in
/// the queue. After ten seconds it ends the drag itself, and says so.
static DWORD WINAPI drags(void *at) {
    const POINT *p = at;
    for (int i = 0; i < 100; i++) {
        POINT now = *p;
        GetCursorPos(&now);
        mouse_event(MOUSEEVENTF_MOVE, p->x + 40 + i % 2 - now.x, 0, 0, 0);
        if (WaitForSingleObject(dragged, 100) == WAIT_OBJECT_0) return 0;
    }
    PostMessageW(window, WM_LBUTTONUP, 0, 0);
    return 1;
}

static void mouse(void) {
    RECT r;
    POINT p, now;
    GetWindowRect(window, &r);
    p.x = (r.left + r.right) / 2, p.y = (r.top + r.bottom) / 2;
    mouse_event(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, (p.x * 65536 + 32768) / GetSystemMetrics(SM_CXSCREEN),
                (p.y * 65536 + 32768) / GetSystemMetrics(SM_CYSCREEN), 0, 0);
    pump(200);
    check("DragDetect without a pressed button", !DragDetect(window, p));
    if (!GetCursorPos(&now) || WindowFromPoint(now) != window) {
        put("the pointer is not over the window: no button is pressed\r\n");
        return;
    }
    p = now;
    downs[0] = downs[1] = 0;
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
    pump(100);
    check("the left button is down", downs[0] == 1 && !downs[1]);
    dragged = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE t = CreateThread(NULL, 0, drags, &p, 0, NULL);
    check("a drag", DragDetect(window, p));
    SetEvent(dragged);
    WaitForSingleObject(t, INFINITE);
    DWORD late = 1;
    check("the moves arrived", GetExitCodeThread(t, &late) && !late);
    CloseHandle(t);
    CloseHandle(dragged);
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
    pump(100);
    GetCursorPos(&p);
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
    pump(100);
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
    check("a click is no drag", !DragDetect(window, p));
    check("the capture is over", !GetCapture());

    check("the buttons are not swapped", !SwapMouseButton(TRUE));
    check("now they are", GetSystemMetrics(SM_SWAPBUTTON) == 1);
    downs[0] = downs[1] = 0;
    mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
    mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
    pump(100);
    check("the left button gives right-button messages", !downs[0] && downs[1] == 1);
    check("and back", SwapMouseButton(FALSE) && !SwapMouseButton(FALSE) && !GetSystemMetrics(SM_SWAPBUTTON));
}

void entry(void) {
    static WNDCLASSW c;
    begin();
    c.hInstance = GetModuleHandleW(NULL);
    c.lpfnWndProc = proc;
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    c.lpszClassName = L"P12Settings";
    RegisterClassW(&c);
    window = CreateWindowExW(0, L"P12Settings", L"P12", WS_OVERLAPPEDWINDOW, 100, 100, 400, 300, NULL, NULL, NULL, NULL);
    ShowWindow(window, SW_SHOW);
    pump(300);
    colours();
    rates();
    layout();
    feedback();
    proximity();
    popup();
    resources();
    flash();
    declared();
    refused();
    mouse();
    end();
}
