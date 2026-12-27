// level: kernel32-only
// link: user32 comctl32
//
// M11 (D1347): common control items whose text is -1. LPSTR_TEXTCALLBACK says
// that the parent gives the text when it is asked, and a toolbar button's
// iString of -1 says that it has none. On Windows, native run r2 (52106714478,
// D1419) ended with an access violation after the tooltip's part, at the
// buttons or at the tab: Learn has no callback for a tab's text. What follows is
// labelled "minwine's own" for that. Self-checking (the case has `oracle =
// no`): it prints "FAIL <check>" for each check that does not hold and exits
// with the number of failures. `m11_wow64_control_texts` is the same program
// built for x86.

#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>

static int failures;

static void out(const char *s) {
    DWORD n;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, lstrlenA(s), &n, 0);
}

static void check(const char *name, BOOL ok) {
    if (!ok) {
        out("FAIL ");
        out(name);
        out("\r\n");
        failures++;
    }
}

// A check that Windows has not confirmed.
static void minwine_own(const char *name, BOOL ok) {
    char line[128];
    wsprintfA(line, "%s (minwine's own)", name);
    check(line, ok);
}

// No CRT: the compiler's own calls.
void *memset(void *p, int c, size_t n) {
    volatile BYTE *b = p;
    while (n--) {
        *b++ = (BYTE)c;
    }
    return p;
}

// The tooltip's questions, and whose tool the last one was about.
static int asked;
static UINT_PTR asked_id;

static LRESULT CALLBACK parent_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NOTIFYFORMAT) {
        return NFR_UNICODE;
    }
    if (m == WM_NOTIFY && ((NMHDR *)l)->code == TTN_GETDISPINFOW) {
        asked++;
        asked_id = ((NMHDR *)l)->idFrom;
        lstrcpyW(((NMTTDISPINFOW *)l)->szText, L"from the parent");
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

static HWND control(const WCHAR *class, DWORD style, HWND parent) {
    return CreateWindowExW(0, class, L"", style, 0, 0, 200, 40, parent, 0, GetModuleHandleW(0), 0);
}

static void tooltip(HWND parent) {
    HWND tip = control(TOOLTIPS_CLASSW, WS_POPUP, parent);
    WCHAR text[80] = L"";
    // The size without lpReserved: comctl32 5.82, which a program without a
    // manifest gets, refused the larger one in run r2.
    TTTOOLINFOW t = {TTTOOLINFOW_V2_SIZE};
    t.hwnd = parent;
    t.uId = 7;
    t.rect.right = t.rect.bottom = 20;
    t.lpszText = LPSTR_TEXTCALLBACKW;
    check("a tool whose text the parent gives is added", SendMessageW(tip, TTM_ADDTOOLW, 0, (LPARAM)&t) != 0);
    t.lpszText = text;
    SendMessageW(tip, TTM_GETTEXTW, 80, (LPARAM)&t);
    check("the parent is asked for it", asked > 0 && asked_id == 7);
    check("what the parent says is the text", lstrcmpW(text, L"from the parent") == 0);
    // A text of the tool's own, then the parent's again.
    t.lpszText = L"own";
    SendMessageW(tip, TTM_UPDATETIPTEXTW, 0, (LPARAM)&t);
    t.lpszText = text;
    SendMessageW(tip, TTM_GETTEXTW, 80, (LPARAM)&t);
    check("a tool can get a text of its own", lstrcmpW(text, L"own") == 0);
    t.lpszText = LPSTR_TEXTCALLBACKW;
    SendMessageW(tip, TTM_UPDATETIPTEXTW, 0, (LPARAM)&t);
    t.lpszText = text;
    SendMessageW(tip, TTM_GETTEXTW, 80, (LPARAM)&t);
    check("and the parent's again", lstrcmpW(text, L"from the parent") == 0);
    SendMessageW(tip, TTM_DELTOOLW, 0, (LPARAM)&t);
    check("the tool goes", SendMessageW(tip, TTM_GETTOOLCOUNT, 0, 0) == 0);
    DestroyWindow(tip);
}

static void toolbar(HWND parent) {
    HWND bar = control(TOOLBARCLASSNAMEW, WS_CHILD | CCS_NORESIZE, parent);
    TBBUTTON b[2] = {{0}};
    TBBUTTON got = {0};
    SendMessageW(bar, TB_BUTTONSTRUCTSIZE, sizeof b[0], 0);
    for (int i = 0; i < 2; i++) {
        b[i].iBitmap = I_IMAGENONE;
        b[i].idCommand = 100 + i;
        b[i].fsState = TBSTATE_ENABLED;
        b[i].iString = -1;
    }
    minwine_own("buttons without a text are added", SendMessageW(bar, TB_ADDBUTTONSW, 2, (LPARAM)b) != 0);
    minwine_own("both are there", SendMessageW(bar, TB_BUTTONCOUNT, 0, 0) == 2);
    minwine_own("the second is the second", SendMessageW(bar, TB_GETBUTTON, 1, (LPARAM)&got) && got.idCommand == 101);
    minwine_own("it still has no text", got.iString == -1);
    DestroyWindow(bar);
}

static void tab_and_header(HWND parent) {
    HWND tab = control(WC_TABCONTROLW, WS_CHILD, parent);
    HWND header = control(WC_HEADERW, WS_CHILD, parent);
    TCITEMW t = {0};
    HDITEMW d = {0};
    t.mask = TCIF_TEXT;
    t.pszText = LPSTR_TEXTCALLBACKW;
    minwine_own("a tab with -1 for its text is added", SendMessageW(tab, TCM_INSERTITEMW, 0, (LPARAM)&t) == 0);
    minwine_own("the tab is there", SendMessageW(tab, TCM_GETITEMCOUNT, 0, 0) == 1);
    d.mask = HDI_TEXT | HDI_WIDTH;
    d.cxy = 50;
    d.pszText = LPSTR_TEXTCALLBACKW;
    minwine_own("a header item whose text the parent gives is added",
          SendMessageW(header, HDM_INSERTITEMW, 0, (LPARAM)&d) == 0);
    minwine_own("the header item is there", SendMessageW(header, HDM_GETITEMCOUNT, 0, 0) == 1);
    DestroyWindow(tab);
    DestroyWindow(header);
}

void entry(void) {
    WNDCLASSW wc = {0};
    INITCOMMONCONTROLSEX icc = {sizeof icc, ICC_BAR_CLASSES | ICC_TAB_CLASSES | ICC_LISTVIEW_CLASSES};
    HWND parent;
    InitCommonControlsEx(&icc);
    wc.lpfnWndProc = parent_proc;
    wc.hInstance = GetModuleHandleW(0);
    wc.lpszClassName = L"m11_control_texts";
    RegisterClassW(&wc);
    parent = CreateWindowExW(0, wc.lpszClassName, L"", WS_OVERLAPPEDWINDOW, 0, 0, 300, 200, 0, 0, wc.hInstance, 0);
    tooltip(parent);
    toolbar(parent);
    tab_and_header(parent);
    DestroyWindow(parent);
    if (!failures) {
        out("m11_control_texts: ok\r\n");
    }
    ExitProcess(failures);
}
