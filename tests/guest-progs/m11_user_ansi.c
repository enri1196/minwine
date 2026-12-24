// level: kernel32-only
// link: user32 gdi32
//
// M11 (D1201): the ANSI menu and text functions of user32, the help
// context, DefMDIChildProc and WaitForInputIdle, which 32-bit games and
// installers import. m11_wow64_user_ansi builds it for x86.
//
// Self-checking against Learn's rules, on message-only windows and an
// off-screen bitmap, so it needs no display. keybd_event is refused by
// minwine alone (D905, D1201); the MDI client here is a class of the
// program's own, which shows the messages the child sends.

#define WIN32_LEAN_AND_MEAN
#include <stddef.h>
#include <windows.h>

#ifndef _WIN64
#include "nocrt32.h"
#endif

static HANDLE out;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static void menus(void) {
    HMENU m = CreatePopupMenu();
    MENUITEMINFOA a = {sizeof a};
    MENUITEMINFOW w = {sizeof w};
    char s[32];
    WCHAR ws[32];

    a.fMask = MIIM_STRING | MIIM_ID | MIIM_DATA;
    a.wID = 7;
    a.dwItemData = 1234;
    a.dwTypeData = (char *)"Caf\xe9 &open";
    check("InsertMenuItemA", InsertMenuItemA(m, 0, TRUE, &a));
    w.fMask = MIIM_STRING;
    w.dwTypeData = ws;
    w.cch = 32;
    check("the W form reads the converted string",
          GetMenuItemInfoW(m, 7, FALSE, &w) && w.cch == 10 && ws[3] == 0xE9 && ws[10] == 0);

    a.fMask = MIIM_STRING | MIIM_ID | MIIM_DATA;
    a.wID = 0;
    a.dwItemData = 0;
    a.dwTypeData = NULL;
    a.cch = 0;
    check("a NULL buffer asks for the length",
          GetMenuItemInfoA(m, 0, TRUE, &a) && a.cch == 10 && a.dwTypeData == NULL && a.wID == 7 &&
              a.dwItemData == 1234);
    a.dwTypeData = s;
    a.cch = sizeof s;
    check("the string comes in the code page",
          GetMenuItemInfoA(m, 0, TRUE, &a) && a.cch == 10 && a.dwTypeData == s && !lstrcmpA(s, "Caf\xe9 &open"));
    s[5] = 'x';
    a.cch = 5;
    check("a short buffer cuts it", GetMenuItemInfoA(m, 0, TRUE, &a) && a.cch == 4 && !lstrcmpA(s, "Caf\xe9") && s[5] == 'x');

    a.fMask = MIIM_TYPE | MIIM_STATE;
    a.fType = MFT_STRING;
    a.fState = MFS_CHECKED;
    a.dwTypeData = (char *)"New";
    check("SetMenuItemInfoA", SetMenuItemInfoA(m, 7, FALSE, &a) && GetMenuStringA(m, 0, s, sizeof s, MF_BYPOSITION) == 3 &&
                                  !lstrcmpA(s, "New") && GetMenuState(m, 7, MF_BYCOMMAND) == MF_CHECKED);
    check("GetMenuStringA cuts and measures",
          GetMenuStringA(m, 0, s, 3, MF_BYPOSITION) == 2 && !lstrcmpA(s, "Ne") &&
              GetMenuStringA(m, 0, NULL, 0, MF_BYPOSITION) == 3);

    a.cbSize = (UINT)offsetof(MENUITEMINFOA, hbmpItem);
    a.fMask = MIIM_ID;
    a.wID = 0;
    a.hbmpItem = (HBITMAP)(UINT_PTR)0x55;
    check("the size without hbmpItem", GetMenuItemInfoA(m, 0, TRUE, &a) && a.wID == 7 && a.hbmpItem == (HBITMAP)(UINT_PTR)0x55);
    a.cbSize = 5;
    SetLastError(0);
    check("another size is refused", !GetMenuItemInfoA(m, 0, TRUE, &a) && GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0);
    check("by the setter too", !SetMenuItemInfoA(m, 0, TRUE, &a) && GetLastError() == ERROR_INVALID_PARAMETER);
    DestroyMenu(m);
    check("GetMenuCheckMarkDimensions", GetMenuCheckMarkDimensions() ==
                                            MAKELONG(GetSystemMetrics(SM_CXMENUCHECK), GetSystemMetrics(SM_CYMENUCHECK)));
}

static BOOL same(const RECT *a, const RECT *b) {
    return a->left == b->left && a->top == b->top && a->right == b->right && a->bottom == b->bottom;
}

static void text(void) {
    HDC dc = CreateCompatibleDC(NULL);
    BITMAPINFO bi = {{sizeof(BITMAPINFOHEADER), 300, -60, 1, 32}};
    void *bits;
    HBITMAP bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
    HGDIOBJ old = SelectObject(dc, bmp);
    RECT a = {0, 0, 300, 60}, w = a;
    char s[40] = "A long caf\xe9 that does not fit";
    WCHAR ws[40];
    DRAWTEXTPARAMS p = {sizeof p};

    MultiByteToWideChar(CP_ACP, 0, s, -1, ws, 40);
    check("DrawTextA measures as DrawTextW does",
          DrawTextA(dc, s, -1, &a, DT_CALCRECT) == DrawTextW(dc, ws, -1, &w, DT_CALCRECT) && same(&a, &w) && a.right > 60);
    SetRect(&a, 0, 0, 300, 60);
    SetRect(&w, 0, 0, 300, 60);
    check("a count stops it",
          DrawTextA(dc, s, 6, &a, DT_CALCRECT) == DrawTextW(dc, ws, 6, &w, DT_CALCRECT) && same(&a, &w));
    SetRect(&a, 0, 0, 60, 60);
    w = a;
    DrawTextA(dc, s, -1, &a, DT_SINGLELINE | DT_END_ELLIPSIS);
    check("without DT_MODIFYSTRING the string stays", !lstrcmpA(s, "A long caf\xe9 that does not fit"));
    check("DrawTextExA takes the parameters",
          DrawTextExA(dc, s, -1, &a, DT_SINGLELINE | DT_END_ELLIPSIS | DT_MODIFYSTRING, &p) && p.uiLengthDrawn == 29);
    DrawTextExW(dc, ws, -1, &w, DT_SINGLELINE | DT_END_ELLIPSIS | DT_MODIFYSTRING, NULL);
    char back[40];
    WideCharToMultiByte(CP_ACP, 0, ws, -1, back, 40, NULL, NULL);
    check("DT_MODIFYSTRING shortens it as the W form does",
          !lstrcmpA(s, back) && lstrlenA(s) < 28 && s[lstrlenA(s) - 1] == '.');
    p.cbSize = 4;
    check("another cbSize is refused", DrawTextExA(dc, s, -1, &a, 0, &p) == 0);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
}

static HWND active;
static UINT seen;
static WPARAM seen_wp;
static LPARAM seen_lp;

static LRESULT CALLBACK frame_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_MENUCHAR) return MAKELRESULT(3, MNC_EXECUTE);
    return DefWindowProcA(h, m, wp, lp);
}

static LRESULT CALLBACK client_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_MDIGETACTIVE) return (LRESULT)active;
    if (m == WM_MDIACTIVATE || m == WM_MDINEXT) {
        seen = m;
        seen_wp = wp;
        seen_lp = lp;
        if (m == WM_MDIACTIVATE) active = (HWND)wp;
        return 0;
    }
    return DefWindowProcA(h, m, wp, lp);
}

static ATOM reg(const char *name, WNDPROC f) {
    WNDCLASSA c = {0};
    c.lpfnWndProc = f;
    c.hInstance = GetModuleHandleA(NULL);
    c.lpszClassName = name;
    return RegisterClassA(&c);
}

static void windows(void) {
    HINSTANCE in = GetModuleHandleA(NULL);
    reg("m11.frame", frame_proc);
    reg("m11.client", client_proc);
    reg("m11.child", DefMDIChildProcA);
    HWND frame = CreateWindowA("m11.frame", "", 0, 0, 0, 400, 300, HWND_MESSAGE, NULL, in, NULL);
    HWND client = CreateWindowA("m11.client", "", WS_CHILD | WS_VISIBLE, 0, 0, 320, 200, frame, NULL, in, NULL);
    HWND child = CreateWindowA("m11.child", "Caf\xe9", WS_CHILD | WS_CAPTION | WS_THICKFRAME, 5, 5, 100, 80, client,
                               NULL, in, NULL);
    check("the MDI windows exist", frame && client && child);
    char s[16];
    check("DefMDIChildProcA keeps the title", GetWindowTextA(child, s, sizeof s) == 4 && !lstrcmpA(s, "Caf\xe9"));

    active = NULL;
    seen = 0;
    SendMessageA(child, WM_CHILDACTIVATE, 0, 0);
    check("WM_CHILDACTIVATE activates the child", seen == WM_MDIACTIVATE && seen_wp == (WPARAM)child && active == child);
    seen = 0;
    SendMessageA(child, WM_CHILDACTIVATE, 0, 0);
    check("an active child stays so", seen == 0);
    DefMDIChildProcW(child, WM_SYSCOMMAND, SC_NEXTWINDOW, 0);
    check("SC_NEXTWINDOW is WM_MDINEXT", seen == WM_MDINEXT && seen_wp == (WPARAM)child && seen_lp == 0);
    DefMDIChildProcW(child, WM_SYSCOMMAND, SC_PREVWINDOW, 0);
    check("SC_PREVWINDOW goes back", seen == WM_MDINEXT && seen_wp == (WPARAM)child && seen_lp != 0);
    check("WM_MENUCHAR goes to the frame", SendMessageA(child, WM_MENUCHAR, 'x', 0) == MAKELRESULT(3, MNC_EXECUTE));

    MINMAXINFO mm = {{0}};
    RECT r;
    GetClientRect(client, &r);
    AdjustWindowRectEx(&r, GetWindowLongA(child, GWL_STYLE), FALSE, GetWindowLongA(child, GWL_EXSTYLE));
    SendMessageA(child, WM_GETMINMAXINFO, 0, (LPARAM)&mm);
    check("a maximized child's client area fills the client",
          mm.ptMaxPosition.x == r.left && mm.ptMaxPosition.y == r.top && mm.ptMaxSize.x == r.right - r.left &&
              mm.ptMaxSize.y == r.bottom - r.top);

    check("a window has no help context at first", GetWindowContextHelpId(child) == 0);
    check("SetWindowContextHelpId", SetWindowContextHelpId(child, 0x80000042) && GetWindowContextHelpId(child) == 0x80000042);
    check("0 takes it away", SetWindowContextHelpId(child, 0) && GetWindowContextHelpId(child) == 0);
    SetLastError(0);
    check("a bad window is refused",
          !SetWindowContextHelpId((HWND)(UINT_PTR)0x1234, 1) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    SetLastError(0);
    check("FlashWindow refuses it too",
          !FlashWindow((HWND)(UINT_PTR)0x1234, TRUE) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    DestroyWindow(frame);

    SetLastError(0);
    keybd_event(0xFF, 0, KEYEVENTF_KEYUP, 0);
    check("keybd_event is refused, not faked", GetLastError() == ERROR_NOT_SUPPORTED);
}

// This program again, as `exe` with the argument `arg`.
static BOOL start(const char *exe, const char *arg, PROCESS_INFORMATION *pi) {
    STARTUPINFOA si = {sizeof si};
    char line[2 * MAX_PATH];
    lstrcpyA(line, "\"");
    lstrcatA(line, exe);
    lstrcatA(line, "\" ");
    lstrcatA(line, arg);
    return CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, pi);
}

static void finish(PROCESS_INFORMATION *pi) {
    WaitForSingleObject(pi->hProcess, 20000);
    CloseHandle(pi->hProcess);
    CloseHandle(pi->hThread);
}

static void idle(void) {
    char self[MAX_PATH], gui[MAX_PATH];
    PROCESS_INFORMATION pi;
    HANDLE go = CreateEventA(NULL, FALSE, FALSE, "m11_user_ansi.go");
    HANDLE done = CreateEventA(NULL, FALSE, FALSE, "m11_user_ansi.done");
    GetModuleFileNameA(NULL, self, sizeof self);
    GetTempPathA(MAX_PATH - 24, gui);
    lstrcatA(gui, "m11_user_ansi_gui.exe");
    check("a copy of the program", CopyFileA(self, gui, FALSE));
    // The copy's headers name the graphical subsystem.
    HANDLE f = CreateFileA(gui, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    LONG nt = 0;
    WORD sub = IMAGE_SUBSYSTEM_WINDOWS_GUI;
    DWORD n;
    SetFilePointer(f, 0x3C, NULL, FILE_BEGIN);
    ReadFile(f, &nt, 4, &n, NULL);
    SetFilePointer(f, nt + 0x5C, NULL, FILE_BEGIN);
    check("made graphical", WriteFile(f, &sub, 2, &n, NULL) && n == 2);
    CloseHandle(f);

    check("a graphical child starts", start(gui, "child", &pi));
    check("WaitForInputIdle times out while it works", WaitForInputIdle(pi.hProcess, 200) == WAIT_TIMEOUT);
    SetEvent(go);
    check("and ends once it finds no message", WaitForInputIdle(pi.hProcess, 20000) == 0);
    check("at once from then on", WaitForInputIdle(pi.hProcess, 0) == 0);
    SetEvent(done);
    finish(&pi);

    check("a console child starts", start(self, "child", &pi));
    check("WaitForInputIdle does not wait for it", WaitForInputIdle(pi.hProcess, INFINITE) == WAIT_FAILED);
    SetEvent(go);
    SetEvent(done);
    finish(&pi);
    SetLastError(0);
    check("a bad handle fails",
          WaitForInputIdle((HANDLE)(UINT_PTR)0x7770, 0) == WAIT_FAILED && GetLastError() == ERROR_INVALID_HANDLE);
    DeleteFileA(gui);
}

static int child(void) {
    MSG m;
    WaitForSingleObject(OpenEventA(SYNCHRONIZE, FALSE, "m11_user_ansi.go"), 20000);
    PeekMessageA(&m, NULL, 0, 0, PM_NOREMOVE);
    WaitForSingleObject(OpenEventA(SYNCHRONIZE, FALSE, "m11_user_ansi.done"), 20000);
    return 0;
}

void entry(void) {
    const char *line = GetCommandLineA();
    int n = lstrlenA(line);
    if (n > 6 && !lstrcmpA(line + n - 6, " child")) ExitProcess(child());
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    menus();
    text();
    windows();
    idle();
    put(fails ? "m11 user ansi: FAIL\r\n" : "m11 user ansi: pass\r\n");
    ExitProcess(fails);
}
