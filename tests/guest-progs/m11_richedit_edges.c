// level: crt
// link: user32 gdi32
//
// M11 (D1355): RichEdit at its edges.
//
//   memory    a 32-bit program's memory is above 2 GB
//   line      EM_GETLINE fills the buffer it is given and no more;
//             a buffer at the end of the memory is not run over
//   index     EM_LINEINDEX of a line that is not there is -1
//   point     EM_POSFROMCHAR with a position behind the text, and with a point
//   high      strings, ranges, streams and formats at high addresses
//   face      a face name that fills its field without a NUL
//   gone      the parent destroys the control in EN_MSGFILTER, in a stream's
//             callback and in EN_CHANGE
//   threads   four threads, each with controls of its own
//
// With an argument, only that group. Self-checking, from Learn.
//
// Native run r2 (52106714478, D1419) answered some checks otherwise, without
// showing how: they are "minwine's own". It ended in the group gone, whose
// first control is destroyed while it works on a key (0xC0000005): no control
// of Windows outlives that, so the group is asked of minwine alone, and the
// threads were not reached. The checks of the face read the format of the
// selection now; the run had them read the default format, which SCF_ALL does
// not change there.

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <commdlg.h>
#include <richedit.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static int fails;
static HWND parent;
static UINT destroy_at;
static HWND victim;
static int destroyed;

static void check(const char *name, BOOL ok) {
    printf("check %s %s\n", name, ok ? "ok" : "FAILED");
    fails += !ok;
}

static void minwine_own(const char *name, BOOL ok) {
    char line[80];
    snprintf(line, sizeof line, "%s (minwine's own)", name);
    check(line, ok);
}

static LRESULT CALLBACK parent_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    UINT code = m == WM_NOTIFY ? ((NMHDR *)l)->code : m == WM_COMMAND ? HIWORD(w) : 0;
    if (code && code == destroy_at && victim) {
        HWND v = victim;
        victim = NULL;
        destroyed += DestroyWindow(v);
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

// A page of the program's, above 2 GB in a 32-bit one, whose end is not
// followed by memory.
static BYTE *page(void) {
#ifdef _WIN64
    BYTE *p = VirtualAlloc(NULL, 0x2000, MEM_RESERVE, PAGE_READWRITE);
#else
    BYTE *p = NULL;
    for (ULONG_PTR at = 0x90000000; !p && at < 0xB0000000; at += 0x10000) {
        p = VirtualAlloc((void *)at, 0x2000, MEM_RESERVE, PAGE_READWRITE);
    }
#endif
    return p ? VirtualAlloc(p, 0x1000, MEM_COMMIT, PAGE_READWRITE) : NULL;
}

static HWND make(const WCHAR *class, HWND over) {
    return CreateWindowExW(0, class, L"", WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL, 0, 0, 300, 200, over, (HMENU)7,
                           GetModuleHandleW(NULL), NULL);
}

static BOOL holds(HWND h, const WCHAR *want) {
    WCHAR got[256];
    GetWindowTextW(h, got, 256);
    return wcscmp(got, want) == 0;
}

static LRESULT line(HWND h, int n, WCHAR *text, WORD room) {
    for (int i = 0; i < 16; i++) text[i] = L'#';
    text[0] = room;
    return SendMessageW(h, EM_GETLINE, n, (LPARAM)text);
}

static void test_line(HWND h, BYTE *at) {
    WCHAR *text = (WCHAR *)at;
    SetWindowTextW(h, L"ab\r\ncde\r\n\tlong enough\r\n\r\nf");
    check("line exact", line(h, 1, text, 3) == 3 && wmemcmp(text, L"cde#", 4) == 0);
    check("line short", line(h, 1, text, 2) == 2 && wmemcmp(text, L"cd#", 3) == 0);
    check("line with its end", line(h, 1, text, 4) == 4 && wmemcmp(text, L"cde\r#", 5) == 0);
    check("line after a tab", line(h, 2, text, 15) == 13 && wmemcmp(text, L"\tlong enough\r#", 14) == 0);
    check("line empty", line(h, 3, text, 1) == 1 && wmemcmp(text, L"\r#", 2) == 0);
    minwine_own("line last", line(h, 4, text, 9) == 1 && wmemcmp(text, L"f#", 2) == 0);
    check("line none", line(h, 9, text, 9) == 0 && text[1] == L'#');
    // At the end of the memory: one unit more would fault.
    WCHAR *last = (WCHAR *)(at + 0x1000) - 3;
    last[0] = 3;
    check("line at the page's end", SendMessageW(h, EM_GETLINE, 1, (LPARAM)last) == 3 && wmemcmp(last, L"cde", 3) == 0);
}

static void test_index(HWND h, BYTE *at) {
    (void)at;
    SetWindowTextW(h, L"ab\r\ncde\r\nf");
    check("index", SendMessageW(h, EM_LINEINDEX, 2, 0) == 7);
    check("index none", SendMessageW(h, EM_LINEINDEX, 99, 0) == -1);
}

static void test_point(HWND h, BYTE *at) {
    POINTL *p = (POINTL *)at;
    SetWindowTextW(h, L"ab\r\ncde");
    LRESULT end = SendMessageW(h, EM_POSFROMCHAR, 5, 0);
    check("point of a position", end != -1 && (short)LOWORD(end) > 0 && (short)HIWORD(end) > 0);
    minwine_own("point behind the text", SendMessageW(h, EM_POSFROMCHAR, 100, 0) == end);
    p->x = p->y = -7;
    SendMessageW(h, EM_POSFROMCHAR, (WPARAM)p, 5);
    check("point filled", p->x == (short)LOWORD(end) && p->y == (short)HIWORD(end));
    p->x = (short)LOWORD(end) + 1;
    p->y = (short)HIWORD(end) + 1;
    check("point back", SendMessageW(h, EM_CHARFROMPOS, 0, (LPARAM)p) == 5);
    SetWindowTextW(h, L"");
    p->x = p->y = -7;
    SendMessageW(h, EM_POSFROMCHAR, (WPARAM)p, 0);
    check("point without text", p->x != -7 && p->y != -7);
}

typedef struct {
    const BYTE *p;
    LONG left;
    HWND destroy;
} Source;

static DWORD CALLBACK feed(DWORD_PTR cookie, BYTE *buf, LONG size, LONG *got) {
    Source *s = (Source *)cookie;
    LONG n = s->left < 7 ? s->left : 7;
    memcpy(buf, s->p, n);
    s->p += n;
    s->left -= n;
    *got = n;
    if (s->destroy && !s->left) {
        destroyed += DestroyWindow(s->destroy);
        s->destroy = NULL;
    }
    return size < n;
}

static DWORD CALLBACK take(DWORD_PTR cookie, BYTE *buf, LONG size, LONG *got) {
    BYTE *to = (BYTE *)cookie;
    memcpy(to + 1 + to[0], buf, size);
    to[0] += (BYTE)size;
    *got = size;
    return 0;
}

static LRESULT put_stream(HWND h, EDITSTREAM *es, Source *s, const char *text, WPARAM format, HWND destroy) {
    *s = (Source){(const BYTE *)text, (LONG)strlen(text), destroy};
    es->dwCookie = (DWORD_PTR)s;
    es->dwError = 99;
    es->pfnCallback = feed;
    return SendMessageW(h, EM_STREAMIN, format, (LPARAM)es);
}

static void test_high(HWND h, BYTE *at) {
    WCHAR *s = (WCHAR *)at, *t = (WCHAR *)(at + 0x200);
    wcscpy(s, L"one\rtwo\u20ac");
    SendMessageW(h, WM_SETTEXT, 0, (LPARAM)s);
    check("high set text", holds(h, L"one\r\ntwo\u20ac"));
    CHARRANGE *r = (CHARRANGE *)(at + 0x400);
    *r = (CHARRANGE){2, 5};
    check("high set selection", SendMessageW(h, EM_EXSETSEL, 0, (LPARAM)r) == 5);
    *r = (CHARRANGE){0, 0};
    SendMessageW(h, EM_EXGETSEL, 0, (LPARAM)r);
    check("high selection", r->cpMin == 2 && r->cpMax == 5);
    DWORD *n = (DWORD *)(at + 0x420);
    SendMessageW(h, EM_GETSEL, (WPARAM)n, (LPARAM)(n + 1));
    check("high EM_GETSEL", n[0] == 2 && n[1] == 5);
    check("high selected text", SendMessageW(h, EM_GETSELTEXT, 0, (LPARAM)t) == 3 && wcscmp(t, L"e\rt") == 0);
    TEXTRANGEW *tr = (TEXTRANGEW *)(at + 0x440);
    *tr = (TEXTRANGEW){{4, -1}, t};
    minwine_own("high text range", SendMessageW(h, EM_GETTEXTRANGE, 0, (LPARAM)tr) == 4 && wcscmp(t, L"two\u20ac") == 0);
    FINDTEXTEXW *f = (FINDTEXTEXW *)(at + 0x460);
    wcscpy(t, L"TWO");
    *f = (FINDTEXTEXW){{0, -1}, t, {0, 0}};
    check("high find", SendMessageW(h, EM_FINDTEXTEXW, FR_DOWN, (LPARAM)f) == 4 && f->chrgText.cpMin == 4 &&
                           f->chrgText.cpMax == 7);
    wcscpy(t, L"none");
    check("high find nothing", SendMessageW(h, EM_FINDTEXTW, FR_DOWN, (LPARAM)f) == -1);
    GETTEXTEX *g = (GETTEXTEX *)(at + 0x4A0);
    char *b = (char *)(at + 0x500);
    *g = (GETTEXTEX){9, GT_DEFAULT, CP_UTF8, NULL, NULL};
    minwine_own("high get text", SendMessageW(h, EM_GETTEXTEX, (WPARAM)g, (LPARAM)b) == 7 && strcmp(b, "one\rtwo") == 0);
    SETTEXTEX *x = (SETTEXTEX *)(at + 0x4E0);
    *x = (SETTEXTEX){ST_DEFAULT, CP_UTF8};
    strcpy(b, "caf\xC3\xA9");
    check("high set text ex", SendMessageW(h, EM_SETTEXTEX, (WPARAM)x, (LPARAM)b) == 1 && holds(h, L"caf\u00e9"));
    GETTEXTLENGTHEX *l = (GETTEXTLENGTHEX *)(at + 0x4F0);
    *l = (GETTEXTLENGTHEX){GTL_NUMBYTES, CP_UTF8};
    minwine_own("high length", SendMessageW(h, EM_GETTEXTLENGTHEX, (WPARAM)l, 0) == 5);
    EDITSTREAM *es = (EDITSTREAM *)(at + 0x600);
    Source *src = (Source *)(at + 0x640);
    check("high stream in", put_stream(h, es, src, "{\\rtf1 rich \\'e9\\par end}", SF_RTF, NULL) > 0 &&
                                es->dwError == 0 && holds(h, L"rich \u00e9\r\nend"));
    at[0x700] = 0;
    es->dwCookie = (DWORD_PTR)(at + 0x700);
    es->pfnCallback = take;
    check("high stream out", SendMessageW(h, EM_STREAMOUT, SF_TEXT, (LPARAM)es) == 11 && at[0x700] == 11 &&
                                 memcmp(at + 0x701, "rich \xE9\r\nend", 11) == 0);
    wcscpy(s, L"<>");
    SendMessageW(h, EM_SETSEL, 0, -1);
    SendMessageW(h, EM_REPLACESEL, 0, (LPARAM)s);
    check("high replace", holds(h, L"<>"));
    PARAFORMAT *pf = (PARAFORMAT *)(at + 0x800);
    memset(pf, 0x5A, sizeof *pf);
    pf->cbSize = sizeof *pf;
    DWORD mask = SendMessageW(h, EM_GETPARAFORMAT, 0, (LPARAM)pf);
    check("high paragraph", mask && mask == pf->dwMask && pf->wAlignment == PFA_LEFT && pf->cTabCount == 0);
    check("high paragraph set", SendMessageW(h, EM_SETPARAFORMAT, 0, (LPARAM)pf) == 1);
    POINT *p = (POINT *)(at + 0x8F0);
    p->x = p->y = -1;
    check("high scroll", SendMessageW(h, EM_GETSCROLLPOS, 0, (LPARAM)p) == 1 && p->x == 0 && p->y == 0 &&
                             SendMessageW(h, EM_SETSCROLLPOS, 0, (LPARAM)p) == 1);
}

static BOOL same_face(HWND h, const WCHAR *want) {
    CHARFORMAT2W f;
    memset(&f, 0x5A, sizeof f);
    f.cbSize = sizeof f;
    SendMessageW(h, EM_SETSEL, 0, -1);
    return SendMessageW(h, EM_GETCHARFORMAT, SCF_SELECTION, (LPARAM)&f) && wcscmp(f.szFaceName, want) == 0 && f.sSpacing == 0;
}

static void test_face(HWND h, BYTE *at) {
    // The structures end where the memory does.
    CHARFORMATW *w = (CHARFORMATW *)(at + 0x1000 - sizeof *w);
    memset(w, 0, sizeof *w);
    w->cbSize = sizeof *w;
    w->dwMask = CFM_FACE;
    // The compiler's header pads the structure at its end; the name's field
    // is what counts.
    wmemset((WCHAR *)((BYTE *)w + offsetof(CHARFORMATW, szFaceName)), L'W', 32);
    check("face full", SendMessageW(h, EM_SETCHARFORMAT, SCF_ALL, (LPARAM)w) == 1 &&
                           same_face(h, L"WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW"));
    CHARFORMATA *a = (CHARFORMATA *)(at + 0x1000 - sizeof *a);
    memset(a, 0, sizeof *a);
    a->cbSize = sizeof *a;
    a->dwMask = CFM_FACE;
    memset((BYTE *)a + offsetof(CHARFORMATA, szFaceName), 'A', 32);
    check("face full ansi", SendMessageW(h, EM_SETCHARFORMAT, SCF_ALL, (LPARAM)a) == 1 &&
                                same_face(h, L"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"));
    memset(a, 0, sizeof *a);
    a->cbSize = sizeof *a;
    a->dwMask = CFM_FACE;
    strcpy(a->szFaceName, "Arial");
    check("face", SendMessageW(h, EM_SETCHARFORMAT, SCF_ALL, (LPARAM)a) == 1 && same_face(h, L"Arial"));
}

static void test_gone(HWND h, BYTE *at) {
    (void)at;
    h = victim = make(L"RichEdit20W", parent);
    destroyed = 0;
    destroy_at = EN_MSGFILTER;
    SendMessageW(h, EM_SETEVENTMASK, 0, ENM_KEYEVENTS | ENM_CHANGE | ENM_SELCHANGE);
    SendMessageW(h, WM_KEYDOWN, VK_ESCAPE, 1);
    minwine_own("gone in a filter", destroyed == 1 && !IsWindow(h));
    h = make(L"RichEdit20W", parent);
    destroy_at = 0;
    SendMessageW(h, EM_SETEVENTMASK, 0, ENM_CHANGE | ENM_SELCHANGE);
    EDITSTREAM es;
    Source s;
    put_stream(h, &es, &s, "a text of some length", SF_TEXT, h);
    minwine_own("gone in a stream", destroyed == 2 && !IsWindow(h));
    h = victim = make(L"RichEdit20W", parent);
    destroy_at = EN_CHANGE;
    SendMessageW(h, EM_SETEVENTMASK, 0, ENM_CHANGE | ENM_SELCHANGE);
    SendMessageW(h, EM_REPLACESEL, 0, (LPARAM)L"x");
    minwine_own("gone in a change", destroyed == 3 && !IsWindow(h));
    h = victim = make(L"RichEdit20W", parent);
    destroy_at = EN_SELCHANGE;
    SendMessageW(h, WM_SETTEXT, 0, (LPARAM)L"abc");
    SendMessageW(h, EM_SETEVENTMASK, 0, ENM_SELCHANGE);
    SendMessageW(h, EM_SETSEL, 1, 2);
    minwine_own("gone in a selection", destroyed == 4 && !IsWindow(h));
    destroy_at = 0;
}

static DWORD WINAPI many(void *param) {
    DWORD bad = 0;
    HWND top = CreateWindowExW(0, L"edges", L"", WS_OVERLAPPEDWINDOW, 0, 0, 300, 200, NULL, NULL, NULL, NULL);
    for (int i = 0; i < 25; i++) {
        HWND h = make(i & 1 ? L"RichEdit20W" : L"RichEdit20A", top);
        WCHAR want[32], got[32];
        swprintf(want, 32, L"%d of %d", i, (int)(LONG_PTR)param);
        SetWindowTextW(h, want);
        CHARFORMATA f = {.cbSize = sizeof f, .dwMask = CFM_SIZE | CFM_BOLD, .dwEffects = CFE_BOLD, .yHeight = 200 + 20 * i};
        bad += SendMessageW(h, EM_SETCHARFORMAT, SCF_ALL, (LPARAM)&f) != 1;
        GetWindowTextW(h, got, 32);
        bad += wcscmp(want, got) != 0;
        bad += !DestroyWindow(h);
    }
    DestroyWindow(top);
    return bad;
}

static void test_threads(HWND h, BYTE *at) {
    (void)h, (void)at;
    HANDLE t[4];
    DWORD bad = 0;
    for (int i = 0; i < 4; i++) t[i] = CreateThread(NULL, 0, many, (void *)(LONG_PTR)i, 0, NULL);
    for (int i = 0; i < 4; i++) {
        DWORD code = 1;
        WaitForSingleObject(t[i], INFINITE);
        GetExitCodeThread(t[i], &code);
        bad += code;
        CloseHandle(t[i]);
    }
    check("threads", bad == 0);
}

static const struct {
    const char *name;
    void (*run)(HWND h, BYTE *at);
} groups[] = {{"line", test_line}, {"index", test_index}, {"point", test_point}, {"high", test_high},
              {"face", test_face}, {"gone", test_gone},   {"threads", test_threads}};

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    WNDCLASSW wc = {.lpfnWndProc = parent_proc, .lpszClassName = L"edges"};
    RegisterClassW(&wc);
    parent = CreateWindowExW(0, L"edges", L"", WS_OVERLAPPEDWINDOW, 0, 0, 360, 280, NULL, NULL, NULL, NULL);
    HMODULE re = LoadLibraryW(L"riched20.dll");
    HWND h = make(L"RichEdit20W", parent);
    BYTE *at = page();
    check("memory", re && h && at && (sizeof(void *) == 8 || (ULONG_PTR)at >= 0x90000000));
    if (!h || !at) return 1;
    for (int i = 0; i < 7; i++) {
        if (argc < 2 || strcmp(argv[1], groups[i].name) == 0) groups[i].run(h, at);
    }
    DestroyWindow(h);
    DestroyWindow(parent);
    printf("failures %d\n", fails);
    return fails;
}
