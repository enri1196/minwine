// level: kernel32-only
// link: user32 gdi32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1141): how a dialog's fonts and controls look to an installer that
// draws its pages with them.
//
//   font     buttons keep the font they are given beside their state; a
//            dialog deletes the font of its template and not one it was
//            given with WM_SETFONT
//   bitmap   an SS_BITMAP static takes its bitmap's size and shows it;
//            SS_REALSIZECONTROL stretches it, SS_CENTERIMAGE centres it
//   group    a group box made after the controls in it does not hide them
//   text     a static's text covers its background only behind the text
//            when the parent answers WM_CTLCOLORSTATIC with a null brush
//   menu     a menu bar's items are drawn in the menu font
//
// Self-checking, from Learn.

#include <windows.h>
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

#define RED RGB(255, 0, 0)
#define GREEN RGB(0, 255, 0)
#define BLUE RGB(0, 0, 255)

static WORD tpl[256];
static int tn;

static void word(DWORD v) {
    tpl[tn++] = (WORD)v;
}

static void dword(DWORD v) {
    word(LOWORD(v));
    word(HIWORD(v));
}

static void text(const WCHAR *s) {
    do
        word(*s);
    while (*s++);
}

static void item(DWORD style, int id, int atom, const WCHAR *title) {
    tn += tn & 1;
    dword(WS_CHILD | WS_VISIBLE | style);
    dword(0);
    word(5), word(5 + 20 * id), word(50), word(14), word(id);
    word(0xFFFF), word(atom);
    text(title);
    word(0);
}

static INT_PTR CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    return m == WM_INITDIALOG;
}

static HWND dialog(HWND owner) {
    tn = 0;
    dword(WS_POPUP | WS_VISIBLE | DS_SETFONT);
    dword(0);
    word(2), word(0), word(0), word(100), word(60), word(0), word(0);
    text(L"look");
    word(8);
    text(L"MS Shell Dlg");
    item(BS_PUSHBUTTON, 1, 0x80, L"one");
    item(BS_AUTOCHECKBOX, 2, 0x80, L"two");
    return CreateDialogIndirectParamW(GetModuleHandleW(NULL), (DLGTEMPLATE *)tpl, owner, proc, 0);
}

static BOOL is_font(HFONT f) {
    LOGFONTW lf;
    return GetObjectW(f, sizeof lf, &lf) == sizeof lf;
}

static void test_font(void) {
    HWND d = dialog(NULL);
    HFONT own = (HFONT)SendMessageW(d, WM_GETFONT, 0, 0);
    check("template font", d && own && is_font(own));
    BOOL same = TRUE;
    for (int id = 1; id <= 2; id++)
        same &= (HFONT)SendDlgItemMessageW(d, id, WM_GETFONT, 0, 0) == own;
    check("button fonts", same);
    SendDlgItemMessageW(d, 1, BM_SETSTATE, TRUE, 0);
    SendDlgItemMessageW(d, 2, BM_SETCHECK, BST_CHECKED, 0);
    check("button state beside the font",
          (HFONT)SendDlgItemMessageW(d, 1, WM_GETFONT, 0, 0) == own && (SendDlgItemMessageW(d, 1, BM_GETSTATE, 0, 0) & BST_PUSHED) &&
              (HFONT)SendDlgItemMessageW(d, 2, WM_GETFONT, 0, 0) == own &&
              SendDlgItemMessageW(d, 2, BM_GETCHECK, 0, 0) == BST_CHECKED);
    HFONT mine = CreateFontW(-20, 0, 0, 0, FW_BOLD, 0, 0, 0, 0, 0, 0, 0, 0, L"Arial");
    SendMessageW(d, WM_SETFONT, (WPARAM)mine, FALSE);
    SendDlgItemMessageW(d, 2, WM_SETFONT, (WPARAM)mine, FALSE);
    check("font set", (HFONT)SendMessageW(d, WM_GETFONT, 0, 0) == mine &&
                          SendDlgItemMessageW(d, 2, BM_GETCHECK, 0, 0) == BST_CHECKED);
    DestroyWindow(d);
    check("set font stays", is_font(mine));
    check("template font goes", !is_font(own));
    DeleteObject(mine);
}

static HBRUSH answer;
static int mode = OPAQUE;

static LRESULT CALLBACK wnd(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_CTLCOLORSTATIC && answer) {
        SetBkColor((HDC)w, GREEN);
        SetBkMode((HDC)w, mode);
        return (LRESULT)answer;
    }
    return DefWindowProcW(h, m, w, l);
}

static HWND top;

static HWND child(const WCHAR *class, const WCHAR *title, DWORD style, int x, int y, int cx, int cy) {
    return CreateWindowExW(0, class, title, WS_CHILD | WS_VISIBLE | style, x, y, cx, cy, top, NULL, NULL, NULL);
}

static COLORREF at(int x, int y) {
    RedrawWindow(top, NULL, NULL, RDW_ALLCHILDREN | RDW_UPDATENOW);
    HDC dc = GetDC(top);
    COLORREF c = GetPixel(dc, x, y);
    ReleaseDC(top, dc);
    return c;
}

/// A red bitmap whose right half is blue.
static HBITMAP picture(int cx, int cy) {
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    HBITMAP b = CreateCompatibleBitmap(screen, cx, cy);
    HGDIOBJ old = SelectObject(dc, b);
    HBRUSH red = CreateSolidBrush(RED), blue = CreateSolidBrush(BLUE);
    RECT r = {0, 0, cx / 2, cy}, q = {cx / 2, 0, cx, cy};
    FillRect(dc, &r, red);
    FillRect(dc, &q, blue);
    SelectObject(dc, old);
    DeleteObject(red);
    DeleteObject(blue);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);
    return b;
}

static BOOL sized(HWND h, int cx, int cy) {
    RECT r;
    GetClientRect(h, &r);
    return r.right == cx && r.bottom == cy;
}

static void test_bitmap(void) {
    HBITMAP b = picture(40, 20);
    HWND s = child(L"Static", L"", SS_BITMAP, 10, 10, 5, 5);
    check("bitmap none before", SendMessageW(s, STM_SETIMAGE, IMAGE_BITMAP, (LPARAM)b) == 0);
    check("bitmap size", sized(s, 40, 20));
    check("bitmap shows", at(15, 15) == RED && at(45, 15) == BLUE);
    HWND f = child(L"Static", L"", SS_BITMAP | SS_REALSIZECONTROL, 60, 10, 80, 10);
    SendMessageW(f, STM_SETIMAGE, IMAGE_BITMAP, (LPARAM)b);
    check("bitmap stretched", sized(f, 80, 10) && at(95, 15) == RED && at(105, 15) == BLUE);
    HWND c = child(L"Static", L"", SS_BITMAP | SS_CENTERIMAGE, 150, 10, 80, 40);
    SendMessageW(c, STM_SETIMAGE, IMAGE_BITMAP, (LPARAM)b);
    COLORREF face = GetSysColor(COLOR_BTNFACE);
    check("bitmap centred", sized(c, 80, 40) && at(165, 30) == face && at(175, 30) == RED && at(205, 30) == BLUE &&
                                at(215, 30) == face && at(190, 15) == face);
    DestroyWindow(s);
    DestroyWindow(f);
    DestroyWindow(c);
    DeleteObject(b);
}

static void test_group(void) {
    HBITMAP b = picture(40, 20);
    HWND s = child(L"Static", L"", SS_BITMAP, 20, 80, 40, 20);
    SendMessageW(s, STM_SETIMAGE, IMAGE_BITMAP, (LPARAM)b);
    HWND g = child(L"Button", L"", BS_GROUPBOX, 10, 60, 100, 60);
    InvalidateRect(top, NULL, TRUE);
    RedrawWindow(top, NULL, NULL, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW);
    check("group box shows its controls", at(25, 85) == RED && at(55, 85) == BLUE);
    check("group box paints itself", at(90, 110) == GetSysColor(COLOR_BTNFACE));
    DestroyWindow(g);
    DestroyWindow(s);
    DeleteObject(b);
}

static void test_text(void) {
    answer = GetStockObject(NULL_BRUSH);
    HWND s = child(L"Static", L"  ", SS_NOPREFIX, 10, 130, 200, 20);
    check("opaque text", at(11, 135) == GREEN && at(200, 135) == RED);
    mode = TRANSPARENT;
    InvalidateRect(top, NULL, TRUE);
    check("transparent text", at(11, 135) == RED);
    DestroyWindow(s);
    answer = NULL;
}

// The first and last columns of `rows` rows from `y` that are not `ground`.
static RECT ink(HDC dc, int width, int y, int rows, COLORREF ground) {
    RECT r = {width, y, 0, y + rows};
    for (int x = 0; x < width; x++)
        for (int i = 0; i < rows; i++)
            if (GetPixel(dc, x, y + i) != ground) {
                r.left = min(r.left, x);
                r.right = x + 1;
            }
    return r;
}

static void test_menu(void) {
    NONCLIENTMETRICSW n = {sizeof n};
    SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof n, &n, 0);
    HMENU m = CreateMenu();
    AppendMenuW(m, MF_STRING, 1, L"Language");
    HWND w = CreateWindowExW(0, L"look", L"menu", WS_POPUP | WS_VISIBLE, 0, 0, 260, 100, NULL, m, NULL, NULL);
    UpdateWindow(w);
    POINT client = {0, 0};
    ClientToScreen(w, &client);
    RECT whole;
    GetWindowRect(w, &whole);
    int bar = client.y - whole.top;
    check("menu bar", bar > 10);
    HDC dc = GetWindowDC(w);
    RECT drawn = ink(dc, 260, 1, bar - 2, GetPixel(dc, 200, 5));
    ReleaseDC(w, dc);

    HDC screen = GetDC(NULL), mem = CreateCompatibleDC(screen);
    HBITMAP b = CreateCompatibleBitmap(screen, 260, 40);
    HGDIOBJ old = SelectObject(mem, b);
    HFONT font = CreateFontIndirectW(&n.lfMenuFont);
    HGDIOBJ system = SelectObject(mem, font);
    PatBlt(mem, 0, 0, 260, 40, WHITENESS);
    TextOutW(mem, 10, 5, L"Language", 8);
    RECT want = ink(mem, 260, 0, 40, RGB(255, 255, 255));
    SelectObject(mem, system);
    PatBlt(mem, 0, 0, 260, 40, WHITENESS);
    TextOutW(mem, 10, 5, L"Language", 8);
    RECT bold = ink(mem, 260, 0, 40, RGB(255, 255, 255));
    int width = want.right - want.left;
    check("menu fonts differ", width > 20 && bold.right - bold.left != width);
    check("menu font", drawn.right - drawn.left == width);
    SelectObject(mem, old);
    DeleteObject(b);
    DeleteObject(font);
    DeleteDC(mem);
    ReleaseDC(NULL, screen);
    DestroyWindow(w);
}

// A list box's horizontal bar is there only for an extent wider than it
// (D1145), and always with LBS_DISABLENOSCROLL.
static void test_list_bar(void) {
    DWORD style = WS_CHILD | WS_VISIBLE | WS_HSCROLL | WS_VSCROLL;
    HWND l = CreateWindowExW(0, L"ListBox", 0, style, 0, 0, 100, 60, top, NULL, NULL, NULL);
    SendMessageW(l, LB_ADDSTRING, 0, (LPARAM)L"one");
    check("list bar hidden", !(GetWindowLongW(l, GWL_STYLE) & WS_HSCROLL));
    SendMessageW(l, LB_SETHORIZONTALEXTENT, 400, 0);
    check("list bar shown", (GetWindowLongW(l, GWL_STYLE) & WS_HSCROLL) != 0);
    SendMessageW(l, LB_SETHORIZONTALEXTENT, 50, 0);
    check("list bar hidden again", !(GetWindowLongW(l, GWL_STYLE) & WS_HSCROLL));
    DestroyWindow(l);
    l = CreateWindowExW(0, L"ListBox", 0, style | LBS_DISABLENOSCROLL, 0, 0, 100, 60, top, NULL, NULL, NULL);
    SendMessageW(l, LB_ADDSTRING, 0, (LPARAM)L"one");
    check("list bar kept", (GetWindowLongW(l, GWL_STYLE) & WS_HSCROLL) != 0);
    DestroyWindow(l);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    test_font();
    HBRUSH red = CreateSolidBrush(RED);
    WNDCLASSW c = {0, wnd, 0, 0, GetModuleHandleW(NULL), NULL, NULL, red, NULL, L"look"};
    RegisterClassW(&c);
    top = CreateWindowExW(0, L"look", L"look", WS_POPUP | WS_VISIBLE, 0, 0, 260, 180, NULL, NULL, NULL, NULL);
    test_bitmap();
    test_group();
    test_text();
    test_menu();
    test_list_bar();
    DestroyWindow(top);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
