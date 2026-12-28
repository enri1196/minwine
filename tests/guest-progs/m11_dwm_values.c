// level: crt
// link: dwmapi user32
//
// DwmSetWindowAttribute: every attribute with zeros of several sizes and with several values (D1506). Self-checking: the
// rules in wanted() are what native runs D45 and D46 answered. With `ours`, the values of 13, 16 and 39 that ask for
// something may be E_NOTIMPL (D437, D599). Prints codes only: no addresses or handles.
#include <stdio.h>
#include <windows.h>
#include <dwmapi.h>

#define COUNT(a) (sizeof(a) / sizeof((a)[0]))
#define TOO_SMALL HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)

static const DWORD SIZES[] = {0, 1, 3, 4, 5, 7, 8, 12, 15, 16, 20, 32, 64};
static const DWORD VALUES[] = {0,      1,          2,          3,          4,          5,          6,         0x100,
                               0xFFFF, 0x00FF0000, 0x01000000, 0x80000000, 0xFFFFFFFD, 0xFFFFFFFE, 0xFFFFFFFF};

static HRESULT wanted(DWORD id, DWORD size, DWORD v) {
    if (size < 4)
        return E_INVALIDARG;
    switch (id) {
    case 2: case 3: case 4: case 6: case 7: case 10: case 11: case 12: case 13: case 16: case 19: case 20: case 38: case 39:
        return S_OK;
    case 5: case 9: // Only DwmGetWindowAttribute's, a RECT.
        return size < sizeof(RECT) ? TOO_SMALL : E_INVALIDARG;
    case 17:
        return size == 4 ? S_OK : E_INVALIDARG;
    case 33:
        return v <= 4 ? S_OK : E_INVALIDARG;
    case 34: case 35: case 36: // Colours: 24 bits, the default, and none but for a text.
        return size == 4 && (v <= 0xFFFFFF || v == 0xFFFFFFFF || (v == 0xFFFFFFFE && id != 36)) ? S_OK : E_INVALIDARG;
    case 40:
        return size < 8 ? TOO_SMALL : v ? E_INVALIDARG : S_OK;
    }
    return E_INVALIDARG;
}

int main(int argc, char **argv) {
    (void)argv;
    int fails = 0, asked = 0;
    setvbuf(stdout, NULL, _IONBF, 0);
    WNDCLASSW wc = {0};
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpfnWndProc = DefWindowProcW;
    wc.lpszClassName = L"dwmvalues";
    RegisterClassW(&wc);
    for (DWORD id = 0; id <= 48; id++) {
        HWND h = CreateWindowExW(0, L"dwmvalues", L"d", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, wc.hInstance, NULL);
        for (size_t s = 0; s < COUNT(SIZES); s++)
            for (size_t i = 0; i < COUNT(VALUES); i++) {
                // Windows takes a large backdrop for an index, and raises an exception (native run D45).
                if (id == 38 && VALUES[i] > 0x01000000)
                    continue;
                DWORD given[16] = {VALUES[i]};
                HRESULT got = DwmSetWindowAttribute(h, id, given, SIZES[s]), want = wanted(id, SIZES[s], VALUES[i]);
                int ours = argc > 1 && (id == 13 || id == 16 || id == 39) && VALUES[i] && want == S_OK && got == E_NOTIMPL;
                asked++;
                if (got != want && !ours) {
                    fails++;
                    printf("attribute %lu, %lu bytes, %#lx: FAIL (%#lx, not %#lx)\n", id, SIZES[s], VALUES[i], got, want);
                }
            }
        DestroyWindow(h);
    }
    printf("asked %d, failures %d\n", asked, fails);
    return fails != 0;
}
