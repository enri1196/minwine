// level: kernel32-only
// link: user32 gdi32
// M11 (D1314): PrintWindow, ScrollDC, ExcludeUpdateRgn, SetCoalescableTimer
// and MessageBoxTimeout.
//
// Self-checking. The scenarios come from Microsoft Learn's pages of the first
// four; MessageBoxTimeout is declared in phnt, with MB_TIMEDOUT as its answer.
// A limit of minwine: PrintWindow refuses a window that is not shown, whose
// picture Windows has (native run r2, 52106714478, D1419). The errors that Learn
// does not name are inferred.

#include "m11_b_p12.h"

#define RED RGB(255, 0, 0)
#define GREEN RGB(0, 255, 0)
#define BLUE RGB(0, 0, 255)
#define SIDE 60

static HWND window;
static HDC mem;
static int ticks;
static UINT_PTR ticked;

static void fill(HDC dc, int l, int t, int r, int b, COLORREF c) {
    RECT box = {l, t, r, b};
    HBRUSH brush = CreateSolidBrush(c);
    FillRect(dc, &box, brush);
    DeleteObject(brush);
}

// The left 20 columns are red, the others green.
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_PAINT) {
        PAINTSTRUCT p;
        HDC dc = BeginPaint(h, &p);
        fill(dc, 0, 0, 20, 2000, RED);
        fill(dc, 20, 0, 4000, 2000, GREEN);
        EndPaint(h, &p);
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

static void print(void) {
    fill(mem, 0, 0, SIDE, SIDE, BLUE);
    check("PrintWindow of the client area", PrintWindow(window, mem, PW_CLIENTONLY));
    check("has the window's picture", GetPixel(mem, 5, 5) == RED && GetPixel(mem, 30, 30) == GREEN);
    InvalidateRect(window, NULL, FALSE);
    check("PrintWindow of a window that has to paint", PrintWindow(window, mem, 0));
    check("paints it first", !GetUpdateRect(window, NULL, FALSE));
    check("another flag is refused", !PrintWindow(window, mem, 0x100));
    FAILS("no window", PrintWindow(NULL, mem, 0), ERROR_INVALID_WINDOW_HANDLE);
}

static void scroll(void) {
    RECT area = {10, 10, 50, 50}, clip = {10, 10, 40, 50}, bounds, want;
    HRGN rgn = CreateRectRgn(0, 0, 0, 0);
    RECT box;
    fill(mem, 0, 0, SIDE, SIDE, GREEN);
    fill(mem, 10, 10, 20, 50, RED);
    check("ScrollDC to the right", ScrollDC(mem, 10, 0, &area, NULL, rgn, &bounds));
    check("moves the bits", GetPixel(mem, 25, 30) == RED && GetPixel(mem, 35, 30) == GREEN);
    check("leaves the rest", GetPixel(mem, 5, 30) == GREEN && GetPixel(mem, 55, 30) == GREEN);
    SetRect(&want, 10, 10, 20, 50);
    check("the rectangle that it uncovered", EqualRect(&bounds, &want));
    check("and the region", GetRgnBox(rgn, &box) == SIMPLEREGION && EqualRect(&box, &want));

    fill(mem, 0, 0, SIDE, SIDE, GREEN);
    fill(mem, 10, 10, 50, 20, RED);
    check("ScrollDC in a clip rectangle", ScrollDC(mem, 0, 20, &area, &clip, NULL, &bounds));
    check("moves only the bits inside", GetPixel(mem, 30, 35) == RED && GetPixel(mem, 45, 35) == GREEN);
    SetRect(&want, 10, 10, 40, 30);
    check("and uncovers only the inside", EqualRect(&bounds, &want));
    fill(mem, 0, 0, SIDE, SIDE, GREEN);
    fill(mem, 0, 0, 10, SIDE, RED);
    check("ScrollDC without rectangles", ScrollDC(mem, 5, 0, NULL, NULL, NULL, NULL));
    check("moves everything", GetPixel(mem, 12, 30) == RED && GetPixel(mem, 17, 30) == GREEN);
    check("no device context", !ScrollDC(NULL, 1, 1, NULL, NULL, NULL, NULL));
    DeleteObject(rgn);
}

static void exclude(void) {
    RECT due = {5, 5, 15, 15};
    UpdateWindow(window);
    ValidateRect(window, NULL);
    HDC dc = GetDC(window);
    int kind = ExcludeUpdateRgn(dc, window);
    check("nothing to paint: the clip region stays a rectangle", kind == SIMPLEREGION);
    InvalidateRect(window, &due, FALSE);
    kind = ExcludeUpdateRgn(dc, window);
    check("a hole for what is to be painted", kind == COMPLEXREGION);
    fill(dc, 0, 0, 40, 40, BLUE);
    check("is not drawn into", GetPixel(dc, 10, 10) != BLUE && GetPixel(dc, 30, 30) == BLUE);
    check("and stays to be painted", GetUpdateRect(window, NULL, FALSE));
    check("no device context", ExcludeUpdateRgn(NULL, window) == ERROR);
    ReleaseDC(window, dc);
    check("no window", ExcludeUpdateRgn(mem, NULL) == ERROR);
}

static void CALLBACK tick(HWND h, UINT m, UINT_PTR id, DWORD t) {
    ticks++;
    ticked = id;
}

static void timer(void) {
    MSG m;
    check("SetCoalescableTimer", SetCoalescableTimer(window, 7, 10, tick, 20));
    for (DWORD start = GetTickCount(); !ticks && GetTickCount() - start < 5000;) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
        Sleep(1);
    }
    check("fires", ticks > 0 && ticked == 7);
    check("KillTimer ends it", KillTimer(window, 7));
    check("no tolerance", SetCoalescableTimer(window, 8, 1000, tick, TIMERV_DEFAULT_COALESCING));
    check("no coalescing", SetCoalescableTimer(window, 8, 1000, tick, TIMERV_NO_COALESCING) && KillTimer(window, 8));
    FAILS("a sum past the longest time", SetCoalescableTimer(window, 8, 0x7FFFFFF0, tick, 0x100),
          ERROR_INVALID_PARAMETER);
    check("a tolerance past the longest", !SetCoalescableTimer(window, 8, 0, tick, 0x7FFFFFF6));
}

// Closes the message box as soon as it is there: an MB_OK box answers IDOK.
static void CALLBACK press(HWND h, UINT m, UINT_PTR id, DWORD t) {
    HWND box = FindWindowW(L"#32770", L"P12 pressed");
    if (box) PostMessageW(box, WM_CLOSE, 0, 0);
}

static void box(void) {
    typedef int(WINAPI * BoxW)(HWND, LPCWSTR, LPCWSTR, UINT, WORD, DWORD);
    typedef int(WINAPI * BoxA)(HWND, LPCSTR, LPCSTR, UINT, WORD, DWORD);
    BoxW w = USER32(BoxW, "MessageBoxTimeoutW");
    BoxA a = USER32(BoxA, "MessageBoxTimeoutA");
    DWORD start = GetTickCount();
    check("a message box that nobody answers", w(NULL, L"text", L"P12 alone", MB_YESNO, 0, 300) == 32000);
    DWORD took = GetTickCount() - start;
    // Not 32000 for an OK box (run r2): IDOK (inferred).
    check("an OK box that nobody answers", w(NULL, L"text", L"P12 alone", MB_OK, 0, 100) == IDOK);
    check("goes after its time", took >= 290 && took < 10000);
    check("the ANSI form", a(NULL, "text", "P12 alone", MB_YESNO, 0, 100) == 32000);
    UINT_PTR id = SetTimer(NULL, 0, 50, press);
    check("one that is answered", w(NULL, L"text", L"P12 pressed", MB_OK, 0, 20000) == IDOK);
    KillTimer(NULL, id);
}

// Learn, "Window Features", Z-Order: a window brought out from under another
// has to paint what the other covered. Without WS_CLIPSIBLINGS it was not
// covered, and does not paint (run r2; the reason is inferred).
static BOOL waits(HWND h) {
    BOOL w = GetUpdateRect(h, NULL, FALSE);
    ValidateRect(h, NULL);
    return w;
}

static void order(DWORD clips) {
    enum { N = 5 };
    HWND k[N];
    MSG m;
    const BOOL covered = clips != 0;
    // The last one touches none of the others.
    for (int i = 0; i < N; i++)
        k[i] = CreateWindowExW(0, L"P12Surface", L"", WS_CHILD | WS_VISIBLE | clips, i == N - 1 ? 200 : 5 * i, 0, 50, 50, window, NULL, NULL, NULL);
    while (PeekMessageW(&m, NULL, WM_PAINT, WM_PAINT, PM_REMOVE)) DispatchMessageW(&m);
    BOOL quiet = TRUE;
    for (int i = 0; i < N; i++) quiet &= !waits(k[i]);
    const UINT keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    SetWindowPos(k[2], HWND_TOP, 0, 0, 0, 0, keep);
    check(clips ? "a child raised over others paints" : "no child without WS_CLIPSIBLINGS does", quiet && waits(k[2]) == covered && !waits(k[0]) && !waits(k[1]) && !waits(k[3]) && !waits(k[4]));
    SetWindowPos(k[2], HWND_TOP, 0, 0, 0, 0, keep);
    check("on top already: nothing to paint", !waits(k[2]) && !waits(k[0]));
    // 2, 0, 1, 3, 4 becomes 0, 1, 2, 3, 4.
    SetWindowPos(k[2], k[1], 0, 0, 0, 0, keep);
    check(clips ? "those it goes behind paint" : "nor those it goes behind", waits(k[0]) == covered && waits(k[1]) == covered && !waits(k[2]) && !waits(k[3]) && GetWindow(k[1], GW_HWNDNEXT) == k[2]);
    SetWindowPos(k[4], HWND_TOP, 0, 0, 0, 0, keep);
    check("one that covers nothing does not", !waits(k[4]) && !waits(k[0]) && GetTopWindow(window) == k[4]);
    for (int i = 0; i < N; i++) DestroyWindow(k[i]);
}

void entry(void) {
    begin();
    reg(L"P12Surface", proc);
    window = CreateWindowExW(0, L"P12Surface", L"P12", WS_OVERLAPPEDWINDOW, 100, 100, 300, 200, NULL, NULL, NULL, NULL);
    HDC screen = GetDC(NULL);
    mem = CreateCompatibleDC(screen);
    SelectObject(mem, CreateCompatibleBitmap(screen, SIDE, SIDE));
    ReleaseDC(NULL, screen);
    minwine_own("a window that is not shown has no picture", !PrintWindow(window, mem, 0));
    ShowWindow(window, SW_SHOWNOACTIVATE);
    UpdateWindow(window);
    print();
    scroll();
    exclude();
    timer();
    box();
    order(0);
    order(WS_CLIPSIBLINGS);
    end();
}
