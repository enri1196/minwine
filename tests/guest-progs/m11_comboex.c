// level: kernel32-only
// link: user32 gdi32 comctl32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1224, D1231, D1234): the extended combo box (ComboBoxEx32).
//
//   class     it is there as soon as comctl32 is loaded; the windows in it, its
//             height
//   items     inserting, reading, changing and deleting them, the combo box's
//             messages, the notifications
//   asked     texts and images the parent gives, once and every time
//   ansi      the ANSI messages and structures
//   edit      the edit control: item -1, what the user types, RETURN, ESC,
//             the focus, a refusal
//   dropped   an item chosen in the list with the keys and by a click, and
//             refused, in both kinds of control and in a plain combo box
//   styles    CBES_EX_*
//   paint     the images and the indent, and a drag of the image
//
// Self-checking, from Learn ("ComboBoxEx Control Reference") and Windows run
// 51756426351 (docs/m11-evidence/wow64-games); the "observe" lines are what
// neither settles, for the next run. In that run the press on the image never
// returned: a second thread now gives such a press its end, and ends the program
// when even that does not help.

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
    wsprintfA(line, "observe %s %d\r\n", name, v);
    put(line);
}

static void observe_text(const char *name, HWND h) {
    WCHAR t[64] = {0};
    char line[160];
    GetWindowTextW(h, t, 64);
    wsprintfA(line, "observe %s '%ls'\r\n", name, t);
    put(line);
}

static HWND top;
static int inserted, deleted, begun, ended, asked, refuse, keep, commands, chosen;
static LPARAM item_param;
static NMCBEENDEDITW last;
static NMCBEENDEDITA last_a;
static NMCBEDRAGBEGINW drag;
static int drags;
static HWND commander;
static int codes[16], n_codes;

static LRESULT told(NMHDR *h) {
    switch ((int)h->code) {
    case CBEN_INSERTITEM:
        inserted++;
        item_param = ((NMCOMBOBOXEXW *)h)->ceItem.lParam;
        break;
    case CBEN_DELETEITEM:
        deleted++;
        item_param = ((NMCOMBOBOXEXW *)h)->ceItem.lParam;
        break;
    case CBEN_BEGINEDIT:
        begun++;
        break;
    case CBEN_ENDEDITW:
        ended++;
        last = *(NMCBEENDEDITW *)h;
        return refuse;
    case CBEN_ENDEDITA:
        ended++;
        last_a = *(NMCBEENDEDITA *)h;
        return refuse;
    case CBEN_DRAGBEGINW:
        drags++;
        drag = *(NMCBEDRAGBEGINW *)h;
        break;
    case CBEN_GETDISPINFOW: {
        COMBOBOXEXITEMW *i = &((NMCOMBOBOXEXW *)h)->ceItem;
        asked++;
        if (i->mask & CBEIF_TEXT)
            lstrcpynW(i->pszText, L"given", i->cchTextMax);
        if (i->mask & CBEIF_IMAGE)
            i->iImage = 1;
        if (i->mask & CBEIF_SELECTEDIMAGE)
            i->iSelectedImage = 1;
        if (i->mask & CBEIF_INDENT)
            i->iIndent = 2;
        if (keep)
            i->mask |= CBEIF_DI_SETITEM;
        break;
    }
    }
    return 0;
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NOTIFY)
        return told((NMHDR *)l);
    if (m == WM_COMMAND && LOWORD(w) == 7) {
        commands++;
        commander = (HWND)l;
        if (HIWORD(w) == CBN_SELCHANGE)
            chosen++;
        if (n_codes < 16)
            codes[n_codes++] = HIWORD(w);
    }
    return DefWindowProcW(h, m, w, l);
}

static HWND make(DWORD style, int cy) {
    return CreateWindowExW(0, WC_COMBOBOXEXW, NULL, WS_CHILD | WS_VISIBLE | style, 10, 10, 200, cy, top, (HMENU)7,
                           GetModuleHandleW(NULL), NULL);
}

static int insert(HWND h, int at, const WCHAR *text, int image, int selected, int indent, LPARAM p) {
    COMBOBOXEXITEMW i = {0};
    i.mask = CBEIF_TEXT | CBEIF_LPARAM | CBEIF_IMAGE | CBEIF_SELECTEDIMAGE | CBEIF_INDENT;
    i.iItem = at;
    i.pszText = (WCHAR *)text;
    i.iImage = image;
    i.iSelectedImage = selected;
    i.iIndent = indent;
    i.lParam = p;
    return (int)SendMessageW(h, CBEM_INSERTITEMW, 0, (LPARAM)&i);
}

static int height(HWND h) {
    RECT r;
    GetWindowRect(h, &r);
    return r.bottom - r.top;
}

static BOOL says(HWND h, const WCHAR *want) {
    WCHAR t[64] = {0};
    GetWindowTextW(h, t, 64);
    return lstrcmpW(t, want) == 0;
}

/* Two images of one colour each, 16 by 16: red and green. */
static HIMAGELIST images(int cy) {
    HIMAGELIST l = ImageList_Create(16, cy, ILC_COLOR32, 2, 0);
    HDC screen = GetDC(NULL), dc = CreateCompatibleDC(screen);
    HBITMAP bm = CreateCompatibleBitmap(screen, 32, cy);
    HGDIOBJ old = SelectObject(dc, bm);
    RECT r = {0, 0, 16, cy}, g = {16, 0, 32, cy};
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0)), green = CreateSolidBrush(RGB(0, 255, 0));
    FillRect(dc, &r, red);
    FillRect(dc, &g, green);
    SelectObject(dc, old);
    ImageList_Add(l, bm, NULL);
    DeleteObject(red);
    DeleteObject(green);
    DeleteObject(bm);
    DeleteDC(dc);
    ReleaseDC(NULL, screen);
    return l;
}

static void class_part(void) {
    INITCOMMONCONTROLSEX icc = {sizeof icc, ICC_USEREX_CLASSES};
    WCHAR name[32] = {0};
    WNDCLASSW there;
    HWND h, c;
    check("class there at once", GetClassInfoW(NULL, WC_COMBOBOXEXW, &there));
    check("class of its family", InitCommonControlsEx(&icc));
    h = make(CBS_DROPDOWN | WS_VSCROLL, 200);
    c = (HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0);
    GetClassNameW(c, name, 32);
    check("class its combo box", GetParent(c) == h && lstrcmpiW(name, L"ComboBox") == 0);
    check("class its edit control", GetParent((HWND)SendMessageW(h, CBEM_GETEDITCONTROL, 0, 0)) == c);
    check("class the combo box's height", height(h) < 60 && height(h) == height(c));
    SetWindowPos(h, NULL, 0, 0, 150, 200, SWP_NOMOVE | SWP_NOZORDER);
    check("class it stays", height(h) == height(c) && height(h) < 60);
    DestroyWindow(h);
    h = make(CBS_DROPDOWNLIST, 200);
    check("class a list has none", !SendMessageW(h, CBEM_GETEDITCONTROL, 0, 0));
    DestroyWindow(h);
    h = make(CBS_SIMPLE, 120);
    /* Learn: CBS_SIMPLE "may not work properly in some cases". */
    c = (HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0);
    observe("a simple one's height", height(h));
    observe("  its combo box's", height(c));
    observe("  an edit control", SendMessageW(h, CBEM_GETEDITCONTROL, 0, 0) != 0);
    observe("  inserted", insert(h, -1, L"one", 0, 0, 0, 1));
    observe("  selected", (int)SendMessageW(h, CB_SETCURSEL, 0, 0));
    observe_text("  its text", h);
    observe_text("  its combo box's", c);
    DestroyWindow(h);
}

static void items(void) {
    COMBOBOXEXITEMW i = {0};
    WCHAR t[64];
    HWND h = make(CBS_DROPDOWNLIST, 200);
    inserted = deleted = 0;
    check("items the first", insert(h, -1, L"alpha", 0, 1, 0, 10) == 0 && inserted == 1 && item_param == 10);
    check("items at the end", insert(h, -1, L"gamma", 1, 0, 2, 30) == 1);
    check("items between", insert(h, 1, L"beta", 0, 0, 1, 20) == 1);
    observe("one past the end", insert(h, 9, L"far", 0, 0, 0, 0));
    check("items count", SendMessageW(h, CB_GETCOUNT, 0, 0) == 3);
    i.mask = CBEIF_TEXT | CBEIF_IMAGE | CBEIF_SELECTEDIMAGE | CBEIF_INDENT | CBEIF_LPARAM;
    i.iItem = 2;
    i.pszText = t;
    i.cchTextMax = 64;
    check("items read", SendMessageW(h, CBEM_GETITEMW, 0, (LPARAM)&i) && !lstrcmpW(t, L"gamma"));
    check("items their members", i.iImage == 1 && i.iSelectedImage == 0 && i.iIndent == 2 && i.lParam == 30);
    i.cchTextMax = 3;
    SendMessageW(h, CBEM_GETITEMW, 0, (LPARAM)&i);
    check("items cut", !lstrcmpW(t, L"ga"));
    i.iItem = 3;
    check("items no such one", !SendMessageW(h, CBEM_GETITEMW, 0, (LPARAM)&i));
    check("items data", SendMessageW(h, CB_GETITEMDATA, 1, 0) == 20);
    SendMessageW(h, CB_SETITEMDATA, 1, 21);
    check("items data set", SendMessageW(h, CB_GETITEMDATA, 1, 0) == 21);
    check("items length", SendMessageW(h, CB_GETLBTEXTLEN, 1, 0) == 4);
    check("items text", SendMessageW(h, CB_GETLBTEXT, 1, (LPARAM)t) == 4 && !lstrcmpW(t, L"beta"));
    check("items found", SendMessageW(h, CB_FINDSTRINGEXACT, -1, (LPARAM)L"GAMMA") == 2);
    check("items not found", SendMessageW(h, CB_FINDSTRINGEXACT, -1, (LPARAM)L"gam") == CB_ERR);
    check("items select", SendMessageW(h, CB_SETCURSEL, 1, 0) == 1 && SendMessageW(h, CB_GETCURSEL, 0, 0) == 1);
    observe_text("the control's text", h);
    observe("  its length", (int)SendMessageW(h, WM_GETTEXTLENGTH, 0, 0));
    observe_text("  its combo box's", (HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0));
    i.mask = CBEIF_TEXT | CBEIF_IMAGE;
    i.iItem = 1;
    i.pszText = (WCHAR *)L"delta";
    i.iImage = 1;
    check("items change", SendMessageW(h, CBEM_SETITEMW, 0, (LPARAM)&i));
    check("items changed", SendMessageW(h, CB_GETLBTEXT, 1, (LPARAM)t) == 5 && !lstrcmpW(t, L"delta"));
    observe("the selection of an item changed", (int)SendMessageW(h, CB_GETCURSEL, 0, 0));
    observe_text("  the text", h);
    check("items the rest stays", SendMessageW(h, CB_GETITEMDATA, 1, 0) == 21);
    check("items delete", SendMessageW(h, CBEM_DELETEITEM, 0, 0) == 2 && deleted == 1 && item_param == 10);
    check("items none to delete", SendMessageW(h, CBEM_DELETEITEM, 7, 0) == CB_ERR && deleted == 1);
    check("items in order", SendMessageW(h, CB_GETITEMDATA, 0, 0) == 21 && SendMessageW(h, CB_GETITEMDATA, 1, 0) == 30);
    check("items CB_ADDSTRING adds none", SendMessageW(h, CB_ADDSTRING, 0, (LPARAM)L"string") == 0 &&
                                              SendMessageW(h, CB_GETCOUNT, 0, 0) == 2);
    observe("CB_INSERTSTRING", (int)SendMessageW(h, CB_INSERTSTRING, 0, (LPARAM)L"string"));
    observe("CB_DIR", (int)SendMessageW(h, CB_DIR, 0, (LPARAM)L"m11_no_such_file.*"));
    observe("  the count", (int)SendMessageW(h, CB_GETCOUNT, 0, 0));
    SendMessageW(h, CB_RESETCONTENT, 0, 0);
    check("items all deleted", SendMessageW(h, CB_GETCOUNT, 0, 0) == 0);
    observe("notifications of a reset", deleted - 1);
    deleted = 0;
    insert(h, -1, L"last", 0, 0, 0, 40);
    DestroyWindow(h);
    observe("notifications at the end", deleted);
}

static void given(void) {
    COMBOBOXEXITEMW i = {0};
    WCHAR t[64] = {0};
    HWND h = make(CBS_DROPDOWN, 200);
    asked = keep = 0;
    insert(h, -1, LPSTR_TEXTCALLBACKW, I_IMAGECALLBACK, I_IMAGECALLBACK, 0, 1);
    check("asked a text", SendMessageW(h, CB_GETLBTEXT, 0, (LPARAM)t) == 5 && !lstrcmpW(t, L"given") && asked);
    asked = 0;
    SendMessageW(h, CB_GETLBTEXT, 0, (LPARAM)t);
    check("asked every time", asked > 0);
    SendMessageW(h, CB_SETCURSEL, 0, 0);
    check("asked for the edit control", says(h, L"given"));
    check("asked and found", SendMessageW(h, CB_FINDSTRINGEXACT, -1, (LPARAM)L"given") == 0);
    keep = 1;
    SendMessageW(h, CB_GETLBTEXT, 0, (LPARAM)t);
    asked = keep = 0;
    t[0] = 0;
    SendMessageW(h, CB_GETLBTEXT, 0, (LPARAM)t);
    check("asked no more", !asked && !lstrcmpW(t, L"given"));
    i.mask = CBEIF_IMAGE;
    SendMessageW(h, CBEM_GETITEMW, 0, (LPARAM)&i);
    check("asked for an image", i.iImage == 1);
    observe("  by CBEM_GETITEM", asked);
    insert(h, -1, LPSTR_TEXTCALLBACKW, I_IMAGECALLBACK, I_IMAGECALLBACK, I_INDENTCALLBACK, 2);
    asked = 0;
    i.mask = CBEIF_IMAGE | CBEIF_SELECTEDIMAGE | CBEIF_INDENT;
    i.iItem = 1;
    i.iImage = i.iSelectedImage = i.iIndent = -7;
    SendMessageW(h, CBEM_GETITEMW, 0, (LPARAM)&i);
    observe("another item's image", i.iImage);
    observe("  selected image", i.iSelectedImage);
    observe("  indent", i.iIndent);
    observe("  asked", asked);
    DestroyWindow(h);
}

static void ansi(void) {
    COMBOBOXEXITEMA i = {0};
    char t[64] = {0};
    HWND h = make(CBS_DROPDOWN, 200), e;
    i.mask = CBEIF_TEXT | CBEIF_LPARAM;
    i.iItem = -1;
    i.pszText = (char *)"narrow";
    i.lParam = 5;
    check("ansi inserted", SendMessageA(h, CBEM_INSERTITEMA, 0, (LPARAM)&i) == 0);
    i.iItem = 0;
    i.pszText = t;
    i.cchTextMax = 64;
    i.lParam = 0;
    check("ansi read", SendMessageA(h, CBEM_GETITEMA, 0, (LPARAM)&i) && !lstrcmpA(t, "narrow") && i.lParam == 5);
    t[0] = 0;
    check("ansi text", SendMessageA(h, CB_GETLBTEXT, 0, (LPARAM)t) == 6 && !lstrcmpA(t, "narrow"));
    check("ansi found", SendMessageA(h, CB_FINDSTRINGEXACT, -1, (LPARAM)"narrow") == 0);
    check("ansi unicode at first", SendMessageW(h, CBEM_GETUNICODEFORMAT, 0, 0) != 0);
    SendMessageW(h, CBEM_SETUNICODEFORMAT, FALSE, 0);
    e = (HWND)SendMessageW(h, CBEM_GETEDITCONTROL, 0, 0);
    SetWindowTextW(e, L"narrow");
    ended = 0;
    SendMessageW(e, WM_KEYDOWN, VK_RETURN, 1);
    check("ansi notification", ended == 1 && !lstrcmpA(last_a.szText, "narrow") && last_a.iNewSelection == 0 &&
                                   last_a.iWhy == CBENF_RETURN);
    DestroyWindow(h);
}

static void edit(void) {
    COMBOBOXEXITEMW i = {0};
    WCHAR t[64] = {0};
    HWND h = make(CBS_DROPDOWN, 200), e = (HWND)SendMessageW(h, CBEM_GETEDITCONTROL, 0, 0);
    ShowWindow(top, SW_SHOWNOACTIVATE);
    insert(h, -1, L"alpha", 0, 0, 0, 10);
    insert(h, -1, L"beta", 0, 0, 0, 20);
    SendMessageW(h, CB_SETCURSEL, 0, 0);
    check("edit the item", says(h, L"alpha") && says(e, L"alpha"));
    check("edit unchanged", !SendMessageW(h, CBEM_HASEDITCHANGED, 0, 0));
    begun = ended = 0;
    SetFocus(top);
    SetFocus(h);
    check("edit focus", GetFocus() == e && begun == 1);
    SendMessageW(e, EM_SETSEL, 0, -1);
    SendMessageW(e, EM_REPLACESEL, FALSE, (LPARAM)L"BETA");
    check("edit changed", SendMessageW(h, CBEM_HASEDITCHANGED, 0, 0) && begun == 1);
    SendMessageW(e, WM_KEYDOWN, VK_RETURN, 1);
    check("edit RETURN", ended == 1 && last.iWhy == CBENF_RETURN && last.fChanged && last.iNewSelection == 1);
    check("edit its text", !lstrcmpW(last.szText, L"BETA") && last.hdr.hwndFrom == h && last.hdr.idFrom == 7);
    observe("the selection then", (int)SendMessageW(h, CB_GETCURSEL, 0, 0));
    check("edit no more changed", !SendMessageW(h, CBEM_HASEDITCHANGED, 0, 0));
    SendMessageW(e, EM_SETSEL, 0, -1);
    SendMessageW(e, EM_REPLACESEL, FALSE, (LPARAM)L"other");
    observe("CBEN_BEGINEDIT after RETURN and another text", begun);
    SendMessageW(e, WM_KEYDOWN, VK_RETURN, 1);
    check("edit no item", ended == 2 && last.iNewSelection == CB_ERR && says(h, L"other"));
    SendMessageW(h, CB_SETCURSEL, 0, 0);
    SendMessageW(e, EM_SETSEL, 0, -1);
    SendMessageW(e, EM_REPLACESEL, FALSE, (LPARAM)L"beta");
    SendMessageW(e, WM_KEYDOWN, VK_ESCAPE, 1);
    check("edit ESC", ended == 3 && last.iWhy == CBENF_ESCAPE);
    observe_text("the text after ESC", h);
    observe("  the selection", (int)SendMessageW(h, CB_GETCURSEL, 0, 0));
    observe("  CBEN_BEGINEDIT", begun);
    check("edit ESC leaves the text", !says(h, L"alpha"));
    SendMessageW(h, CB_SETCURSEL, 0, 0);
    SendMessageW(e, EM_SETSEL, 0, -1);
    SendMessageW(e, EM_REPLACESEL, FALSE, (LPARAM)L"beta");
    refuse = 1;
    SendMessageW(e, WM_KEYDOWN, VK_RETURN, 1);
    refuse = 0;
    observe("the selection of a refusal", (int)SendMessageW(h, CB_GETCURSEL, 0, 0));
    observe_text("  the text", h);
    SendMessageW(e, EM_REPLACESEL, FALSE, (LPARAM)L"x");
    ended = 0;
    SetFocus(top);
    observe("CBEN_ENDEDIT as the focus goes", ended);
    observe("  why", ended ? (int)last.iWhy : -1);
    /* The focus alone, and with a text typed. */
    SendMessageW(h, CB_SETCURSEL, 0, 0);
    begun = ended = 0;
    SetFocus(h);
    observe("the focus begins", begun);
    SetFocus(top);
    observe("  it goes, CBEN_ENDEDIT", ended);
    observe("  why", ended ? (int)last.iWhy : -1);
    begun = ended = 0;
    SetFocus(h);
    SendMessageW(e, WM_CHAR, 'z', 1);
    observe("a character typed begins", begun);
    observe("  changed", (int)SendMessageW(h, CBEM_HASEDITCHANGED, 0, 0));
    SetFocus(top);
    observe("  the focus goes, CBEN_ENDEDIT", ended);
    observe("  why", ended ? (int)last.iWhy : -1);

    i.mask = CBEIF_TEXT | CBEIF_IMAGE | CBEIF_LPARAM;
    i.iItem = -1;
    i.pszText = (WCHAR *)L"own";
    i.iImage = 1;
    i.lParam = 99;
    check("edit item -1", SendMessageW(h, CBEM_SETITEMW, 0, (LPARAM)&i) && says(e, L"own"));
    observe("the selection with it", (int)SendMessageW(h, CB_GETCURSEL, 0, 0));
    i.pszText = t;
    i.cchTextMax = 64;
    i.iImage = 0;
    i.lParam = 0;
    check("edit item -1 read", SendMessageW(h, CBEM_GETITEMW, 0, (LPARAM)&i) && !lstrcmpW(t, L"own") && i.iImage == 1);
    SendMessageW(h, CB_SETCURSEL, 1, 0);
    check("edit an item again", says(e, L"beta"));
    SetWindowTextW(h, L"set");
    check("edit WM_SETTEXT", says(e, L"set"));
    DestroyWindow(h);
}

/* The window messages of the last choice, in order. */
static void observe_commands(void) {
    int i;
    for (i = 0; i < n_codes; i++)
        observe("  command", codes[i]);
}

/* A choice in the dropped list by RETURN, by a click, and one refused. `h` is
 * the control, `c` its combo box and `keys` what gets the keys. */
static void dropped(const char *name, DWORD kind) {
    HWND h = make(kind, 200), c = (HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0), keys;
    COMBOBOXINFO info = {sizeof info};
    RECT r;
    BOOL list = kind == CBS_DROPDOWNLIST;
    put("observe the list of ");
    put(name);
    put("\r\n");
    insert(h, -1, L"alpha", 0, 0, 0, 10);
    insert(h, -1, L"beta", 0, 0, 0, 20);
    insert(h, -1, L"gamma", 0, 0, 0, 30);
    SendMessageW(h, CB_SETCURSEL, 0, 0);
    SetFocus(h);
    SendMessageW(c, CB_GETCOMBOBOXINFO, 0, (LPARAM)&info);
    keys = list ? c : info.hwndItem;
    check("dropped focus", GetFocus() == keys);
    begun = ended = commands = chosen = n_codes = 0;
    SendMessageW(h, CB_SHOWDROPDOWN, TRUE, 0);
    check("dropped", SendMessageW(h, CB_GETDROPPEDSTATE, 0, 0) != 0);
    check("dropped its command", commands && commander == h);
    observe("  CBEN_BEGINEDIT", begun);
    observe("  CBEN_ENDEDIT", ended);
    SendMessageW(info.hwndList, LB_SETCURSEL, 2, 0);
    SendMessageW(keys, WM_KEYDOWN, VK_RETURN, 1);
    observe("  after RETURN dropped", (int)SendMessageW(h, CB_GETDROPPEDSTATE, 0, 0));
    observe("  the selection", (int)SendMessageW(h, CB_GETCURSEL, 0, 0));
    observe_text("  the text", h);
    observe("  CBEN_ENDEDIT", ended);
    if (ended) {
        observe("  why", last.iWhy);
        observe("  its item", last.iNewSelection);
    }
    observe_commands();
    if (list) {
        check("dropped an item chosen", SendMessageW(h, CB_GETCURSEL, 0, 0) == 2 && chosen == 1);
        check("dropped no CBEN_ENDEDIT", ended == 0);
    }

    refuse = 1;
    ended = chosen = 0;
    SendMessageW(h, CB_SHOWDROPDOWN, TRUE, 0);
    SendMessageW(info.hwndList, LB_SETCURSEL, 0, 0);
    SendMessageW(keys, WM_KEYDOWN, VK_RETURN, 1);
    refuse = 0;
    observe("  asked for a refusal", ended);
    observe("  the selection refused", (int)SendMessageW(h, CB_GETCURSEL, 0, 0));
    observe("  the changes told", chosen);
    if (list)
        check("dropped not refused", SendMessageW(h, CB_GETCURSEL, 0, 0) == 0 && chosen == 1);

    SendMessageW(h, CB_SHOWDROPDOWN, TRUE, 0);
    ended = 0;
    SendMessageW(keys, WM_KEYDOWN, VK_ESCAPE, 1);
    observe("  after ESC dropped", (int)SendMessageW(h, CB_GETDROPPEDSTATE, 0, 0));
    if (list)
        check("dropped and closed", !SendMessageW(h, CB_GETDROPPEDSTATE, 0, 0));
    SendMessageW(h, CB_SHOWDROPDOWN, FALSE, 0);
    observe("  CBEN_ENDEDIT of a list closed", ended);

    ended = begun = chosen = n_codes = 0;
    SendMessageW(h, CB_SHOWDROPDOWN, TRUE, 0);
    SendMessageW(info.hwndList, LB_GETITEMRECT, 1, (LPARAM)&r);
    SendMessageW(info.hwndList, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(r.left + 20, (r.top + r.bottom) / 2));
    SendMessageW(info.hwndList, WM_LBUTTONUP, 0, MAKELPARAM(r.left + 20, (r.top + r.bottom) / 2));
    observe("  after a click dropped", (int)SendMessageW(h, CB_GETDROPPEDSTATE, 0, 0));
    observe("  the selection", (int)SendMessageW(h, CB_GETCURSEL, 0, 0));
    observe("  CBEN_BEGINEDIT", begun);
    observe("  CBEN_ENDEDIT", ended);
    observe_commands();
    SendMessageW(h, CB_SHOWDROPDOWN, FALSE, 0);
    DestroyWindow(h);
}

/* The same choice by RETURN in a combo box without the extended one. */
static void plain(DWORD kind) {
    HWND c = CreateWindowExW(0, L"ComboBox", NULL, WS_CHILD | WS_VISIBLE | WS_VSCROLL | kind, 10, 10, 200, 200, top,
                             (HMENU)7, GetModuleHandleW(NULL), NULL), keys;
    COMBOBOXINFO info = {sizeof info};
    observe("the list of a plain combo box, its style", (int)kind);
    SendMessageW(c, CB_ADDSTRING, 0, (LPARAM)L"alpha");
    SendMessageW(c, CB_ADDSTRING, 0, (LPARAM)L"beta");
    SendMessageW(c, CB_SETCURSEL, 0, 0);
    SetFocus(c);
    SendMessageW(c, CB_GETCOMBOBOXINFO, 0, (LPARAM)&info);
    keys = kind == CBS_DROPDOWN ? info.hwndItem : c;
    n_codes = 0;
    SendMessageW(c, CB_SHOWDROPDOWN, TRUE, 0);
    SendMessageW(info.hwndList, LB_SETCURSEL, 1, 0);
    SendMessageW(keys, WM_KEYDOWN, VK_RETURN, 1);
    observe("  after RETURN dropped", (int)SendMessageW(c, CB_GETDROPPEDSTATE, 0, 0));
    observe("  the selection", (int)SendMessageW(c, CB_GETCURSEL, 0, 0));
    observe_commands();
    SendMessageW(c, CB_SHOWDROPDOWN, FALSE, 0);
    DestroyWindow(c);
}

static void styles(void) {
    HWND h = make(CBS_DROPDOWN, 200), e = (HWND)SendMessageW(h, CBEM_GETEDITCONTROL, 0, 0);
    HIMAGELIST l = images(30), old;
    RECT with, without;
    int face = height(h), tall;
    observe("the face's height", face);
    insert(h, -1, L"alpha", 0, 0, 0, 10);
    check("styles none", SendMessageW(h, CBEM_GETEXTENDEDSTYLE, 0, 0) == 0);
    old = (HIMAGELIST)SendMessageW(h, CBEM_SETIMAGELIST, 0, (LPARAM)l);
    check("styles images", !old && (HIMAGELIST)SendMessageW(h, CBEM_GETIMAGELIST, 0, 0) == l);
    tall = height(h);
    observe("  with images of 30", tall);
    check("styles as high as they are", tall > face && tall >= 30);
    GetWindowRect(e, &with);
    check("styles set", SendMessageW(h, CBEM_SETEXTENDEDSTYLE, 0, CBES_EX_NOEDITIMAGEINDENT) == 0);
    GetWindowRect(e, &without);
    check("styles no room for an image", with.left - without.left >= 16);
    check("styles by a mask",
          SendMessageW(h, CBEM_SETEXTENDEDSTYLE, CBES_EX_CASESENSITIVE, CBES_EX_CASESENSITIVE | CBES_EX_NOEDITIMAGE) ==
              CBES_EX_NOEDITIMAGEINDENT);
    check("styles both",
          SendMessageW(h, CBEM_GETEXTENDEDSTYLE, 0, 0) == (CBES_EX_NOEDITIMAGEINDENT | CBES_EX_CASESENSITIVE));
    check("styles case", SendMessageW(h, CB_FINDSTRINGEXACT, -1, (LPARAM)L"Alpha") == CB_ERR &&
                             SendMessageW(h, CB_FINDSTRINGEXACT, -1, (LPARAM)L"alpha") == 0);
    SendMessageW(h, CBEM_SETEXTENDEDSTYLE, 0, CBES_EX_NOSIZELIMIT);
    SetWindowPos(h, NULL, 0, 0, 200, 12, SWP_NOMOVE | SWP_NOZORDER);
    check("styles smaller", height(h) == 12);
    SendMessageW(h, CBEM_SETEXTENDEDSTYLE, 0, CBES_EX_PATHWORDBREAKPROC);
    observe("the height without CBES_EX_NOSIZELIMIT", height(h));
    SetWindowPos(h, NULL, 0, 0, 200, 14, SWP_NOMOVE | SWP_NOZORDER);
    observe("  after another size", height(h));
    SetWindowTextW(e, L"C:\\one two\\three");
    SendMessageW(e, EM_SETSEL, 15, 15);
    check("styles a word of a path", SendMessageW(e, EM_GETWORDBREAKPROC, 0, 0) != 0);
    DestroyWindow(h);
    check("styles the list stays", ImageList_GetImageCount(l) == 2);
    ImageList_Destroy(l);
}

/* The first column of row `y` with colour `c`, -1 for none. */
static int find(HDC dc, int y, COLORREF c) {
    int x;
    for (x = 0; x < 200; x++)
        if (GetPixel(dc, x, y) == c)
            return x;
    return -1;
}

/* A press that waits for the mouse gets a move and a release after 0.7 seconds
 * and ESC after 1.4; the program ends after 5, or after 40 of anything. */
static volatile LONG pressing;
static HWND pressed;

static void end_press(void) {
    POINT away = {120, 60};
    ClientToScreen(pressed, &away);
    SetCursorPos(away.x, away.y);
    PostMessageW(pressed, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(120, 60));
    PostMessageW(pressed, WM_LBUTTONUP, 0, MAKELPARAM(120, 60));
}

static DWORD WINAPI watch(void *unused) {
    DWORD start = GetTickCount();
    LONG now, before = 0;
    int waited = 0;
    (void)unused;
    while ((now = pressing) >= 0) {
        waited = now && now == before ? waited + 1 : 0;
        before = now;
        if (waited == 70) {
            put("observe the press waits for the mouse\r\n");
            end_press();
        } else if (waited == 140) {
            put("observe the press waits for ESC\r\n");
            PostMessageW(pressed, WM_KEYDOWN, VK_ESCAPE, 1);
        } else if (waited == 500 || GetTickCount() - start > 40000) {
            put(waited ? "observe the press never ends\r\nFAILED\r\n" : "observe the program is stuck here\r\nFAILED\r\n");
            ExitProcess(99);
        }
        Sleep(10);
    }
    return 0;
}

static void pump(void) {
    MSG m;
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE))
        DispatchMessageW(&m);
}

static void press(HWND c, LONG which) {
    pressed = c;
    drags = 0;
    InterlockedExchange(&pressing, which);
    SendMessageW(c, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(8, 10));
    InterlockedExchange(&pressing, 0);
    observe("a press returned", which);
    observe("  CBEN_DRAGBEGIN by then", drags);
    pump();
}

static void paint(void) {
    HWND h = make(CBS_DROPDOWNLIST, 200), c;
    HIMAGELIST l = images(16);
    HDC dc;
    COMBOBOXINFO info = {sizeof info};
    RECT r;
    int y, red, green;
    insert(h, -1, L"alpha", 0, 1, 0, 10);
    insert(h, -1, L"beta", 0, 1, 3, 20);
    SendMessageW(h, CBEM_SETIMAGELIST, 0, (LPARAM)l);
    SendMessageW(h, CB_SETCURSEL, 1, 0);
    ShowWindow(top, SW_SHOWNOACTIVATE);
    SetFocus(top);
    UpdateWindow(h);
    RedrawWindow(h, NULL, NULL, RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN);
    dc = GetDC((HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0));
    y = height(h) / 2;
    green = find(dc, y, RGB(0, 255, 0));
    red = find(dc, y, RGB(255, 0, 0));
    ReleaseDC((HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0), dc);
    check("paint an image", green >= 0 || red >= 0);
    observe("the face shows the selected image", green >= 0);
    observe("where", green >= 0 ? green : red);
    SendMessageW((HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0), CB_GETCOMBOBOXINFO, 0, (LPARAM)&info);
    observe("  its item's left edge", info.rcItem.left);
    SendMessageW(h, CB_SHOWDROPDOWN, TRUE, 0);
    UpdateWindow(info.hwndList);
    dc = GetDC(info.hwndList);
    SendMessageW(info.hwndList, LB_GETITEMRECT, 0, (LPARAM)&r);
    red = find(dc, (r.top + r.bottom) / 2, RGB(255, 0, 0));
    SendMessageW(info.hwndList, LB_GETITEMRECT, 1, (LPARAM)&r);
    green = find(dc, (r.top + r.bottom) / 2, RGB(0, 255, 0));
    ReleaseDC(info.hwndList, dc);
    check("paint the list's image", red >= 0);
    check("paint the selected one's", green >= 0);
    observe("an image without an indent", red);
    observe("  with one of 3", green);
    check("paint the indent", green > red);
    SendMessageW(h, CB_SHOWDROPDOWN, FALSE, 0);
    DestroyWindow(h);

    h = make(CBS_DROPDOWN, 200);
    insert(h, -1, L"alpha", 0, 0, 0, 10);
    SendMessageW(h, CBEM_SETIMAGELIST, 0, (LPARAM)l);
    SendMessageW(h, CB_SETCURSEL, 0, 0);
    RedrawWindow(h, NULL, NULL, RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN);
    dc = GetDC((HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0));
    red = find(dc, height(h) / 2, RGB(255, 0, 0));
    ReleaseDC((HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0), dc);
    observe("beside the edit control", red);
    check("paint beside the edit control", red >= 0 && red < 10);
    c = (HWND)SendMessageW(h, CBEM_GETCOMBOCONTROL, 0, 0);
    /* The release waits in the queue; then a move does as well; then nothing. */
    PostMessageW(c, WM_LBUTTONUP, 0, MAKELPARAM(8, 10));
    press(c, 1);
    check("paint a press is no drag", !drags);
    PostMessageW(c, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(60, 10));
    PostMessageW(c, WM_LBUTTONUP, 0, MAKELPARAM(60, 10));
    press(c, 2);
    observe("CBEN_DRAGBEGIN of a move that waited", drags);
    press(c, 3);
    observe("CBEN_DRAGBEGIN of the press alone", drags);
    if (!drags) {
        end_press();
        pump();
    }
    check("paint dragged", drags == 1 && !lstrcmpW(drag.szText, L"alpha") && GetCapture() != c);
    observe("the item dragged", drag.iItemid);
    DestroyWindow(h);
    ImageList_Destroy(l);
}

void entry(void) {
    WNDCLASSW wc = {0};
    HANDLE thread;
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"m11_comboex";
    RegisterClassW(&wc);
    top = CreateWindowExW(0, wc.lpszClassName, NULL, WS_POPUP, 0, 0, 400, 300, NULL, NULL, wc.hInstance, NULL);
    thread = CreateThread(NULL, 0, watch, NULL, 0, NULL);
    class_part();
    items();
    given();
    ansi();
    edit();
    dropped("CBS_DROPDOWNLIST", CBS_DROPDOWNLIST);
    dropped("CBS_DROPDOWN", CBS_DROPDOWN);
    plain(CBS_DROPDOWNLIST);
    plain(CBS_DROPDOWN);
    styles();
    paint();
    InterlockedExchange(&pressing, -1);
    WaitForSingleObject(thread, INFINITE);
    CloseHandle(thread);
    DestroyWindow(top);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
