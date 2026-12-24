// level: kernel32-only
// link: user32 gdi32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1144): RichEdit, as installers and small programs use it.
//
//   load      riched20.dll's and msftedit.dll's classes
//   rtf       EM_STREAMIN of an RTF document, and what is no RTF
//   text      EM_STREAMIN of ANSI and UTF-16 text, WM_SETTEXT, the limit
//   position  a paragraph's end counts once: EM_EXSETSEL, EM_EXGETSEL,
//             EM_LINEINDEX, EM_EXLINEFROMCHAR, EM_GETTEXTRANGE, EM_GETLINE
//   get       EM_GETSELTEXT, EM_GETTEXTEX, EM_GETTEXTLENGTHEX, EM_STREAMOUT
//   find      EM_FINDTEXTEX both ways
//   events    the event mask: EN_CHANGE, EN_SELCHANGE, EN_MSGFILTER
//   colour    EM_SETBKGNDCOLOR and the pixels; the parent is not asked
//   scroll    the scroll bar comes and goes with the text
//   format    EM_SETCHARFORMAT and EM_GETCHARFORMAT
//   ansi      RichEdit20A's own strings
//   unload    FreeLibrary unregisters the classes
//
// Self-checking, from Learn.

#include <windows.h>
#include <richedit.h>
#include "nocrt32.h"

static HANDLE out;
static int fails;
static HWND parent;
static int changes, selections, asked, filters;
static SELCHANGE last;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static LRESULT CALLBACK parent_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_COMMAND && HIWORD(w) == EN_CHANGE) changes++;
    if (m >= WM_CTLCOLORMSGBOX && m <= WM_CTLCOLORSTATIC) asked++;
    if (m == WM_NOTIFY) {
        NMHDR *n = (NMHDR *)l;
        if (n->code == EN_SELCHANGE && n->idFrom == 7 && w == 7) {
            selections++;
            last = *(SELCHANGE *)l;
        }
        if (n->code == EN_MSGFILTER) {
            MSGFILTER *f = (MSGFILTER *)l;
            filters++;
            // Take the letter q.
            return f->msg == WM_CHAR && f->wParam == 'q';
        }
    }
    return DefWindowProcW(h, m, w, l);
}

typedef struct {
    const BYTE *p;
    LONG left;
    LONG step;
} Source;

static DWORD CALLBACK feed(DWORD_PTR cookie, BYTE *buf, LONG size, LONG *got) {
    Source *s = (Source *)cookie;
    LONG n = s->left < s->step ? s->left : s->step;
    if (n > size) n = size;
    memcpy(buf, s->p, n);
    s->p += n;
    s->left -= n;
    *got = n;
    return 0;
}

static char taken[1024];
static LONG taken_len;

static DWORD CALLBACK take(DWORD_PTR cookie, BYTE *buf, LONG size, LONG *got) {
    (void)cookie;
    if (taken_len + size >= (LONG)sizeof taken) return 5;
    memcpy(taken + taken_len, buf, size);
    taken_len += size;
    taken[taken_len] = 0;
    *got = size;
    return 0;
}

static LRESULT stream(HWND h, WPARAM format, const void *p, LONG n, DWORD *error) {
    // Uneven pieces: a control word or a character may be cut in two.
    Source s = {p, n, 7};
    EDITSTREAM es = {(DWORD_PTR)&s, 99, feed};
    LRESULT r = SendMessageW(h, EM_STREAMIN, format, (LPARAM)&es);
    *error = es.dwError;
    return r;
}

static BOOL holds(HWND h, const WCHAR *want) {
    WCHAR got[512];
    GetWindowTextW(h, got, 512);
    return lstrcmpW(got, want) == 0;
}

static BOOL selected(HWND h, LONG min, LONG max) {
    CHARRANGE r;
    SendMessageW(h, EM_EXGETSEL, 0, (LPARAM)&r);
    return r.cpMin == min && r.cpMax == max;
}

static void select_range(HWND h, LONG min, LONG max) {
    CHARRANGE r = {min, max};
    SendMessageW(h, EM_EXSETSEL, 0, (LPARAM)&r);
}

static HWND make(const WCHAR *class, DWORD style) {
    return CreateWindowExW(0, class, L"", WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL | style, 0,
                           0, 300, 200, parent, (HMENU)7, GetModuleHandleW(NULL), NULL);
}

static void test_rtf(HWND h) {
    static const char doc[] =
        "{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fnil Arial;}{\\f1\\fnil\\fcharset2 Symbol;}}\r\n"
        "{\\colortbl;\\red255\\green0\\blue0;}{\\*\\generator Test;}\\viewkind4\\uc1\\pard\\b\\fs24 Licence\\b0\\par\r\n"
        "caf\\'e9 \\u8364?5\\par\r\n\\pard{\\pntext\\f1\\'B7\\tab}item \\{one\\}\\line next\\par\r\n}";
    DWORD error;
    LRESULT n = stream(h, SF_RTF, doc, sizeof doc - 1, &error);
    check("rtf text", n > 0 && error == 0 && holds(h, L"Licence\r\ncaf\u00e9 \u20ac5\r\n\u2022\titem {one}\r\nnext\r\n"));
    stream(h, SF_RTF, "no document", 11, &error);
    check("rtf refuses what is none", error != 0);
    SendMessageW(h, WM_SETTEXT, 0, (LPARAM)L"{\\rtf1 set\\par text}");
    check("rtf in WM_SETTEXT", holds(h, L"set\r\ntext"));
}

static void test_text(HWND h) {
    DWORD error;
    stream(h, SF_TEXT, "one\ntwo\r\nthree\rfour", 19, &error);
    check("text line ends", error == 0 && holds(h, L"one\r\ntwo\r\nthree\r\nfour"));
    stream(h, SF_TEXT | SF_UNICODE, L"\u4e2d\u6587 a", 8, &error);
    check("text unicode", error == 0 && holds(h, L"\u4e2d\u6587 a"));
    select_range(h, 1, 2);
    stream(h, SF_TEXT | SFF_SELECTION, "xy", 2, &error);
    check("text into the selection", holds(h, L"\u4e2dxy a"));
    check("limit default", SendMessageW(h, EM_GETLIMITTEXT, 0, 0) == 32767);
    SendMessageW(h, EM_EXLIMITTEXT, 0, 4);
    stream(h, SF_TEXT, "123456", 6, &error);
    check("limit holds for text", holds(h, L"1234"));
    SendMessageW(h, EM_EXLIMITTEXT, 0, 0x7fffffff);
    check("limit set", SendMessageW(h, EM_GETLIMITTEXT, 0, 0) == 0x7fffffff);
}

static void test_position(HWND h) {
    SetWindowTextW(h, L"ab\r\ncde\r\n\r\nf");
    // Positions: a0 b1 end2 c3 d4 e5 end6 end7 f8.
    select_range(h, 3, 6);
    check("position selection", selected(h, 3, 6));
    check("position EM_GETSEL", SendMessageW(h, EM_GETSEL, 0, 0) == MAKELONG(3, 6));
    select_range(h, 0, -1);
    check("position all", selected(h, 0, 9) || selected(h, 0, 10));
    check("position line start", SendMessageW(h, EM_LINEINDEX, 1, 0) == 3 && SendMessageW(h, EM_LINEINDEX, 3, 0) == 8);
    check("position line of", SendMessageW(h, EM_EXLINEFROMCHAR, 0, 5) == 1 &&
                                  SendMessageW(h, EM_EXLINEFROMCHAR, 0, 8) == 3 &&
                                  SendMessageW(h, EM_LINELENGTH, 4, 0) == 3);
    WCHAR text[32];
    TEXTRANGEW r = {{1, 6}, text};
    check("position range", SendMessageW(h, EM_GETTEXTRANGE, 0, (LPARAM)&r) == 5 && lstrcmpW(text, L"b\rcde") == 0);
    text[0] = 32;
    LRESULT n = SendMessageW(h, EM_GETLINE, 1, (LPARAM)text);
    text[n] = 0;
    check("position line text", n == 4 && lstrcmpW(text, L"cde\r") == 0);
    POINTL p = {-1, -1}, q;
    SendMessageW(h, EM_POSFROMCHAR, (WPARAM)&p, 3);
    SendMessageW(h, EM_POSFROMCHAR, (WPARAM)&q, 0);
    check("position point", p.x == q.x && p.y > q.y);
    p.x++;
    p.y++;
    check("position at point", SendMessageW(h, EM_CHARFROMPOS, 0, (LPARAM)&p) == 3);
}

static void test_get(HWND h) {
    SetWindowTextW(h, L"a\u00e9\r\n{b}");
    select_range(h, 1, 4);
    WCHAR text[32];
    check("get selection", SendMessageW(h, EM_GETSELTEXT, 0, (LPARAM)text) == 3 && lstrcmpW(text, L"\u00e9\r{") == 0);
    GETTEXTEX g = {sizeof text, GT_USECRLF, 1200, NULL, NULL};
    check("get text", SendMessageW(h, EM_GETTEXTEX, (WPARAM)&g, (LPARAM)text) == 7 &&
                          lstrcmpW(text, L"a\u00e9\r\n{b}") == 0);
    char bytes[32];
    GETTEXTEX u = {5, GT_DEFAULT, CP_UTF8, NULL, NULL};
    check("get text cut whole", SendMessageW(h, EM_GETTEXTEX, (WPARAM)&u, (LPARAM)bytes) == 4 &&
                                    lstrcmpA(bytes, "a\xc3\xa9\r") == 0);
    GETTEXTLENGTHEX l = {GTL_DEFAULT, 1200}, b = {GTL_NUMBYTES | GTL_USECRLF, CP_UTF8};
    check("get length", SendMessageW(h, EM_GETTEXTLENGTHEX, (WPARAM)&l, 0) == 6 &&
                            SendMessageW(h, EM_GETTEXTLENGTHEX, (WPARAM)&b, 0) == 8);
    EDITSTREAM es = {0, 99, take};
    taken_len = 0;
    SendMessageW(h, EM_STREAMOUT, SF_TEXT | (CP_UTF8 << 16) | SF_USECODEPAGE, (LPARAM)&es);
    check("get stream", es.dwError == 0 && lstrcmpA(taken, "a\xc3\xa9\r\n{b}") == 0);
    taken_len = 0;
    SendMessageW(h, EM_STREAMOUT, SF_RTF, (LPARAM)&es);
    DWORD error;
    SetWindowTextW(h, L"");
    stream(h, SF_RTF, taken, lstrlenA(taken), &error);
    check("get rtf reads back", holds(h, L"a\u00e9\r\n{b}"));
}

static void test_find(HWND h) {
    SetWindowTextW(h, L"one\r\nOne done");
    FINDTEXTEXW f = {{1, -1}, L"one", {0, 0}};
    check("find down", SendMessageW(h, EM_FINDTEXTEXW, FR_DOWN, (LPARAM)&f) == 4 && f.chrgText.cpMin == 4 &&
                           f.chrgText.cpMax == 7);
    check("find case", SendMessageW(h, EM_FINDTEXTEXW, FR_DOWN | FR_MATCHCASE, (LPARAM)&f) == 9);
    f.chrg.cpMin = 8;
    f.chrg.cpMax = 0;
    check("find up", SendMessageW(h, EM_FINDTEXTEXW, 0, (LPARAM)&f) == 4);
    f.lpstrText = L"none";
    check("find nothing", SendMessageW(h, EM_FINDTEXTEXW, FR_DOWN, (LPARAM)&f) == -1 && f.chrgText.cpMin == -1);
}

static void test_events(HWND h) {
    SetWindowTextW(h, L"abc");
    changes = selections = filters = 0;
    SendMessageW(h, EM_REPLACESEL, 0, (LPARAM)L"x");
    check("events none by default", changes == 0 && selections == 0);
    check("events mask", SendMessageW(h, EM_SETEVENTMASK, 0, ENM_CHANGE | ENM_SELCHANGE | ENM_KEYEVENTS) == 0 &&
                             SendMessageW(h, EM_GETEVENTMASK, 0, 0) == (ENM_CHANGE | ENM_SELCHANGE | ENM_KEYEVENTS));
    SendMessageW(h, WM_CHAR, 'y', 1);
    check("events change", changes == 1 && filters == 1 && holds(h, L"xyabc"));
    select_range(h, 1, 3);
    check("events selection", selections >= 1 && last.chrg.cpMin == 1 && last.chrg.cpMax == 3 &&
                                  last.seltyp == (SEL_TEXT | SEL_MULTICHAR));
    SendMessageW(h, WM_CHAR, 'q', 1);
    check("events filter takes a key", filters == 2 && holds(h, L"xyabc"));
    SendMessageW(h, EM_SETEVENTMASK, 0, 0);
}

static void test_colour(HWND h) {
    SetWindowTextW(h, L"");
    ShowWindow(parent, SW_SHOW);
    asked = 0;
    COLORREF old = SendMessageW(h, EM_SETBKGNDCOLOR, 0, RGB(10, 200, 30));
    check("colour old", old == GetSysColor(COLOR_WINDOW));
    RedrawWindow(h, NULL, NULL, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW);
    HDC dc = GetDC(h);
    COLORREF seen = GetPixel(dc, 150, 100);
    ReleaseDC(h, dc);
    check("colour drawn", seen == RGB(10, 200, 30));
    check("colour is the control's own", asked == 0);
    check("colour system", SendMessageW(h, EM_SETBKGNDCOLOR, 1, 0) == RGB(10, 200, 30));
}

static BOOL bar(HWND h) {
    return (GetWindowLongW(h, GWL_STYLE) & WS_VSCROLL) != 0;
}

static void test_scroll(HWND h) {
    static WCHAR many[200];
    for (int i = 0; i < 99; i++) lstrcpyW(many + 2 * i, L"x\n");
    SetWindowTextW(h, L"short");
    check("scroll nothing", !bar(h));
    SetWindowTextW(h, many);
    SCROLLINFO s = {.cbSize = sizeof s, .fMask = SIF_ALL};
    check("scroll long text", bar(h) && GetScrollInfo(h, SB_VERT, &s) && s.nMax >= 98 && s.nPage > 1);
    SendMessageW(h, WM_VSCROLL, SB_BOTTOM, 0);
    LRESULT first = SendMessageW(h, EM_GETFIRSTVISIBLELINE, 0, 0);
    POINT p = {0, 0};
    SendMessageW(h, EM_GETSCROLLPOS, 0, (LPARAM)&p);
    check("scroll position", first > 0 && p.y > first);
    p.y = 0;
    SendMessageW(h, EM_SETSCROLLPOS, 0, (LPARAM)&p);
    check("scroll back", SendMessageW(h, EM_GETFIRSTVISIBLELINE, 0, 0) == 0);
    SetWindowTextW(h, L"");
    check("scroll gone", !bar(h));
}

static void test_format(HWND h) {
    CHARFORMAT2W f = {0};
    f.cbSize = sizeof f;
    f.dwMask = CFM_BOLD | CFM_SIZE | CFM_COLOR | CFM_FACE;
    f.dwEffects = CFE_BOLD;
    f.yHeight = 240;
    f.crTextColor = RGB(1, 2, 3);
    lstrcpyW(f.szFaceName, L"Courier New");
    check("format set", SendMessageW(h, EM_SETCHARFORMAT, SCF_ALL, (LPARAM)&f) != 0);
    CHARFORMATA g = {0};
    g.cbSize = sizeof g;
    DWORD mask = SendMessageW(h, EM_GETCHARFORMAT, SCF_DEFAULT, (LPARAM)&g);
    check("format get", mask == g.dwMask && (g.dwEffects & CFE_BOLD) && !(g.dwEffects & CFE_ITALIC) && g.yHeight == 240 &&
                            g.crTextColor == RGB(1, 2, 3) && lstrcmpiA(g.szFaceName, "Courier New") == 0);
    g.cbSize = 5;
    check("format bad size", SendMessageW(h, EM_SETCHARFORMAT, SCF_ALL, (LPARAM)&g) == 0);
}

static void test_ansi(void) {
    HWND h = make(L"RichEdit20A", 0);
    SendMessageA(h, WM_SETTEXT, 0, (LPARAM) "line\r\ntwo");
    select_range(h, 3, 6);
    char text[16] = "";
    LRESULT n = SendMessageA(h, EM_GETSELTEXT, 0, (LPARAM)text);
    check("ansi selection", n == 3 && lstrcmpA(text, "e\rt") == 0);
    SendMessageA(h, EM_REPLACESEL, 0, (LPARAM) "-");
    check("ansi replace", holds(h, L"lin-wo"));
    DestroyWindow(h);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    HMODULE self = GetModuleHandleW(NULL);
    WNDCLASSEXW wc = {.cbSize = sizeof wc, .lpfnWndProc = parent_proc, .hInstance = self, .lpszClassName = L"parent"};
    RegisterClassExW(&wc);
    parent = CreateWindowExW(0, L"parent", L"RichEdit", WS_OVERLAPPEDWINDOW, 0, 0, 360, 280, NULL, NULL, self, NULL);
    check("load no class before", make(L"RichEdit20W", 0) == NULL && GetLastError() == ERROR_CANNOT_FIND_WND_CLASS);
    HMODULE re = LoadLibraryW(L"RichEd20.dll");
    HMODULE ms = LoadLibraryW(L"MSFTEDIT.DLL");
    HWND h = make(L"RichEdit20W", 0), h5 = make(L"RICHEDIT50W", ES_READONLY);
    check("load classes", re && ms && h && h5);
    SetWindowTextW(h5, L"read\r\nonly");
    select_range(h5, 5, 6);
    check("load msftedit", selected(h5, 5, 6) && (SendMessageW(h5, EM_GETOPTIONS, 0, 0) & ECO_READONLY));
    DestroyWindow(h5);
    test_rtf(h);
    test_text(h);
    test_position(h);
    test_get(h);
    test_find(h);
    test_events(h);
    test_colour(h);
    test_scroll(h);
    test_format(h);
    test_ansi();
    DestroyWindow(h);
    FreeLibrary(ms);
    FreeLibrary(re);
    WNDCLASSEXW info = {.cbSize = sizeof info};
    check("unload", !GetClassInfoExW(NULL, L"RichEdit20W", &info) && !GetClassInfoExW(NULL, L"RICHEDIT50W", &info));
    ExitProcess(fails);
}
