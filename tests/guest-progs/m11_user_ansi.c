// level: kernel32-only
// link: user32 gdi32
//
// M11 (D1201): the ANSI menu and text functions of user32, the help
// context, DefMDIChildProc and WaitForInputIdle, which 32-bit games and
// installers import. m11_wow64_user_ansi builds it for x86.
//
// Self-checking against Learn's rules, on message-only windows and an
// off-screen bitmap, so it needs no display. keybd_event has a program of
// its own (m11_sendinput, D1208). Where native run 51756426351 showed that a
// rule of ours is not Windows', the "observe" lines print what the call does
// (D1241).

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

#include "m11_observe.h"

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

// What DrawTextEx says it drew of `str`, 29 characters, in a `width` by
// `height` rectangle: the result and uiLengthDrawn.
static void drawn(const char *name, HDC dc, const char *str, int width, int height, UINT flags) {
    char s[40];
    RECT r = {0, 0, width, height};
    DRAWTEXTPARAMS p = {sizeof p};
    p.uiLengthDrawn = 99;
    lstrcpyA(s, str);
    int h = DrawTextExA(dc, s, -1, &r, flags, &p);
    OBSERVE(name, h != 0, p.uiLengthDrawn, lstrlenA(s));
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
    drawn("drawn of a line that fits", dc, s, 300, 60, DT_SINGLELINE);
    drawn("drawn of a line cut off", dc, s, 60, 60, DT_SINGLELINE);
    drawn("drawn without a clip", dc, s, 60, 60, DT_SINGLELINE | DT_NOCLIP);
    drawn("drawn with an ellipsis", dc, s, 60, 60, DT_SINGLELINE | DT_END_ELLIPSIS);
    drawn("drawn with a changed string", dc, s, 60, 60, DT_SINGLELINE | DT_END_ELLIPSIS | DT_MODIFYSTRING);
    drawn("drawn of broken lines", dc, s, 60, 200, DT_WORDBREAK);
    drawn("drawn of broken lines, one fits", dc, s, 60, 10, DT_WORDBREAK);
    drawn("drawn while measuring", dc, s, 60, 60, DT_SINGLELINE | DT_CALCRECT);
    check("DrawTextExA takes the parameters",
          DrawTextExA(dc, s, -1, &a, DT_SINGLELINE | DT_END_ELLIPSIS | DT_MODIFYSTRING, &p) != 0);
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

// The messages that reach the MDI client, while `logging`.
static struct {
    UINT m;
    int wp, lp;
} seen[6];
static int seens;
static BOOL logging;
// The windows a message can name: 1 and 2 for the children, 0 for NULL.
static HWND children[2];
static WNDPROC client_was;
// The active child of the client of another class.
static HWND active;

static int which(WPARAM w) {
    return !w ? 0 : (HWND)w == children[0] ? 1 : (HWND)w == children[1] ? 2 : -1;
}

static void saw(UINT m, WPARAM wp, LPARAM lp) {
    if (logging && seens < 6) {
        seen[seens].m = m;
        seen[seens].wp = which(wp);
        // Only whether it is 0: for some messages it is a pointer.
        seen[seens++].lp = lp != 0;
    }
}

static LRESULT CALLBACK frame_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_MENUCHAR) return MAKELRESULT(3, MNC_EXECUTE);
    return DefWindowProcA(h, m, wp, lp);
}

static LRESULT CALLBACK client_proc(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    saw(m, wp, lp);
    if (client_was) return CallWindowProcA(client_was, h, m, wp, lp);
    if (m == WM_MDIGETACTIVE) return (LRESULT)active;
    if (m == WM_MDIACTIVATE) active = (HWND)wp;
    return DefWindowProcA(h, m, wp, lp);
}

// Send `m` to `child`; the messages the client got meanwhile, each with the
// child its wParam names and whether its lParam is not 0.
static void sent(const char *name, HWND child, UINT m, WPARAM wp) {
    seens = 0;
    logging = TRUE;
    SendMessageA(child, m, wp, 0);
    logging = FALSE;
    int v[1 + 3 * 6], n = 0;
    v[n++] = seens;
    for (int i = 0; i < seens; i++) {
        v[n++] = (int)seen[i].m;
        v[n++] = seen[i].wp;
        v[n++] = seen[i].lp;
    }
    observe_values(name, v, n, FALSE);
}

// What DefMDIChildProc does for `child` in `client`.
static void mdi(HWND client, HWND child) {
    sent("WM_CHILDACTIVATE", child, WM_CHILDACTIVATE, 0);
    sent("WM_CHILDACTIVATE again", child, WM_CHILDACTIVATE, 0);
    sent("SC_NEXTWINDOW", child, WM_SYSCOMMAND, SC_NEXTWINDOW);
    sent("SC_PREVWINDOW", child, WM_SYSCOMMAND, SC_PREVWINDOW);
    LRESULT r = SendMessageA(child, WM_MENUCHAR, 'x', 0);
    OBSERVE("WM_MENUCHAR reaches the frame", r == MAKELRESULT(3, MNC_EXECUTE));
    // The place of a maximized child, less the one whose client area fills
    // the client's, and whether the message changed the structure at all.
    MINMAXINFO mm = {{0}};
    RECT c;
    GetClientRect(client, &c);
    AdjustWindowRectEx(&c, GetWindowLongA(child, GWL_STYLE), FALSE, GetWindowLongA(child, GWL_EXSTYLE));
    SendMessageA(child, WM_GETMINMAXINFO, 0, (LPARAM)&mm);
    OBSERVE("WM_GETMINMAXINFO", mm.ptMaxSize.x || mm.ptMaxSize.y, mm.ptMaxPosition.x - c.left, mm.ptMaxPosition.y - c.top,
            mm.ptMaxSize.x - (c.right - c.left), mm.ptMaxSize.y - (c.bottom - c.top));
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

    // Learn: DefMDIChildProc assumes a parent of the class MDICLIENT. First
    // one of the program's own class, then a real one, where there is one.
    children[0] = child;
    put("observe a client of another class\r\n");
    mdi(client, child);
    CLIENTCREATESTRUCT cc = {NULL, 100};
    HWND top = CreateWindowA("m11.frame", "", WS_OVERLAPPEDWINDOW, 0, 0, 400, 300, NULL, NULL, in, NULL);
    HWND real = CreateWindowA("MDICLIENT", "", WS_CHILD | WS_VISIBLE, 0, 0, 320, 200, top, NULL, in, &cc);
    OBSERVE("a client of the class MDICLIENT", real != NULL);
    if (real) {
        for (int i = 0; i < 2; i++) {
            MDICREATESTRUCTA mc = {"m11.child", i ? "two" : "one", in, 5, 5, 100, 80, 0, 0};
            children[i] = (HWND)SendMessageA(real, WM_MDICREATE, 0, (LPARAM)&mc);
        }
        OBSERVE("its children", children[0] != NULL, children[1] != NULL,
                which((WPARAM)SendMessageA(real, WM_MDIGETACTIVE, 0, 0)));
        client_was = (WNDPROC)SetWindowLongPtrA(real, GWLP_WNDPROC, (LONG_PTR)client_proc);
        mdi(real, children[0]);
        OBSERVE("the active one", which((WPARAM)SendMessageA(real, WM_MDIGETACTIVE, 0, 0)));
    }
    DestroyWindow(top);
    client_was = NULL;

    check("a window has no help context at first", GetWindowContextHelpId(child) == 0);
    check("SetWindowContextHelpId", SetWindowContextHelpId(child, 0x80000042) && GetWindowContextHelpId(child) == 0x80000042);
    check("0 takes it away", SetWindowContextHelpId(child, 0) && GetWindowContextHelpId(child) == 0);
    SetLastError(0);
    check("a bad window is refused",
          !SetWindowContextHelpId((HWND)(UINT_PTR)0x1234, 1) && GetLastError() == ERROR_INVALID_WINDOW_HANDLE);
    SetLastError(0);
    BOOL was = FlashWindow((HWND)(UINT_PTR)0x1234, TRUE);
    OBSERVE("FlashWindow of a bad window, its error", was, GetLastError());
    DestroyWindow(frame);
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

// What waits of 0, 0, 200 and 0 ms for `process` give, and whether the third
// took its 200 ms.
static void idle_again(HANDLE process) {
    int a = (int)WaitForInputIdle(process, 0);
    int b = (int)WaitForInputIdle(process, 0);
    DWORD t = GetTickCount();
    int c = (int)WaitForInputIdle(process, 200);
    BOOL slow = GetTickCount() - t >= 150;
    int d = (int)WaitForInputIdle(process, 0);
    OBSERVE("waits of 0, 0, 200 and 0 ms, the third was slow", a, b, c, d, slow);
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
    // Learn: "subsequent WaitForInputIdle calls return immediately".
    idle_again(pi.hProcess);
    SetEvent(done);
    finish(&pi);

    // The first wait comes when the child has been idle for some time.
    SetEvent(go);
    check("a second graphical child starts", start(gui, "child", &pi));
    Sleep(1500);
    idle_again(pi.hProcess);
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
