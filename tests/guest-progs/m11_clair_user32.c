// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
// link: user32 gdi32 dwmapi imm32
//
// M11, Clair Obscur's imports from user32, gdi32, dwmapi and imm32 (D905),
// each through its documented contract. Self-checking (D49, oracle = no):
// Wine answers several of these differently or not at all, and what D905
// calls inferred is printed as "observe" lines, which never fail, for a
// native run to settle. Relations only: no handles, addresses or times.
//
//   window station  GetProcessWindowStation is the same non-NULL handle
//                   twice; GetUserObjectInformationW gives UOI_FLAGS'
//                   WSF_VISIBLE, UOI_NAME "WinSta0", UOI_TYPE
//                   "WindowStation", the size needed in lpnLengthNeeded,
//                   ERROR_INSUFFICIENT_BUFFER for a short buffer (Learn);
//                   a handle that is no user object is observed
//   touch           RegisterTouchWindow on this program's window succeeds
//                   (Learn); a destroyed window, flags 4, and
//                   GetTouchInputInfo / CloseTouchInputHandle on a handle
//                   no WM_TOUCH gave are observed
//   affinity        GetWindowDisplayAffinity is WDA_NONE first and gives
//                   back WDA_MONITOR once set, then WDA_NONE (Learn);
//                   value 5 and a child window are observed
//   SendInput       a cbSize of 1 is 0 inserted; the error is observed
//   cursor files    LoadCursorFromFileW of a .cur keeps its hot spot and
//                   is a cursor (fIcon FALSE); a .ani's first frame
//                   likewise; a missing file is NULL with
//                   ERROR_FILE_NOT_FOUND; a text file is NULL (its error
//                   observed)
//   DrawStateW      DST_TEXT draws in the text colour (some pixel of the
//                   rectangle changes); DST_COMPLEX calls the procedure
//                   with lData, wData, cx and cy; DST_BITMAP copies the
//                   bitmap's pixel; DST_ICON draws; DSS_UNION's answer is
//                   observed
//   PtInRegion      a rectangle's inside, its right and bottom edges
//                   outside (Learn: the region excludes them), a combined
//                   region's hole; a deleted region is FALSE
//   (Without a display minwine makes no surface window, so the program
//   falls back to a message-only window, D543, for the window checks.)
//   pixel formats   ChoosePixelFormat, SetPixelFormat and SwapBuffers
//                   agree with opengl32's own wglChoosePixelFormat,
//                   wglSetPixelFormat, wglSwapBuffers when opengl32
//                   exports them; when it does not (minwine before Mesa,
//                   D546) they fail, the error observed
//   dwmapi          DwmIsCompositionEnabled TRUE (Learn: always on since
//                   Windows 8); DwmGetCompositionTimingInfo with a window
//                   is E_INVALIDARG (Learn, 8.1+), with NULL fills a
//                   refresh rate and a period of QPC frequency / rate; a
//                   wrong cbSize and NULL pointers are observed; DwmFlush
//                   is S_OK
//   imm32           ImmGetDescriptionW and ImmGetIMEFileNameW of the
//                   thread's layout: the answers observed
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <dwmapi.h>
#include <imm.h>

#ifndef WDA_EXCLUDEFROMCAPTURE
#define WDA_EXCLUDEFROMCAPTURE 0x11
#endif

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void observe(const char *what, long value, DWORD error) {
    printf("observe %s: %ld %lu\n", what, value, (unsigned long)error);
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }

static void station(void) {
    HWINSTA a = GetProcessWindowStation();
    HWINSTA b = GetProcessWindowStation();
    check("winsta-handle", a != NULL && a == b);
    USEROBJECTFLAGS f;
    DWORD need = 0;
    memset(&f, 0xCC, sizeof f);
    BOOL ok = GetUserObjectInformationW(a, UOI_FLAGS, &f, sizeof f, &need);
    check("winsta-flags", ok && need == sizeof f && (f.dwFlags & WSF_VISIBLE) && !f.fInherit);
    WCHAR name[32];
    need = 0;
    ok = GetUserObjectInformationW(a, UOI_NAME, name, sizeof name, &need);
    check("winsta-name", ok && need == 16 && wcscmp(name, L"WinSta0") == 0);
    need = 0;
    ok = GetUserObjectInformationW(a, UOI_TYPE, name, sizeof name, &need);
    check("winsta-type", ok && need == 28 && wcscmp(name, L"WindowStation") == 0);
    need = 0;
    SetLastError(0);
    ok = GetUserObjectInformationW(a, UOI_NAME, name, 4, &need);
    check("winsta-short", !ok && GetLastError() == ERROR_INSUFFICIENT_BUFFER && need == 16);
    HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL);
    SetLastError(0);
    ok = GetUserObjectInformationW(ev, UOI_NAME, name, sizeof name, &need);
    observe("winsta-event-handle", ok, GetLastError());
    CloseHandle(ev);
}

static void touch_and_affinity(HWND h, HWND child) {
    check("touch-register", RegisterTouchWindow(h, 0) != 0);
    SetLastError(0);
    observe("touch-flags-4", RegisterTouchWindow(h, 4), GetLastError());
    HWND gone = CreateWindowExW(0, L"clairprobe", L"g", 0, 0, 0, 50, 50, HWND_MESSAGE, NULL, NULL, NULL);
    DestroyWindow(gone);
    SetLastError(0);
    observe("touch-gone-window", RegisterTouchWindow(gone, 0), GetLastError());
    TOUCHINPUT ti;
    SetLastError(0);
    observe("touch-info-bad", GetTouchInputInfo((HTOUCHINPUT)(ULONG_PTR)0x1234, 1, &ti, sizeof ti), GetLastError());
    SetLastError(0);
    observe("touch-close-bad", CloseTouchInputHandle((HTOUCHINPUT)(ULONG_PTR)0x1234), GetLastError());

    DWORD v = 7;
    check("affinity-default", GetWindowDisplayAffinity(h, &v) && v == WDA_NONE);
    check("affinity-set-monitor", SetWindowDisplayAffinity(h, WDA_MONITOR) != 0);
    v = 7;
    check("affinity-get-monitor", GetWindowDisplayAffinity(h, &v) && v == WDA_MONITOR);
    check("affinity-set-none", SetWindowDisplayAffinity(h, WDA_NONE) != 0);
    v = 7;
    check("affinity-get-none", GetWindowDisplayAffinity(h, &v) && v == WDA_NONE);
    SetLastError(0);
    observe("affinity-value-5", SetWindowDisplayAffinity(h, 5), GetLastError());
    SetLastError(0);
    observe("affinity-child", SetWindowDisplayAffinity(child, WDA_MONITOR), GetLastError());
    SetLastError(0);
    observe("affinity-gone", GetWindowDisplayAffinity(gone, &v), GetLastError());
}

static void send_input(void) {
    INPUT in;
    memset(&in, 0, sizeof in);
    in.type = INPUT_KEYBOARD;
    SetLastError(0);
    UINT n = SendInput(1, &in, 1);
    check("sendinput-bad-size", n == 0);
    observe("sendinput-bad-size-error", n, GetLastError());
}

// A 32 x 32 monochrome cursor with its hot spot at 5, 7.
static size_t cur_bytes(unsigned char *b) {
    size_t at = 0;
    memset(b, 0, 400);
    b[2] = 2;
    b[4] = 1;
    at = 6;
    b[at] = 32;
    b[at + 1] = 32;
    b[at + 4] = 5;
    b[at + 6] = 7;
    DWORD image = 40 + 8 + 128 + 128;
    memcpy(b + at + 8, &image, 4);
    DWORD off = 22;
    memcpy(b + at + 12, &off, 4);
    BITMAPINFOHEADER bih;
    memset(&bih, 0, sizeof bih);
    bih.biSize = 40;
    bih.biWidth = 32;
    bih.biHeight = 64;
    bih.biPlanes = 1;
    bih.biBitCount = 1;
    memcpy(b + 22, &bih, 40);
    // Palette black, white; the AND mask: the top half transparent.
    b[22 + 40 + 4] = 0xFF;
    b[22 + 40 + 5] = 0xFF;
    b[22 + 40 + 6] = 0xFF;
    memset(b + 22 + 48 + 128, 0xFF, 64);
    return 22 + image;
}

static void write_file(const WCHAR *path, const void *data, DWORD n) {
    HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD done = 0;
    WriteFile(f, data, n, &done, NULL);
    CloseHandle(f);
}

static void cursor_hotspot(const char *what, HCURSOR c) {
    ICONINFO ii;
    memset(&ii, 0, sizeof ii);
    BOOL ok = c && GetIconInfo(c, &ii);
    check(what, ok && !ii.fIcon && ii.xHotspot == 5 && ii.yHotspot == 7);
    if (ii.hbmMask)
        DeleteObject(ii.hbmMask);
    if (ii.hbmColor)
        DeleteObject(ii.hbmColor);
}

static void cursor_files(void) {
    unsigned char cur[400];
    size_t n = cur_bytes(cur);
    write_file(L"clair_probe.cur", cur, (DWORD)n);
    HCURSOR c = LoadCursorFromFileW(L"clair_probe.cur");
    cursor_hotspot("cursor-cur", c);
    if (c)
        DestroyCursor(c);

    // RIFF ACON: anih (36 bytes), then LIST fram with one icon chunk.
    static unsigned char ani[600];
    size_t at = 0;
    memcpy(ani, "RIFF", 4);
    memcpy(ani + 8, "ACON", 4);
    at = 12;
    memcpy(ani + at, "anih", 4);
    DWORD v = 36;
    memcpy(ani + at + 4, &v, 4);
    v = 36;
    memcpy(ani + at + 8, &v, 4);
    v = 1;
    memcpy(ani + at + 12, &v, 4); // frames
    memcpy(ani + at + 16, &v, 4); // steps
    memcpy(ani + at + 36, &v, 4); // jiffies
    v = 1;
    memcpy(ani + at + 40, &v, 4); // AF_ICON
    at += 8 + 36;
    memcpy(ani + at, "LIST", 4);
    v = (DWORD)(4 + 8 + n);
    memcpy(ani + at + 4, &v, 4);
    memcpy(ani + at + 8, "fram", 4);
    memcpy(ani + at + 12, "icon", 4);
    v = (DWORD)n;
    memcpy(ani + at + 16, &v, 4);
    memcpy(ani + at + 20, cur, n);
    at += 20 + n;
    v = (DWORD)(at - 8);
    memcpy(ani + 4, &v, 4);
    write_file(L"clair_probe.ani", ani, (DWORD)at);
    c = LoadCursorFromFileW(L"clair_probe.ani");
    cursor_hotspot("cursor-ani", c);
    if (c)
        DestroyCursor(c);

    SetLastError(0);
    c = LoadCursorFromFileW(L"clair_no_such_file.cur");
    check("cursor-missing", c == NULL && GetLastError() == ERROR_FILE_NOT_FOUND);
    write_file(L"clair_probe.txt", "not a cursor\n", 13);
    SetLastError(0);
    c = LoadCursorFromFileW(L"clair_probe.txt");
    check("cursor-text-null", c == NULL);
    observe("cursor-text-error", c != NULL, GetLastError());
    DeleteFileW(L"clair_probe.cur");
    DeleteFileW(L"clair_probe.ani");
    DeleteFileW(L"clair_probe.txt");
}

static int complex_calls;
static LPARAM complex_l;
static WPARAM complex_w;
static int complex_cx, complex_cy;

static BOOL CALLBACK complex_proc(HDC hdc, LPARAM l, WPARAM w, int cx, int cy) {
    (void)hdc;
    complex_calls++;
    complex_l = l;
    complex_w = w;
    complex_cx = cx;
    complex_cy = cy;
    return TRUE;
}

static int any_pixel(HDC dc, int x0, int y0, int x1, int y1, COLORREF not) {
    for (int y = y0; y < y1; y++)
        for (int x = x0; x < x1; x++)
            if (GetPixel(dc, x, y) != not)
                return 1;
    return 0;
}

static void draw_state(void) {
    HDC dc = CreateCompatibleDC(NULL);
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 64;
    bi.bmiHeader.biHeight = -64;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    void *bits = NULL;
    HBITMAP dib = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
    HGDIOBJ old = SelectObject(dc, dib);
    RECT all = {0, 0, 64, 64};
    FillRect(dc, &all, (HBRUSH)GetStockObject(WHITE_BRUSH));
    SetTextColor(dc, RGB(0, 0, 0));
    BOOL ok = DrawStateW(dc, NULL, NULL, (LPARAM)L"Hi", 0, 2, 2, 0, 0, DST_TEXT | DSS_NORMAL);
    check("drawstate-text", ok && any_pixel(dc, 0, 0, 40, 30, RGB(255, 255, 255)));

    ok = DrawStateW(dc, NULL, complex_proc, 0x1234, 0x56, 10, 10, 7, 9, DST_COMPLEX | DSS_NORMAL);
    check("drawstate-complex", ok && complex_calls == 1 && complex_l == 0x1234 && complex_w == 0x56 &&
                                   complex_cx == 7 && complex_cy == 9);

    FillRect(dc, &all, (HBRUSH)GetStockObject(WHITE_BRUSH));
    HDC src = CreateCompatibleDC(dc);
    HBITMAP bm = CreateCompatibleBitmap(dc, 4, 4);
    HGDIOBJ sold = SelectObject(src, bm);
    RECT r4 = {0, 0, 4, 4};
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0));
    FillRect(src, &r4, red);
    SelectObject(src, sold);
    DeleteDC(src);
    ok = DrawStateW(dc, NULL, NULL, (LPARAM)bm, 0, 20, 20, 0, 0, DST_BITMAP | DSS_NORMAL);
    check("drawstate-bitmap", ok && GetPixel(dc, 21, 21) == RGB(255, 0, 0) && GetPixel(dc, 24, 24) == RGB(255, 255, 255));

    HICON icon = LoadIconW(NULL, (LPCWSTR)IDI_APPLICATION);
    ok = DrawStateW(dc, NULL, NULL, (LPARAM)icon, 0, 30, 30, 0, 0, DST_ICON | DSS_NORMAL);
    check("drawstate-icon", ok != 0);
    SetLastError(0);
    ok = DrawStateW(dc, NULL, NULL, (LPARAM)L"Hi", 0, 2, 2, 0, 0, DST_TEXT | DSS_UNION);
    observe("drawstate-union", ok, GetLastError());

    DeleteObject(red);
    DeleteObject(bm);
    SelectObject(dc, old);
    DeleteObject(dib);
    DeleteDC(dc);
}

static void regions(void) {
    HRGN r = CreateRectRgn(10, 10, 20, 20);
    check("ptinregion-inside", PtInRegion(r, 10, 10) && PtInRegion(r, 19, 19));
    check("ptinregion-edges", !PtInRegion(r, 20, 15) && !PtInRegion(r, 15, 20) && !PtInRegion(r, 9, 15));
    HRGN hole = CreateRectRgn(12, 12, 14, 14);
    CombineRgn(r, r, hole, RGN_DIFF);
    check("ptinregion-hole", !PtInRegion(r, 12, 12) && PtInRegion(r, 14, 12));
    DeleteObject(hole);
    DeleteObject(r);
    SetLastError(0);
    check("ptinregion-deleted", !PtInRegion(r, 15, 15));
    observe("ptinregion-deleted-error", 0, GetLastError());
}

static void pixel_formats(HWND h) {
    HMODULE gl = LoadLibraryW(L"opengl32.dll");
    FARPROC choose = gl ? GetProcAddress(gl, "wglChoosePixelFormat") : NULL;
    HDC dc = GetDC(h);
    PIXELFORMATDESCRIPTOR pfd;
    memset(&pfd, 0, sizeof pfd);
    pfd.nSize = sizeof pfd;
    pfd.nVersion = 1;
    pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER;
    pfd.iPixelType = PFD_TYPE_RGBA;
    pfd.cColorBits = 32;
    SetLastError(0);
    int f = ChoosePixelFormat(dc, &pfd);
    DWORD e = GetLastError();
    if (choose) {
        int (WINAPI *wcp)(HDC, const PIXELFORMATDESCRIPTOR *) = (void *)choose;
        check("pixelformat-choose-is-wgl", f == wcp(dc, &pfd));
    } else {
        check("pixelformat-choose-fails", f == 0);
        observe("pixelformat-choose-error", f, e);
        SetLastError(0);
        BOOL ok = SetPixelFormat(dc, 1, &pfd);
        check("pixelformat-set-fails", !ok);
        observe("pixelformat-set-error", ok, GetLastError());
        SetLastError(0);
        ok = SwapBuffers(dc);
        check("pixelformat-swap-fails", !ok);
        observe("pixelformat-swap-error", ok, GetLastError());
    }
    ReleaseDC(h, dc);
}

static void dwm(HWND h) {
    BOOL on = FALSE;
    check("dwm-composition", DwmIsCompositionEnabled(&on) == S_OK && on == TRUE);
    observe("dwm-composition-null", (long)DwmIsCompositionEnabled(NULL), 0);
    DWM_TIMING_INFO ti;
    memset(&ti, 0, sizeof ti);
    ti.cbSize = sizeof ti;
    check("dwm-timing-size", sizeof ti == 292);
    check("dwm-timing-window", DwmGetCompositionTimingInfo(h, &ti) == E_INVALIDARG);
    HRESULT hr = DwmGetCompositionTimingInfo(NULL, &ti);
    LARGE_INTEGER freq;
    QueryPerformanceFrequency(&freq);
    int rate_ok = ti.rateRefresh.uiNumerator != 0 && ti.rateRefresh.uiDenominator != 0;
    ULONGLONG want = rate_ok ? (ULONGLONG)freq.QuadPart * ti.rateRefresh.uiDenominator / ti.rateRefresh.uiNumerator : 0;
    ULONGLONG got = ti.qpcRefreshPeriod;
    int period_ok = rate_ok && got + got / 50 + 2 >= want && want + want / 50 + 2 >= got;
    check("dwm-timing", hr == S_OK && ti.cbSize == sizeof ti && rate_ok && period_ok && ti.qpcVBlank != 0);
    ti.cbSize = 100;
    observe("dwm-timing-cbsize-100", (long)DwmGetCompositionTimingInfo(NULL, &ti), 0);
    observe("dwm-timing-null", (long)DwmGetCompositionTimingInfo(NULL, NULL), 0);
    check("dwm-flush", DwmFlush() == S_OK);
}

static void imm(void) {
    HKL hkl = GetKeyboardLayout(0);
    WCHAR buf[128];
    SetLastError(0x1234);
    UINT n = ImmGetDescriptionW(hkl, buf, 128);
    observe("imm-description", n, GetLastError());
    SetLastError(0x1234);
    n = ImmGetIMEFileNameW(hkl, buf, 128);
    observe("imm-filename-w", n, GetLastError());
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    (void)argc;
    (void)argv;
    WNDCLASSW wc;
    memset(&wc, 0, sizeof wc);
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpfnWndProc = proc;
    wc.lpszClassName = L"clairprobe";
    RegisterClassW(&wc);
    HWND h = CreateWindowExW(0, L"clairprobe", L"c", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, wc.hInstance,
                             NULL);
    // Without a display minwine makes no surface window; a message-only
    // window (D543) is a top-level window of this process all the same.
    if (!h)
        h = CreateWindowExW(0, L"clairprobe", L"c", 0, 0, 0, 100, 100, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    HWND child = CreateWindowExW(0, L"clairprobe", L"k", WS_CHILD, 0, 0, 10, 10, h, NULL, wc.hInstance, NULL);
    printf("window: %s\n", h ? "yes" : "no");
    station();
    touch_and_affinity(h, child);
    send_input();
    cursor_files();
    draw_state();
    regions();
    pixel_formats(h);
    dwm(h);
    imm();
    DestroyWindow(h);
    printf("fails: %d\n", fails);
    return fails != 0;
}
