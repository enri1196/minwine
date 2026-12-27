// level: kernel32-only
// link: user32
// M11 (D1314): directory lists - DlgDirList and DlgDirListComboBox, the
// DlgDirSelect functions, and LB_DIR, CB_DIR and LB_ADDFILE under them.
//
// Self-checking. The scenarios come from the pages of these functions and
// messages on Microsoft Learn; what they leave open and minwine decided is
// marked "inferred". Native run r2 (52106714478, D1419) corrected them: a
// read-only file is always listed, DDL_DRIVES alone lists drives alone, and
// LB_DIR answers another index than the last name's. The files are made in a folder of the program's own in
// the temporary folder and removed again; none is hidden, an attribute that
// minwine does not keep. The dialog is never shown.

#include "m11_b_p12.h"

#define LIST 10
#define LABEL 11
#define COMBO 12
#define MANY 13

static HWND dlg;
static WCHAR root[MAX_PATH];

static void make(const WCHAR *name, DWORD attributes) {
    HANDLE f = CreateFileW(name, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    CloseHandle(f);
    if (attributes) SetFileAttributesW(name, attributes);
}

static HWND control(const WCHAR *class, DWORD style, int id) {
    return CreateWindowExW(0, class, L"", WS_CHILD | style, 0, 0, 100, 100, dlg, (HMENU)(LONG_PTR)id, GetModuleHandleW(NULL), NULL);
}

static BOOL has(int id, const WCHAR *text) {
    UINT m = id == COMBO ? CB_FINDSTRINGEXACT : LB_FINDSTRINGEXACT;
    return (int)SendDlgItemMessageW(dlg, id, m, -1, (LPARAM)text) >= 0;
}

static int entries(int id) { return (int)SendDlgItemMessageW(dlg, id, id == COMBO ? CB_GETCOUNT : LB_GETCOUNT, 0, 0); }

static void pick(int id, const WCHAR *text) {
    UINT f = id == COMBO ? CB_FINDSTRINGEXACT : LB_FINDSTRINGEXACT, s = id == COMBO ? CB_SETCURSEL : LB_SETCURSEL;
    SendDlgItemMessageW(dlg, id, s, SendDlgItemMessageW(dlg, id, f, -1, (LPARAM)text), 0);
}

static BOOL list(const WCHAR *path, int id, int label, UINT flags) {
    WCHAR p[MAX_PATH];
    lstrcpyW(p, path);
    return DlgDirListW(dlg, p, id, label, flags);
}

static WCHAR drive_of_root(void) { return root[0] | 0x20; }

static void lists(void) {
    WCHAR p[MAX_PATH], label[MAX_PATH], here[MAX_PATH];
    lstrcpyW(p, root);
    lstrcatW(p, L"\\*.*");
    check("DlgDirListW", DlgDirListW(dlg, p, LIST, LABEL, DDL_READWRITE) != 0);
    check("the plain files", entries(LIST) == 3 && has(LIST, L"one.txt") && has(LIST, L"two.dat") && has(LIST, L"locked.txt"));
    check("the path keeps its file name (inferred)", lstrcmpW(p, L"*.*") == 0);
    GetCurrentDirectoryW(MAX_PATH, here);
    GetDlgItemTextW(dlg, LABEL, label, MAX_PATH);
    check("the current directory changed", lstrcmpiW(here, root) == 0);
    // Windows' text is not this one letter for letter (run r2).
    minwine_own("the label shows it", lstrcmpW(label, here) == 0);

    check("a file name alone", list(L"*.txt", LIST, 0, DDL_READWRITE) && entries(LIST) == 2 && has(LIST, L"one.txt") && has(LIST, L"locked.txt"));
    list(L"*.*", LIST, 0, DDL_READONLY);
    check("read-only files too", entries(LIST) == 3 && has(LIST, L"locked.txt"));
    list(L"*.*", LIST, 0, DDL_READONLY | DDL_EXCLUSIVE);
    check("exclusive: read-only files alone", entries(LIST) == 1 && has(LIST, L"locked.txt"));
    list(L"*.*", LIST, 0, DDL_DIRECTORY | DDL_EXCLUSIVE);
    check("directories in brackets", entries(LIST) == 2 && has(LIST, L"[sub]") && has(LIST, L"[..]"));
    WCHAR drive[] = L"[-?-]";
    drive[2] = drive_of_root();
    list(L"*.*", LIST, 0, DDL_DRIVES | DDL_EXCLUSIVE);
    check("drives alone", has(LIST, drive) && !has(LIST, L"[sub]") && !has(LIST, L"one.txt"));
    list(L"*.*", LIST, 0, DDL_DRIVES);
    check("drives alone without DDL_EXCLUSIVE too", has(LIST, drive) && !has(LIST, L"one.txt"));
    list(L"*.*", LIST, 0, DDL_DRIVES | DDL_DIRECTORY);
    check("drives with files", has(LIST, drive) && has(LIST, L"one.txt") && has(LIST, L"[sub]"));

    lstrcpyW(p, root);
    lstrcatW(p, L"\\sub");
    check("a path without a file name: all files", DlgDirListW(dlg, p, LIST, LABEL, DDL_READWRITE) && entries(LIST) == 1 && has(LIST, L"inner.txt"));
    list(L"..", LIST, 0, DDL_READWRITE);
    check("the parent directory", entries(LIST) == 3);
    check("label only", list(L"sub", 0, LABEL, 0) && entries(LIST) == 3);
    SetCurrentDirectoryW(root);

    WCHAR bad[] = L"no such folder\\*.*";
    check("no such directory", !DlgDirListW(dlg, bad, LIST, LABEL, 0) && entries(LIST) == 3);
    WCHAR any[] = L"*.*";
    OWN_FAILS("no such list box", DlgDirListW(dlg, any, 99, LABEL, 0), ERROR_CONTROL_ID_NOT_FOUND);

    MSG m;
    list(L"*.txt", LIST, 0, DDL_READWRITE);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    check("posted: nothing yet", list(L"*.dat", LIST, 0, DDL_POSTMSGS) && has(LIST, L"one.txt") && !has(LIST, L"two.dat"));
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&m);
    minwine_own("posted: listed by the queue", entries(LIST) == 1 && has(LIST, L"two.dat"));
}

static void ansi(void) {
    char p[] = ".\\*.txt", out[40];
    WCHAR w[] = L"*.*";
    check("DlgDirListA", DlgDirListA(dlg, p, LIST, LABEL, 0) && entries(LIST) == 2 && has(LIST, L"one.txt") && !lstrcmpA(p, "*.txt"));
    pick(LIST, L"one.txt");
    check("DlgDirSelectExA: a file", !DlgDirSelectExA(dlg, out, 40, LIST) && !lstrcmpA(out, "one.txt"));
    check("DlgDirListComboBoxA", DlgDirListComboBoxA(dlg, p, COMBO, 0, 0) && entries(COMBO) == 2);
    pick(COMBO, L"one.txt");
    check("DlgDirSelectComboBoxExA", !DlgDirSelectComboBoxExA(dlg, out, 5, COMBO) && !lstrcmpA(out, "one."));
    DlgDirListW(dlg, w, LIST, 0, DDL_DIRECTORY);
}

static void selects(void) {
    WCHAR out[40], drive[] = L"[-?-]", colon[] = L"?:", all[] = L"*.*";
    list(L"*.*", LIST, 0, DDL_DIRECTORY | DDL_DRIVES);
    lstrcpyW(out, L"kept");
    check("nothing chosen", !DlgDirSelectExW(dlg, out, 40, LIST));
    pick(LIST, L"one.txt");
    check("a file: FALSE and its name", !DlgDirSelectExW(dlg, out, 40, LIST) && !lstrcmpW(out, L"one.txt"));
    pick(LIST, L"[sub]");
    check("a directory: TRUE and a backslash", DlgDirSelectExW(dlg, out, 40, LIST) && !lstrcmpW(out, L"sub\\"));
    drive[2] = colon[0] = drive_of_root();
    pick(LIST, drive);
    check("a drive: TRUE and a colon", DlgDirSelectExW(dlg, out, 40, LIST) && !lstrcmpiW(out, colon));
    pick(LIST, L"one.txt");
    check("cut to the buffer", !DlgDirSelectExW(dlg, out, 4, LIST) && !lstrcmpW(out, L"one"));

    check("DlgDirListComboBoxW", DlgDirListComboBoxW(dlg, all, COMBO, LABEL, DDL_DIRECTORY) && has(COMBO, L"[sub]") && has(COMBO, L"two.dat"));
    pick(COMBO, L"[sub]");
    check("DlgDirSelectComboBoxExW", DlgDirSelectComboBoxExW(dlg, out, 40, COMBO) && !lstrcmpW(out, L"sub\\"));

    WCHAR any[] = L"*.*";
    DlgDirListW(dlg, any, MANY, 0, 0);
    lstrcpyW(out, L"kept");
    minwine_own("several selections: the buffer stays", DlgDirSelectExW(dlg, out, 40, MANY) && !lstrcmpW(out, L"kept"));
}

// Every bit of wParam but the DDL_* flags is ignored, and the path stays the
// sender's, on the heap or not.
static BOOL odd_flags(HWND box, UINT m, UINT count, WPARAM flags, BOOL ansi, BOOL heap) {
    char bytes[32] = "*.txt";
    WCHAR wide[32] = L"*.txt";
    void *path = ansi ? (void *)bytes : (void *)wide;
    HANDLE h = GetProcessHeap();
    if (heap) {
        void *copy = HeapAlloc(h, 0, sizeof wide);
        for (int i = 0; i < (int)sizeof bytes; i++) ((volatile char *)copy)[i] = ((char *)path)[i];
        path = copy;
    }
    int before = (int)SendMessageW(box, count, 0, 0);
    if (ansi) SendMessageA(box, m, flags, (LPARAM)path);
    else SendMessageW(box, m, flags, (LPARAM)path);
    BOOL ok = (int)SendMessageW(box, count, 0, 0) == before + 2 && HeapValidate(h, 0, NULL);
    if (heap) ok &= HeapValidate(h, 0, path) && HeapFree(h, 0, path);
    return ok;
}

static void messages(void) {
    HWND l = GetDlgItem(dlg, LIST), c = GetDlgItem(dlg, COMBO);
    SendMessageW(l, LB_RESETCONTENT, 0, 0);
    SendMessageW(l, LB_ADDSTRING, 0, (LPARAM)L"zzz");
    // Not the 0 of the name in the sorted list (run r2): the list's last index
    // (inferred).
    check("LB_DIR adds, and says the last index", SendMessageW(l, LB_DIR, 0, (LPARAM)L"*.dat") == 1 && entries(LIST) == 2);
    check("LB_DIR in bytes", SendMessageA(l, LB_DIR, 0, (LPARAM)"*.txt") == 3 && entries(LIST) == 4);
    check("LB_DIR finds nothing (inferred)", (int)SendMessageW(l, LB_DIR, 0, (LPARAM)L"*.none") == LB_ERR && entries(LIST) == 4);
    check("LB_ADDFILE", (int)SendMessageW(l, LB_ADDFILE, 0, (LPARAM)L"locked.txt") >= 0 && has(LIST, L"locked.txt"));
    SendMessageW(c, CB_RESETCONTENT, 0, 0);
    static const WPARAM flags[] = {0x80000000, 0xFFFF0000, ~(WPARAM)0xFFFF};
    BOOL ok = TRUE;
    for (int i = 0; i < 12; i++) {
        ok &= odd_flags(l, LB_DIR, LB_GETCOUNT, flags[i / 4], i & 1, i & 2);
        ok &= odd_flags(c, CB_DIR, CB_GETCOUNT, flags[i / 4], i & 1, i & 2);
    }
    check("bits beside the flags leave the path to its owner", ok);
    OWN_FAILS("LB_DIR is not posted", PostMessageW(l, LB_DIR, 0x80000000, (LPARAM)L"*.txt"), ERROR_MESSAGE_SYNC_ONLY);
    SendMessageW(c, CB_RESETCONTENT, 0, 0);
    check("CB_DIR", SendMessageW(c, CB_DIR, DDL_DIRECTORY | DDL_EXCLUSIVE, (LPARAM)L"s*") == 0 && has(COMBO, L"[sub]"));
}

void entry(void) {
    begin();
    GetTempPathW(MAX_PATH - 40, root);
    lstrcatW(root, L"m11_b_p12_dirlist");
    CreateDirectoryW(root, NULL);
    SetCurrentDirectoryW(root);
    make(L"one.txt", 0);
    make(L"two.dat", 0);
    make(L"locked.txt", FILE_ATTRIBUTE_READONLY);
    CreateDirectoryW(L"sub", NULL);
    make(L"sub\\inner.txt", 0);

    reg(L"P12Dir", DefWindowProcW);
    dlg = CreateWindowExW(0, L"P12Dir", L"", WS_OVERLAPPEDWINDOW, 0, 0, 300, 300, NULL, NULL, GetModuleHandleW(NULL), NULL);
    control(L"ListBox", LBS_SORT, LIST);
    control(L"Static", 0, LABEL);
    control(L"ComboBox", CBS_DROPDOWNLIST | CBS_SORT, COMBO);
    control(L"ListBox", LBS_MULTIPLESEL, MANY);
    lists();
    ansi();
    selects();
    messages();
    DestroyWindow(dlg);

    SetFileAttributesW(L"locked.txt", 0);
    DeleteFileW(L"sub\\inner.txt");
    RemoveDirectoryW(L"sub");
    DeleteFileW(L"one.txt");
    DeleteFileW(L"two.dat");
    DeleteFileW(L"locked.txt");
    SetCurrentDirectoryW(L"..");
    check("the folder is gone", RemoveDirectoryW(root));
    end();
}
