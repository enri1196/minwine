// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
// `cargo xtask input-delay`: a letter on stdout for each input message, as
// soon as GetMessageW returns it. Small letters are the window's messages (k
// WM_KEYDOWN, b WM_LBUTTONDOWN, m WM_MOUSEMOVE), capitals WM_INPUT's data of
// the same three (K, B, M); r is `ready`. It waits until xtask ends it.

#include "k32.h"

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    return DefWindowProcW(h, m, w, l);
}

__attribute__((noreturn)) static void fail(const char *why) {
    out(why);
    ExitProcess(1);
}

static void raw(HRAWINPUT h) {
    static RAWINPUT in;
    UINT size = sizeof in;
    if (GetRawInputData(h, RID_INPUT, &in, &size, sizeof(RAWINPUTHEADER)) == (UINT)-1)
        fail("GetRawInputData");
    if (in.header.dwType == RIM_TYPEKEYBOARD) {
        if (!(in.data.keyboard.Flags & RI_KEY_BREAK))
            out_n("K", 1);
    } else if (in.header.dwType == RIM_TYPEMOUSE) {
        if (in.data.mouse.usButtonFlags & RI_MOUSE_LEFT_BUTTON_DOWN)
            out_n("B", 1);
        if (in.data.mouse.lLastX || in.data.mouse.lLastY)
            out_n("M", 1);
    }
}

void entry(void) {
    static WNDCLASSW wc;
    static RAWINPUTDEVICE devices[2];
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"MinwineInputDelay";
    if (!RegisterClassW(&wc))
        fail("RegisterClassW");
    if (!CreateWindowExW(0, wc.lpszClassName, L"minwine input delay", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 640, 480,
                         0, 0, wc.hInstance, 0))
        fail("CreateWindowExW");
    // Generic desktop controls: the mouse and the keyboard.
    devices[0].usUsagePage = devices[1].usUsagePage = 1;
    devices[0].usUsage = 2;
    devices[1].usUsage = 6;
    if (!RegisterRawInputDevices(devices, 2, sizeof devices[0]))
        fail("RegisterRawInputDevices");
    out_n("r", 1);
    MSG msg;
    while (GetMessageW(&msg, 0, 0, 0) > 0) {
        if (msg.message == WM_KEYDOWN)
            out_n("k", 1);
        else if (msg.message == WM_LBUTTONDOWN)
            out_n("b", 1);
        else if (msg.message == WM_MOUSEMOVE)
            out_n("m", 1);
        else if (msg.message == WM_INPUT)
            raw((HRAWINPUT)msg.lParam);
        DispatchMessageW(&msg);
    }
    fail("the message loop ended");
}
