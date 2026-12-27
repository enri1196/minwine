// level: crt
// link: uxtheme user32 gdi32
//
// uxtheme with visual styles off (D437): the functions Notepad++ 8.9.9 and
// SumatraPDF 3.6.1 import. The argument (the mode):
// - none: what Windows without visual styles does that Wine 11.22 shares,
//   although its default prefix has its Light theme active:
//   OpenThemeData's NULL for a NULL or unknown class list, the theme
//   functions' E_HANDLE for a NULL theme with their outputs left alone,
//   SetWindowTheme's WM_THEMECHANGED to the window only,
//   EnableThemeDialogTexture's results with nothing sent;
// - `selfcheck`: what Windows without visual styles does and Wine does
//   otherwise: OpenThemeData's NULL for a real class (Wine has a theme),
//   E_HANDLE for a theme handle that is not NULL, SetWindowTheme with
//   empty names (Learn; Wine fails), and the buffered animation's buffer
//   (Wine has none), now the target rectangle's size and in its
//   coordinates even left of and above the DC's origin, with an excluded
//   rectangle and a blend function (D438); and DrawThemeParentBackground's
//   WM_ERASEBKGND and WM_PRINTCLIENT drawn into the child's own DC with
//   its origin moved (D438), the DC's state restored after, which needs a
//   child window: Wine without a display (the oracle's) creates none under
//   a message-only parent. Wine 11.22 with a display draws the same,
//   except for a rectangle away from the child's origin, where it offsets
//   the parent by the rectangle.
// Wine records the goldens without a display, on message-only windows;
// minwine has no message-only windows yet (D420), so the program falls
// back to hidden top-level ones and the cases need a display. Relations
// only: no addresses or handles.
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <uxtheme.h>
#include <vssym32.h>

// HRESULT_FROM_WIN32(ERROR_NOT_FOUND): no class of the list matches.
#define E_PROP_ID_UNSUPPORTED_ 0x80070490u

static int parent_paints = 1;
static char trace[512];
// The DC the parent was handed last.
static HDC parent_dc;

static void note(const char *s) {
    if (strlen(trace) + strlen(s) + 2 < sizeof trace) {
        if (trace[0])
            strcat(trace, " ");
        strcat(trace, s);
    }
}

#define ERASE RGB(0x11, 0x22, 0x33)
#define MARKER RGB(0x44, 0x55, 0x66)
// The same colours as 32-bit DIB pixels (0x00RRGGBB).
#define ERASE_PX 0x112233u
#define MARKER_PX 0x445566u

static LRESULT CALLBACK parent_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    char b[64];
    switch (m) {
    case WM_ERASEBKGND:
        note("erase");
        parent_dc = (HDC)w;
        if (parent_paints) {
            // Beyond the client area's top-left too: a child there shows it.
            RECT r = {-100, -100, 200, 200};
            HBRUSH br = CreateSolidBrush(ERASE);
            FillRect((HDC)w, &r, br);
            DeleteObject(br);
        }
        return 1;
    case WM_PRINTCLIENT: {
        sprintf(b, "printclient(%#lx)", (unsigned long)l);
        note(b);
        // Markers in the parent's coordinates: the child sits at (10, 20),
        // so they are the child's (2, 3) to (4, 5) and (11, 6).
        HBRUSH br = CreateSolidBrush(MARKER);
        RECT m1 = {12, 23, 14, 25};
        FillRect((HDC)w, &m1, br);
        RECT m2 = {21, 26, 22, 27};
        FillRect((HDC)w, &m2, br);
        DeleteObject(br);
        return 0;
    }
    case WM_THEMECHANGED:
        note("parent-themechanged");
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

static LRESULT CALLBACK child_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_THEMECHANGED) {
        note("themechanged");
        return 0;
    }
    if (m == WM_ERASEBKGND) {
        note("child-erase");
        return 1;
    }
    return DefWindowProcW(h, m, w, l);
}

static HWND parent, child, lone, corner;

static void windows(void) {
    WNDCLASSW wc = {0};
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpfnWndProc = parent_proc;
    wc.lpszClassName = L"uxparent";
    RegisterClassW(&wc);
    wc.lpfnWndProc = child_proc;
    wc.lpszClassName = L"uxchild";
    RegisterClassW(&wc);
    // Message-only windows where there are (Wine records the goldens
    // without a display), else hidden top-level ones (minwine, D420).
    parent = CreateWindowExW(0, L"uxparent", L"p", 0, 0, 0, 100, 100, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    if (!parent)
        parent = CreateWindowExW(0, L"uxparent", L"p", WS_POPUP, 0, 0, 100, 100, NULL, NULL, wc.hInstance, NULL);
    child = CreateWindowExW(0, L"uxchild", L"c", WS_CHILD | WS_VISIBLE, 10, 20, 30, 20, parent, NULL, wc.hInstance,
                            NULL);
    // A child partly left of and above its parent's client area.
    corner = CreateWindowExW(0, L"uxchild", L"k", WS_CHILD | WS_VISIBLE, -10, -5, 30, 20, parent, NULL, wc.hInstance,
                             NULL);
    lone = CreateWindowExW(0, L"uxchild", L"l", 0, 0, 0, 50, 50, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    if (!lone)
        lone = CreateWindowExW(0, L"uxchild", L"l", WS_POPUP, 0, 0, 50, 50, NULL, NULL, wc.hInstance, NULL);
    printf("windows: %s\n", parent && lone ? "yes" : "no");
}

static void open_tests(void) {
    SetLastError(0xdead);
    HTHEME t = OpenThemeData(lone, NULL);
    printf("open null list: %s error=%#lx\n", t ? "handle" : "NULL", GetLastError());
    SetLastError(0xdead);
    t = OpenThemeData(NULL, NULL);
    printf("open null list, no window: %s error=%#lx\n", t ? "handle" : "NULL", GetLastError());
    SetLastError(0xdead);
    t = OpenThemeData(lone, L"");
    printf("open empty list: %s error=%#lx\n", t ? "handle" : "NULL", GetLastError());
    SetLastError(0xdead);
    t = OpenThemeData(lone, L"NoSuchClass;NorThis");
    printf("open unknown classes: %s error=%#lx\n", t ? "handle" : "NULL", GetLastError());
}

// Each theme function with `theme`, its outputs checked untouched.
static void theme_calls(HTHEME theme, const char *what) {
    HDC dc = CreateCompatibleDC(NULL);
    RECT r = {0, 0, 10, 10}, out = {1, 2, 3, 4};
    COLORREF c = 0x12345678;
    LOGFONTW lf;
    SIZE sz = {7, 8};
    DWORD d = 0x55;
    DTTOPTS o = {sizeof o};
    printf("%s close: %#lx\n", what, CloseThemeData(theme));
    printf("%s draw background: %#lx\n", what, DrawThemeBackground(theme, dc, BP_PUSHBUTTON, PBS_NORMAL, &r, NULL));
    printf("%s draw text ex: %#lx\n", what, DrawThemeTextEx(theme, dc, BP_PUSHBUTTON, PBS_NORMAL, L"x", 1, 0, &r, &o));
    printf("%s content rect: %#lx untouched=%d\n", what,
           GetThemeBackgroundContentRect(theme, dc, BP_PUSHBUTTON, PBS_NORMAL, &r, &out), out.left == 1);
    printf("%s color: %#lx untouched=%d\n", what, GetThemeColor(theme, BP_PUSHBUTTON, PBS_NORMAL, TMT_TEXTCOLOR, &c),
           c == 0x12345678);
    memset(&lf, 0x55, sizeof lf);
    printf("%s font: %#lx untouched=%d\n", what, GetThemeFont(theme, dc, BP_PUSHBUTTON, PBS_NORMAL, TMT_FONT, &lf),
           lf.lfHeight == 0x55555555);
    printf("%s part size: %#lx untouched=%d\n", what,
           GetThemePartSize(theme, dc, BP_PUSHBUTTON, PBS_NORMAL, NULL, TS_TRUE, &sz), sz.cx == 7);
    printf("%s transition: %#lx untouched=%d\n", what,
           GetThemeTransitionDuration(theme, BP_PUSHBUTTON, PBS_NORMAL, PBS_HOT, TMT_TRANSITIONDURATIONS, &d),
           d == 0x55);
    DeleteDC(dc);
}

static void set_theme_tests(void) {
    trace[0] = 0;
    printf("set theme explorer: %#lx", SetWindowTheme(lone, L"Explorer", NULL));
    printf(" [%s]\n", trace);
    trace[0] = 0;
    printf("set theme ids: %#lx", SetWindowTheme(lone, NULL, L"Button"));
    printf(" [%s]\n", trace);
    trace[0] = 0;
    printf("set theme reset: %#lx", SetWindowTheme(lone, NULL, NULL));
    printf(" [%s]\n", trace);
    trace[0] = 0;
    printf("set theme on the parent: %#lx", SetWindowTheme(parent, L"Explorer", NULL));
    printf(" [%s]\n", trace);
    printf("set theme no window: %#lx\n", SetWindowTheme(NULL, L"Explorer", NULL));
    DWORD flags[] = {ETDT_ENABLETAB, ETDT_DISABLE, ETDT_ENABLE, ETDT_ENABLEAEROWIZARDTAB, 0, 0x10};
    for (int i = 0; i < 6; i++) {
        trace[0] = 0;
        printf("dialog texture %#lx: %#lx", flags[i], EnableThemeDialogTexture(lone, flags[i]));
        printf(" [%s]\n", trace);
    }
    printf("dialog texture no window: %#lx\n", EnableThemeDialogTexture(NULL, ETDT_ENABLE));
}

// A 30 x 20 top-down DIB the size of the child, filled with `fill`.
static HDC dib_dc(DWORD **bits, DWORD fill) {
    BITMAPINFO bi = {0};
    bi.bmiHeader.biSize = sizeof bi.bmiHeader;
    bi.bmiHeader.biWidth = 30;
    bi.bmiHeader.biHeight = -20;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    HDC dc = CreateCompatibleDC(NULL);
    HBITMAP b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, (void **)bits, NULL, 0);
    SelectObject(dc, b);
    for (int i = 0; i < 30 * 20; i++)
        (*bits)[i] = fill;
    return dc;
}

static void refill(DWORD *bits) {
    for (int i = 0; i < 30 * 20; i++)
        bits[i] = 0xFF;
}

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

// Windows answered otherwise in native run r2 (52106714478, D1419), and its rule
// is not known.
static void minwine_own(const char *what, int ok) {
    char line[160];
    snprintf(line, sizeof line, "%s (minwine's own)", what);
    check(line, ok);
}

static void selfcheck_themes(void) {
    const WCHAR *lists[] = {L"Button", L"Tab;Button", L"Window"};
    for (int i = 0; i < 3; i++) {
        char b[64];
        SetLastError(0xdead);
        HTHEME t = OpenThemeData(i == 2 ? NULL : lone, lists[i]);
        sprintf(b, "open class %d: NULL, E_PROP_ID_UNSUPPORTED", i);
        // A Windows with visual styles, as the native run's was, has one.
        if (IsThemeActive() && t)
            CloseThemeData(t);
        else
            check(b, t == NULL && GetLastError() == E_PROP_ID_UNSUPPORTED_);
    }
    // A handle OpenThemeData never gave: E_HANDLE throughout.
    HTHEME bad = (HTHEME)(ULONG_PTR)0x10001;
    HDC dc = CreateCompatibleDC(NULL);
    RECT r = {0, 0, 10, 10}, out = {1, 2, 3, 4};
    COLORREF c = 0;
    LOGFONTW lf;
    SIZE sz;
    DWORD d;
    minwine_own("bad theme close", CloseThemeData(bad) == E_HANDLE);
    check("bad theme draw background", DrawThemeBackground(bad, dc, 1, 1, &r, NULL) == E_HANDLE);
    check("bad theme draw text ex", DrawThemeTextEx(bad, dc, 1, 1, L"x", 1, 0, &r, NULL) == E_HANDLE);
    check("bad theme content rect", GetThemeBackgroundContentRect(bad, dc, 1, 1, &r, &out) == E_HANDLE);
    check("bad theme color", GetThemeColor(bad, 1, 1, TMT_TEXTCOLOR, &c) == E_HANDLE);
    check("bad theme font", GetThemeFont(bad, dc, 1, 1, TMT_FONT, &lf) == E_HANDLE);
    check("bad theme part size", GetThemePartSize(bad, dc, 1, 1, NULL, TS_TRUE, &sz) == E_HANDLE);
    check("bad theme transition", GetThemeTransitionDuration(bad, 1, 1, 2, TMT_TRANSITIONDURATIONS, &d) == E_HANDLE);
    DeleteDC(dc);
    // Learn: L"" names no section, which keeps visual styles off the window.
    trace[0] = 0;
    HRESULT hr = SetWindowTheme(lone, L"", L"");
    check("set theme empty names: S_OK, WM_THEMECHANGED", hr == S_OK && strcmp(trace, "themechanged") == 0);
}

static void selfcheck_parent(void) {
    DWORD *bits;
    HDC dc = dib_dc(&bits, 0xFF);
    check("child window", child != NULL);
    // The child's whole client area: the parent's erase, then its markers
    // at the child's place.
    trace[0] = 0;
    HRESULT hr = DrawThemeParentBackground(child, dc, NULL);
    check("parent background whole: S_OK, erase then printclient(PRF_CLIENT)",
          hr == S_OK && strcmp(trace, "erase printclient(0x4)") == 0);
    check("parent background whole: erased", bits[0] == ERASE_PX && bits[5 * 30 + 4] == ERASE_PX &&
                                                  bits[19 * 30 + 29] == ERASE_PX);
    check("parent background whole: markers at the child's place",
          bits[3 * 30 + 2] == MARKER_PX && bits[4 * 30 + 3] == MARKER_PX && bits[6 * 30 + 11] == MARKER_PX);
    // Windows hands the parent the child's own DC (D438), its state put
    // back afterwards: no origin left moved, no clip left.
    check("parent background whole: the parent painted the child's DC", parent_dc == dc);
    POINT was = {7, 7};
    SetWindowOrgEx(dc, 0, 0, &was);
    HRGN probe = CreateRectRgn(0, 0, 1, 1);
    check("parent background: the DC's origin and clip restored", was.x == 0 && was.y == 0 && GetClipRgn(dc, probe) == 0);
    // A rectangle at the child's origin clips.
    RECT part = {0, 0, 12, 7};
    refill(bits);
    trace[0] = 0;
    hr = DrawThemeParentBackground(child, dc, &part);
    check("parent background clipped: S_OK, erase then printclient", hr == S_OK && strcmp(trace, "erase printclient(0x4)") == 0);
    check("parent background clipped: inside drawn",
          bits[0] == ERASE_PX && bits[3 * 30 + 2] == MARKER_PX && bits[6 * 30 + 11] == MARKER_PX);
    check("parent background clipped: outside untouched", bits[6 * 30 + 12] == 0xFF && bits[7 * 30 + 11] == 0xFF);
    // What the parent leaves alone stays.
    refill(bits);
    parent_paints = 0;
    hr = DrawThemeParentBackground(child, dc, NULL);
    parent_paints = 1;
    check("parent background, erase paints nothing: the child's pixels stay",
          hr == S_OK && bits[0] == 0xFF && bits[3 * 30 + 2] == MARKER_PX);
    // A rectangle away from the child's origin: the parent is still drawn
    // at the child's place, only inside the rectangle.
    RECT inner = {5, 5, 15, 15};
    refill(bits);
    trace[0] = 0;
    hr = DrawThemeParentBackground(child, dc, &inner);
    check("parent background inner rect: S_OK, erase then printclient",
          hr == S_OK && strcmp(trace, "erase printclient(0x4)") == 0);
    check("parent background inner rect: marker at the child's place", bits[6 * 30 + 11] == MARKER_PX);
    check("parent background inner rect: erased inside", bits[5 * 30 + 5] == ERASE_PX && bits[14 * 30 + 14] == ERASE_PX);
    check("parent background inner rect: untouched outside",
          bits[0] == 0xFF && bits[3 * 30 + 2] == 0xFF && bits[15 * 30 + 15] == 0xFF && bits[4 * 30 + 14] == 0xFF);
    // A child partly outside its parent's client area: its whole client is
    // drawn, the part left of and above the parent's origin too (D438).
    check("corner child window", corner != NULL);
    refill(bits);
    hr = DrawThemeParentBackground(corner, dc, NULL);
    check("parent background beyond the parent's origin: drawn",
          hr == S_OK && bits[0] == ERASE_PX && bits[4 * 30 + 9] == ERASE_PX && bits[19 * 30 + 29] == ERASE_PX);
    RECT corner_clip = {0, 0, 6, 4};
    refill(bits);
    hr = DrawThemeParentBackground(corner, dc, &corner_clip);
    check("parent background beyond the parent's origin, clipped",
          hr == S_OK && bits[0] == ERASE_PX && bits[3 * 30 + 5] == ERASE_PX && bits[4 * 30 + 6] == 0xFF);
    DeleteObject(probe);
    // A top-level window has no parent to draw: S_OK, nothing sent.
    refill(bits);
    trace[0] = 0;
    hr = DrawThemeParentBackground(lone, dc, NULL);
    check("parent background, no parent: S_OK, nothing sent", hr == S_OK && trace[0] == 0 && bits[0] == 0xFF);
    DeleteDC(dc);
}

static void selfcheck_animation(void) {
    // Learn asks this of a thread first, and without it Windows gave no buffer
    // in native run r2 (D1419). minwine has no such function and needs none.
    HRESULT(WINAPI * init)(void) = (void *)GetProcAddress(GetModuleHandleW(L"uxtheme.dll"), "BufferedPaintInit");
    if (init)
        check("BufferedPaintInit", init() == S_OK);
    DWORD *bits;
    HDC target = dib_dc(&bits, 0xFF);
    HBRUSH br = CreateSolidBrush(RGB(0x77, 0x88, 0x99));
    RECT r = {0, 0, 30, 20};
    BP_ANIMATIONPARAMS ap = {sizeof ap, 0, BPAS_LINEAR, 0};
    HDC from = (HDC)1, to = NULL;
    // Learn: a zero duration gives only phdcTo, phdcFrom NULL.
    HANIMATIONBUFFER a = BeginBufferedAnimation(lone, target, &r, BPBF_COMPATIBLEBITMAP, NULL, &ap, &from, &to);
    check("animation zero duration: a buffer, from NULL, to a DC", a != NULL && from == NULL && to != NULL);
    if (a) {
        FillRect(to, &r, br);
        check("animation zero duration: the target unchanged until the end", bits[0] == 0xFF);
        check("animation zero duration: end", EndBufferedAnimation(a, TRUE) == S_OK);
        check("animation zero duration: the target updated", bits[0] == 0x778899 && bits[19 * 30 + 29] == 0x778899);
    }
    // Not updated: the target stays as it was.
    refill(bits);
    a = BeginBufferedAnimation(lone, target, &r, BPBF_TOPDOWNDIB, NULL, &ap, &from, &to);
    check("animation top-down DIB: a buffer", a != NULL && to != NULL);
    if (a) {
        FillRect(to, &r, br);
        check("animation not updated: end", EndBufferedAnimation(a, FALSE) == S_OK);
        check("animation not updated: the target untouched", bits[0] == 0xFF);
    }
    // A target rectangle inside the DC: the buffer uses the target's
    // coordinates and only the rectangle reaches the target.
    RECT inner = {5, 6, 15, 16}, all = {0, 0, 30, 20};
    BP_PAINTPARAMS pp = {sizeof pp, 0, NULL, NULL};
    a = BeginBufferedAnimation(lone, target, &inner, BPBF_DIB, &pp, &ap, &from, &to);
    check("animation inner rect: a buffer", a != NULL && to != NULL);
    if (a) {
        FillRect(to, &all, br);
        check("animation inner rect: end", EndBufferedAnimation(a, TRUE) == S_OK);
        check("animation inner rect: inside updated", bits[6 * 30 + 5] == 0x778899 && bits[15 * 30 + 14] == 0x778899);
        check("animation inner rect: outside untouched",
              bits[0] == 0xFF && bits[5 * 30 + 5] == 0xFF && bits[16 * 30 + 14] == 0xFF && bits[6 * 30 + 15] == 0xFF);
    }
    // Left of and above the DC's origin: the buffer still uses the target's
    // coordinates, and the part inside the target lands (D438).
    RECT before = {-5, -5, 10, 10};
    refill(bits);
    a = BeginBufferedAnimation(lone, target, &before, BPBF_COMPATIBLEBITMAP, NULL, &ap, &from, &to);
    check("animation before the origin: a buffer", a != NULL && to != NULL);
    if (a) {
        FillRect(to, &all, br);
        check("animation before the origin: end", EndBufferedAnimation(a, TRUE) == S_OK);
        check("animation before the origin: updated", bits[0] == 0x778899 && bits[9 * 30 + 9] == 0x778899 &&
                                                          bits[10 * 30 + 10] == 0xFF && bits[10] == 0xFF);
    }
    // An excluded rectangle stays as it was; a blend function blends.
    RECT ex = {0, 0, 5, 5};
    BP_PAINTPARAMS px = {sizeof px, 0, &ex, NULL};
    refill(bits);
    a = BeginBufferedAnimation(lone, target, &r, BPBF_TOPDOWNDIB, &px, &ap, &from, &to);
    check("animation excluded rect: a buffer", a != NULL && to != NULL);
    if (a) {
        FillRect(to, &all, br);
        check("animation excluded rect: end", EndBufferedAnimation(a, TRUE) == S_OK);
        check("animation excluded rect: left alone inside, updated outside",
              bits[0] == 0xFF && bits[4 * 30 + 4] == 0xFF && bits[5 * 30 + 5] == 0x778899);
    }
    BLENDFUNCTION half = {AC_SRC_OVER, 0, 128, 0};
    BP_PAINTPARAMS pb = {sizeof pb, 0, NULL, &half};
    for (int i = 0; i < 30 * 20; i++)
        bits[i] = 0;
    a = BeginBufferedAnimation(lone, target, &r, BPBF_TOPDOWNDIB, &pb, &ap, &from, &to);
    check("animation blended: a buffer", a != NULL && to != NULL);
    if (a) {
        HBRUSH white = CreateSolidBrush(RGB(0xFF, 0xFF, 0xFF));
        FillRect(to, &all, white);
        DeleteObject(white);
        check("animation blended: end", EndBufferedAnimation(a, TRUE) == S_OK);
        DWORD g = bits[0] & 0xFF;
        check("animation blended: half of white over black", g >= 0x7F && g <= 0x81);
    }
    // A duration: still a buffer to paint the final state into.
    ap.dwDuration = 200;
    from = to = NULL;
    a = BeginBufferedAnimation(lone, target, &r, BPBF_COMPATIBLEBITMAP, NULL, &ap, &from, &to);
    check("animation 200 ms: a buffer with a to DC", a != NULL && to != NULL);
    if (a)
        check("animation 200 ms: end", EndBufferedAnimation(a, TRUE) == S_OK);
    // No buffered animation paints this window now.
    HDC other = dib_dc(&bits, 0xFF);
    check("render with no animation: FALSE", BufferedPaintRenderAnimation(parent, other) == FALSE);
    check("stop all animations: S_OK", BufferedPaintStopAllAnimations(parent) == S_OK);
    DeleteDC(other);
    DeleteObject(br);
    DeleteDC(target);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    windows();
    if (argc > 1 && strcmp(argv[1], "selfcheck") == 0) {
        selfcheck_parent();
        selfcheck_animation();
        selfcheck_themes();
        printf("ux selfcheck: %s\n", fails ? "fail" : "pass");
        return fails;
    }
    open_tests();
    theme_calls(NULL, "null theme");
    set_theme_tests();
    return 0;
}
