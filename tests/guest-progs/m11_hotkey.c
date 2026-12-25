// level: kernel32-only
// link: user32 gdi32 comctl32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1223, D1231, D1233): the hot key control (msctls_hotkey32).
//
//   class     it is there as soon as comctl32 is loaded
//   messages  HKM_SETHOTKEY, HKM_GETHOTKEY and HKM_SETRULES
//   keys      keys with and without modifiers, the extended ones, the keys the
//             control leaves alone, the rules, a modifier alone, EN_CHANGE; the
//             modifiers are held in the thread's key state (SetKeyboardState)
//   focus     the focus by a click, the caret
//   paint     the text drawn, in the font set
//
// Self-checking, from Learn ("About Hot Key Controls") and Windows run
// 51756426351 (docs/m11-evidence/wow64-games); the "observe" lines are what
// neither settles, for the next run.

#include <windows.h>
#include <commctrl.h>
#include "nocrt32.h"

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

static void observe(const char *name, int v) {
    char line[96];
    wsprintfA(line, "observe %s 0x%x\r\n", name, v);
    put(line);
}

static HWND top, hot;
static int changes;
static HWND changer;

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_COMMAND && HIWORD(w) == EN_CHANGE && LOWORD(w) == 7) {
        changes++;
        changer = (HWND)l;
    }
    return DefWindowProcW(h, m, w, l);
}

static WORD key(void) {
    return (WORD)SendMessageW(hot, HKM_GETHOTKEY, 0, 0);
}

static void down(UINT vk, BOOL extended) {
    SendMessageW(hot, WM_KEYDOWN, vk, 1 | (extended ? 1 << 24 : 0));
}

static void up(UINT vk) {
    SendMessageW(hot, WM_KEYUP, vk, 0xC0000001);
}

/* The key's state for this thread, as GetKeyState gives it. */
static void hold(UINT vk, BOOL held) {
    BYTE keys[256];
    GetKeyboardState(keys);
    keys[vk] = held ? 0x80 : 0;
    SetKeyboardState(keys);
}

/* A modifier as the keyboard has it: its state, then its message. */
static void press(UINT vk) {
    hold(vk, TRUE);
    down(vk, FALSE);
}

static void release(UINT vk) {
    hold(vk, FALSE);
    up(vk);
}

/* The hot key is `want`; what it is, in any case. */
static void check_key(const char *name, WORD want) {
    WORD k = key();
    check(name, k == want);
    if (k != want)
        observe(name, k);
}

static void messages(void) {
    check("messages none", key() == 0);
    check("messages set", SendMessageW(hot, HKM_SETHOTKEY, MAKEWORD('A', HOTKEYF_CONTROL | HOTKEYF_ALT), 0) == 0);
    check("messages get", LOBYTE(key()) == 'A' && HIBYTE(key()) == (HOTKEYF_CONTROL | HOTKEYF_ALT));
    check("messages no EN_CHANGE", changes == 0);
    SendMessageW(hot, HKM_SETRULES, HKCOMB_NONE, MAKELPARAM(HOTKEYF_ALT, 0));
    SendMessageW(hot, HKM_SETHOTKEY, MAKEWORD('B', 0), 0);
    observe("a hot key set against the rules", key());
    SendMessageW(hot, HKM_SETRULES, 0, 0);
    SendMessageW(hot, HKM_SETHOTKEY, 0, 0);
    check("messages cleared", key() == 0);
}

static void keys(void) {
    LRESULT code = SendMessageW(hot, WM_GETDLGCODE, 0, 0);
    check("keys wanted", (code & DLGC_WANTARROWS) && (code & DLGC_WANTCHARS));
    down('A', FALSE);
    up('A');
    check("keys alone", key() == 'A' && changes == 1 && changer == hot);
    /* The messages of a modifier that is not held say nothing. */
    down(VK_CONTROL, FALSE);
    check_key("keys a modifier's message without its state", 0);
    down('K', FALSE);
    observe("the key after it", key());
    up('K');
    up(VK_CONTROL);
    press(VK_CONTROL);
    observe("a modifier alone", key());
    press(VK_SHIFT);
    observe("two of them", key());
    down('K', FALSE);
    check_key("keys with modifiers", MAKEWORD('K', HOTKEYF_CONTROL | HOTKEYF_SHIFT));
    up('K');
    release(VK_SHIFT);
    observe("one released", key());
    release(VK_CONTROL);
    check_key("keys released", MAKEWORD('K', HOTKEYF_CONTROL | HOTKEYF_SHIFT));
    hold(VK_MENU, TRUE);
    SendMessageW(hot, WM_SYSKEYDOWN, VK_MENU, 0x20000001);
    SendMessageW(hot, WM_SYSKEYDOWN, VK_F7, 0x20000001);
    SendMessageW(hot, WM_SYSKEYUP, VK_F7, 0xE0000001);
    release(VK_MENU);
    check_key("keys with ALT", MAKEWORD(VK_F7, HOTKEYF_ALT));
    down(VK_HOME, TRUE);
    check("keys extended", key() == MAKEWORD(VK_HOME, HOTKEYF_EXT));
    changes = 0;
    down(VK_HOME, TRUE);
    check("keys the same again", changes == 0);
    down(VK_BACK, FALSE);
    observe("after BACKSPACE", key());
    observe("notifications of it", changes);
    down('Q', FALSE);
    down(VK_DELETE, TRUE);
    observe("after DEL", key());
    down('Q', FALSE);
    down(VK_SPACE, FALSE);
    observe("after SPACE", key());

    /* None and SHIFT alone get ALT and CONTROL as well. */
    SendMessageW(hot, HKM_SETRULES, HKCOMB_NONE | HKCOMB_S, MAKELPARAM(HOTKEYF_ALT | HOTKEYF_CONTROL, 0));
    down('C', FALSE);
    check_key("keys none is invalid", MAKEWORD('C', HOTKEYF_ALT | HOTKEYF_CONTROL));
    press(VK_SHIFT);
    observe("SHIFT alone under the rules", key());
    down('D', FALSE);
    release(VK_SHIFT);
    check_key("keys SHIFT is invalid", MAKEWORD('D', HOTKEYF_ALT | HOTKEYF_CONTROL | HOTKEYF_SHIFT));
    press(VK_CONTROL);
    down('E', FALSE);
    release(VK_CONTROL);
    check_key("keys CONTROL is valid", MAKEWORD('E', HOTKEYF_CONTROL));
    SendMessageW(hot, HKM_SETRULES, 0, 0);
    SendMessageW(hot, HKM_SETHOTKEY, 0, 0);
    press(VK_CONTROL);
    release(VK_CONTROL);
    observe("a modifier that came and went", key());
}

/* Whatever is posted, for `ms`. */
static void pump(DWORD ms) {
    DWORD t = GetTickCount();
    MSG m;
    while (GetTickCount() - t < ms) {
        while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
            DispatchMessageW(&m);
        Sleep(5);
    }
}

static void caret(const char *name, POINT *p) {
    p->x = p->y = -1;
    UpdateWindow(hot);
    pump(50);
    observe(name, GetCaretPos(p));
    observe("  x", p->x);
    observe("  y", p->y);
}

static void focus(void) {
    POINT first, longer;
    ShowWindow(top, SW_SHOWNOACTIVATE);
    SetFocus(top);
    SendMessageW(hot, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(3, 3));
    SendMessageW(hot, WM_LBUTTONUP, 0, MAKELPARAM(3, 3));
    check("focus by a click", GetFocus() == hot);
    caret("the caret without a hot key", &first);
    SendMessageW(hot, HKM_SETHOTKEY, MAKEWORD('A', HOTKEYF_CONTROL | HOTKEYF_SHIFT), 0);
    caret("the caret after HKM_SETHOTKEY", &longer);
    down('B', FALSE);
    caret("the caret after a key", &longer);
    press(VK_CONTROL);
    down('B', FALSE);
    release(VK_CONTROL);
    caret("the caret after one with CTRL", &longer);
    SetFocus(top);
}

/* What differs from the ground in the control's own DC: how many pixels, the
 * last column with one and the lowest row. */
static int dark(int *right, int *low) {
    HDC dc;
    int x, y, n = 0;
    COLORREF back;
    RedrawWindow(hot, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW);
    dc = GetDC(hot);
    back = GetPixel(dc, 280, 2);
    *right = *low = 0;
    for (y = 0; y < 30; y++)
        for (x = 0; x < 290; x++)
            if (GetPixel(dc, x, y) != back) {
                n++;
                if (x > *right)
                    *right = x;
                *low = y;
            }
    ReleaseDC(hot, dc);
    return n;
}

/* The same of WM_PRINTCLIENT, or of WM_PAINT with a DC in wParam: Learn's
 * table of the control's messages has neither. */
static int printed(UINT message) {
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    HBITMAP bm = CreateCompatibleBitmap(screen, 300, 40);
    HGDIOBJ old = SelectObject(dc, bm);
    RECT all = {0, 0, 300, 40};
    int x, y, n = 0;
    COLORREF back;
    FillRect(dc, &all, GetStockObject(WHITE_BRUSH));
    SendMessageW(hot, message, (WPARAM)dc, message == WM_PRINTCLIENT ? PRF_CLIENT : 0);
    back = GetPixel(dc, 280, 2);
    for (y = 0; y < 30; y++)
        for (x = 0; x < 290; x++)
            n += GetPixel(dc, x, y) != back;
    SelectObject(dc, old);
    DeleteObject(bm);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);
    return n;
}

static void paint(void) {
    HFONT big = CreateFontW(28, 0, 0, 0, FW_BOLD, 0, 0, 0, 0, 0, 0, 0, 0, L"Arial");
    int none, some, r0, r1, r2, low;
    SendMessageW(hot, HKM_SETHOTKEY, 0, 0);
    none = dark(&r0, &low);
    SendMessageW(hot, HKM_SETHOTKEY, MAKEWORD('A', HOTKEYF_CONTROL | HOTKEYF_SHIFT | HOTKEYF_ALT), 0);
    some = dark(&r1, &low);
    observe("pixels without a hot key", none);
    observe("  as far as", r0);
    observe("pixels with one", some);
    observe("  as far as", r1);
    observe("pixels by WM_PRINTCLIENT", printed(WM_PRINTCLIENT));
    observe("pixels by WM_PAINT with a DC", printed(WM_PAINT));
    ValidateRect(hot, NULL);
    check("paint a text without a hot key", none > 10);
    check("paint the modifiers", some > none && r1 > r0);
    SendMessageW(hot, WM_SETFONT, (WPARAM)big, TRUE);
    check("paint the font", (HFONT)SendMessageW(hot, WM_GETFONT, 0, 0) == big);
    dark(&r2, &low);
    observe("as far as in it", r2);
    check("paint in it", r2 > r1);
    SendMessageW(hot, WM_SETFONT, 0, 0);
    DeleteObject(big);
}

void entry(void) {
    INITCOMMONCONTROLSEX icc = {sizeof icc, ICC_HOTKEY_CLASS};
    WNDCLASSW wc = {0}, there;
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"m11_hotkey";
    RegisterClassW(&wc);
    top = CreateWindowExW(0, wc.lpszClassName, NULL, WS_POPUP, 0, 0, 400, 100, NULL, NULL, wc.hInstance, NULL);
    check("class there at once", GetClassInfoW(NULL, HOTKEY_CLASSW, &there) &&
                                     CreateWindowExW(0, HOTKEY_CLASSW, NULL, WS_CHILD, 0, 0, 9, 9, top, NULL, NULL, NULL));
    check("class of its family", InitCommonControlsEx(&icc));
    hot = CreateWindowExW(0, HOTKEY_CLASSW, NULL, WS_CHILD | WS_VISIBLE, 5, 5, 300, 34, top, (HMENU)7, NULL, NULL);
    check("class a window", hot != NULL);
    observe("extended style", (int)GetWindowLongPtrW(hot, GWL_EXSTYLE));
    messages();
    keys();
    focus();
    paint();
    DestroyWindow(top);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
