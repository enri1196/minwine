#include <windows.h>
#include <stdio.h>
static HCURSOR own;
static LPCSTR ids[] = {IDC_ARROW, IDC_IBEAM, IDC_WAIT, IDC_CROSS, IDC_SIZENWSE, IDC_SIZEALL, IDC_NO, IDC_HAND, IDC_HELP};
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
  if (m == WM_SETCURSOR && LOWORD(l) == HTCLIENT) {
    POINT p; GetCursorPos(&p); ScreenToClient(h, &p);
    int i = p.x / 60;
    if (i < 9) SetCursor(LoadCursorA(NULL, ids[i])); else if (i == 9) SetCursor(own); else SetCursor(NULL);
    return TRUE;
  }
  if (m == WM_DESTROY) PostQuitMessage(0);
  return DefWindowProcA(h, m, w, l);
}
int main(void) {
  BITMAPV5HEADER b = {sizeof b, 32, -32, 1, 32, BI_BITFIELDS};
  b.bV5RedMask = 0xff0000; b.bV5GreenMask = 0xff00; b.bV5BlueMask = 0xff; b.bV5AlphaMask = 0xff000000;
  DWORD *px; HDC dc = GetDC(0);
  HBITMAP c = CreateDIBSection(dc, (BITMAPINFO *)&b, 0, (void **)&px, 0, 0), k = CreateBitmap(32, 32, 1, 1, NULL);
  for (int i = 0; i < 1024; i++) px[i] = i % 32 < 16 ? 0xffff0000 : 0x800000ff;
  ICONINFO ii = {FALSE, 16, 16, k, c}; own = CreateIconIndirect(&ii);
  WNDCLASSA wc = {0, proc, 0, 0, GetModuleHandleA(0), 0, 0, (HBRUSH)(COLOR_WINDOW + 1), 0, "cur"};
  SetProcessDPIAware();
  RegisterClassA(&wc);
  CreateWindowA("cur", "cur", WS_POPUP | WS_VISIBLE, 0, 0, 700, 100, 0, 0, wc.hInstance, 0);
  MSG m; puts("ready"); fflush(stdout);
  while (GetMessageA(&m, 0, 0, 0)) DispatchMessageA(&m);
}
