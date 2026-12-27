// level: kernel32-only
// link: user32 gdi32
// M11 (D1314): the menu and dialog calls of user32 that take a template or a
// flag word: LoadMenuIndirect, ChangeMenu, HiliteMenuItem, the menus' help
// identifiers, the AorW dialog functions, and the two exports without a
// suffix, TranslateAccelerator and IsDialogMessage.
//
// Self-checking. Each scenario comes from the function's page on Microsoft
// Learn, the templates from "Menu Resources" and "Dialog Box Resources";
// ChangeMenu has no page (its flags are winuser.h's), and the AorW functions
// have phnt's declaration only: what that leaves open is marked "inferred".

#include "m11_b_p12.h"

// MENUITEMTEMPLATEHEADER, then a popup "File" of one item, and "Help".
static const WORD plain[] = {0, 0, MF_POPUP, 'F', 'i', 'l', 'e', 0, MF_END | MF_GRAYED, 101, 'O', 'p', 'e', 'n', 0, MF_END, 102, 'H', 'e', 'l', 'p', 0};
// The extended form, without a help identifier: one checked item.
static const WORD extended[] = {1, 4, 0, 0, 0, 0, MFS_CHECKED, 0, 7, 0, 0x80, 'S', 'i', 'x', 0, 0};

static BOOL is_item(HMENU m, UINT at, UINT id, const char *text) {
    char s[32] = "";
    GetMenuStringA(m, at, s, sizeof s, MF_BYPOSITION);
    return GetMenuItemID(m, at) == id && !lstrcmpA(s, text);
}

static void templates(void) {
    HMENU m = LoadMenuIndirectW(plain), a = LoadMenuIndirectA(plain);
    HMENU file = GetSubMenu(m, 0);
    check("LoadMenuIndirectW", GetMenuItemCount(m) == 2 && file && is_item(m, 1, 102, "Help") && GetMenuItemCount(file) == 1 && is_item(file, 0, 101, "Open") &&
                                   GetMenuState(file, 101, MF_BYCOMMAND) & MF_GRAYED);
    check("LoadMenuIndirectA has the same strings", GetMenuItemCount(a) == 2 && is_item(a, 1, 102, "Help"));
    HMENU x = LoadMenuIndirectW(extended);
    check("an extended template", GetMenuItemCount(x) == 1 && is_item(x, 0, 7, "Six") && GetMenuState(x, 7, MF_BYCOMMAND) & MF_CHECKED);
    WORD bad[] = {9, 0, MF_END, 1, 'a', 0};
    SetLastError(0);
    minwine_own("a version there is not", !LoadMenuIndirectW(bad) && GetLastError());

    // The template ends where the memory does.
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    BYTE *two = VirtualAlloc(NULL, 2 * si.dwPageSize, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(two, si.dwPageSize, MEM_COMMIT, PAGE_READWRITE);
    WORD *at = (WORD *)(two + si.dwPageSize - sizeof plain);
    for (UINT i = 0; i < sizeof plain / 2; i++) at[i] = plain[i];
    HMENU e = LoadMenuIndirectW(at);
    check("a template at the end of its memory", GetMenuItemCount(e) == 2);
    VirtualFree(two, 0, MEM_RELEASE);

    check("no help identifier", GetMenuContextHelpId(m) == 0);
    check("SetMenuContextHelpId", SetMenuContextHelpId(m, 77) && GetMenuContextHelpId(m) == 77 && GetMenuContextHelpId(file) == 0);
    SetLastError(0);
    check("a menu that is none", !SetMenuContextHelpId((HMENU)(UINT_PTR)0x1234, 1) && GetLastError() == ERROR_INVALID_MENU_HANDLE);

    HWND w = CreateWindowExW(0, L"p12.menus", L"", WS_OVERLAPPEDWINDOW, 0, 0, 200, 100, HWND_MESSAGE, NULL, NULL, NULL);
    check("HiliteMenuItem by position", HiliteMenuItem(w, m, 1, MF_BYPOSITION | MF_HILITE) && GetMenuState(m, 102, MF_BYCOMMAND) & MF_HILITE);
    check("MF_UNHILITE", HiliteMenuItem(w, m, 102, MF_BYCOMMAND | MF_UNHILITE) && !(GetMenuState(m, 102, MF_BYCOMMAND) & MF_HILITE));
    // TRUE all the same (native run r2, D1419).
    check("no such item to highlight", HiliteMenuItem(w, m, 9, MF_BYPOSITION | MF_HILITE));
    DestroyWindow(w);
    DestroyMenu(m), DestroyMenu(a), DestroyMenu(x), DestroyMenu(e);
}

static void change(void) {
    HMENU m = CreateMenu();
    check("ChangeMenuA appends", ChangeMenuA(m, 0, "one", 1, MF_APPEND) && ChangeMenuW(m, 0, L"three", 3, MF_APPEND) && is_item(m, 0, 1, "one") && is_item(m, 1, 3, "three"));
    check("ChangeMenuW inserts before the item", ChangeMenuW(m, 3, L"two", 2, MF_INSERT) && GetMenuItemCount(m) == 3 && is_item(m, 1, 2, "two"));
    check("ChangeMenuA changes the item", ChangeMenuA(m, 1, "ten", 10, MF_CHANGE) && is_item(m, 0, 10, "ten"));
    check("ChangeMenuW deletes by position", ChangeMenuW(m, 2, NULL, 0, MF_DELETE | MF_BYPOSITION) && GetMenuItemCount(m) == 2);
    HMENU sub = CreatePopupMenu();
    ChangeMenuW(m, 0, L"sub", (UINT)(UINT_PTR)sub, MF_APPEND | MF_POPUP);
    check("MF_REMOVE keeps the submenu", GetSubMenu(m, 2) == sub && ChangeMenuW(m, 2, NULL, 0, MF_REMOVE | MF_BYPOSITION) && GetMenuItemCount(m) == 2 && IsMenu(sub));
    check("an item there is not", !ChangeMenuW(m, 99, NULL, 0, MF_DELETE));
    DestroyMenu(sub);
    DestroyMenu(m);
}

static BOOL unicode;
static INT_PTR CALLBACK dialog(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    // The A forms' procedure gets its strings in bytes.
    if (m == WM_SETTEXT) unicode = *(const WCHAR *)lp == L'x';
    if (m != WM_INITDIALOG) return FALSE;
    SetWindowTextW(h, L"xy");
    if (lp) EndDialog(h, lp);
    return TRUE;
}

static UINT command;
static LRESULT CALLBACK keys(HWND h, UINT m, WPARAM wp, LPARAM lp) {
    if (m == WM_COMMAND) command = (UINT)wp;
    return DefWindowProcW(h, m, wp, lp);
}

typedef HWND(WINAPI *CREATE)(HINSTANCE, LPCDLGTEMPLATEW, HWND, DLGPROC, LPARAM, ULONG);
typedef INT_PTR(WINAPI *BOX)(HINSTANCE, LPCDLGTEMPLATEW, HWND, DLGPROC, LPARAM, ULONG);

static void dialogs(void) {
    // An empty dialog of no menu, class or title.
    static const struct {
        DLGTEMPLATE t;
        WORD none[4];
    } t = {{WS_POPUP, 0, 0, 0, 0, 50, 20}, {0}};
    CREATE create = USER32(CREATE, "CreateDialogIndirectParamAorW");
    BOX run = USER32(BOX, "DialogBoxIndirectParamAorW");
    HWND d = create(NULL, &t.t, NULL, dialog, 0, 0);
    check("CreateDialogIndirectParamAorW: a W dialog", d && unicode);
    DestroyWindow(d);
    d = create(NULL, &t.t, NULL, dialog, 0, 2);
    // Inferred: that the bit is the ANSI one.
    check("CreateDialogIndirectParamAorW: an A dialog", d && !unicode);

    BOOL(WINAPI * is_dialog)(HWND, LPMSG) = USER32(BOOL(WINAPI *)(HWND, LPMSG), "IsDialogMessage");
    MSG g = {d, WM_NULL, 0, 0};
    check("IsDialogMessage", is_dialog(d, &g));
    g.hwnd = NULL;
    check("IsDialogMessage of another window's", !is_dialog(d, &g));
    DestroyWindow(d);
    check("DialogBoxIndirectParamAorW", run(NULL, &t.t, NULL, dialog, 42, 0) == 42 && unicode && run(NULL, &t.t, NULL, dialog, 43, 2) == 43 && !unicode);

    int(WINAPI * translate)(HWND, HACCEL, LPMSG) = USER32(int(WINAPI *)(HWND, HACCEL, LPMSG), "TranslateAccelerator");
    ACCEL e = {FVIRTKEY, VK_F7, 55};
    HACCEL table = CreateAcceleratorTableW(&e, 1);
    HWND w = CreateWindowExW(0, L"p12.menus", L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, NULL, NULL);
    MSG k = {w, WM_KEYDOWN, VK_F7, 1};
    check("TranslateAccelerator", translate(w, table, &k) && command == MAKELONG(55, 1));
    k.wParam = VK_F8;
    check("TranslateAccelerator: another key", !translate(w, table, &k));
    DestroyAcceleratorTable(table);
    DestroyWindow(w);
}

void entry(void) {
    begin();
    reg(L"p12.menus", keys);
    templates();
    change();
    dialogs();
    end();
}
