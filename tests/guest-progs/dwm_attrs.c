// level: crt
// link: dwmapi user32
//
// dwmapi with desktop composition always on (D437): the functions
// Notepad++ 8.9.9 and SumatraPDF 3.6.1 import. Self-checking: Wine 11.22
// answers S_OK for every attribute and size and E_NOTIMPL for the
// colorization colour, so the expected values are Windows 11 24H2's: which
// attributes take a zero DWORD is native run r1 of m9_version_probe
// (10.0.26100, D599), which the client run confirms (D606), as is the
// colorization colour; sizes and ranges are native runs D40, D45
// and D46's (D1506). Relations only: no addresses or handles.
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <dwmapi.h>

static int fails;

static void expect(const char *what, HRESULT got, HRESULT want) {
    int ok = got == want;
    printf("%s: %s (%#lx)\n", what, ok ? "ok" : "FAIL", (unsigned long)got);
    fails += !ok;
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) { return DefWindowProcW(h, m, w, l); }

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    (void)argv;
    WNDCLASSW wc = {0};
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpfnWndProc = proc;
    wc.lpszClassName = L"dwmprobe";
    RegisterClassW(&wc);
    HWND h = CreateWindowExW(0, L"dwmprobe", L"d", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, wc.hInstance, NULL);
    printf("window: %s\n", h ? "yes" : "no");
    HWND gone = CreateWindowExW(0, L"dwmprobe", L"g", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, wc.hInstance,
                                NULL);
    DestroyWindow(gone);

    BOOL on = TRUE, off = FALSE;
    DWORD v;
    // The attributes the targets set: dark mode (20, and 19 before 20H1).
    expect("dark mode 20", DwmSetWindowAttribute(h, 20, &on, sizeof on), S_OK);
    expect("dark mode 20 off", DwmSetWindowAttribute(h, 20, &off, sizeof off), S_OK);
    expect("dark mode 19", DwmSetWindowAttribute(h, 19, &on, sizeof on), S_OK);
    // Settable BOOL attributes.
    int bools[] = {DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_ALLOW_NCPAINT,  DWMWA_NONCLIENT_RTL_LAYOUT,
                   DWMWA_FORCE_ICONIC_REPRESENTATION, DWMWA_HAS_ICONIC_BITMAP, DWMWA_DISALLOW_PEEK,
                   DWMWA_EXCLUDED_FROM_PEEK, DWMWA_CLOAK, 16, 17};
    for (int i = 0; i < 10; i++) {
        char b[64];
        sprintf(b, "bool attribute %d", bools[i]);
        expect(b, DwmSetWindowAttribute(h, bools[i], &off, sizeof off), S_OK);
        sprintf(b, "bool attribute %d short", bools[i]);
        expect(b, DwmSetWindowAttribute(h, bools[i], &off, 2), E_INVALIDARG);
        sprintf(b, "bool attribute %d long", bools[i]);
        BOOL two[2] = {FALSE, FALSE};
        expect(b, DwmSetWindowAttribute(h, bools[i], two, sizeof two), bools[i] == 17 ? E_INVALIDARG : S_OK);
    }
    // Enumerations and their ranges: rendering policy, corner preference
    // (33) and system backdrop (38). Windows looks at the corners' only
    // (native runs D40 and D45).
    for (v = 0; v <= 5; v++) {
        char b[64];
        sprintf(b, "nc rendering policy %lu", v);
        expect(b, DwmSetWindowAttribute(h, DWMWA_NCRENDERING_POLICY, &v, sizeof v), S_OK);
        sprintf(b, "corner preference %lu", v);
        expect(b, DwmSetWindowAttribute(h, 33, &v, sizeof v), v <= 4 ? S_OK : E_INVALIDARG);
        sprintf(b, "system backdrop %lu", v);
        expect(b, DwmSetWindowAttribute(h, 38, &v, sizeof v), S_OK);
    }
    // The colours (34 border, 35 caption, 36 text): the default, none (which
    // a text cannot have), a colour, and what is no colour.
    DWORD colours[] = {0xFFFFFFFF, 0xFFFFFFFE, 0x00FF0000, 0x01000000, 0xFFFFFFFD};
    for (int a = 34; a <= 36; a++)
        for (int i = 0; i < 5; i++) {
            char b[64];
            int ok = i == 0 || i == 2 || (i == 1 && a != 36);
            sprintf(b, "colour attribute %d %#lx", a, (unsigned long)colours[i]);
            expect(b, DwmSetWindowAttribute(h, a, &colours[i], sizeof(DWORD)), ok ? S_OK : E_INVALIDARG);
        }
    v = 0;
    expect("attribute 39 zero", DwmSetWindowAttribute(h, 39, &v, sizeof v), S_OK);
    // Attributes only DwmGetWindowAttribute takes, Windows 10's 8 and 15,
    // none, and unknown ones.
    int refused[] = {0, DWMWA_NCRENDERING_ENABLED, DWMWA_FLIP3D_POLICY, DWMWA_CLOAKED, DWMWA_FREEZE_REPRESENTATION,
                     18, 21, 32, 37, 41, 1000};
    RECT big = {0};
    for (int i = 0; i < (int)(sizeof refused / sizeof refused[0]); i++) {
        char b[64];
        sprintf(b, "refused attribute %d", refused[i]);
        expect(b, DwmSetWindowAttribute(h, refused[i], &big, sizeof(DWORD)), E_INVALIDARG);
    }
    // A DWORD is too small for the bounds RECTs and for 40.
    int sized[] = {DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_EXTENDED_FRAME_BOUNDS, 40};
    for (int i = 0; i < 3; i++) {
        char b[64];
        sprintf(b, "too small attribute %d", sized[i]);
        expect(b, DwmSetWindowAttribute(h, sized[i], &big, sizeof(DWORD)), HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER));
    }
    expect("null value", DwmSetWindowAttribute(h, 20, NULL, sizeof on), E_INVALIDARG);
    expect("null window", DwmSetWindowAttribute(NULL, 20, &on, sizeof on), E_HANDLE);
    expect("destroyed window", DwmSetWindowAttribute(gone, 20, &on, sizeof on), E_HANDLE);

    // DwmExtendFrameIntoClientArea.
    MARGINS m = {0, 0, 25, 0}, glass = {-1, -1, -1, -1}, none = {0, 0, 0, 0};
    expect("extend bottom", DwmExtendFrameIntoClientArea(h, &m), S_OK);
    expect("extend glass", DwmExtendFrameIntoClientArea(h, &glass), S_OK);
    expect("extend none", DwmExtendFrameIntoClientArea(h, &none), S_OK);
    // Windows raises an exception for no margins (native run D40).
    if (argc > 1)
        expect("extend null margins", DwmExtendFrameIntoClientArea(h, NULL), E_INVALIDARG);
    // Native run D46.
    expect("extend null window", DwmExtendFrameIntoClientArea(NULL, &m), E_INVALIDARG);
    expect("extend destroyed window", DwmExtendFrameIntoClientArea(gone, &m), E_INVALIDARG);

    // DwmGetColorizationColor: 10.0.26100's default theme colour, opaque
    // (the client run and r1 of m9_version_probe, D606).
    DWORD color = 0;
    BOOL opaque = 7;
    expect("colorization", DwmGetColorizationColor(&color, &opaque), S_OK);
    int ok = color == 0xE3006FC4 && opaque == TRUE;
    printf("colorization value: %s (%#lx %d)\n", ok ? "ok" : "FAIL", color, opaque);
    fails += !ok;
    // Native run D39 for the blend (D1506).
    expect("colorization null color", DwmGetColorizationColor(NULL, &opaque), E_INVALIDARG);
    expect("colorization null blend", DwmGetColorizationColor(&color, NULL), E_INVALIDARG);

    DestroyWindow(h);
    printf("dwm selfcheck: %s\n", fails ? "fail" : "pass");
    return fails;
}
