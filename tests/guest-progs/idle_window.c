// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
// `cargo xtask idle-window`: a program that does nothing, so what still runs
// is the engine's. Its argument says what it has: `none` (a thread that waits
// for messages), `window` (that and a shown window) or `pad` (that and an
// open gamepad). It prints `ready` and waits in GetMessageW until xtask ends
// it. A window or pad it cannot have is a failure, never a quieter run.

#include "k32.h"

__attribute__((noreturn)) static void fail(const char *why) {
    out("idle_window failed: ");
    out(why);
    out("\n");
    ExitProcess(1);
}

/// Does the command line end with the word `w`?
static int has(const WCHAR *w) {
    const WCHAR *s = GetCommandLineW();
    int n = 0, k = 0;
    while (s[n])
        n++;
    while (w[k])
        k++;
    for (int i = 0; i < k; i++)
        if (n <= k || s[n - k + i] != w[i])
            return 0;
    return s[n - k - 1] == L' ';
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    return DefWindowProcW(h, m, w, l);
}

static void show_window(void) {
    static WNDCLASSW wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"MinwineIdleWindow";
    if (!RegisterClassW(&wc))
        fail("RegisterClassW");
    if (!CreateWindowExW(0, wc.lpszClassName, L"minwine idle window", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 640, 480,
                         0, 0, wc.hInstance, 0))
        fail("CreateWindowExW");
}

/// The first XInputGetState starts the gamepad part and opens the pad.
static void open_pad(void) {
    static BYTE state[16];
    HMODULE dll = LoadLibraryW(L"xinput1_4.dll");
    DWORD(WINAPI * get_state)(DWORD, void *) = dll ? (void *)GetProcAddress(dll, "XInputGetState") : 0;
    if (!get_state)
        fail("XInputGetState is missing");
    for (int i = 0; i < 100; i++) {
        if (get_state(0, state) == ERROR_SUCCESS)
            return;
        Sleep(20);
    }
    fail("no gamepad");
}

void entry(void) {
    int pad = has(L"pad");
    if (pad || has(L"window"))
        show_window();
    else if (!has(L"none"))
        fail("usage: idle_window none|window|pad");
    if (pad)
        open_pad();
    out("ready\n");
    MSG msg;
    while (GetMessageW(&msg, 0, 0, 0) > 0)
        DispatchMessageW(&msg);
    fail("the message loop ended");
}
