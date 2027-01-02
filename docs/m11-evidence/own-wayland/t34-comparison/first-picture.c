#include <windows.h>
static LRESULT CALLBACK proc(HWND w, UINT m, WPARAM a, LPARAM b) {
    if (m == WM_PAINT) { PAINTSTRUCT p; HDC d = BeginPaint(w, &p); FillRect(d, &p.rcPaint, GetStockObject(BLACK_BRUSH)); EndPaint(w, &p); return 0; }
    if (m == WM_TIMER) { DestroyWindow(w); return 0; }
    if (m == WM_DESTROY) { PostQuitMessage(0); return 0; }
    return DefWindowProcW(w, m, a, b);
}
int main(void) {
    WNDCLASSW c = {0, proc, 0, 0, GetModuleHandleW(0), 0, 0, 0, 0, L"first"};
    RegisterClassW(&c);
    HWND w = CreateWindowW(L"first", L"first", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 800, 600, 0, 0, c.hInstance, 0);
    SetTimer(w, 1, 400, 0);
    MSG m;
    while (GetMessageW(&m, 0, 0, 0) > 0) DispatchMessageW(&m);
    return 0;
}
