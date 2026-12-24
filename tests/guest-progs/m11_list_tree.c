// level: kernel32-only
// link: user32 gdi32 comctl32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1142): the list view, header, tree view and progress bar, as the
// pages of installers and the programs they install use them.
//
//   progress  the range, the position, the step and what it draws
//   hidden    a control on a page that is not shown yet draws nothing
//   header    its items, their order, widths and hit test
//   list      items, further columns, states with their notifications,
//             text the parent gives, sorting, finding, columns, hit test
//   virtual   a list whose items the parent keeps (LVS_OWNERDATA)
//   tree      items and their relations, expanding, selecting, sorting,
//             hit test, check boxes and deletion with the notifications
//   mouse     clicks on a tree's button and label and on a list's row, and a
//             drag from a tree
//   keys      the arrow keys move the selection
//   ansi      the ANSI messages and structures
//
// Self-checking, from Learn.

#define COBJMACROS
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

static HWND top;
static int changed, changing, clicks, columns, deleted, inserted, activated;
static int expanding, expanded, selchanged, drag, refuse;
static int last_item, last_sub;
static UINT old_state, new_state, tree_action;
static HTREEITEM old_item, new_item;
static LPARAM item_param;
static WCHAR num[32];

static LRESULT told(NMHDR *h) {
    switch ((int)h->code) {
    case LVN_ITEMCHANGING:
        changing++;
        return refuse;
    case LVN_ITEMCHANGED: {
        NMLISTVIEW *v = (NMLISTVIEW *)h;
        changed++;
        last_item = v->iItem;
        old_state = v->uOldState;
        new_state = v->uNewState;
        item_param = v->lParam;
        break;
    }
    case LVN_INSERTITEM:
        inserted++;
        break;
    case LVN_DELETEITEM:
    case TVN_DELETEITEMW:
    case TVN_DELETEITEMA:
        deleted++;
        break;
    case LVN_COLUMNCLICK:
        columns++;
        last_sub = ((NMLISTVIEW *)h)->iSubItem;
        break;
    case LVN_ITEMACTIVATE:
        activated++;
        last_item = ((NMITEMACTIVATE *)h)->iItem;
        break;
    case LVN_GETDISPINFOW: {
        NMLVDISPINFOW *d = (NMLVDISPINFOW *)h;
        if (d->item.mask & LVIF_TEXT) {
            wsprintfW(num, L"row %d col %d", d->item.iItem, d->item.iSubItem);
            d->item.pszText = num;
        }
        break;
    }
    case TVN_GETDISPINFOW: {
        NMTVDISPINFOW *d = (NMTVDISPINFOW *)h;
        if (d->item.mask & TVIF_TEXT)
            lstrcpynW(d->item.pszText, L"asked", d->item.cchTextMax);
        if (d->item.mask & TVIF_CHILDREN)
            d->item.cChildren = 1;
        break;
    }
    case NM_CLICK:
        clicks++;
        break;
    case TVN_ITEMEXPANDINGW:
        expanding++;
        tree_action = ((NMTREEVIEWW *)h)->action;
        return refuse;
    case TVN_ITEMEXPANDEDW:
        expanded++;
        break;
    case TVN_SELCHANGINGW:
        return refuse;
    case TVN_SELCHANGEDW:
        selchanged++;
        old_item = ((NMTREEVIEWW *)h)->itemOld.hItem;
        new_item = ((NMTREEVIEWW *)h)->itemNew.hItem;
        item_param = ((NMTREEVIEWW *)h)->itemNew.lParam;
        break;
    case TVN_BEGINDRAGW:
        drag++;
        break;
    }
    return 0;
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NOTIFY)
        return told((NMHDR *)l);
    return DefWindowProcW(h, m, w, l);
}

static HWND child(const WCHAR *class, DWORD style, int x, int y, int cx, int cy) {
    return CreateWindowExW(0, class, NULL, WS_CHILD | WS_VISIBLE | style, x, y, cx, cy, top, (HMENU)7, NULL, NULL);
}

static void pump(void) {
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}

static BOOL same(const WCHAR *a, const WCHAR *b) {
    return lstrcmpW(a, b) == 0;
}

static COLORREF at(HWND h, int x, int y) {
    HDC dc = GetDC(h);
    COLORREF c = GetPixel(dc, x, y);
    ReleaseDC(h, dc);
    return c;
}

static LPARAM point(int x, int y) {
    return MAKELPARAM(x, y);
}

static void click(HWND h, int x, int y) {
    SendMessageW(h, WM_LBUTTONDOWN, MK_LBUTTON, point(x, y));
    SendMessageW(h, WM_LBUTTONUP, 0, point(x, y));
}

static void progress(void) {
    HWND p = child(PROGRESS_CLASSW, PBS_SMOOTH, 10, 10, 104, 20);
    PBRANGE r = {0, 0};
    RECT c;
    check("progress made", p != NULL);
    check("progress range", SendMessageW(p, PBM_SETRANGE, 0, MAKELPARAM(0, 200)) == MAKELRESULT(0, 100));
    check("progress range told", SendMessageW(p, PBM_GETRANGE, FALSE, (LPARAM)&r) == 200 && r.iLow == 0 && r.iHigh == 200);
    check("progress position", SendMessageW(p, PBM_SETPOS, 60, 0) == 0 && SendMessageW(p, PBM_GETPOS, 0, 0) == 60);
    check("progress past the end", SendMessageW(p, PBM_SETPOS, 900, 0) == 60 && SendMessageW(p, PBM_GETPOS, 0, 0) == 200);
    check("progress step", SendMessageW(p, PBM_SETSTEP, 25, 0) == 10);
    SendMessageW(p, PBM_SETPOS, 0, 0);
    SendMessageW(p, PBM_STEPIT, 0, 0);
    check("progress stepped", SendMessageW(p, PBM_DELTAPOS, 75, 0) == 25 && SendMessageW(p, PBM_GETPOS, 0, 0) == 100);
    SendMessageW(p, PBM_SETBARCOLOR, 0, RGB(255, 0, 0));
    SendMessageW(p, PBM_SETBKCOLOR, 0, RGB(0, 0, 255));
    pump();
    GetClientRect(p, &c);
    check("progress half drawn", at(p, c.right / 4, c.bottom / 2) == RGB(255, 0, 0) &&
                                     at(p, c.right * 3 / 4, c.bottom / 2) == RGB(0, 0, 255));
    DestroyWindow(p);
}

static void hidden(void) {
    HWND page = CreateWindowExW(0, L"m11 page", NULL, WS_CHILD, 0, 0, 200, 100, top, NULL, NULL, NULL);
    HWND p = CreateWindowExW(0, PROGRESS_CLASSW, NULL, WS_CHILD | WS_VISIBLE | WS_BORDER, 0, 16, 150, 18, page, NULL, NULL, NULL);
    HWND v = CreateWindowExW(WS_EX_CLIENTEDGE, WC_LISTVIEWW, NULL, WS_CHILD | WS_VISIBLE | WS_BORDER | LVS_REPORT, 0, 40, 150, 50, page, NULL, NULL, NULL);
    COLORREF back = GetSysColor(COLOR_WINDOW);
    SendMessageW(p, PBM_SETRANGE, 0, MAKELPARAM(0, 30000));
    SendMessageW(p, PBM_SETPOS, 20000, 0);
    SendMessageW(v, WM_SETFONT, (WPARAM)GetStockObject(DEFAULT_GUI_FONT), TRUE);
    SetWindowPos(p, NULL, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    UpdateWindow(p);
    pump();
    check("nothing drawn while hidden", at(top, 1, 16) == back && at(top, 20, 25) == back && at(top, 60, 60) == back &&
                                            at(top, 0, 45) == back);
    SetWindowPos(page, NULL, 100, 100, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    SendMessageW(p, PBM_SETPOS, 20001, 0);
    pump();
    check("nothing drawn once moved", at(top, 1, 16) == back && at(top, 20, 25) == back && at(top, 120, 125) == back);
    ShowWindow(page, SW_SHOWNA);
    pump();
    check("drawn once shown", at(top, 120, 125) != back && at(top, 1, 16) == back);
    DestroyWindow(page);
    pump();
}

static void header(void) {
    HWND h = child(WC_HEADERW, HDS_BUTTONS | HDS_HORZ, 0, 0, 300, 20);
    HDITEMW i = {0};
    WCHAR b[20];
    HDHITTESTINFO t = {{0}};
    int order[3] = {0};
    RECT r;
    i.mask = HDI_WIDTH | HDI_TEXT | HDI_FORMAT | HDI_LPARAM;
    i.fmt = HDF_STRING;
    i.cxy = 50;
    i.pszText = L"one";
    i.lParam = 11;
    check("header first", SendMessageW(h, HDM_INSERTITEMW, 0, (LPARAM)&i) == 0);
    i.pszText = L"two";
    i.cxy = 60;
    check("header second", SendMessageW(h, HDM_INSERTITEMW, 9, (LPARAM)&i) == 1);
    i.pszText = L"three";
    i.cxy = 70;
    check("header third", SendMessageW(h, HDM_INSERTITEMW, 9, (LPARAM)&i) == 2 && SendMessageW(h, HDM_GETITEMCOUNT, 0, 0) == 3);
    i.mask = HDI_TEXT | HDI_WIDTH | HDI_LPARAM;
    i.pszText = b;
    i.cchTextMax = 20;
    check("header read", SendMessageW(h, HDM_GETITEMW, 1, (LPARAM)&i) && same(b, L"two") && i.cxy == 60 && i.lParam == 11);
    SendMessageW(h, HDM_GETITEMRECT, 2, (LPARAM)&r);
    check("header rectangle", r.left == 110 && r.right == 180);
    t.pt.x = 20;
    t.pt.y = 5;
    check("header hit", SendMessageW(h, HDM_HITTEST, 0, (LPARAM)&t) == 0 && t.flags == HHT_ONHEADER);
    t.pt.x = 50;
    check("header divider", SendMessageW(h, HDM_HITTEST, 0, (LPARAM)&t) == 0 && t.flags == HHT_ONDIVIDER);
    order[0] = 2;
    order[1] = 0;
    order[2] = 1;
    SendMessageW(h, HDM_SETORDERARRAY, 3, (LPARAM)order);
    SendMessageW(h, HDM_GETITEMRECT, 0, (LPARAM)&r);
    check("header order", r.left == 70 && SendMessageW(h, HDM_ORDERTOINDEX, 0, 0) == 2);
    check("header delete", SendMessageW(h, HDM_DELETEITEM, 2, 0) && SendMessageW(h, HDM_GETITEMCOUNT, 0, 0) == 2);
    SendMessageW(h, HDM_GETITEMRECT, 1, (LPARAM)&r);
    check("header closes up", r.left == 50 && r.right == 110);
    DestroyWindow(h);
}

static int add(HWND v, int at, const WCHAR *text, LPARAM param) {
    LVITEMW i = {0};
    i.mask = LVIF_TEXT | LVIF_PARAM;
    i.iItem = at;
    i.pszText = (WCHAR *)text;
    i.lParam = param;
    return (int)SendMessageW(v, LVM_INSERTITEMW, 0, (LPARAM)&i);
}

static void set_text(HWND v, int item, int sub, const WCHAR *text) {
    LVITEMW i = {0};
    i.iSubItem = sub;
    i.pszText = (WCHAR *)text;
    SendMessageW(v, LVM_SETITEMTEXTW, item, (LPARAM)&i);
}

static WCHAR *get_text(HWND v, int item, int sub) {
    static WCHAR b[40];
    LVITEMW i = {0};
    b[0] = 0;
    i.iSubItem = sub;
    i.pszText = b;
    i.cchTextMax = 40;
    SendMessageW(v, LVM_GETITEMTEXTW, item, (LPARAM)&i);
    return b;
}

static void set_state(HWND v, int item, UINT mask, UINT state) {
    LVITEMW i = {0};
    i.stateMask = mask;
    i.state = state;
    SendMessageW(v, LVM_SETITEMSTATE, item, (LPARAM)&i);
}

static void column(HWND v, int at, const WCHAR *text, int cx, int fmt) {
    LVCOLUMNW c = {0};
    c.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_FMT;
    c.pszText = (WCHAR *)text;
    c.cx = cx;
    c.fmt = fmt;
    check("column made", (int)SendMessageW(v, LVM_INSERTCOLUMNW, at, (LPARAM)&c) == at);
}

static int CALLBACK backwards(LPARAM a, LPARAM b, LPARAM extra) {
    return extra == 77 ? (int)(b - a) : 0;
}

static int next(HWND v, int from, UINT flags) {
    return (int)SendMessageW(v, LVM_GETNEXTITEM, from, flags);
}

static void list(void) {
    HWND v = child(WC_LISTVIEWW, LVS_REPORT | LVS_SHOWSELALWAYS, 0, 0, 300, 160);
    LVFINDINFOW f = {0};
    LVHITTESTINFO t = {{0}};
    LVITEMW i = {0};
    LVCOLUMNW c = {0};
    RECT r, r1;
    WCHAR b[10];
    column(v, 0, L"Name", 100, LVCFMT_LEFT);
    column(v, 1, L"Size", 80, LVCFMT_RIGHT);
    inserted = 0;
    check("list items", add(v, 0, L"beta", 2) == 0 && add(v, 100, L"gamma", 3) == 1 && add(v, 0, L"alpha", 1) == 0 && inserted == 3);
    check("list count", SendMessageW(v, LVM_GETITEMCOUNT, 0, 0) == 3);
    set_text(v, 1, 1, L"22");
    check("list text", same(get_text(v, 0, 0), L"alpha") && same(get_text(v, 1, 1), L"22") && same(get_text(v, 2, 1), L""));
    column(v, 1, L"Kind", 50, LVCFMT_LEFT);
    check("list column between", same(get_text(v, 1, 1), L"") && same(get_text(v, 1, 2), L"22"));
    c.mask = LVCF_TEXT | LVCF_WIDTH | LVCF_FMT;
    c.pszText = b;
    c.cchTextMax = 10;
    check("list column read", SendMessageW(v, LVM_GETCOLUMNW, 2, (LPARAM)&c) && same(b, L"Size") && c.cx == 80 && (c.fmt & 3) == LVCFMT_RIGHT);
    check("list column gone", SendMessageW(v, LVM_DELETECOLUMN, 1, 0) && same(get_text(v, 1, 1), L"22"));
    check("list column width", SendMessageW(v, LVM_SETCOLUMNWIDTH, 0, 120) && SendMessageW(v, LVM_GETCOLUMNWIDTH, 0, 0) == 120);
    check("list header", SendMessageW((HWND)SendMessageW(v, LVM_GETHEADER, 0, 0), HDM_GETITEMCOUNT, 0, 0) == 2);

    changed = 0;
    set_state(v, 1, LVIS_SELECTED | LVIS_FOCUSED, LVIS_SELECTED | LVIS_FOCUSED);
    check("list selected", changed == 1 && last_item == 1 && item_param == 2 && old_state == 0 && new_state == (LVIS_SELECTED | LVIS_FOCUSED));
    set_state(v, 2, LVIS_SELECTED, LVIS_SELECTED);
    check("list two selected", SendMessageW(v, LVM_GETSELECTEDCOUNT, 0, 0) == 2 && next(v, -1, LVNI_SELECTED) == 1 &&
                                   next(v, 1, LVNI_SELECTED) == 2 && next(v, 2, LVNI_SELECTED) == -1 && next(v, -1, LVNI_FOCUSED) == 1);
    refuse = 1;
    changing = 0;
    set_state(v, 0, LVIS_SELECTED, LVIS_SELECTED);
    refuse = 0;
    check("list change refused", changing == 1 && SendMessageW(v, LVM_GETITEMSTATE, 0, LVIS_SELECTED) == 0);
    set_state(v, -1, LVIS_SELECTED, 0);
    check("list none selected", SendMessageW(v, LVM_GETSELECTEDCOUNT, 0, 0) == 0);

    f.flags = LVFI_STRING;
    f.psz = L"GAMMA";
    check("list find", SendMessageW(v, LVM_FINDITEMW, -1, (LPARAM)&f) == 2 && SendMessageW(v, LVM_FINDITEMW, 2, (LPARAM)&f) == -1);
    f.flags = LVFI_PARTIAL;
    f.psz = L"be";
    check("list find a beginning", SendMessageW(v, LVM_FINDITEMW, -1, (LPARAM)&f) == 1);
    f.flags = LVFI_PARAM;
    f.lParam = 1;
    check("list find a value", SendMessageW(v, LVM_FINDITEMW, -1, (LPARAM)&f) == 0);

    set_state(v, 0, LVIS_FOCUSED, LVIS_FOCUSED);
    check("list sort", SendMessageW(v, LVM_SORTITEMS, 77, (LPARAM)backwards) && same(get_text(v, 0, 0), L"gamma") &&
                           same(get_text(v, 2, 0), L"alpha") && same(get_text(v, 1, 1), L"22") && next(v, -1, LVNI_FOCUSED) == 2);

    r.left = LVIR_BOUNDS;
    r1.left = LVIR_LABEL;
    check("list rectangles", SendMessageW(v, LVM_GETITEMRECT, 1, (LPARAM)&r) && SendMessageW(v, LVM_GETITEMRECT, 1, (LPARAM)&r1) &&
                                 r.left == 0 && r.right == 200 && r1.right == 120 && r1.top == r.top && r.top > 0);
    t.pt.x = r1.left + 5;
    t.pt.y = (r.top + r.bottom) / 2;
    check("list hit", SendMessageW(v, LVM_HITTEST, 0, (LPARAM)&t) == 1 && t.flags == LVHT_ONITEMLABEL);
    t.pt.x = 150;
    check("list hit a column", SendMessageW(v, LVM_SUBITEMHITTEST, 0, (LPARAM)&t) == 1 && t.iSubItem == 1);
    t.pt.x = 280;
    check("list hit nothing", SendMessageW(v, LVM_HITTEST, 0, (LPARAM)&t) == -1 && t.flags == LVHT_NOWHERE);

    clicks = 0;
    click(v, r1.left + 5, r.top + 3);
    check("list clicked", clicks == 1 && SendMessageW(v, LVM_GETITEMSTATE, 1, LVIS_SELECTED) && GetFocus() == v);
    SendMessageW(v, WM_KEYDOWN, VK_DOWN, 0);
    check("list key", next(v, -1, LVNI_SELECTED) == 2 && next(v, -1, LVNI_FOCUSED) == 2);
    activated = 0;
    SendMessageW(v, WM_KEYDOWN, VK_RETURN, 0);
    check("list activated", activated == 1 && last_item == 2);
    columns = 0;
    click((HWND)SendMessageW(v, LVM_GETHEADER, 0, 0), 150, 5);
    check("list column click", columns == 1 && last_sub == 1);

    SendMessageW(v, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_CHECKBOXES, LVS_EX_CHECKBOXES);
    check("list check boxes", (SendMessageW(v, LVM_GETITEMSTATE, 0, LVIS_STATEIMAGEMASK) >> 12) == 1 &&
                                  SendMessageW(v, LVM_GETIMAGELIST, LVSIL_STATE, 0) != 0);
    changed = 0;
    click(v, 8, r.top + r.bottom - r.top - 8);
    check("list checked", changed == 1 && (new_state & LVIS_STATEIMAGEMASK) >> 12 == 2 && (old_state & LVIS_STATEIMAGEMASK) >> 12 == 1);

    i.mask = LVIF_STATE | LVIF_PARAM;
    i.stateMask = (UINT)-1;
    i.iItem = 2;
    check("list read", SendMessageW(v, LVM_GETITEMW, 0, (LPARAM)&i) && i.lParam == 1 && (i.state & LVIS_SELECTED));
    deleted = 0;
    check("list delete", SendMessageW(v, LVM_DELETEITEM, 0, 0) && deleted == 1 && same(get_text(v, 0, 0), L"beta"));
    check("list delete none", !SendMessageW(v, LVM_DELETEITEM, 9, 0));
    check("list empty", SendMessageW(v, LVM_DELETEALLITEMS, 0, 0) && SendMessageW(v, LVM_GETITEMCOUNT, 0, 0) == 0 && deleted == 3);
    for (int k = 0; k < 100; k++)
        add(v, k, L"row", k);
    SendMessageW(v, LVM_ENSUREVISIBLE, 99, FALSE);
    r.left = LVIR_BOUNDS;
    SendMessageW(v, LVM_GETITEMRECT, 99, (LPARAM)&r);
    GetClientRect(v, &r1);
    check("list scrolls", r.bottom <= r1.bottom && r.top > 0 &&
                              SendMessageW(v, LVM_GETTOPINDEX, 0, 0) + SendMessageW(v, LVM_GETCOUNTPERPAGE, 0, 0) == 100 &&
                              GetScrollPos(v, SB_VERT) == SendMessageW(v, LVM_GETTOPINDEX, 0, 0));
    SendMessageW(v, WM_VSCROLL, SB_TOP, 0);
    check("list scrolls back", SendMessageW(v, LVM_GETTOPINDEX, 0, 0) == 0);
    pump();
    DestroyWindow(v);

    v = child(WC_LISTVIEWW, LVS_REPORT | LVS_SORTASCENDING | LVS_SINGLESEL, 0, 0, 300, 160);
    column(v, 0, L"Name", 100, LVCFMT_LEFT);
    add(v, 0, L"b", 0);
    add(v, 0, L"c", 0);
    check("list keeps order", add(v, 0, L"a", 0) == 0 && add(v, 0, L"bb", 0) == 2);
    set_state(v, 0, LVIS_SELECTED, LVIS_SELECTED);
    set_state(v, 1, LVIS_SELECTED, LVIS_SELECTED);
    check("list one selected", SendMessageW(v, LVM_GETSELECTEDCOUNT, 0, 0) == 1 && next(v, -1, LVNI_SELECTED) == 1);
    set_text(v, 0, 0, LPSTR_TEXTCALLBACKW);
    check("list asks for text", same(get_text(v, 0, 0), L"row 0 col 0"));
    DestroyWindow(v);
}

static void virtual(void) {
    HWND v = child(WC_LISTVIEWW, LVS_REPORT | LVS_OWNERDATA, 0, 0, 300, 160);
    column(v, 0, L"Name", 100, LVCFMT_LEFT);
    SendMessageW(v, LVM_SETITEMCOUNT, 100000, 0);
    check("virtual count", SendMessageW(v, LVM_GETITEMCOUNT, 0, 0) == 100000);
    check("virtual text", same(get_text(v, 77777, 0), L"row 77777 col 0"));
    set_state(v, 5, LVIS_SELECTED, LVIS_SELECTED);
    check("virtual selection", next(v, -1, LVNI_SELECTED) == 5);
    check("virtual keeps no item", add(v, 0, L"x", 0) == -1);
    pump();
    DestroyWindow(v);
}

static HTREEITEM grow(HWND t, HTREEITEM parent, HTREEITEM after, const WCHAR *text, LPARAM param) {
    TVINSERTSTRUCTW s = {0};
    s.hParent = parent;
    s.hInsertAfter = after;
    s.item.mask = TVIF_TEXT | TVIF_PARAM;
    s.item.pszText = (WCHAR *)text;
    s.item.lParam = param;
    return (HTREEITEM)SendMessageW(t, TVM_INSERTITEMW, 0, (LPARAM)&s);
}

static WCHAR *tree_text(HWND t, HTREEITEM h) {
    static WCHAR b[40];
    TVITEMW i = {0};
    b[0] = 0;
    i.mask = TVIF_TEXT;
    i.hItem = h;
    i.pszText = b;
    i.cchTextMax = 40;
    SendMessageW(t, TVM_GETITEMW, 0, (LPARAM)&i);
    return b;
}

static HTREEITEM rel(HWND t, UINT what, HTREEITEM h) {
    return (HTREEITEM)SendMessageW(t, TVM_GETNEXTITEM, what, (LPARAM)h);
}

static int CALLBACK by_param(LPARAM a, LPARAM b, LPARAM extra) {
    (void)extra;
    return (int)(a - b);
}

static void tree(void) {
    HWND t = child(WC_TREEVIEWW, TVS_HASBUTTONS | TVS_HASLINES | TVS_LINESATROOT, 0, 0, 200, 160);
    HTREEITEM a = grow(t, TVI_ROOT, TVI_LAST, L"a", 3), c = grow(t, TVI_ROOT, TVI_LAST, L"c", 1);
    HTREEITEM b = grow(t, NULL, a, L"b", 2), z = grow(t, TVI_ROOT, TVI_FIRST, L"z", 4);
    HTREEITEM a1 = grow(t, a, TVI_SORT, L"m", 5), a2 = grow(t, a, TVI_SORT, L"d", 6), a3 = grow(t, a1, TVI_LAST, L"deep", 7);
    TVITEMW i = {0};
    TVHITTESTINFO hit = {{0}};
    TVSORTCB sort = {0};
    RECT r, r1;
    int height;
    check("tree items", a && b && c && z && a1 && a2 && a3 && SendMessageW(t, TVM_GETCOUNT, 0, 0) == 7);
    check("tree order", rel(t, TVGN_ROOT, NULL) == z && rel(t, TVGN_NEXT, z) == a && rel(t, TVGN_NEXT, a) == b &&
                            rel(t, TVGN_NEXT, b) == c && rel(t, TVGN_NEXT, c) == NULL && rel(t, TVGN_PREVIOUS, b) == a);
    check("tree children", rel(t, TVGN_CHILD, a) == a2 && rel(t, TVGN_NEXT, a2) == a1 && rel(t, TVGN_PARENT, a3) == a1 &&
                               rel(t, TVGN_PARENT, a) == NULL);
    check("tree text", same(tree_text(t, a3), L"deep"));
    check("tree none", rel(t, TVGN_CHILD, b) == NULL && !SendMessageW(t, TVM_EXPAND, TVE_EXPAND, (LPARAM)b));

    expanding = expanded = 0;
    check("tree expand", SendMessageW(t, TVM_EXPAND, TVE_EXPAND, (LPARAM)a) && expanding == 1 && expanded == 1 && tree_action == TVE_EXPAND);
    check("tree visible", rel(t, TVGN_NEXTVISIBLE, a) == a2 && rel(t, TVGN_NEXTVISIBLE, a1) == b && rel(t, TVGN_PREVIOUSVISIBLE, b) == a1);
    SendMessageW(t, TVM_EXPAND, TVE_COLLAPSE, (LPARAM)a);
    expanding = 0;
    SendMessageW(t, TVM_EXPAND, TVE_EXPAND, (LPARAM)a);
    check("tree tells once", expanding == 0 && (SendMessageW(t, TVM_GETITEMSTATE, (WPARAM)a, TVIS_EXPANDEDONCE | TVIS_EXPANDED) ==
                                                  (TVIS_EXPANDEDONCE | TVIS_EXPANDED)));

    selchanged = 0;
    check("tree select", SendMessageW(t, TVM_SELECTITEM, TVGN_CARET, (LPARAM)a1) && selchanged == 1 && new_item == a1 && old_item == NULL &&
                             item_param == 5 && rel(t, TVGN_CARET, NULL) == a1);
    refuse = 1;
    check("tree select refused", !SendMessageW(t, TVM_SELECTITEM, TVGN_CARET, (LPARAM)b) && rel(t, TVGN_CARET, NULL) == a1);
    refuse = 0;
    SendMessageW(t, TVM_EXPAND, TVE_COLLAPSE, (LPARAM)a);
    check("tree selection goes up", rel(t, TVGN_CARET, NULL) == a && old_item == a1);
    SendMessageW(t, TVM_SELECTITEM, TVGN_CARET, (LPARAM)a3);
    check("tree selection opens", rel(t, TVGN_CARET, NULL) == a3 && rel(t, TVGN_NEXTVISIBLE, a1) == a3);

    *(HTREEITEM *)&r1 = *(HTREEITEM *)&r = a;
    height = (int)SendMessageW(t, TVM_GETITEMHEIGHT, 0, 0);
    check("tree rectangles", SendMessageW(t, TVM_GETITEMRECT, TRUE, (LPARAM)&r) && SendMessageW(t, TVM_GETITEMRECT, FALSE, (LPARAM)&r1) &&
                                 r.bottom - r.top == height && r.top == height && r1.left == 0 && r.left > 0 && r.right < r1.right);
    hit.pt.x = r.left + 3;
    hit.pt.y = r.top + 3;
    check("tree hit", (HTREEITEM)SendMessageW(t, TVM_HITTEST, 0, (LPARAM)&hit) == a && hit.hItem == a && hit.flags == TVHT_ONITEMLABEL);
    hit.pt.x = r.left - 8;
    check("tree hit button", (HTREEITEM)SendMessageW(t, TVM_HITTEST, 0, (LPARAM)&hit) == a && hit.flags == TVHT_ONITEMBUTTON);
    hit.pt.y = 150;
    check("tree hit nothing", SendMessageW(t, TVM_HITTEST, 0, (LPARAM)&hit) == 0 && hit.flags == TVHT_NOWHERE);

    clicks = 0;
    click(t, r.left - 8, r.top + 3);
    check("tree button", !(SendMessageW(t, TVM_GETITEMSTATE, (WPARAM)a, TVIS_EXPANDED)) && rel(t, TVGN_CARET, NULL) == a);
    click(t, r.left + 3, r.bottom + 3);
    check("tree clicked", clicks == 1 && rel(t, TVGN_CARET, NULL) == b);
    drag = 0;
    SendMessageW(t, WM_LBUTTONDOWN, MK_LBUTTON, point(r.left + 3, r.bottom + 3));
    SendMessageW(t, WM_MOUSEMOVE, MK_LBUTTON, point(r.left + 60, r.bottom + 60));
    SendMessageW(t, WM_LBUTTONUP, 0, point(r.left + 60, r.bottom + 60));
    check("tree drag", drag == 1 && clicks == 1);
    SendMessageW(t, WM_KEYDOWN, VK_UP, 0);
    check("tree key up", rel(t, TVGN_CARET, NULL) == a);
    SendMessageW(t, WM_KEYDOWN, VK_RIGHT, 0);
    SendMessageW(t, WM_KEYDOWN, VK_RIGHT, 0);
    check("tree key right", rel(t, TVGN_CARET, NULL) == a2);
    SendMessageW(t, WM_KEYDOWN, VK_LEFT, 0);
    check("tree key left", rel(t, TVGN_CARET, NULL) == a);

    check("tree sort", SendMessageW(t, TVM_SORTCHILDREN, 0, (LPARAM)TVI_ROOT) && rel(t, TVGN_ROOT, NULL) == a && rel(t, TVGN_NEXT, c) == z);
    sort.hParent = TVI_ROOT;
    sort.lpfnCompare = by_param;
    check("tree sort by value", SendMessageW(t, TVM_SORTCHILDRENCB, 0, (LPARAM)&sort) && rel(t, TVGN_ROOT, NULL) == c &&
                                    rel(t, TVGN_NEXT, b) == a && rel(t, TVGN_NEXT, a) == z && rel(t, TVGN_NEXT, z) == NULL);

    i.mask = TVIF_STATE | TVIF_CHILDREN | TVIF_TEXT;
    i.hItem = b;
    i.stateMask = TVIS_STATEIMAGEMASK | TVIS_BOLD;
    i.state = INDEXTOSTATEIMAGEMASK(3) | TVIS_BOLD;
    i.cChildren = I_CHILDRENCALLBACK;
    i.pszText = LPSTR_TEXTCALLBACKW;
    check("tree change", SendMessageW(t, TVM_SETITEMW, 0, (LPARAM)&i) &&
                             SendMessageW(t, TVM_GETITEMSTATE, (WPARAM)b, i.stateMask) == (LRESULT)i.state);
    i.cChildren = 0;
    i.mask = TVIF_CHILDREN;
    check("tree asks", same(tree_text(t, b), L"asked") && SendMessageW(t, TVM_GETITEMW, 0, (LPARAM)&i) && i.cChildren == 1);
    pump();

    deleted = 0;
    SendMessageW(t, TVM_SELECTITEM, TVGN_CARET, (LPARAM)a3);
    check("tree delete", SendMessageW(t, TVM_DELETEITEM, 0, (LPARAM)a) && deleted == 4 && SendMessageW(t, TVM_GETCOUNT, 0, 0) == 3 &&
                             rel(t, TVGN_NEXT, b) == z && rel(t, TVGN_CARET, NULL) == z);
    check("tree empty", SendMessageW(t, TVM_DELETEITEM, 0, (LPARAM)TVI_ROOT) && deleted == 7 && SendMessageW(t, TVM_GETCOUNT, 0, 0) == 0 &&
                            rel(t, TVGN_CARET, NULL) == NULL);
    a = grow(t, TVI_ROOT, TVI_LAST, L"again", 0);
    check("tree again", a && same(tree_text(t, a), L"again"));
    SetWindowLongW(t, GWL_STYLE, GetWindowLongW(t, GWL_STYLE) | TVS_CHECKBOXES);
    a = grow(t, TVI_ROOT, TVI_LAST, L"box", 0);
    check("tree check box", (SendMessageW(t, TVM_GETITEMSTATE, (WPARAM)a, TVIS_STATEIMAGEMASK) >> 12) == 1);
    SendMessageW(t, TVM_SELECTITEM, TVGN_CARET, (LPARAM)a);
    SendMessageW(t, WM_KEYDOWN, VK_SPACE, 0);
    check("tree checked", (SendMessageW(t, TVM_GETITEMSTATE, (WPARAM)a, TVIS_STATEIMAGEMASK) >> 12) == 2);
    pump();
    DestroyWindow(t);
}

static void ansi(void) {
    HWND v = CreateWindowExA(0, "SysListView32", NULL, WS_CHILD | LVS_REPORT, 0, 0, 100, 100, top, NULL, NULL, NULL);
    HWND t = CreateWindowExA(0, "SysTreeView32", NULL, WS_CHILD, 0, 0, 100, 100, top, NULL, NULL, NULL);
    LVITEMA i = {0};
    TVINSERTSTRUCTA s = {0};
    TVITEMA ti = {0};
    char b[20] = "";
    i.mask = LVIF_TEXT;
    i.pszText = "narrow";
    check("ansi list", SendMessageA(v, LVM_INSERTITEMA, 0, (LPARAM)&i) == 0 && same(get_text(v, 0, 0), L"narrow"));
    i.pszText = b;
    i.cchTextMax = 20;
    check("ansi list text", SendMessageA(v, LVM_GETITEMTEXTA, 0, (LPARAM)&i) == 6 && lstrcmpA(b, "narrow") == 0);
    s.hParent = TVI_ROOT;
    s.hInsertAfter = TVI_LAST;
    s.item.mask = TVIF_TEXT;
    s.item.pszText = "leaf";
    ti.hItem = (HTREEITEM)SendMessageA(t, TVM_INSERTITEMA, 0, (LPARAM)&s);
    ti.mask = TVIF_TEXT;
    ti.pszText = b;
    ti.cchTextMax = 20;
    check("ansi tree", SendMessageA(t, TVM_GETITEMA, 0, (LPARAM)&ti) && lstrcmpA(b, "leaf") == 0 && same(tree_text(t, ti.hItem), L"leaf"));
    DestroyWindow(v);
    DestroyWindow(t);
}

void entry(void) {
    WNDCLASSW c = {0};
    INITCOMMONCONTROLSEX ic = {sizeof ic, ICC_LISTVIEW_CLASSES | ICC_TREEVIEW_CLASSES | ICC_PROGRESS_CLASS};
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    check("classes", InitCommonControlsEx(&ic));
    c.lpfnWndProc = proc;
    c.lpszClassName = L"m11 page";
    c.hbrBackground = (HBRUSH)(COLOR_WINDOW + 1);
    RegisterClassW(&c);
    top = CreateWindowExW(0, L"m11 page", L"m11", WS_POPUP | WS_VISIBLE, 0, 0, 400, 300, NULL, NULL, NULL, NULL);
    pump();
    progress();
    hidden();
    header();
    list();
    virtual();
    tree();
    ansi();
    DestroyWindow(top);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails != 0);
}
