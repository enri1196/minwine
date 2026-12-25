// level: kernel32-only
// link: user32
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1235): the keys of a combo box, in its edit control too.
//
//   DROPDOWNLIST, DROPDOWN   F4, ALT+UP and ALT+DOWN, the arrows and the page
//                            keys, RETURN and ESC, with the list open and closed
//   SIMPLE                   the arrows and the page keys
//   extended                 CB_SETEXTENDEDUI
//   passed                   WM_KEYDOWN and WM_CHAR sent to the combo box
//   dialog                   WM_GETDLGCODE, RETURN and ESC by IsDialogMessage
//   edit                     an edit control that is in no combo box
//
// Self-checking, from Learn ("Combo Box Features", "About Combo Boxes",
// CB_SETEXTENDEDUI, CBN_*) and native keyboard probe runs r3 and r4 (cc-combo-*,
// docs/m9-evidence), whose combo box was a drop-down list. Inferred, though
// checked here: that RETURN, ESC, the page keys and ALT with an arrow do in the
// edit control of a DROPDOWN what they do in a drop-down list, and that RETURN
// and ESC are not the dialog's while the list is open. The "observe" lines give
// each step's return value, the state after it and the CBN_* codes in order, for
// a run on Windows. The keys are messages, with ALT set in the key state; no step
// needs the foreground.

#include <windows.h>
#include "nocrt32.h"

static HANDLE out;
static int fails, buttons[3], seen;
static HWND top, c, e, list, keys;
static char told[96];
static const char *part;
static WNDPROC edit_before;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(part);
    put(" ");
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static void observe(const char *name, int v) {
    char line[128];
    wsprintfA(line, "observe %s %s 0x%x\r\n", part, name, v);
    put(line);
}

/* The combo box is 7; the dialog's buttons are IDOK and IDCANCEL. */
static void command(WPARAM w, LPARAM l) {
    if (LOWORD(w) == 7 && (HWND)l == c && lstrlenA(told) < 80)
        wsprintfA(told + lstrlenA(told), told[0] ? " %d" : "%d", HIWORD(w));
    else if (LOWORD(w) == IDOK || LOWORD(w) == IDCANCEL)
        buttons[LOWORD(w)]++;
}

static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_COMMAND)
        command(w, l);
    return DefWindowProcW(h, m, w, l);
}

static INT_PTR CALLBACK dialog_proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    (void)h;
    if (m == WM_COMMAND)
        command(w, l);
    return FALSE;
}

static int selection(void) {
    return (int)SendMessageW(c, CB_GETCURSEL, 0, 0);
}

static BOOL dropped(void) {
    return SendMessageW(c, CB_GETDROPPEDSTATE, 0, 0) != 0;
}

static BOOL says(const WCHAR *want) {
    WCHAR t[32] = {0};
    GetWindowTextW(c, t, 32);
    return lstrcmpW(t, want) == 0;
}

static void state(const char *name, LRESULT r) {
    WCHAR t[32] = {0};
    char line[256];
    DWORD from = 0, to = 0;
    GetWindowTextW(c, t, 32);
    if (e)
        SendMessageW(e, EM_GETSEL, (WPARAM)&from, (LPARAM)&to);
    wsprintfA(line, "observe %s %s: returned %d, dropped %d, selection %d, text '%ls' %d-%d, told '%s'\r\n", part, name,
              (int)r, dropped(), selection(), t, (int)from, (int)to, told);
    put(line);
}

static LRESULT give(const char *name, HWND h, UINT m, WPARAM w, LPARAM l) {
    LRESULT r;
    told[0] = 0;
    r = SendMessageW(h, m, w, l);
    state(name, r);
    return r;
}

static void key(const char *name, WPARAM vk) {
    give(name, keys, WM_KEYDOWN, vk, 1);
}

static void alt(const char *name, WPARAM vk) {
    BYTE k[256] = {0};
    k[VK_MENU] = 0x80;
    SetKeyboardState(k);
    give(name, keys, WM_SYSKEYDOWN, vk, 0x20000001);
    k[VK_MENU] = 0;
    SetKeyboardState(k);
}

/* What the parent was told, and whether the list is open. */
static BOOL is(BOOL open, int sel, const char *codes) {
    return dropped() == open && selection() == sel && lstrcmpA(told, codes) == 0;
}

static void make(HWND parent, DWORD kind) {
    static const WCHAR *const items[] = {L"alpha", L"beta", L"delta", L"gamma"};
    COMBOBOXINFO info = {sizeof info};
    int i;
    c = CreateWindowExW(0, L"ComboBox", NULL, WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_AUTOHSCROLL | kind, 10,
                        10, 200, 200, parent, (HMENU)7, GetModuleHandleW(NULL), NULL);
    for (i = 0; i < 4; i++)
        SendMessageW(c, CB_ADDSTRING, 0, (LPARAM)items[i]);
    SendMessageW(c, CB_SETCURSEL, 0, 0);
    SendMessageW(c, CB_GETCOMBOBOXINFO, 0, (LPARAM)&info);
    list = info.hwndList;
    e = kind == CBS_DROPDOWNLIST ? NULL : info.hwndItem;
    keys = e ? e : c;
    SetFocus(c);
    check("focus", GetFocus() == keys);
}

/* The two kinds that drop: the same keys do the same. */
static void drops(const char *name, DWORD kind) {
    part = name;
    make(top, kind);
    key("F4", VK_F4);
    check("F4 opens", is(TRUE, 0, "7"));
    key("F4 again", VK_F4);
    check("F4 closes", is(FALSE, 0, "9 8"));
    alt("ALT+DOWN", VK_DOWN);
    check("ALT+DOWN opens", is(TRUE, 0, "7"));
    alt("ALT+UP", VK_UP);
    check("ALT+UP closes", is(FALSE, 0, "9 8"));
    alt("ALT+UP again", VK_UP);
    SendMessageW(c, CB_SHOWDROPDOWN, FALSE, 0);

    key("DOWN closed", VK_DOWN);
    check("DOWN selects", is(FALSE, 1, "9 1") && says(L"beta"));
    key("UP closed", VK_UP);
    check("UP selects", is(FALSE, 0, "9 1") && says(L"alpha"));
    key("UP at the first", VK_UP);
    check("UP at the first tells nothing", is(FALSE, 0, ""));
    key("PAGE DOWN closed", VK_NEXT);
    key("PAGE UP closed", VK_PRIOR);
    key("END closed", VK_END);
    key("HOME closed", VK_HOME);
    key("RIGHT closed", VK_RIGHT);
    key("LEFT closed", VK_LEFT);
    SendMessageW(c, CB_SETCURSEL, 0, 0);
    key("RETURN closed", VK_RETURN);
    check("RETURN closed tells nothing", is(FALSE, 0, ""));
    key("ESC closed", VK_ESCAPE);
    check("ESC closed tells nothing", is(FALSE, 0, ""));

    SendMessageW(c, CB_SHOWDROPDOWN, TRUE, 0);
    key("DOWN open", VK_DOWN);
    check("DOWN open selects", is(TRUE, 1, "1") && says(L"beta"));
    key("RETURN open", VK_RETURN);
    check("RETURN closes", is(FALSE, 1, "9 8") && says(L"beta"));
    SendMessageW(c, CB_SHOWDROPDOWN, TRUE, 0);
    key("DOWN open", VK_DOWN);
    key("ESC open", VK_ESCAPE);
    check("ESC closes", is(FALSE, 2, "10 8"));
    SendMessageW(c, CB_SETCURSEL, 0, 0);
    SendMessageW(c, CB_SHOWDROPDOWN, TRUE, 0);
    key("PAGE DOWN open", VK_NEXT);
    key("PAGE UP open", VK_PRIOR);
    key("END open", VK_END);
    key("HOME open", VK_HOME);
    key("RIGHT open", VK_RIGHT);
    key("LEFT open", VK_LEFT);
    key("TAB open", VK_TAB);
    SendMessageW(c, CB_SHOWDROPDOWN, FALSE, 0);

    /* The list's selection moved without a key, as the mouse does over it. */
    SendMessageW(c, CB_SETCURSEL, 0, 0);
    SendMessageW(c, CB_SHOWDROPDOWN, TRUE, 0);
    SendMessageW(list, LB_SETCURSEL, 3, 0);
    key("RETURN on another item", VK_RETURN);
    check("RETURN takes it", !dropped() && selection() == 3 && says(L"gamma"));
    SendMessageW(c, CB_SETCURSEL, 0, 0);
    SendMessageW(c, CB_SHOWDROPDOWN, TRUE, 0);
    SendMessageW(list, LB_SETCURSEL, 3, 0);
    key("ESC on another item", VK_ESCAPE);
    check("ESC does not", is(FALSE, 0, "10 8") && says(L"alpha"));

    if (e) {
        SetWindowTextW(c, L"gam");
        state("a text that is no item", 0);
        key("F4 with it", VK_F4);
        key("RETURN with it", VK_RETURN);
        check("RETURN keeps the text", !dropped() && says(L"gam"));
        key("DOWN with it", VK_DOWN);
        SendMessageW(e, EM_SETSEL, 0, -1);
        give("a character", e, WM_CHAR, 'z', 1);
    }

    told[0] = 0;
    SendMessageW(c, CB_SHOWDROPDOWN, TRUE, 0);
    SetFocus(top);
    state("the focus goes with the list open", 0);
    check("the focus closes it", !dropped());
    DestroyWindow(c);
}

static void simple(void) {
    part = "SIMPLE";
    make(top, CBS_SIMPLE);
    key("DOWN", VK_DOWN);
    /* Learn, CBN_SELENDOK: immediately before every CBN_SELCHANGE. */
    check("DOWN selects", selection() == 1 && !lstrcmpA(told, "9 1") && says(L"beta"));
    key("UP", VK_UP);
    check("UP selects", selection() == 0 && !lstrcmpA(told, "9 1") && says(L"alpha"));
    key("PAGE DOWN", VK_NEXT);
    key("PAGE UP", VK_PRIOR);
    key("END", VK_END);
    key("HOME", VK_HOME);
    key("F4", VK_F4);
    check("F4 opens nothing", !dropped() && !told[0]);
    alt("ALT+DOWN", VK_DOWN);
    key("RETURN", VK_RETURN);
    check("RETURN tells nothing", !told[0]);
    key("ESC", VK_ESCAPE);
    check("ESC tells nothing", !told[0]);
    check("no extended user interface", SendMessageW(c, CB_SETEXTENDEDUI, TRUE, 0) == CB_ERR);
    check("still none", !SendMessageW(c, CB_GETEXTENDEDUI, 0, 0));
    told[0] = 0;
    SetFocus(top);
    state("the focus goes", 0);
    /* Learn, CBN_SELENDCANCEL: not sent for this style. */
    check("no CBN_SELENDCANCEL", !lstrcmpA(told, "4"));
    DestroyWindow(c);
}

static void extended(const char *name, DWORD kind) {
    part = name;
    make(top, kind);
    give("a turn of the wheel", c, WM_MOUSEWHEEL, MAKEWPARAM(0, -WHEEL_DELTA), MAKELPARAM(20, 20));
    SendMessageW(c, CB_SETCURSEL, 0, 0);
    check("none at first", !SendMessageW(c, CB_GETEXTENDEDUI, 0, 0));
    check("set", SendMessageW(c, CB_SETEXTENDEDUI, TRUE, 0) == CB_OKAY && SendMessageW(c, CB_GETEXTENDEDUI, 0, 0) == 1);
    key("F4", VK_F4);
    check("F4 is disabled", is(FALSE, 0, ""));
    give("a turn of the wheel", c, WM_MOUSEWHEEL, MAKEWPARAM(0, -WHEEL_DELTA), MAKELPARAM(20, 20));
    check("the wheel does nothing", is(FALSE, 0, ""));
    key("UP", VK_UP);
    SendMessageW(c, CB_SHOWDROPDOWN, FALSE, 0);
    key("DOWN", VK_DOWN);
    check("DOWN opens", is(TRUE, 0, "7"));
    key("DOWN again", VK_DOWN);
    key("F4 open", VK_F4);
    check("F4 closes nothing", dropped() && !told[0]);
    alt("ALT+UP", VK_UP);
    SendMessageW(c, CB_SHOWDROPDOWN, FALSE, 0);
    alt("ALT+DOWN", VK_DOWN);
    SendMessageW(c, CB_SHOWDROPDOWN, FALSE, 0);
    check("unset", SendMessageW(c, CB_SETEXTENDEDUI, FALSE, 0) == CB_OKAY && !SendMessageW(c, CB_GETEXTENDEDUI, 0, 0));
    key("F4 again", VK_F4);
    check("F4 opens", dropped());
    DestroyWindow(c);
}

static LRESULT CALLBACK watched(HWND h, UINT m, WPARAM w, LPARAM l) {
    seen += m == WM_KEYDOWN || m == WM_CHAR;
    return CallWindowProcW(edit_before, h, m, w, l);
}

static void passed(void) {
    part = "passed";
    make(top, CBS_DROPDOWN);
    edit_before = (WNDPROC)SetWindowLongPtrW(e, GWLP_WNDPROC, (LONG_PTR)watched);
    seen = 0;
    give("DOWN", c, WM_KEYDOWN, VK_DOWN, 1);
    check("a key to the edit control", seen == 1);
    check("and from it to the list", selection() == 1);
    SendMessageW(c, CB_SETEDITSEL, 0, MAKELPARAM(0, 0));
    give("RIGHT", c, WM_KEYDOWN, VK_RIGHT, 1);
    give("a character", c, WM_CHAR, 'x', 1);
    check("a character to the edit control", seen == 3);
    give("F4", c, WM_KEYDOWN, VK_F4, 1);
    give("RETURN", c, WM_KEYDOWN, VK_RETURN, 1);
    observe("keys seen", seen);
    DestroyWindow(c);
}

/* One key through IsDialogMessage, and what it leaves in the queue. */
static BOOL by_dialog(const char *name, HWND dialog, WPARAM vk) {
    MSG m = {0};
    BOOL r;
    m.hwnd = keys;
    m.message = WM_KEYDOWN;
    m.wParam = vk;
    m.lParam = 1;
    told[0] = 0;
    buttons[IDOK] = buttons[IDCANCEL] = 0;
    r = IsDialogMessageW(dialog, &m);
    while (PeekMessageW(&m, NULL, WM_KEYFIRST, WM_KEYLAST, PM_REMOVE))
        if (!IsDialogMessageW(dialog, &m))
            DispatchMessageW(&m);
    state(name, r);
    observe("  IDOK", buttons[IDOK]);
    observe("  IDCANCEL", buttons[IDCANCEL]);
    return r;
}

static int code(WPARAM vk) {
    MSG m = {0};
    m.hwnd = keys;
    m.message = WM_KEYDOWN;
    m.wParam = vk;
    m.lParam = 1;
    return (int)SendMessageW(keys, WM_GETDLGCODE, vk, vk ? (LPARAM)&m : 0);
}

static void dialog(const char *name, DWORD kind) {
    static const DWORD template[8] = {WS_POPUP | WS_CAPTION, 0};
    HINSTANCE inst = GetModuleHandleW(NULL);
    int plain = kind == CBS_DROPDOWNLIST ? 0x81 : 0x89;
    HWND d = CreateDialogIndirectParamW(inst, (const DLGTEMPLATE *)template, top, dialog_proc, 0);
    part = name;
    check("there", d != NULL);
    SetWindowPos(d, NULL, 0, 0, 300, 300, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    make(d, kind);
    CreateWindowExW(0, L"Button", L"OK", WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON, 10, 220, 60, 24, d,
                    (HMENU)IDOK, inst, NULL);
    CreateWindowExW(0, L"Button", L"Cancel", WS_CHILD | WS_VISIBLE | WS_TABSTOP, 80, 220, 60, 24, d, (HMENU)IDCANCEL, inst,
                    NULL);
    SendMessageW(d, DM_SETDEFID, IDOK, 0);

    check("WM_GETDLGCODE", code(0) == plain);
    observe("WM_GETDLGCODE of RETURN", code(VK_RETURN));
    observe("WM_GETDLGCODE of ESC", code(VK_ESCAPE));
    by_dialog("RETURN closed", d, VK_RETURN);
    check("RETURN is the default button's", buttons[IDOK] == 1 && !buttons[IDCANCEL]);
    by_dialog("ESC closed", d, VK_ESCAPE);
    check("ESC is Cancel's", buttons[IDCANCEL] == 1 && !buttons[IDOK]);

    SendMessageW(c, CB_SHOWDROPDOWN, TRUE, 0);
    observe("WM_GETDLGCODE open", code(0));
    observe("WM_GETDLGCODE open of RETURN", code(VK_RETURN));
    observe("WM_GETDLGCODE open of ESC", code(VK_ESCAPE));
    observe("WM_GETDLGCODE open of TAB", code(VK_TAB));
    observe("WM_GETDLGCODE open of F4", code(VK_F4));
    by_dialog("DOWN open", d, VK_DOWN);
    check("DOWN is the list's", is(TRUE, 1, "1"));
    by_dialog("RETURN open", d, VK_RETURN);
    check("RETURN is the list's", is(FALSE, 1, "9 8") && !buttons[IDOK] && !buttons[IDCANCEL]);
    SendMessageW(c, CB_SHOWDROPDOWN, TRUE, 0);
    by_dialog("ESC open", d, VK_ESCAPE);
    check("ESC is the list's", is(FALSE, 1, "10 8") && !buttons[IDOK] && !buttons[IDCANCEL]);
    by_dialog("ESC again", d, VK_ESCAPE);
    check("ESC again is Cancel's", buttons[IDCANCEL] == 1);
    SetFocus(c);
    by_dialog("TAB", d, VK_TAB);
    observe("the focus after TAB", GetDlgCtrlID(GetFocus()));
    check("TAB goes on", GetFocus() == GetDlgItem(d, IDOK));
    check("the next one", GetNextDlgTabItem(d, keys, FALSE) == GetDlgItem(d, IDOK));
    check("the previous one", GetNextDlgTabItem(d, keys, TRUE) == GetDlgItem(d, IDCANCEL));
    DestroyWindow(d);
}

static void edit(void) {
    static const WPARAM own[] = {VK_RETURN, VK_ESCAPE, VK_F4, VK_UP, VK_DOWN, VK_PRIOR, VK_NEXT};
    WCHAR t[32] = {0};
    DWORD from = 0, to = 0;
    int i;
    part = "edit";
    keys = CreateWindowExW(0, L"Edit", L"text", WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL, 10, 10, 200, 24, top, (HMENU)7,
                           GetModuleHandleW(NULL), NULL);
    SendMessageW(keys, EM_SETSEL, 2, 2);
    for (i = 0; i < 7; i++)
        SendMessageW(keys, WM_KEYDOWN, own[i], 1);
    SendMessageW(keys, WM_SYSKEYDOWN, VK_DOWN, 0x20000001);
    GetWindowTextW(keys, t, 32);
    SendMessageW(keys, EM_GETSEL, (WPARAM)&from, (LPARAM)&to);
    check("its text stays", !lstrcmpW(t, L"text"));
    observe("its caret", (int)to);
    check("WM_GETDLGCODE", code(0) == 0x89 && code(VK_RETURN) == 0x89 && code(VK_ESCAPE) == 0x89);
    DestroyWindow(keys);
}

void entry(void) {
    WNDCLASSW wc = {0};
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"m11_combo_keys";
    RegisterClassW(&wc);
    top = CreateWindowExW(0, wc.lpszClassName, NULL, WS_POPUP, 0, 0, 400, 300, NULL, NULL, wc.hInstance, NULL);
    ShowWindow(top, SW_SHOWNOACTIVATE);
    drops("DROPDOWNLIST", CBS_DROPDOWNLIST);
    drops("DROPDOWN", CBS_DROPDOWN);
    simple();
    extended("extended DROPDOWNLIST", CBS_DROPDOWNLIST);
    extended("extended DROPDOWN", CBS_DROPDOWN);
    passed();
    dialog("dialog DROPDOWNLIST", CBS_DROPDOWNLIST);
    dialog("dialog DROPDOWN", CBS_DROPDOWN);
    edit();
    DestroyWindow(top);
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
