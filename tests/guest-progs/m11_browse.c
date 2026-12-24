// level: kernel32-only
// link: user32 shell32 ole32
//
// M11 (D1127): SHBrowseForFolder, which the Browse button of an NSIS installer
// opens, and the functions that make an ID list from a path. Self-checking
// against documented Windows behaviour (the case has `oracle = no`): it prints
// "FAIL <check>" for each check that does not hold and exits with the number
// of failures. `m11_wow64_browse` is the same program built for x86.
//
//   parse     SHParseDisplayName and ILCreateFromPathA/W
//   select    the callback's selection, its ID list, the answer
//   root      a program's root; a typed name, right and wrong
//   ansi      SHBrowseForFolderA
//   cancel    NULL; This PC is no file-system folder
//   make      a new folder. Its name is asked in a dialog of minwine's own;
//             on Windows it is edited in the tree
//
// No path is printed.

#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <shlobj.h>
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

// No CRT: the compiler's own calls.
void *memset(void *p, int c, size_t n) {
    volatile BYTE *b = p;
    while (n--) {
        *b++ = (BYTE)c;
    }
    return p;
}

static WCHAR base[MAX_PATH], alpha[MAX_PATH], inner[MAX_PATH], beta[MAX_PATH], made[MAX_PATH];

static void name(WCHAR *to, const WCHAR *dir, const WCHAR *leaf) {
    lstrcpyW(to, dir);
    lstrcatW(to, L"\\");
    lstrcatW(to, leaf);
}

static BOOL names(PCIDLIST_ABSOLUTE list, const WCHAR *path) {
    WCHAR p[MAX_PATH];
    return list && SHGetPathFromIDListW(list, p) && lstrcmpiW(p, path) == 0;
}

static BOOL CALLBACK by_class(HWND h, LPARAM lp) {
    WCHAR c[64];
    GetClassNameW(h, c, 64);
    if (lstrcmpiW(c, WC_TREEVIEWW) == 0) {
        *(HWND *)lp = h;
        return FALSE;
    }
    return TRUE;
}

static HWND tree_of(HWND dlg) {
    HWND t = 0;
    EnumChildWindows(dlg, by_class, (LPARAM)&t);
    return t;
}

static BOOL CALLBACK by_edit(HWND h, LPARAM lp) {
    WCHAR c[64];
    GetClassNameW(h, c, 64);
    if (lstrcmpiW(c, L"Edit") == 0) {
        *(HWND *)lp = h;
        return FALSE;
    }
    return TRUE;
}

static BOOL CALLBACK by_text(HWND h, LPARAM lp) {
    WCHAR t[64];
    GetWindowTextW(h, t, 64);
    if (lstrcmpW(t, L"&Make New Folder") == 0) {
        *(HWND *)lp = h;
        return FALSE;
    }
    return TRUE;
}

static void parse(void) {
    PIDLIST_ABSOLUTE l = 0;
    SFGAOF got = 0xFFFFFFFF;
    HRESULT r = SHParseDisplayName(alpha, 0, &l, SFGAO_FOLDER | SFGAO_FILESYSTEM | SFGAO_READONLY, &got);
    check("parse", r == S_OK && names(l, alpha));
    check("parse attributes", got == (SFGAO_FOLDER | SFGAO_FILESYSTEM));
    CoTaskMemFree(l);
    l = (PIDLIST_ABSOLUTE)1;
    WCHAR none[MAX_PATH];
    name(none, base, L"none");
    r = SHParseDisplayName(none, 0, &l, 0, 0);
    check("parse nothing", r == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND) && l == 0);
    check("from nothing", ILCreateFromPathW(none) == 0);
    l = ILCreateFromPathW(alpha);
    check("from path", names(l, alpha));
    ILFree(l);
    char a[MAX_PATH];
    WideCharToMultiByte(CP_ACP, 0, alpha, -1, a, MAX_PATH, 0, 0);
    l = ILCreateFromPathA(a);
    check("from path ansi", names(l, alpha));
    ILFree(l);
    PIDLIST_ABSOLUTE pc = 0;
    l = 0;
    SHGetSpecialFolderLocation(0, CSIDL_DRIVES, &pc);
    r = SHParseDisplayName(L"::{20d04fe0-3aea-1069-a2d8-08002b30309d}", 0, &l, 0, 0);
    check("parse this pc", r == S_OK && ILIsEqual(l, pc));
    ILFree(l);
    ILFree(pc);
}

static int initialized, changed, refused;
static BOOL param_ok, list_ok, ok_off, typed_ok;
static int step;

static int CALLBACK select_cb(HWND h, UINT msg, LPARAM lp, LPARAM data) {
    param_ok = data == 0x1234;
    if (msg == BFFM_INITIALIZED) {
        initialized++;
        SendMessageW(h, BFFM_SETSELECTIONW, TRUE, (LPARAM)inner);
        SendMessageW(h, BFFM_SETOKTEXT, 0, (LPARAM)L"Take");
        WCHAR t[16];
        GetDlgItemTextW(h, IDOK, t, 16);
        check("ok text", lstrcmpW(t, L"Take") == 0);
        SendMessageW(h, BFFM_ENABLEOK, 0, FALSE);
        check("ok off", !IsWindowEnabled(GetDlgItem(h, IDOK)));
        SendMessageW(h, BFFM_ENABLEOK, 0, TRUE);
        check("ok on", IsWindowEnabled(GetDlgItem(h, IDOK)));
        PostMessageW(h, WM_COMMAND, IDOK, 0);
    } else if (msg == BFFM_SELCHANGED) {
        changed++;
        list_ok = names((PCIDLIST_ABSOLUTE)lp, inner);
    }
    return 0;
}

static void test_select(void) {
    WCHAR display[MAX_PATH] = L"";
    BROWSEINFOW b;
    memset(&b, 0, sizeof b);
    b.pszDisplayName = display;
    b.lpszTitle = L"Choose a folder";
    b.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    b.lpfn = select_cb;
    b.lParam = 0x1234;
    PIDLIST_ABSOLUTE l = SHBrowseForFolderW(&b);
    check("select", names(l, inner));
    check("select display", lstrcmpiW(display, L"Inner") == 0);
    check("select callback", initialized == 1 && changed >= 1 && param_ok && list_ok);
    CoTaskMemFree(l);
}

static int CALLBACK root_cb(HWND h, UINT msg, LPARAM lp, LPARAM data) {
    (void)data;
    HWND edit = 0;
    if (msg == BFFM_INITIALIZED) {
        HWND t = tree_of(h);
        HTREEITEM top = TreeView_GetRoot(t);
        WCHAR text[64] = L"";
        TVITEMW it;
        memset(&it, 0, sizeof it);
        it.mask = TVIF_TEXT;
        it.hItem = TreeView_GetChild(t, top);
        it.pszText = text;
        it.cchTextMax = 64;
        SendMessageW(t, TVM_GETITEMW, 0, (LPARAM)&it);
        check("root children", lstrcmpW(text, L"Alpha") == 0);
        it.hItem = TreeView_GetNextSibling(t, it.hItem);
        check("root sorted", SendMessageW(t, TVM_GETITEMW, 0, (LPARAM)&it) && lstrcmpW(text, L"Beta") == 0);
        check("root only folders", TreeView_GetNextSibling(t, it.hItem) == 0);
        EnumChildWindows(h, by_edit, (LPARAM)&edit);
        check("root edit", edit != 0);
        SetWindowTextW(edit, L"wrong");
        PostMessageW(h, WM_COMMAND, IDOK, 0);
    } else if (msg == BFFM_VALIDATEFAILEDW) {
        refused++;
        typed_ok = lstrcmpW((const WCHAR *)lp, L"wrong") == 0;
        EnumChildWindows(h, by_edit, (LPARAM)&edit);
        SetWindowTextW(edit, L"beta");
        PostMessageW(h, WM_COMMAND, IDOK, 0);
        return 1;
    }
    return 0;
}

static void test_root(void) {
    BROWSEINFOW b;
    memset(&b, 0, sizeof b);
    PIDLIST_ABSOLUTE root = ILCreateFromPathW(base);
    b.pidlRoot = root;
    b.ulFlags = BIF_RETURNONLYFSDIRS | BIF_EDITBOX | BIF_VALIDATE | BIF_STATUSTEXT;
    b.lpfn = root_cb;
    PIDLIST_ABSOLUTE l = SHBrowseForFolderW(&b);
    check("root answer", names(l, beta));
    check("root refused", refused == 1 && typed_ok);
    ILFree(l);
    ILFree(root);
}

static int CALLBACK ansi_cb(HWND h, UINT msg, LPARAM lp, LPARAM data) {
    (void)lp;
    if (msg == BFFM_INITIALIZED) {
        SendMessageA(h, BFFM_SETSELECTIONA, TRUE, data);
        PostMessageA(h, WM_COMMAND, IDOK, 0);
    }
    return 0;
}

static void test_ansi(void) {
    char display[MAX_PATH] = "", a[MAX_PATH];
    WideCharToMultiByte(CP_ACP, 0, alpha, -1, a, MAX_PATH, 0, 0);
    BROWSEINFOA b;
    memset(&b, 0, sizeof b);
    b.pszDisplayName = display;
    b.lpszTitle = "Choose";
    b.lpfn = ansi_cb;
    b.lParam = (LPARAM)a;
    PIDLIST_ABSOLUTE l = SHBrowseForFolderA(&b);
    check("ansi", names(l, alpha) && lstrcmpA(display, "Alpha") == 0);
    ILFree(l);
}

static int CALLBACK cancel_cb(HWND h, UINT msg, LPARAM lp, LPARAM data) {
    (void)lp;
    if (msg == BFFM_INITIALIZED) {
        SendMessageW(h, BFFM_SETSELECTIONW, FALSE, data);
        ok_off = !IsWindowEnabled(GetDlgItem(h, IDOK));
        PostMessageW(h, WM_COMMAND, IDCANCEL, 0);
    }
    return 0;
}

static void test_cancel(void) {
    PIDLIST_ABSOLUTE pc = 0;
    SHGetSpecialFolderLocation(0, CSIDL_DRIVES, &pc);
    BROWSEINFOW b;
    memset(&b, 0, sizeof b);
    b.ulFlags = BIF_RETURNONLYFSDIRS;
    b.lpfn = cancel_cb;
    b.lParam = (LPARAM)pc;
    check("cancel", SHBrowseForFolderW(&b) == 0);
    check("this pc is no folder", ok_off);
    ILFree(pc);
}

static HWND browser;

static void CALLBACK press(HWND h, UINT m, UINT_PTR id, DWORD now) {
    (void)h, (void)m, (void)now;
    HWND d = GetLastActivePopup(browser), edit = 0;
    if (d == browser) {
        return;
    }
    KillTimer(0, id);
    EnumChildWindows(d, by_edit, (LPARAM)&edit);
    SetWindowTextW(edit, L"Made");
    PostMessageW(d, WM_COMMAND, IDOK, 0);
}

static int CALLBACK make_cb(HWND h, UINT msg, LPARAM lp, LPARAM data) {
    (void)data;
    if (msg == BFFM_INITIALIZED) {
        browser = h;
        SendMessageW(h, BFFM_SETSELECTIONW, TRUE, (LPARAM)beta);
        step = 1;
        HWND button = 0;
        EnumChildWindows(h, by_text, (LPARAM)&button);
        check("make button", button != 0);
        SetTimer(0, 0, 50, press);
        PostMessageW(button, BM_CLICK, 0, 0);
    } else if (msg == BFFM_SELCHANGED && step == 1 && names((PCIDLIST_ABSOLUTE)lp, made)) {
        step = 2;
        PostMessageW(h, WM_COMMAND, IDOK, 0);
    }
    return 0;
}

static void test_make(void) {
    BROWSEINFOW b;
    memset(&b, 0, sizeof b);
    b.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    b.lpfn = make_cb;
    PIDLIST_ABSOLUTE l = SHBrowseForFolderW(&b);
    check("make", names(l, made) && GetFileAttributesW(made) & FILE_ATTRIBUTE_DIRECTORY);
    ILFree(l);
}

void entry(void) {
    WCHAR file[MAX_PATH];
    OleInitialize(0);
    GetTempPathW(MAX_PATH, base);
    // The path as the file system spells it, without a short name.
    GetLongPathNameW(base, base, MAX_PATH);
    lstrcatW(base, L"m11_browse");
    name(alpha, base, L"Alpha");
    name(inner, alpha, L"Inner");
    name(beta, base, L"Beta");
    name(made, beta, L"Made");
    name(file, base, L"file.txt");
    CreateDirectoryW(base, 0);
    CreateDirectoryW(beta, 0);
    CreateDirectoryW(alpha, 0);
    CreateDirectoryW(inner, 0);
    CloseHandle(CreateFileW(file, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0));
    parse();
    test_select();
    test_root();
    test_ansi();
    test_cancel();
    test_make();
    DeleteFileW(file);
    RemoveDirectoryW(made);
    RemoveDirectoryW(inner);
    RemoveDirectoryW(alpha);
    RemoveDirectoryW(beta);
    check("tidy", RemoveDirectoryW(base));
    OleUninitialize();
    out(failures ? "m11_browse: failed\r\n" : "m11_browse: ok\r\n");
    ExitProcess(failures);
}
