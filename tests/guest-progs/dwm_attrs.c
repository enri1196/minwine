// level: crt
// link: dwmapi user32
//
// dwmapi with desktop composition always on (D437): the functions
// Notepad++ 8.9.9 and SumatraPDF 3.6.1 import. Self-checking: Wine 11.22
// answers S_OK for every attribute and size and E_NOTIMPL for the
// colorization colour, so the expected values are Windows 10 22H2's, as
// D437 records them. Relations only: no addresses or handles.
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
    (void)argc;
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
                   DWMWA_EXCLUDED_FROM_PEEK, DWMWA_CLOAK, DWMWA_FREEZE_REPRESENTATION, 16};
    for (int i = 0; i < 10; i++) {
        char b[64];
        sprintf(b, "bool attribute %d", bools[i]);
        expect(b, DwmSetWindowAttribute(h, bools[i], &off, sizeof off), S_OK);
        sprintf(b, "bool attribute %d short", bools[i]);
        expect(b, DwmSetWindowAttribute(h, bools[i], &off, 2), E_INVALIDARG);
        sprintf(b, "bool attribute %d long", bools[i]);
        expect(b, DwmSetWindowAttribute(h, bools[i], &off, 8), E_INVALIDARG);
    }
    // Enumerations and their ranges.
    for (v = 0; v <= 3; v++) {
        char b[64];
        sprintf(b, "nc rendering policy %lu", v);
        expect(b, DwmSetWindowAttribute(h, DWMWA_NCRENDERING_POLICY, &v, sizeof v), v <= 2 ? S_OK : E_INVALIDARG);
        sprintf(b, "flip3d policy %lu", v);
        expect(b, DwmSetWindowAttribute(h, DWMWA_FLIP3D_POLICY, &v, sizeof v), v <= 2 ? S_OK : E_INVALIDARG);
    }
    // Attributes only DwmGetWindowAttribute takes, none, and Windows 11's.
    int refused[] = {0, DWMWA_NCRENDERING_ENABLED, DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_EXTENDED_FRAME_BOUNDS,
                     DWMWA_CLOAKED, 17, 18, 21, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 1000};
    RECT big = {0};
    for (int i = 0; i < (int)(sizeof refused / sizeof refused[0]); i++) {
        char b[64];
        sprintf(b, "refused attribute %d", refused[i]);
        expect(b, DwmSetWindowAttribute(h, refused[i], &big, sizeof(DWORD)), E_INVALIDARG);
    }
    expect("null value", DwmSetWindowAttribute(h, 20, NULL, sizeof on), E_INVALIDARG);
    expect("null window", DwmSetWindowAttribute(NULL, 20, &on, sizeof on), E_HANDLE);
    expect("destroyed window", DwmSetWindowAttribute(gone, 20, &on, sizeof on), E_HANDLE);

    // DwmExtendFrameIntoClientArea.
    MARGINS m = {0, 0, 25, 0}, glass = {-1, -1, -1, -1}, none = {0, 0, 0, 0};
    expect("extend bottom", DwmExtendFrameIntoClientArea(h, &m), S_OK);
    expect("extend glass", DwmExtendFrameIntoClientArea(h, &glass), S_OK);
    expect("extend none", DwmExtendFrameIntoClientArea(h, &none), S_OK);
    expect("extend null margins", DwmExtendFrameIntoClientArea(h, NULL), E_INVALIDARG);
    expect("extend null window", DwmExtendFrameIntoClientArea(NULL, &m), E_HANDLE);
    expect("extend destroyed window", DwmExtendFrameIntoClientArea(gone, &m), E_HANDLE);

    // DwmGetColorizationColor: Windows 10's default accent, not opaque.
    DWORD color = 0;
    BOOL opaque = 7;
    expect("colorization", DwmGetColorizationColor(&color, &opaque), S_OK);
    int ok = color == 0xC40078D7 && opaque == FALSE;
    printf("colorization value: %s (%#lx %d)\n", ok ? "ok" : "FAIL", color, opaque);
    fails += !ok;
    expect("colorization null color", DwmGetColorizationColor(NULL, &opaque), E_POINTER);
    expect("colorization null blend", DwmGetColorizationColor(&color, NULL), E_POINTER);

    DestroyWindow(h);
    printf("dwm selfcheck: %s\n", fails ? "fail" : "pass");
    return fails;
}
