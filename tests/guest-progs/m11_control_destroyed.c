// level: kernel32-only
// link: user32 comctl32
//
// M11 (D1348): a tree view and a list view whose parent destroys them, or
// takes their items out, while it is told something. Each control gets the
// same messages again and again, and the parent acts in the first
// notification, then in the second, and so on until a round has no more.
// What minwine's controls bear and Windows' do not: native run r2 (52106714478,
// D1419) ended with an access violation in the tree view's rounds, before any
// check had failed. Self-checking (the case has `oracle = no`): it prints "FAIL <check>" for
// each check that does not hold and exits with the number of failures.
// `m11_wow64_control_destroyed` is the same program built for x86.

#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <commctrl.h>

static int failures;

static void out(const char *s) {
    DWORD n;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, lstrlenA(s), &n, 0);
}

static void check(const char *control, const char *name, int round, BOOL ok) {
    if (!ok) {
        char line[128];
        wsprintfA(line, "FAIL %s: %s, notification %d\r\n", control, name, round);
        out(line);
        failures++;
    }
}

// No CRT: the compiler's own calls.
void *memset(void *p, int c, size_t n) {
    volatile BYTE *b = p;
    while (n--) {
        *b++ = (BYTE)c;
    }
    return p;
}

static HWND control;
// The notification the parent acts in, how many came, how many had come once
// the control was destroyed (which tells of its own items), and what it does.
static int act_at, told, told_when_gone;
static BOOL destroys;
static UINT delete_all;
static LPARAM delete_what;

static LRESULT CALLBACK parent_proc(HWND w, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_NOTIFY) {
        NMHDR *nm = (NMHDR *)lp;
        if (nm->hwndFrom == control && ++told == act_at) {
            if (destroys) {
                DestroyWindow(control);
                told_when_gone = told;
            } else {
                SendMessageW(control, delete_all, 0, delete_what);
            }
        } else if (nm->code == TVN_GETDISPINFOW) {
            ((NMTVDISPINFOW *)lp)->item.pszText = (WCHAR *)L"asked";
        } else if (nm->code == LVN_GETDISPINFOW) {
            ((NMLVDISPINFOW *)lp)->item.pszText = (WCHAR *)L"asked";
        } else if (nm->code == NM_CUSTOMDRAW) {
            return CDRF_NOTIFYITEMDRAW | CDRF_NOTIFYPOSTPAINT;
        }
        return 0;
    }
    return DefWindowProcW(w, m, wp, lp);
}

static void use_tree(HWND w) {
    HTREEITEM first = 0, inside = 0;
    for (int i = 0; i < 6; i++) {
        TVINSERTSTRUCTW is = {0};
        is.hParent = i % 3 ? first : TVI_ROOT;
        is.hInsertAfter = TVI_LAST;
        is.item.mask = TVIF_TEXT | TVIF_PARAM;
        is.item.pszText = i % 2 ? LPSTR_TEXTCALLBACKW : (WCHAR *)L"own";
        is.item.lParam = i;
        HTREEITEM made = (HTREEITEM)SendMessageW(w, TVM_INSERTITEMW, 0, (LPARAM)&is);
        if (i == 0) {
            first = made;
        } else if (i == 1) {
            inside = made;
        }
    }
    SendMessageW(w, TVM_EXPAND, TVE_EXPAND, (LPARAM)first);
    SendMessageW(w, TVM_SELECTITEM, TVGN_CARET, (LPARAM)inside);
    UpdateWindow(w);
    SendMessageW(w, WM_KEYDOWN, VK_DOWN, 0);
    SendMessageW(w, WM_LBUTTONDBLCLK, MK_LBUTTON, MAKELPARAM(30, 4));
    SendMessageW(w, TVM_SORTCHILDREN, 0, (LPARAM)first);
    SendMessageW(w, TVM_DELETEITEM, 0, (LPARAM)first);
    SendMessageW(w, TVM_DELETEITEM, 0, (LPARAM)TVI_ROOT);
}

static void use_list(HWND w) {
    LVCOLUMNW column = {0};
    column.mask = LVCF_WIDTH | LVCF_TEXT;
    column.cx = 80;
    column.pszText = (WCHAR *)L"column";
    SendMessageW(w, LVM_INSERTCOLUMNW, 0, (LPARAM)&column);
    for (int i = 0; i < 6; i++) {
        LVITEMW item = {0};
        item.mask = LVIF_TEXT | LVIF_PARAM;
        item.iItem = i;
        item.pszText = i % 2 ? LPSTR_TEXTCALLBACKW : (WCHAR *)L"own";
        item.lParam = i;
        SendMessageW(w, LVM_INSERTITEMW, 0, (LPARAM)&item);
    }
    LVITEMW all = {0};
    all.state = all.stateMask = LVIS_SELECTED;
    SendMessageW(w, LVM_SETITEMSTATE, (WPARAM)-1, (LPARAM)&all);
    UpdateWindow(w);
    SendMessageW(w, WM_KEYDOWN, VK_DOWN, 0);
    SendMessageW(w, WM_LBUTTONDBLCLK, MK_LBUTTON, MAKELPARAM(30, 40));
    SendMessageW(w, LVM_SETCOLUMNWIDTH, 0, LVSCW_AUTOSIZE);
    SendMessageW(w, LVM_DELETEITEM, 2, 0);
    SendMessageW(w, LVM_DELETEALLITEMS, 0, 0);
}

static void rounds(HWND parent, const char *name, const WCHAR *class, DWORD style, void (*use)(HWND), UINT count) {
    for (int pass = 0; pass < 2; pass++) {
        destroys = pass == 0;
        int round = 1;
        for (;; round++) {
            act_at = round;
            told = 0;
            control = 0;
            HWND w = CreateWindowExW(0, class, L"", WS_CHILD | WS_VISIBLE | style, 0, 0, 200, 150, parent, (HMENU)7, 0, 0);
            check(name, "made", round, w != 0);
            control = w;
            use(w);
            BOOL acted = told >= round;
            if (acted && destroys) {
                check(name, "the control is gone", round, !IsWindow(w));
                check(name, "it tells nothing after", round, told == told_when_gone);
            } else {
                check(name, "the control is there", round, IsWindow(w));
                check(name, "it has no items", round, SendMessageW(w, count, 0, 0) == 0);
                DestroyWindow(w);
            }
            if (!acted || round == 400) {
                break;
            }
        }
        check(name, "it told something", round, round > 10);
        check(name, "the rounds end", round, round < 400);
    }
}

void entry(void) {
    INITCOMMONCONTROLSEX icc = {sizeof icc, ICC_TREEVIEW_CLASSES | ICC_LISTVIEW_CLASSES};
    InitCommonControlsEx(&icc);
    WNDCLASSW wc = {0};
    wc.lpfnWndProc = parent_proc;
    wc.lpszClassName = L"parent";
    RegisterClassW(&wc);
    HWND parent = CreateWindowExW(0, L"parent", L"", WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 400, 300, 0, 0, 0, 0);

    delete_all = TVM_DELETEITEM;
    delete_what = (LPARAM)TVI_ROOT;
    rounds(parent, "tree view", WC_TREEVIEWW, TVS_HASBUTTONS | TVS_HASLINES | TVS_LINESATROOT, use_tree, TVM_GETCOUNT);
    delete_all = LVM_DELETEALLITEMS;
    delete_what = 0;
    rounds(parent, "list view", WC_LISTVIEWW, LVS_REPORT | LVS_SHOWSELALWAYS, use_list, LVM_GETITEMCOUNT);

    out(failures ? "some checks failed\r\n" : "all checks passed\r\n");
    ExitProcess(failures);
}
