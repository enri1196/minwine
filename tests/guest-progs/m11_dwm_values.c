// level: crt
// link: dwmapi user32
//
// DwmSetWindowAttribute: the answer for every attribute with zeros of several sizes, and with several values of a DWORD
// (D1506). Prints codes only: no addresses or handles.
#include <stdio.h>
#include <windows.h>
#include <dwmapi.h>

static const DWORD SIZES[] = {0, 1, 3, 4, 5, 8, 12, 16, 20, 32, 64};
static const DWORD VALUES[] = {1,      2,          3,          4,          5,          6,         0x100,
                               0xFFFF, 0x00FF0000, 0x01000000, 0x80000000, 0xFFFFFFFD, 0xFFFFFFFE, 0xFFFFFFFF};
#define COUNT(a) (sizeof(a) / sizeof((a)[0]))

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    WNDCLASSW wc = {0};
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpfnWndProc = DefWindowProcW;
    wc.lpszClassName = L"dwmvalues";
    RegisterClassW(&wc);
    for (DWORD id = 0; id <= 48; id++) {
        HWND h = CreateWindowExW(0, L"dwmvalues", L"d", WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, NULL, NULL, wc.hInstance, NULL);
        printf("%lu sizes:", id);
        for (size_t i = 0; i < COUNT(SIZES); i++) {
            DWORD zeros[16] = {0};
            printf(" %lx", DwmSetWindowAttribute(h, id, zeros, SIZES[i]));
        }
        // Windows takes a large backdrop (38) for an index, and raises an exception (native run D45).
        size_t values = id == 38 ? 10 : COUNT(VALUES);
        printf("\n%lu values:", id);
        for (size_t i = 0; i < values; i++)
            printf(" %lx", DwmSetWindowAttribute(h, id, &VALUES[i], sizeof(DWORD)));
        printf("\n%lu 8 bytes:", id);
        for (size_t i = 0; i < values; i++) {
            DWORD pair[2] = {VALUES[i], 0};
            printf(" %lx", DwmSetWindowAttribute(h, id, pair, sizeof pair));
        }
        printf("\n");
        DestroyWindow(h);
    }
    return 0;
}
