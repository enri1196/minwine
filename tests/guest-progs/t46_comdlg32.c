// level: crt
// link: comdlg32 shell32 ole32 user32 gdi32 winspool
// cflags: -fms-extensions -fasynchronous-unwind-tables
//
// M9 Task 46 follow-up (D753, D756 to D760): comdlg32.dll's dialogs,
// driven as a person drives them. Each dialog runs modal; a hook
// (GetOpenFileName, GetSaveFileName, ChooseColor, ChooseFont) or an
// IFileDialogEvents sink (the COM file dialogs) sets its controls and
// presses OK or Cancel by posting WM_COMMAND, and the program checks the
// results and the errors. Also: SHCreateItemFromParsingName (shell32,
// D753 §5) and winspool.drv's "no printer installed" answers (D753 §8).
//
// The controls are found by the IDs of dlgs.h and colordlg.h (SDK), which
// both Windows' dialogs and minwine's carry. The files are the case's own,
// made in a folder under the current directory.
//
// Self-checking (D49): "FAIL <what>" for each difference and the failure
// count as the exit code. Where D753 or a later decision says "inferred",
// the check is minwine's rule and an "observe" line prints the value for
// a native run to settle. What native runs 2 to 6 (GitHub runs
// 48380222015, 48385001354, 48388330695, 48392081766 and 48395097649)
// showed is checked as Windows' rule (D756 to D760; evidence in
// docs/m9-evidence/task46-comdlg32/). No goldens.
//
// Native run 1 (run 48376010093) ended in an access violation with its
// buffered output lost; runs 2 to 4 in an exception inside a callback
// (0xC000041D) at the first dialog after test_font; run 5 reached the
// end, and a child that ran every test before the COM open test ended
// in 0xC0000409 at test_font. The calls Windows faults on inside
// comdlg32 (ChooseColorW without custom colours, PrintDlgExW(NULL)) had
// run in those processes; a fault there unwinds past what the call set
// up (run 5: a thread timer left in the queue), so they run only in
// child processes ("run <tests>"), with what they leave in the queue and
// the next dialogs after them, and the rest runs in the case's own
// process again (D759), which run 6 ran to its end. Windows' ChooseColorW
// leaves a live #32770 window behind its fault and the next dialog then
// fails (run 6, D760): that child's exit code is printed, not checked. So: stdout is unbuffered; the calls on bad
// arguments run under __try (a fault is an "observe ... fault" line);
// every dialog the case opens has a hook that ends it; ChooseFontA runs
// in child processes ("fontA <n>", one variant each); each child's exit
// code is an "observe child ... exit" line; the IFileDialogEvents methods
// print their names, under __try; and each test is followed by what it
// left in the thread's queue. FAIL lines show no host path. HRESULTs,
// exception codes and fault exit codes print by name (statusname.h), not
// as the hex the native runs 1 to 7 printed.
#define COBJMACROS
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <commdlg.h>
#include <colordlg.h>
#include <dlgs.h>
#include <shobjidl.h>
#include <winspool.h>

#include "statusname.h"

static int fails;

static void expect(const char *what, long long got, long long want) {
    if (got != want) {
        printf("FAIL %s got %lld (0x%llx) want %lld (0x%llx)\n", what, got, (unsigned long long)got, want,
               (unsigned long long)want);
        fails++;
    }
}

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        fails++;
    }
}

// `var = call`, a fault caught: Windows may fault where Learn gives no
// answer for a bad argument (minwine answers with an error). A fault sets
// `var` to 0x7EADBEEF, which no check takes, and prints the exception
// code.
#define GUARD(what, var, call)                                                         \
    do {                                                                               \
        __try {                                                                        \
            var = (call);                                                              \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                       \
            var = FAULTED;                                                             \
            printf("observe %s fault %s\n", what, nt_status_name(GetExceptionCode())); \
        }                                                                              \
    } while (0)

#define FAULTED 0x7EADBEEF

static WCHAR start[MAX_PATH];
static WCHAR dir[MAX_PATH];

// `s` as a FAIL line may show it: the case's folder and the starting
// directory by name, any other absolute path not at all (no host path).
static void shown(WCHAR *out, size_t n, const WCHAR *s) {
    size_t d = wcslen(dir), st = wcslen(start);
    if (d && _wcsnicmp(s, dir, d) == 0) {
        _snwprintf(out, n, L"<case folder>%ls", s + d);
    } else if (st && _wcsnicmp(s, start, st) == 0) {
        _snwprintf(out, n, L"<start>%ls", s + st);
    } else if (wcschr(s, L':') || (s[0] == L'\\' && s[1] == L'\\')) {
        _snwprintf(out, n, L"<another path>");
    } else {
        _snwprintf(out, n, L"%ls", s);
    }
    out[n - 1] = 0;
}

static void expect_str(const char *what, const WCHAR *got, const WCHAR *want) {
    if (wcscmp(got, want) != 0) {
        WCHAR g[2 * MAX_PATH], w[2 * MAX_PATH];
        shown(g, 2 * MAX_PATH, got);
        shown(w, 2 * MAX_PATH, want);
        printf("FAIL %s got \"%ls\" want \"%ls\"\n", what, g, w);
        fails++;
    }
}

// The GUIDs, here so that no import library decides them (shobjidl.h).
static const GUID my_CLSID_FileOpenDialog = {0xdc1c5a9c, 0xe88a, 0x4dde, {0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7}};
static const GUID my_CLSID_FileSaveDialog = {0xc0b4e2f3, 0xba21, 0x4773, {0x8d, 0xba, 0x33, 0x5e, 0xc9, 0x46, 0xeb, 0x8b}};
static const GUID my_IID_IFileOpenDialog = {0xd57c7288, 0xd4ad, 0x4768, {0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60}};
static const GUID my_IID_IFileSaveDialog = {0x84bccd23, 0x5fde, 0x4cdb, {0xae, 0xa4, 0xaf, 0x64, 0xb8, 0x3d, 0x78, 0xab}};
static const GUID my_IID_IFileDialogEvents = {0x973510db, 0x7d7f, 0x452b, {0x89, 0x75, 0x74, 0xa8, 0x58, 0x28, 0xd3, 0x54}};
static const GUID my_IID_IFileDialogCustomize = {0xe6fdd21a, 0x163f, 0x4975, {0x9c, 0x8c, 0xa6, 0x9f, 0x1b, 0xa3, 0x70, 0x34}};
static const GUID my_IID_IOleWindow = {0x00000114, 0x0000, 0x0000, {0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}};
static const GUID my_IID_IUnknown = {0x00000000, 0x0000, 0x0000, {0xc0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}};
static const GUID my_IID_IShellItem = {0x43826d1e, 0xe718, 0x42ee, {0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe}};

// The case's folder (<current directory>\t46cd) and its files.
static char dir_a[MAX_PATH];

static void path_of(WCHAR *out, const WCHAR *name) {
    wcscpy(out, dir);
    wcscat(out, L"\\");
    wcscat(out, name);
}

static void make_file(const WCHAR *name) {
    WCHAR p[MAX_PATH];
    path_of(p, name);
    HANDLE h = CreateFileW(p, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    check("make a file", h != INVALID_HANDLE_VALUE);
    DWORD n;
    WriteFile(h, "x", 1, &n, NULL);
    CloseHandle(h);
}

static void setup(void) {
    GetCurrentDirectoryW(MAX_PATH, start);
    wcscpy(dir, start);
    size_t n = wcslen(dir);
    if (n > 0 && dir[n - 1] == L'\\') {
        dir[n - 1] = 0;
    }
    wcscat(dir, L"\\t46cd");
    CreateDirectoryW(dir, NULL);
    WideCharToMultiByte(CP_ACP, 0, dir, -1, dir_a, MAX_PATH, NULL, NULL);
    make_file(L"a.txt");
    make_file(L"b.log");
    make_file(L"c.txt");
    WCHAR sub[MAX_PATH];
    path_of(sub, L"sub");
    CreateDirectoryW(sub, NULL);
}

static void back_to_start(void) {
    SetCurrentDirectoryW(start);
}

static int no_printer;

// A child process (this program with "run <tests>"): font's ChooseFontA
// children do not run again inside it.
static int in_child;
// The ChooseFontW modes test_font runs, a bit each.
static unsigned font_mode_mask = 0xF;

// ------------------------------------------------------------ GetOpenFileName / GetSaveFileName

// What the hook does once the dialog is up.
static struct {
    const WCHAR *typed;  // the name to type, or NULL
    const char *typed_a; // the same, for the A dialog
    WPARAM press;        // IDOK or IDCANCEL
    int refuse_ok;       // refuse the first CDN_FILEOK, then cancel
    int fileok;          // CDN_FILEOKs seen
    int initdone;        // CDN_INITDONEs seen
    LPARAM init_param;   // WM_INITDIALOG's lParam
    LPARAM notify_ofn;   // OFNOTIFY's lpOFN
    LRESULT folder_ret;  // CDM_GETFOLDERPATH's answer at CDN_INITDONE
    int folder_changes;  // CDN_FOLDERCHANGEs seen
    int changes_before_init; // of them, before CDN_INITDONE
    WCHAR folder_at_change[MAX_PATH]; // CDM_GETFOLDERPATH at the first CDN_FOLDERCHANGE
    WCHAR folder[MAX_PATH];
    WCHAR path_at_ok[MAX_PATH];
    WCHAR spec_at_ok[MAX_PATH];
} drive;

static void reset_drive(const WCHAR *typed, WPARAM press) {
    memset(&drive, 0, sizeof drive);
    drive.typed = typed;
    drive.press = press;
}

static UINT_PTR CALLBACK ofn_hook(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)wp;
    if (msg == WM_INITDIALOG) {
        drive.init_param = lp;
        return TRUE;
    }
    if (msg != WM_NOTIFY) {
        return 0;
    }
    OFNOTIFYW *n = (OFNOTIFYW *)lp;
    HWND dlg = GetParent(h);
    switch (n->hdr.code) {
    case CDN_FOLDERCHANGE:
        if (drive.folder_changes++ == 0) {
            SendMessageW(dlg, CDM_GETFOLDERPATH, MAX_PATH, (LPARAM)drive.folder_at_change);
        }
        if (!drive.initdone) {
            drive.changes_before_init++;
        }
        break;
    case CDN_INITDONE:
        drive.initdone++;
        drive.notify_ofn = (LPARAM)n->lpOFN;
        // '#'s first, so that an answer that writes nothing shows.
        wmemset(drive.folder, L'#', 8);
        drive.folder[8] = 0;
        drive.folder_ret = SendMessageW(dlg, CDM_GETFOLDERPATH, MAX_PATH, (LPARAM)drive.folder);
        if (drive.typed) {
            SendMessageW(dlg, CDM_SETCONTROLTEXT, cmb13, (LPARAM)drive.typed);
        }
        PostMessageW(dlg, WM_COMMAND, drive.press, 0);
        break;
    case CDN_FILEOK:
        drive.fileok++;
        SendMessageW(dlg, CDM_GETFILEPATH, MAX_PATH, (LPARAM)drive.path_at_ok);
        SendMessageW(dlg, CDM_GETSPEC, MAX_PATH, (LPARAM)drive.spec_at_ok);
        if (drive.refuse_ok && drive.fileok == 1) {
            SetWindowLongPtrW(h, DWLP_MSGRESULT, 1);
            PostMessageW(dlg, WM_COMMAND, IDCANCEL, 0);
            return TRUE;
        }
        break;
    }
    return 0;
}

static UINT_PTR CALLBACK ofn_hook_a(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)wp;
    if (msg == WM_INITDIALOG) {
        drive.init_param = lp;
        return TRUE;
    }
    if (msg == WM_NOTIFY && ((NMHDR *)lp)->code == CDN_INITDONE) {
        HWND dlg = GetParent(h);
        drive.initdone++;
        if (drive.typed_a) {
            SendMessageA(dlg, CDM_SETCONTROLTEXT, cmb13, (LPARAM)drive.typed_a);
        }
        PostMessageW(dlg, WM_COMMAND, drive.press, 0);
    }
    return 0;
}

static WCHAR file[1024];
static WCHAR title[MAX_PATH];
static const WCHAR filters[] = L"Text\0*.txt\0Logs\0*.log\0All\0*.*\0";

static void init_ofn(OPENFILENAMEW *o, DWORD flags) {
    memset(o, 0, sizeof *o);
    memset(file, 0, sizeof file);
    memset(title, 0, sizeof title);
    o->lStructSize = sizeof *o;
    o->lpstrFilter = filters;
    o->nFilterIndex = 1;
    o->lpstrFile = file;
    o->nMaxFile = sizeof file / sizeof file[0];
    o->lpstrFileTitle = title;
    o->nMaxFileTitle = MAX_PATH;
    o->lpstrInitialDir = dir;
    o->Flags = OFN_EXPLORER | OFN_ENABLEHOOK | flags;
    o->lpfnHook = ofn_hook;
}

static void test_ofn_errors(void) {
    OPENFILENAMEW o;
    long long r;
    // A dialog Windows would show anyway is cancelled by the hook.
    reset_drive(NULL, IDCANCEL);
    GUARD("open NULL", r, GetOpenFileNameW(NULL));
    expect("open NULL", r, 0);
    expect("open NULL error", CommDlgExtendedError(), CDERR_INITIALIZATION);
    printf("observe open NULL error %lu\n", CommDlgExtendedError());

    init_ofn(&o, 0);
    o.lStructSize = 0;
    reset_drive(NULL, IDCANCEL);
    expect("open size 0", GetOpenFileNameW(&o), 0);
    expect("open size 0 error", CommDlgExtendedError(), CDERR_STRUCTSIZE);

    init_ofn(&o, 0);
    o.lpstrFile = NULL;
    reset_drive(NULL, IDCANCEL);
    // A NULL lpstrFile shows the dialog (run 2): Cancel, FALSE, no error.
    GUARD("open no buffer", r, GetOpenFileNameW(&o));
    expect("open no buffer", r, 0);
    expect("open no buffer error", CommDlgExtendedError(), 0);
    expect("open no buffer init done", drive.initdone, 1);

    init_ofn(&o, 0);
    wcscpy(file, L"a|b");
    reset_drive(NULL, IDCANCEL);
    expect("open invalid name", GetOpenFileNameW(&o), 0);
    expect("open invalid name error", CommDlgExtendedError(), FNERR_INVALIDFILENAME);
}

static void test_open_single(void) {
    OPENFILENAMEW o;
    WCHAR want[MAX_PATH];
    path_of(want, L"a.txt");
    init_ofn(&o, OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY);
    reset_drive(L"a.txt", IDOK);
    expect("open", GetOpenFileNameW(&o), 1);
    expect("open error", CommDlgExtendedError(), 0);
    expect_str("open file", file, want);
    expect("open nFileOffset", o.nFileOffset, (long long)wcslen(dir) + 1);
    expect("open nFileExtension", o.nFileExtension, (long long)wcslen(dir) + 3);
    expect_str("open file title", title, L"a.txt");
    expect("open nFilterIndex", o.nFilterIndex, 1);
    expect("open init done", drive.initdone, 1);
    expect("open file ok", drive.fileok, 1);
    // At CDN_INITDONE no folder is entered yet: CDM_GETFOLDERPATH is -1
    // and writes nothing; the first CDN_FOLDERCHANGE comes after it (runs
    // 2 and 3).
    expect("open CDM_GETFOLDERPATH at CDN_INITDONE", drive.folder_ret, -1);
    expect_str("open CDM_GETFOLDERPATH at CDN_INITDONE buffer", drive.folder, L"########");
    check("open a CDN_FOLDERCHANGE", drive.folder_changes >= 1);
    expect("open CDN_FOLDERCHANGE before CDN_INITDONE", drive.changes_before_init, 0);
    expect_str("open CDM_GETFOLDERPATH at CDN_FOLDERCHANGE", drive.folder_at_change, dir);
    expect_str("open CDM_GETFILEPATH", drive.path_at_ok, want);
    expect_str("open CDM_GETSPEC", drive.spec_at_ok, L"a.txt");
    printf("observe open hook gets the program's OPENFILENAME %d %d\n", drive.init_param == (LPARAM)&o,
           drive.notify_ofn == (LPARAM)&o);
    WCHAR cwd[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, cwd);
    expect_str("open moves the current directory", cwd, dir);
    back_to_start();

    // The second filter, kept.
    init_ofn(&o, OFN_FILEMUSTEXIST);
    o.nFilterIndex = 2;
    reset_drive(L"b.log", IDOK);
    expect("open log", GetOpenFileNameW(&o), 1);
    expect("open log nFilterIndex", o.nFilterIndex, 2);
    expect_str("open log title", title, L"b.log");
    back_to_start();

    // A missing file under OFN_FILEMUSTEXIST would ask; a refused OK and a
    // cancel instead.
    init_ofn(&o, 0);
    wcscpy(file, L"keep");
    reset_drive(L"a.txt", IDOK);
    drive.refuse_ok = 1;
    expect("open refused", GetOpenFileNameW(&o), 0);
    expect("open refused error", CommDlgExtendedError(), 0);
    expect("open refused file ok", drive.fileok, 1);
    back_to_start();

    init_ofn(&o, 0);
    reset_drive(NULL, IDCANCEL);
    expect("open cancel", GetOpenFileNameW(&o), 0);
    expect("open cancel error", CommDlgExtendedError(), 0);
    expect("open cancel file ok", drive.fileok, 0);
    back_to_start();

    // Too small a buffer: the size needed in its first two bytes (doc),
    // FNERR_BUFFERTOOSMALL, and TRUE (run 2).
    init_ofn(&o, 0);
    o.nMaxFile = 8;
    reset_drive(L"a.txt", IDOK);
    expect("open small", GetOpenFileNameW(&o), 1);
    expect("open small error", CommDlgExtendedError(), FNERR_BUFFERTOOSMALL);
    expect("open small size", *(WORD *)file, (long long)wcslen(want) + 1);
    back_to_start();
}

// The buffer after an empty initial name, filled with '#' so that a
// missing NUL shows.
static void fill_after_name(void) {
    wmemset(file + 1, L'#', sizeof file / sizeof file[0] - 1);
}

static void test_open_multi(void) {
    OPENFILENAMEW o;
    init_ofn(&o, OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST);
    fill_after_name();
    reset_drive(L"\"a.txt\" \"c.txt\"", IDOK);
    expect("multi", GetOpenFileNameW(&o), 1);
    size_t d = wcslen(dir);
    expect_str("multi folder", file, dir);
    expect("multi nFileOffset", o.nFileOffset, (long long)d + 1);
    expect_str("multi first", file + d + 1, L"a.txt");
    expect_str("multi second", file + d + 7, L"c.txt");
    expect("multi end", file[d + 13], 0);
    printf("observe multi nFileExtension %u\n", o.nFileExtension);
    back_to_start();

    // One file chosen under OFN_ALLOWMULTISELECT: the path and a second
    // NUL, which programs that parse a multiple selection read (run 2).
    WCHAR want[MAX_PATH];
    path_of(want, L"a.txt");
    init_ofn(&o, OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST);
    fill_after_name();
    reset_drive(L"a.txt", IDOK);
    expect("multi one", GetOpenFileNameW(&o), 1);
    expect_str("multi one file", file, want);
    size_t n = wcslen(want);
    expect("multi one nFileOffset", o.nFileOffset, (long long)d + 1);
    expect("multi one second NUL", file[n + 1], 0);
    back_to_start();
}

static void test_save(void) {
    OPENFILENAMEW o;
    WCHAR want[MAX_PATH];
    path_of(want, L"new.txt");
    init_ofn(&o, OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST);
    o.lpstrDefExt = L"txt";
    reset_drive(L"new", IDOK);
    expect("save", GetSaveFileNameW(&o), 1);
    expect_str("save file", file, want);
    expect("save nFileExtension", o.nFileExtension, (long long)wcslen(dir) + 5);
    check("save no OFN_EXTENSIONDIFFERENT", !(o.Flags & OFN_EXTENSIONDIFFERENT));
    WCHAR cwd[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, cwd);
    expect_str("save OFN_NOCHANGEDIR", cwd, start);

    init_ofn(&o, OFN_NOCHANGEDIR);
    o.lpstrDefExt = L"txt";
    reset_drive(L"other.log", IDOK);
    expect("save log", GetSaveFileNameW(&o), 1);
    check("save OFN_EXTENSIONDIFFERENT", (o.Flags & OFN_EXTENSIONDIFFERENT) != 0);
    back_to_start();

    // A default extension of four characters is appended whole (run 2),
    // though Learn says only the first three are.
    // The type "All" (*.*), whose pattern gives no extension of its own.
    init_ofn(&o, OFN_NOCHANGEDIR);
    o.nFilterIndex = 3;
    o.lpstrDefExt = L"text";
    reset_drive(L"four", IDOK);
    expect("save four", GetSaveFileNameW(&o), 1);
    expect_str("save four title", title, L"four.text");

    // lpstrCustomFilter is left as passed when a listed type is chosen
    // (run 2).
    static WCHAR custom[64] = L"Mine\0*.mine\0";
    init_ofn(&o, OFN_NOCHANGEDIR);
    o.lpstrCustomFilter = custom;
    o.nMaxCustFilter = sizeof custom / sizeof custom[0];
    reset_drive(L"custom.txt", IDOK);
    expect("save custom filter", GetSaveFileNameW(&o), 1);
    expect_str("save custom filter text", custom, L"Mine");
    expect_str("save custom filter pattern", custom + wcslen(custom) + 1, L"*.mine");
    expect("save custom filter nFilterIndex", o.nFilterIndex, 1);
    back_to_start();

    // GetSaveFileNameA, with the A hook.
    OPENFILENAMEA a;
    char buf[MAX_PATH] = "";
    memset(&a, 0, sizeof a);
    a.lStructSize = sizeof a;
    a.lpstrFilter = "Text\0*.txt\0All\0*.*\0";
    a.nFilterIndex = 1;
    a.lpstrFile = buf;
    a.nMaxFile = sizeof buf;
    a.lpstrInitialDir = dir_a;
    a.lpstrDefExt = "txt";
    a.Flags = OFN_EXPLORER | OFN_ENABLEHOOK | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
    a.lpfnHook = ofn_hook_a;
    reset_drive(NULL, IDOK);
    drive.typed_a = "newa";
    expect("save A", GetSaveFileNameA(&a), 1);
    char want_a[MAX_PATH];
    snprintf(want_a, sizeof want_a, "%s\\newa.txt", dir_a);
    check("save A file", strcmp(buf, want_a) == 0);
    expect("save A nFileExtension", a.nFileExtension, (long long)strlen(dir_a) + 6);
    back_to_start();
}

static void test_open_a(void) {
    OPENFILENAMEA o;
    char buf[MAX_PATH] = "";
    char ttl[MAX_PATH] = "";
    memset(&o, 0, sizeof o);
    o.lStructSize = sizeof o;
    o.lpstrFilter = "Text\0*.txt\0All\0*.*\0";
    o.nFilterIndex = 1;
    o.lpstrFile = buf;
    o.nMaxFile = sizeof buf;
    o.lpstrFileTitle = ttl;
    o.nMaxFileTitle = sizeof ttl;
    o.lpstrInitialDir = dir_a;
    o.Flags = OFN_EXPLORER | OFN_ENABLEHOOK | OFN_FILEMUSTEXIST;
    o.lpfnHook = ofn_hook_a;
    reset_drive(NULL, IDOK);
    drive.typed_a = "c.txt";
    expect("open A", GetOpenFileNameA(&o), 1);
    char want[MAX_PATH];
    snprintf(want, sizeof want, "%s\\c.txt", dir_a);
    check("open A file", strcmp(buf, want) == 0);
    check("open A title", strcmp(ttl, "c.txt") == 0);
    expect("open A nFileOffset", o.nFileOffset, (long long)strlen(dir_a) + 1);
    expect("open A nFileExtension", o.nFileExtension, (long long)strlen(dir_a) + 3);
    printf("observe open A hook gets the program's OPENFILENAMEA %d\n", drive.init_param == (LPARAM)&o);
    back_to_start();
}

// ------------------------------------------------------------ ChooseColor

// The value a hook keeps in its dialog's DWLP_USER (a common pattern),
// which must not disturb the dialog's own state.
static int hook_user_value;

static struct {
    int mode; // 0 OK; 1 SETRGB then OK; 2 red edit then add then OK; 3 refuse at COLOROK then cancel;
              // 4 cancel; 5 the hook's own DWLP_USER, then (at WM_APP) SETRGB of a basic colour and OK;
              // 6 SETRGB of a colour no box has, at WM_APP, then OK; 7 as 6 in the open dialog
    UINT msg_ok, msg_setrgb;
    int color_ok;
    COLORREF result_at_ok;
    LPARAM init_param;
    CHOOSECOLORW *cc;
    int user_kept; // mode 5: DWLP_USER still the hook's at WM_APP
} cdrive;

static UINT_PTR CALLBACK color_hook(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)wp;
    if (msg == WM_INITDIALOG) {
        cdrive.init_param = lp;
        if (cdrive.mode == 4) {
            PostMessageW(h, WM_COMMAND, IDCANCEL, 0);
            return TRUE;
        }
        if (cdrive.mode >= 5) {
            if (cdrive.mode == 5) {
                SetWindowLongPtrW(h, DWLP_USER, (LONG_PTR)&hook_user_value);
            }
            PostMessageW(h, WM_APP, 0, 0);
            return TRUE;
        }
        if (cdrive.mode == 1) {
            SendMessageW(h, cdrive.msg_setrgb, 0, RGB(0, 255, 0));
        } else if (cdrive.mode == 2) {
            SetDlgItemInt(h, COLOR_RED, 200, FALSE);
            SendMessageW(h, WM_COMMAND, MAKEWPARAM(COLOR_ADD, BN_CLICKED), (LPARAM)GetDlgItem(h, COLOR_ADD));
        }
        PostMessageW(h, WM_COMMAND, IDOK, 0);
        return TRUE;
    }
    if (msg == WM_APP && cdrive.mode >= 5) {
        cdrive.user_kept = GetWindowLongPtrW(h, DWLP_USER) == (LONG_PTR)&hook_user_value;
        SendMessageW(h, cdrive.msg_setrgb, 0, cdrive.mode == 5 ? RGB(255, 0, 0) : RGB(1, 2, 3));
        PostMessageW(h, WM_COMMAND, IDOK, 0);
        return TRUE;
    }
    if (msg == cdrive.msg_ok && cdrive.msg_ok != 0) {
        cdrive.color_ok++;
        cdrive.result_at_ok = cdrive.cc->rgbResult;
        if (cdrive.mode == 3 && cdrive.color_ok == 1) {
            PostMessageW(h, WM_COMMAND, IDCANCEL, 0);
            return TRUE;
        }
    }
    return 0;
}

static void test_color(void) {
    static COLORREF custom[16];
    CHOOSECOLORW cc;
    cdrive.msg_ok = RegisterWindowMessageW(COLOROKSTRINGW);
    cdrive.msg_setrgb = RegisterWindowMessageW(SETRGBSTRINGW);
    check("color messages", cdrive.msg_ok != 0 && cdrive.msg_setrgb != 0);

    long long r0;
    GUARD("color NULL", r0, ChooseColorW(NULL));
    expect("color NULL", r0, 0);
    printf("observe color NULL error %lu\n", CommDlgExtendedError());
    memset(&cc, 0, sizeof cc);
    expect("color size 0", ChooseColorW(&cc), 0);
    expect("color size 0 error", CommDlgExtendedError(), CDERR_STRUCTSIZE);
    // NULL custom colours: test_color_fault, in a child process.

    for (int mode = 0; mode < 8; mode++) {
        if (mode == 4) {
            continue;
        }
        for (int i = 0; i < 16; i++) {
            custom[i] = RGB(255, 255, 255);
        }
        memset(&cc, 0, sizeof cc);
        cc.lStructSize = sizeof cc;
        cc.rgbResult = RGB(0x56, 0x34, 0x12);
        cc.lpCustColors = custom;
        cc.Flags = CC_RGBINIT | CC_ENABLEHOOK | (mode == 2 || mode == 7 ? CC_FULLOPEN : 0);
        cc.lpfnHook = color_hook;
        cdrive.mode = mode;
        cdrive.color_ok = 0;
        cdrive.cc = &cc;
        BOOL r = ChooseColorW(&cc);
        char what[64];
        snprintf(what, sizeof what, "color mode %d", mode);
        expect(what, r, mode == 3 ? 0 : 1);
        expect("color error", CommDlgExtendedError(), 0);
        check("color hook param", cdrive.init_param == (LPARAM)&cc);
        expect("color COLOROK count", cdrive.color_ok, 1);
        switch (mode) {
        case 0:
            expect("color kept", cc.rgbResult, RGB(0x56, 0x34, 0x12));
            break;
        case 1:
            expect("color SETRGB", cc.rgbResult, RGB(0, 255, 0));
            expect("color SETRGB at COLOROK", cdrive.result_at_ok, RGB(0, 255, 0));
            break;
        case 2:
            expect("color red edit", cc.rgbResult, RGB(200, 0x34, 0x12));
            expect("color added custom", custom[0], RGB(200, 0x34, 0x12));
            expect("color other custom", custom[1], RGB(255, 255, 255));
            break;
        case 3:
            expect("color refused custom kept", custom[0], RGB(255, 255, 255));
            break;
        case 5:
            check("color hook's DWLP_USER kept", cdrive.user_kept);
            expect("color after the hook's DWLP_USER", cc.rgbResult, RGB(255, 0, 0));
            break;
        case 6:
            // The closed dialog keeps its colour when SETRGB names one no
            // box holds (runs 2 and 3; so run 2's DWLP_USER mode failed by
            // its colour, not by DWLP_USER).
            expect("color SETRGB of no box's colour", cc.rgbResult, RGB(0x56, 0x34, 0x12));
            break;
        case 7:
            // The open dialog takes the colour (run 4).
            expect("color SETRGB of no box's colour, open", cc.rgbResult, RGB(1, 2, 3));
            break;
        }
    }

    // ChooseColorA: the same structure.
    CHOOSECOLORA ca;
    memset(&ca, 0, sizeof ca);
    ca.lStructSize = sizeof ca;
    ca.rgbResult = RGB(9, 8, 7);
    ca.lpCustColors = custom;
    ca.Flags = CC_RGBINIT | CC_ENABLEHOOK;
    ca.lpfnHook = color_hook;
    cdrive.mode = 0;
    cdrive.color_ok = 0;
    cdrive.cc = (CHOOSECOLORW *)&ca;
    expect("color A", ChooseColorA(&ca), 1);
    expect("color A error", CommDlgExtendedError(), 0);
    expect("color A kept", ca.rgbResult, RGB(9, 8, 7));
    expect("color A COLOROK count", cdrive.color_ok, 1);
}

// ------------------------------------------------------------ ChooseFont

static WCHAR face[LF_FACESIZE];

// The first TrueType face of normal weight that is not a symbol font
// (run 2's first face, Marlett, has weight 500 and no "Regular" style).
static int CALLBACK first_face(const LOGFONTW *lf, const TEXTMETRICW *tm, DWORD type, LPARAM lp) {
    (void)tm;
    (void)lp;
    if ((type & TRUETYPE_FONTTYPE) && lf->lfFaceName[0] != L'@' && lf->lfWeight == FW_NORMAL &&
        lf->lfCharSet != SYMBOL_CHARSET) {
        wcscpy(face, lf->lfFaceName);
        return 0;
    }
    return 1;
}

// Finds `face` (once); the screen's dots per inch.
static int screen_face(void) {
    HDC screen = GetDC(NULL);
    if (!face[0]) {
        LOGFONTW want;
        memset(&want, 0, sizeof want);
        want.lfCharSet = DEFAULT_CHARSET;
        EnumFontFamiliesExW(screen, &want, (FONTENUMPROCW)first_face, 0, 0);
    }
    int dpi = GetDeviceCaps(screen, LOGPIXELSY);
    ReleaseDC(NULL, screen);
    return dpi;
}

static struct {
    int mode; // 0 OK; 1 Bold, underline, 14 points, then OK; 2 as 0 (CF_LIMITSIZE to INT_MAX);
              // 3 the hook's own DWLP_USER, then OK at WM_APP; 4 OK (an A dialog); 5 cancel;
              // 6 the face and 12 points typed, then OK
    LPARAM init_param;
    WCHAR got_face[LF_FACESIZE];
    int user_kept; // mode 3: DWLP_USER still the hook's at WM_APP
} fdrive;

static UINT_PTR CALLBACK font_hook(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)wp;
    if (msg == WM_APP && fdrive.mode == 3) {
        fdrive.user_kept = GetWindowLongPtrW(h, DWLP_USER) == (LONG_PTR)&hook_user_value;
        PostMessageW(h, WM_COMMAND, IDOK, 0);
        return TRUE;
    }
    if (msg != WM_INITDIALOG) {
        return 0;
    }
    fdrive.init_param = lp;
    if (fdrive.mode == 6) {
        SetDlgItemTextW(h, cmb1, face);
        SetDlgItemTextW(h, cmb3, L"12");
    }
    if (fdrive.mode >= 4) {
        PostMessageW(h, WM_COMMAND, fdrive.mode == 5 ? IDCANCEL : IDOK, 0);
        return TRUE;
    }
    LOGFONTW lf;
    memset(&lf, 0, sizeof lf);
    SendMessageW(h, WM_CHOOSEFONT_GETLOGFONT, 0, (LPARAM)&lf);
    wcscpy(fdrive.got_face, lf.lfFaceName);
    if (fdrive.mode == 1) {
        SendDlgItemMessageW(h, cmb2, CB_SELECTSTRING, (WPARAM)-1, (LPARAM)L"Bold");
        SendMessageW(h, WM_COMMAND, MAKEWPARAM(cmb2, CBN_SELCHANGE), (LPARAM)GetDlgItem(h, cmb2));
        SendDlgItemMessageW(h, chx2, BM_SETCHECK, BST_CHECKED, 0);
        SendMessageW(h, WM_COMMAND, MAKEWPARAM(chx2, BN_CLICKED), (LPARAM)GetDlgItem(h, chx2));
        SetDlgItemTextW(h, cmb3, L"14");
    }
    if (fdrive.mode == 3) {
        SetWindowLongPtrW(h, DWLP_USER, (LONG_PTR)&hook_user_value);
        PostMessageW(h, WM_APP, 0, 0);
        return TRUE;
    }
    PostMessageW(h, WM_COMMAND, IDOK, 0);
    return TRUE;
}

// ------------------------------------------------------------ ChooseFontA, in child processes

// Runs 2 and 3 ended in ChooseFontA with an exception inside a dialog
// callback (0xC000041D), which no handler of the caller reaches, with and
// without an lpszStyle buffer. Each variant runs in a child process (this
// program with "fontA <n>"), so a crash ends only it; the hook catches
// faults of its own and prints the messages it gets, so the last line
// before a crash names the message. Run 4: all five returned in their
// own processes, so the exception was not ChooseFontA's own (D758).
//   0 no hook: another thread posts IDOK; CF_INITTOLOGFONTSTRUCT
//   1 the hook posts IDCANCEL
//   2 the hook types the face and 12 points, then posts IDOK; no
//     CF_INITTOLOGFONTSTRUCT
//   3 the hook posts IDOK; CF_INITTOLOGFONTSTRUCT (run 2's call)
//   4 as 3 with CF_USESTYLE and a style buffer (run 3's call)
#define FONT_A_VARIANTS 5

static struct {
    int variant;
    CHOOSEFONTA *ca;
    char face[LF_FACESIZE];
} adrive;

static UINT_PTR CALLBACK font_hook_a(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    UINT_PTR r = 0;
    __try {
        // The messages, but the frequent drawing and mouse ones.
        if (msg != WM_SETCURSOR && msg != WM_MOUSEMOVE && msg != WM_NCHITTEST && msg != WM_PAINT &&
            msg != WM_ERASEBKGND && msg != WM_NCPAINT && msg != WM_GETDLGCODE && msg != WM_ENTERIDLE &&
            !(msg >= WM_CTLCOLORMSGBOX && msg <= WM_CTLCOLORSTATIC)) {
            printf("observe font A variant %d hook msg 0x%x wp 0x%llx\n", adrive.variant, msg, (unsigned long long)wp);
        }
        if (msg == WM_COMMAND && LOWORD(wp) == IDOK && adrive.variant == 2) {
            // What the dialog holds when OK comes: the face box's text,
            // its list's selection and that item's text, the size box.
            char text[LF_FACESIZE] = "", item[LF_FACESIZE] = "", size[16] = "";
            GetDlgItemTextA(h, cmb1, text, LF_FACESIZE);
            LRESULT sel = SendDlgItemMessageA(h, cmb1, CB_GETCURSEL, 0, 0);
            if (sel >= 0 && SendDlgItemMessageA(h, cmb1, CB_GETLBTEXTLEN, (WPARAM)sel, 0) < LF_FACESIZE) {
                SendDlgItemMessageA(h, cmb1, CB_GETLBTEXT, (WPARAM)sel, (LPARAM)item);
            }
            GetDlgItemTextA(h, cmb3, size, 16);
            printf("observe font A variant 2 at OK face box \"%s\" selection %ld \"%s\" size box \"%s\"\n", text,
                   (long)sel, item, size);
        }
        if (msg == WM_INITDIALOG) {
            printf("observe font A variant %d init lp is the CHOOSEFONTA %d unicode %d\n", adrive.variant,
                   lp == (LPARAM)adrive.ca, IsWindowUnicode(h));
            if (adrive.variant == 2) {
                SetDlgItemTextA(h, cmb1, adrive.face);
                SetDlgItemTextA(h, cmb3, "12");
            }
            PostMessageW(h, WM_COMMAND, adrive.variant == 1 ? IDCANCEL : IDOK, 0);
            r = TRUE;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        printf("observe font A hook fault %s msg 0x%x\n", nt_status_name(GetExceptionCode()), msg);
    }
    return r;
}

static BOOL CALLBACK find_dialog(HWND h, LPARAM lp) {
    WCHAR c[16];
    if (GetClassNameW(h, c, 16) && wcscmp(c, L"#32770") == 0) {
        *(HWND *)lp = h;
        return FALSE;
    }
    return TRUE;
}

// Variant 0's closer: IDOK to the dialog of thread `p`, once it exists.
static DWORD WINAPI font_a_closer(LPVOID p) {
    DWORD tid = (DWORD)(UINT_PTR)p;
    for (int i = 0; i < 400; i++) {
        HWND found = NULL;
        EnumThreadWindows(tid, find_dialog, (LPARAM)&found);
        if (found) {
            PostMessageW(found, WM_COMMAND, IDOK, 0);
            return 0;
        }
        Sleep(50);
    }
    return 1;
}

// The child: one variant; its failures are its exit code.
static int font_a_child(int v) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    int dpi = screen_face();
    WideCharToMultiByte(CP_ACP, 0, face, -1, adrive.face, LF_FACESIZE, NULL, NULL);
    CHOOSEFONTA ca;
    LOGFONTA la;
    char style_a[LF_FACESIZE] = "Regular";
    memset(&la, 0, sizeof la);
    strcpy(la.lfFaceName, adrive.face);
    la.lfHeight = -MulDiv(12, dpi, 72);
    la.lfWeight = FW_NORMAL;
    la.lfCharSet = DEFAULT_CHARSET;
    memset(&ca, 0, sizeof ca);
    ca.lStructSize = sizeof ca;
    ca.lpLogFont = &la;
    ca.Flags = CF_SCREENFONTS | (v == 2 ? 0 : CF_INITTOLOGFONTSTRUCT) | (v == 0 ? 0 : CF_ENABLEHOOK);
    if (v != 0) {
        ca.lpfnHook = font_hook_a;
    }
    if (v == 4) {
        ca.Flags |= CF_USESTYLE;
        ca.lpszStyle = style_a;
    }
    adrive.variant = v;
    adrive.ca = &ca;
    if (v == 0) {
        CloseHandle(CreateThread(NULL, 0, font_a_closer, (LPVOID)(UINT_PTR)GetCurrentThreadId(), 0, NULL));
    }
    printf("observe font A variant %d calls\n", v);
    BOOL r = ChooseFontA(&ca);
    DWORD e = CommDlgExtendedError();
    printf("observe font A variant %d returned %d error 0x%lx\n", v, r, e);
    char what[64];
    snprintf(what, sizeof what, "font A variant %d", v);
    expect(what, r, v == 1 ? 0 : 1);
    expect("font A error", e, 0);
    if (r) {
        // Variant 2 only set the face box's text (WM_SETTEXT, no list
        // selection, no CBN_EDITCHANGE): Windows returned no face (run 5).
        check("font A face", strcmp(la.lfFaceName, v == 2 ? "" : adrive.face) == 0);
        expect("font A size", ca.iPointSize, 120);
        expect("font A height", la.lfHeight, -MulDiv(12, dpi, 72));
    }
    if (r && v == 4) {
        check("font A style", style_a[0] != 0 && !strstr(style_a, "Bold"));
        printf("observe font A style %s\n", style_a);
    }
    return fails;
}

static WCHAR self_path[MAX_PATH];

// This program again with `arg`, its output relayed; its exit code, -1
// when it did not start, -2 when it did not end in 60 s (then ended).
static long long run_child(const WCHAR *arg) {
    WCHAR cmd[MAX_PATH + 64];
    _snwprintf(cmd, MAX_PATH + 64, L"\"%ls\" %ls", self_path, arg);
    cmd[MAX_PATH + 63] = 0;
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE rd = NULL, wr = NULL;
    if (!CreatePipe(&rd, &wr, &sa, 1 << 16)) {
        return -1;
    }
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW si;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr;
    si.hStdError = wr;
    PROCESS_INFORMATION pi;
    memset(&pi, 0, sizeof pi);
    BOOL started = CreateProcessW(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi);
    CloseHandle(wr);
    if (!started) {
        CloseHandle(rd);
        return -1;
    }
    // The output is relayed while the child runs, so a full pipe never
    // stops it.
    char buf[4096];
    DWORD got = 0, avail = 0, w = WAIT_TIMEOUT, begun = GetTickCount();
    for (;;) {
        while (PeekNamedPipe(rd, NULL, 0, NULL, &avail, NULL) && avail &&
               ReadFile(rd, buf, avail < sizeof buf ? avail : sizeof buf, &got, NULL) && got) {
            fwrite(buf, 1, got, stdout);
        }
        w = WaitForSingleObject(pi.hProcess, 20);
        if (w == WAIT_OBJECT_0) {
            break;
        }
        if (GetTickCount() - begun > 60000) {
            TerminateProcess(pi.hProcess, 1);
            WaitForSingleObject(pi.hProcess, 5000);
            break;
        }
    }
    while (ReadFile(rd, buf, sizeof buf, &got, NULL) && got) {
        fwrite(buf, 1, got, stdout);
    }
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(rd);
    return w == WAIT_OBJECT_0 ? (long long)code : -2;
}

// run_child's answer as text: -1 and -2 by what they mean, an exit code
// with the top bit set by its NTSTATUS name (a fault ends a process with
// its exception code), any other in decimal (the child's failure count).
static const char *exit_text(long long code) {
    static char b[2][16];
    static unsigned n;
    if (code == -1)
        return "not started";
    if (code == -2)
        return "not ended in 60 s";
    if ((DWORD)code & 0x80000000u)
        return nt_status_name((LONG)(DWORD)code);
    char *p = b[n++ & 1];
    snprintf(p, sizeof b[0], "%lu", (unsigned long)(DWORD)code);
    return p;
}

static void test_font_a(void) {
    DWORD n = GetModuleFileNameW(NULL, self_path, MAX_PATH);
    self_path[n < MAX_PATH ? n : MAX_PATH - 1] = 0;
    for (int v = 0; v < FONT_A_VARIANTS; v++) {
        WCHAR arg[32];
        _snwprintf(arg, 32, L"fontA %d", v);
        arg[31] = 0;
        long long code = run_child(arg);
        printf("observe font A variant %d exit %s\n", v, exit_text(code));
        char what[64];
        snprintf(what, sizeof what, "font A variant %d exit", v);
        expect(what, code, 0);
    }
}

static void test_font(void) {
    int dpi = screen_face();
    check("a TrueType face", face[0] != 0);
    printf("observe font face %ls dpi %d\n", face, dpi);

    CHOOSEFONTW cf;
    LOGFONTW lf;
    long long r0;
    memset(&lf, 0, sizeof lf);
    memset(&cf, 0, sizeof cf);
    expect("font size 0", ChooseFontW(&cf), 0);
    expect("font size 0 error", CommDlgExtendedError(), CDERR_STRUCTSIZE);
    // A dialog Windows would show anyway is cancelled by the hook.
    cf.lStructSize = sizeof cf;
    cf.Flags = CF_SCREENFONTS | CF_ENABLEHOOK;
    cf.lpfnHook = font_hook;
    fdrive.mode = 5;
    fdrive.init_param = 0;
    // A NULL lpLogFont shows the dialog (run 2): Cancel, FALSE, no error.
    GUARD("font no LOGFONT", r0, ChooseFontW(&cf));
    expect("font no LOGFONT", r0, 0);
    expect("font no LOGFONT error", CommDlgExtendedError(), 0);
    check("font no LOGFONT dialog", fdrive.init_param == (LPARAM)&cf);
    cf.lpLogFont = &lf;
    cf.Flags = CF_SCREENFONTS | CF_LIMITSIZE | CF_ENABLEHOOK;
    cf.nSizeMin = 20;
    cf.nSizeMax = 10;
    expect("font max < min", ChooseFontW(&cf), 0);
    expect("font max < min error", CommDlgExtendedError(), CFERR_MAXLESSTHANMIN);
    cf.Flags = CF_PRINTERFONTS | CF_ENABLEHOOK;
    cf.nSizeMin = cf.nSizeMax = 0;
    if (no_printer) {
        expect("font printer fonts", ChooseFontW(&cf), 0);
        expect("font printer fonts error", CommDlgExtendedError(), CFERR_NOFONTS);
    }

    WCHAR style[LF_FACESIZE];
    for (int mode = 0; mode < 4; mode++) {
        if (!(font_mode_mask & (1u << mode))) {
            continue;
        }
        memset(&lf, 0, sizeof lf);
        wcscpy(lf.lfFaceName, face);
        lf.lfHeight = -MulDiv(12, dpi, 72);
        lf.lfWeight = FW_NORMAL;
        lf.lfCharSet = DEFAULT_CHARSET;
        memset(&cf, 0, sizeof cf);
        cf.lStructSize = sizeof cf;
        cf.lpLogFont = &lf;
        cf.Flags = CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_EFFECTS | CF_ENABLEHOOK | CF_USESTYLE;
        if (mode == 2) {
            // The limits in points, any int: INT_MAX is no overflow.
            cf.Flags |= CF_LIMITSIZE;
            cf.nSizeMin = 8;
            cf.nSizeMax = INT_MAX;
        }
        cf.rgbColors = RGB(255, 0, 0);
        cf.lpfnHook = font_hook;
        wcscpy(style, L"Regular");
        cf.lpszStyle = style;
        fdrive.mode = mode;
        fdrive.user_kept = 0;
        char what[64];
        snprintf(what, sizeof what, "font mode %d", mode);
        expect(what, ChooseFontW(&cf), 1);
        expect("font error", CommDlgExtendedError(), 0);
        check("font hook param", fdrive.init_param == (LPARAM)&cf);
        expect_str("font WM_CHOOSEFONT_GETLOGFONT", fdrive.got_face, face);
        expect_str("font face", lf.lfFaceName, face);
        expect("font colour", cf.rgbColors, RGB(255, 0, 0));
        check("font SCREEN_FONTTYPE", (cf.nFontType & SCREEN_FONTTYPE) != 0);
        // A TrueType face that is not a symbol face (run 3, Arial: 0x4).
        check("font TRUETYPE_FONTTYPE", (cf.nFontType & TRUETYPE_FONTTYPE) != 0);
        printf("observe font mode %d lfHeight %ld iPointSize %d nFontType 0x%x quality %u out %u clip %u\n", mode,
               lf.lfHeight, cf.iPointSize, cf.nFontType, lf.lfQuality, lf.lfOutPrecision, lf.lfClipPrecision);
        if (mode == 3) {
            check("font hook's DWLP_USER kept", fdrive.user_kept);
        }
        if (mode != 1) {
            expect("font size", cf.iPointSize, 120);
            expect("font height", lf.lfHeight, -MulDiv(12, dpi, 72));
            expect("font weight", lf.lfWeight, FW_NORMAL);
            check("font REGULAR_FONTTYPE", (cf.nFontType & REGULAR_FONTTYPE) != 0);
            // The face's own name for its normal style.
            check("font style regular", style[0] && !wcsstr(style, L"Bold") && !wcsstr(style, L"Italic"));
            printf("observe font mode %d style %ls\n", mode, style);
        } else {
            expect("font bold size", cf.iPointSize, 140);
            expect("font bold height", lf.lfHeight, -MulDiv(14, dpi, 72));
            expect("font bold weight", lf.lfWeight, FW_BOLD);
            expect("font underline", lf.lfUnderline, 1);
            expect("font no strikeout", lf.lfStrikeOut, 0);
            check("font BOLD_FONTTYPE", (cf.nFontType & BOLD_FONTTYPE) != 0);
            check("font bold style", wcsstr(style, L"Bold") != NULL);
            printf("observe font mode %d style %ls\n", mode, style);
        }
    }

    if (!in_child) {
        test_font_a();
    }
}

// ------------------------------------------------------------ printing

static void test_print(void) {
    WCHAR name[256];
    DWORD size = 256;
    BOOL has = GetDefaultPrinterW(name, &size);
    DWORD err = GetLastError();
    DWORD needed = 0, count = 0;
    BOOL listed = EnumPrintersW(PRINTER_ENUM_LOCAL, NULL, 2, NULL, 0, &needed, &count);
    printf("observe printers default %d (%lu) enum %d needed %lu count %lu\n", has, has ? 0 : err, listed, needed,
           count);
    no_printer = !has;
    if (no_printer) {
        expect("GetDefaultPrinterW error", err, ERROR_FILE_NOT_FOUND);
        expect("EnumPrintersW", listed, 1);
        expect("EnumPrintersW needed", needed, 0);
        expect("EnumPrintersW count", count, 0);
    }

    PRINTDLGW pd;
    memset(&pd, 0, sizeof pd);
    expect("PrintDlgW size 0", PrintDlgW(&pd), 0);
    expect("PrintDlgW size 0 error", CommDlgExtendedError(), CDERR_STRUCTSIZE);
    pd.lStructSize = sizeof pd;
    pd.Flags = PD_RETURNDEFAULT;
    BOOL r = PrintDlgW(&pd);
    printf("observe PrintDlgW default %d error 0x%lx\n", r, CommDlgExtendedError());
    if (no_printer) {
        expect("PrintDlgW default", r, 0);
        expect("PrintDlgW default error", CommDlgExtendedError(), PDERR_NODEFAULTPRN);
    } else {
        GlobalFree(pd.hDevMode);
        GlobalFree(pd.hDevNames);
    }

    PRINTDLGA pa;
    memset(&pa, 0, sizeof pa);
    expect("PrintDlgA size 0", PrintDlgA(&pa), 0);
    expect("PrintDlgA size 0 error", CommDlgExtendedError(), CDERR_STRUCTSIZE);
    pa.lStructSize = sizeof pa;
    pa.Flags = PD_RETURNDEFAULT;
    r = PrintDlgA(&pa);
    printf("observe PrintDlgA default %d error 0x%lx\n", r, CommDlgExtendedError());
    if (no_printer) {
        expect("PrintDlgA default", r, 0);
        expect("PrintDlgA default error", CommDlgExtendedError(), PDERR_NODEFAULTPRN);
    } else if (r) {
        GlobalFree(pa.hDevMode);
        GlobalFree(pa.hDevNames);
    }

    long long hr;
    // NULL: test_printdlgex_fault, in a child process.
    PRINTDLGEXW px;
    memset(&px, 0, sizeof px);
    expect("PrintDlgExW size 0", PrintDlgExW(&px), E_INVALIDARG);
    // PD_RETURNDEFAULT, no dialog: with no printer, E_FAIL and
    // PDERR_NODEFAULTPRN (minwine's rule, inferred).
    px.lStructSize = sizeof px;
    px.hwndOwner = GetDesktopWindow();
    px.Flags = PD_RETURNDEFAULT | PD_NOPAGENUMS;
    px.nStartPage = START_PAGE_GENERAL;
    hr = PrintDlgExW(&px);
    printf("observe PrintDlgExW default %s error 0x%lx\n", hresult_name(hr), CommDlgExtendedError());
    if (no_printer) {
        expect("PrintDlgExW default", hr, E_FAIL);
        expect("PrintDlgExW default error", CommDlgExtendedError(), PDERR_NODEFAULTPRN);
    } else if (hr == S_OK) {
        GlobalFree(px.hDevMode);
        GlobalFree(px.hDevNames);
    }

    // winspool.drv on a printer name that does not exist and on no handle:
    // the codes Windows gives with or without a printer (run 2).
    static WCHAR missing[] = L"minwine t46 no such printer";
    HANDLE hp = NULL;
    SetLastError(0);
    expect("OpenPrinterW missing", OpenPrinterW(missing, &hp, NULL), 0);
    expect("OpenPrinterW missing error", GetLastError(), ERROR_INVALID_PRINTER_NAME);
    check("OpenPrinterW missing handle", hp == NULL);
    SetLastError(0);
    expect("ClosePrinter NULL", ClosePrinter(NULL), 0);
    expect("ClosePrinter NULL error", GetLastError(), ERROR_INVALID_HANDLE);
    DWORD got = 0;
    SetLastError(0);
    expect("GetPrinterW NULL", GetPrinterW(NULL, 2, NULL, 0, &got), 0);
    expect("GetPrinterW NULL error", GetLastError(), ERROR_INVALID_HANDLE);
    SetLastError(0);
    expect("DeviceCapabilitiesW missing", DeviceCapabilitiesW(missing, NULL, DC_PAPERS, NULL, NULL), -1);
    expect("DeviceCapabilitiesW missing error", GetLastError(), ERROR_INVALID_PRINTER_NAME);
    SetLastError(0);
    expect("DocumentPropertiesW missing", DocumentPropertiesW(NULL, NULL, missing, NULL, NULL, 0), -1);
    expect("DocumentPropertiesW missing error", GetLastError(), ERROR_INVALID_HANDLE);
}

// ------------------------------------------------------------ SHCreateItemFromParsingName

static void test_shell_item(void) {
    WCHAR p[MAX_PATH];
    path_of(p, L"a.txt");
    IShellItem *item = NULL;
    HRESULT hr = SHCreateItemFromParsingName(p, NULL, &my_IID_IShellItem, (void **)&item);
    expect("item", hr, S_OK);
    if (item) {
        WCHAR *got = NULL;
        expect("item path", IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &got), S_OK);
        if (got) {
            expect_str("item path", got, p);
            CoTaskMemFree(got);
        }
        SFGAOF a = 0;
        IShellItem_GetAttributes(item, SFGAO_FOLDER | SFGAO_FILESYSTEM, &a);
        expect("item attributes", a, SFGAO_FILESYSTEM);
        IShellItem_Release(item);
    }
    item = NULL;
    path_of(p, L"sub");
    expect("folder item", SHCreateItemFromParsingName(p, NULL, &my_IID_IShellItem, (void **)&item), S_OK);
    if (item) {
        SFGAOF a = 0;
        IShellItem_GetAttributes(item, SFGAO_FOLDER, &a);
        expect("folder item attributes", a, SFGAO_FOLDER);
        IShellItem_Release(item);
    }
    item = (IShellItem *)1;
    path_of(p, L"missing.txt");
    expect("missing item", SHCreateItemFromParsingName(p, NULL, &my_IID_IShellItem, (void **)&item),
           HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND));
    check("missing item out", item == NULL);
    long long r;
    GUARD("NULL item", r, SHCreateItemFromParsingName(NULL, NULL, &my_IID_IShellItem, (void **)&item));
    expect("NULL item", r, E_INVALIDARG);

    // Forward slashes are refused: E_INVALIDARG (run 4).
    wcscpy(p, dir);
    for (WCHAR *c = p; *c; c++) {
        if (*c == L'\\') {
            *c = L'/';
        }
    }
    item = NULL;
    hr = SHCreateItemFromParsingName(p, NULL, &my_IID_IShellItem, (void **)&item);
    expect("forward-slash item", hr, E_INVALIDARG);
    if (item) {
        IShellItem_Release(item);
    }
}

// ------------------------------------------------------------ the COM file dialogs

typedef struct {
    IFileDialogEvents iface;
    LONG refs;
    const WCHAR *name; // the name to set, or NULL to cancel
    int folder_changes;
    int file_ok;
    int posted;
    HWND hwnd;
} Events;

// Every method Windows calls on the case's IFileDialogEvents prints its
// name first; its body runs under __try, a fault printing the method, so
// a crash inside the dialog names the last call (run 4 ended with
// 0xC000041D in the COM open test).
#define EV_BEGIN(name)                                                                                                 \
    printf("observe com event %s\n", name);                                                                           \
    __try {
#define EV_END(name)                                                                                                   \
    }                                                                                                                  \
    __except (EXCEPTION_EXECUTE_HANDLER) {                                                                             \
        printf("observe com event fault %s in %s\n", nt_status_name(GetExceptionCode()), name);                      \
    }

static HRESULT STDMETHODCALLTYPE ev_qi(IFileDialogEvents *t, REFIID riid, void **out) {
    HRESULT r = E_NOINTERFACE;
    printf("observe com event QueryInterface {%08lx-%04x-%04x}\n", riid->Data1, riid->Data2, riid->Data3);
    __try {
        if (IsEqualIID(riid, &my_IID_IUnknown) || IsEqualIID(riid, &my_IID_IFileDialogEvents)) {
            *out = t;
            InterlockedIncrement(&((Events *)t)->refs);
            r = S_OK;
        } else {
            *out = NULL;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        printf("observe com event fault %s in QueryInterface\n", nt_status_name(GetExceptionCode()));
    }
    return r;
}
static ULONG STDMETHODCALLTYPE ev_addref(IFileDialogEvents *t) {
    ULONG n = InterlockedIncrement(&((Events *)t)->refs);
    printf("observe com event AddRef %lu\n", n);
    return n;
}
static ULONG STDMETHODCALLTYPE ev_release(IFileDialogEvents *t) {
    ULONG n = InterlockedDecrement(&((Events *)t)->refs);
    printf("observe com event Release %lu\n", n);
    return n;
}
static HRESULT STDMETHODCALLTYPE ev_file_ok(IFileDialogEvents *t, IFileDialog *d) {
    (void)d;
    EV_BEGIN("OnFileOk")
    ((Events *)t)->file_ok++;
    EV_END("OnFileOk")
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_folder_changing(IFileDialogEvents *t, IFileDialog *d, IShellItem *i) {
    (void)t;
    (void)d;
    (void)i;
    EV_BEGIN("OnFolderChanging")
    EV_END("OnFolderChanging")
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_folder_change(IFileDialogEvents *t, IFileDialog *d) {
    Events *e = (Events *)t;
    EV_BEGIN("OnFolderChange")
    e->folder_changes++;
    if (!e->posted) {
        IOleWindow *w = NULL;
        if (SUCCEEDED(IFileDialog_QueryInterface(d, &my_IID_IOleWindow, (void **)&w)) && w) {
            IOleWindow_GetWindow(w, &e->hwnd);
            IOleWindow_Release(w);
        }
        if (e->hwnd) {
            if (e->name) {
                printf("observe com event OnFolderChange SetFileName %s\n",
                       hresult_name(IFileDialog_SetFileName(d, e->name)));
            }
            PostMessageW(e->hwnd, WM_COMMAND, e->name ? IDOK : IDCANCEL, 0);
            printf("observe com event OnFolderChange posted %s\n", e->name ? "IDOK" : "IDCANCEL");
            e->posted = 1;
        }
    }
    EV_END("OnFolderChange")
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_selection_change(IFileDialogEvents *t, IFileDialog *d) {
    (void)t;
    (void)d;
    EV_BEGIN("OnSelectionChange")
    EV_END("OnSelectionChange")
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_share(IFileDialogEvents *t, IFileDialog *d, IShellItem *i,
                                          FDE_SHAREVIOLATION_RESPONSE *r) {
    (void)t;
    (void)d;
    (void)i;
    (void)r;
    EV_BEGIN("OnShareViolation")
    EV_END("OnShareViolation")
    return E_NOTIMPL;
}
static HRESULT STDMETHODCALLTYPE ev_type_change(IFileDialogEvents *t, IFileDialog *d) {
    (void)t;
    (void)d;
    EV_BEGIN("OnTypeChange")
    EV_END("OnTypeChange")
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE ev_overwrite(IFileDialogEvents *t, IFileDialog *d, IShellItem *i,
                                              FDE_OVERWRITE_RESPONSE *r) {
    (void)t;
    (void)d;
    (void)i;
    EV_BEGIN("OnOverwrite")
    *r = FDEOR_ACCEPT;
    EV_END("OnOverwrite")
    return S_OK;
}

static IFileDialogEventsVtbl ev_vtbl = {ev_qi,           ev_addref,          ev_release,          ev_file_ok,
                                        ev_folder_changing, ev_folder_change, ev_selection_change, ev_share,
                                        ev_type_change,  ev_overwrite};

static void init_events(Events *e, const WCHAR *name) {
    memset(e, 0, sizeof *e);
    e->iface.lpVtbl = &ev_vtbl;
    e->refs = 1;
    e->name = name;
}

static IShellItem *folder_item(void) {
    IShellItem *item = NULL;
    SHCreateItemFromParsingName(dir, NULL, &my_IID_IShellItem, (void **)&item);
    return item;
}

static void test_com_open(void) {
    IFileOpenDialog *d = NULL;
    HRESULT hr = CoCreateInstance(&my_CLSID_FileOpenDialog, NULL, CLSCTX_INPROC_SERVER, &my_IID_IFileOpenDialog,
                                  (void **)&d);
    expect("FileOpenDialog", hr, S_OK);
    if (!d) {
        return;
    }
    FILEOPENDIALOGOPTIONS fos = 0;
    IFileOpenDialog_GetOptions(d, &fos);
    // FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR (run 4: 0x1808).
    expect("open options", fos, FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR);
    COMDLG_FILTERSPEC types[] = {{L"Text", L"*.txt"}, {L"All", L"*.*"}};
    expect("SetFileTypes", IFileOpenDialog_SetFileTypes(d, 2, types), S_OK);
    IShellItem *f = folder_item();
    expect("SetFolder", IFileOpenDialog_SetFolder(d, f), S_OK);
    Events e;
    init_events(&e, L"c.txt");
    DWORD cookie = 0;
    expect("Advise", IFileOpenDialog_Advise(d, &e.iface, &cookie), S_OK);
    check("cookie", cookie != 0);
    printf("observe com open Show begins\n");
    expect("Show", IFileOpenDialog_Show(d, NULL), S_OK);
    printf("observe com open Show returned\n");
    check("GetWindow in OnFolderChange", e.hwnd != NULL);
    expect("OnFileOk", e.file_ok, 1);
    IShellItem *r = NULL;
    expect("GetResult", IFileOpenDialog_GetResult(d, &r), S_OK);
    if (r) {
        WCHAR *got = NULL, want[MAX_PATH];
        path_of(want, L"c.txt");
        IShellItem_GetDisplayName(r, SIGDN_FILESYSPATH, &got);
        if (got) {
            expect_str("open result", got, want);
            CoTaskMemFree(got);
        }
        IShellItem_Release(r);
    }
    UINT index = 0;
    IFileOpenDialog_GetFileTypeIndex(d, &index);
    expect("open type index", index, 1);
    WCHAR cwd[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, cwd);
    expect_str("COM open keeps the current directory", cwd, start);
    expect("Unadvise", IFileOpenDialog_Unadvise(d, cookie), S_OK);
    IFileOpenDialog_Release(d);

    // A cancel.
    d = NULL;
    CoCreateInstance(&my_CLSID_FileOpenDialog, NULL, CLSCTX_INPROC_SERVER, &my_IID_IFileOpenDialog, (void **)&d);
    if (d) {
        IFileOpenDialog_SetFolder(d, f);
        init_events(&e, NULL);
        IFileOpenDialog_Advise(d, &e.iface, &cookie);
        printf("observe com open cancel Show begins\n");
        expect("Show cancelled", IFileOpenDialog_Show(d, NULL), HRESULT_FROM_WIN32(ERROR_CANCELLED));
        printf("observe com open cancel Show returned\n");
        r = NULL;
        check("no result after cancel", FAILED(IFileOpenDialog_GetResult(d, &r)) && r == NULL);
        IFileOpenDialog_Unadvise(d, cookie);
        IFileOpenDialog_Release(d);
    }
    if (f) {
        IShellItem_Release(f);
    }
}

static void test_com_save(void) {
    IFileSaveDialog *d = NULL;
    HRESULT hr = CoCreateInstance(&my_CLSID_FileSaveDialog, NULL, CLSCTX_INPROC_SERVER, &my_IID_IFileSaveDialog,
                                  (void **)&d);
    expect("FileSaveDialog", hr, S_OK);
    if (!d) {
        return;
    }
    // comdlg32's DllCanUnloadNow: S_FALSE while a dialog object lives
    // (run 5) and after (runs 5 and 6, D760).
    HRESULT(WINAPI * can_unload)(void) =
        (HRESULT(WINAPI *)(void))(void *)GetProcAddress(GetModuleHandleW(L"comdlg32.dll"), "DllCanUnloadNow");
    check("DllCanUnloadNow", can_unload != NULL);
    if (can_unload) {
        expect("DllCanUnloadNow with a dialog", can_unload(), S_FALSE);
    }
    FILEOPENDIALOGOPTIONS fos = 0;
    IFileSaveDialog_GetOptions(d, &fos);
    // Run 5: 0x880a.
    expect("save options", fos, FOS_OVERWRITEPROMPT | FOS_NOREADONLYRETURN | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR);
    IFileDialogCustomize *c = NULL;
    expect("IFileDialogCustomize", IFileSaveDialog_QueryInterface(d, &my_IID_IFileDialogCustomize, (void **)&c),
           S_OK);
    if (c) {
        expect("AddCheckButton", IFileDialogCustomize_AddCheckButton(c, 100, L"Extra", TRUE), S_OK);
        BOOL on = FALSE;
        IFileDialogCustomize_GetCheckButtonState(c, 100, &on);
        expect("check button state", on, TRUE);
        expect("SetCheckButtonState", IFileDialogCustomize_SetCheckButtonState(c, 100, FALSE), S_OK);
    }
    IFileSaveDialog_SetDefaultExtension(d, L"txt");
    IShellItem *f = folder_item();
    IFileSaveDialog_SetFolder(d, f);
    Events e;
    init_events(&e, L"saved");
    DWORD cookie = 0;
    IFileSaveDialog_Advise(d, &e.iface, &cookie);
    printf("observe com save Show begins\n");
    expect("save Show", IFileSaveDialog_Show(d, NULL), S_OK);
    printf("observe com save Show returned\n");
    IShellItem *r = NULL;
    expect("save GetResult", IFileSaveDialog_GetResult(d, &r), S_OK);
    if (r) {
        WCHAR *got = NULL, want[MAX_PATH];
        path_of(want, L"saved.txt");
        IShellItem_GetDisplayName(r, SIGDN_FILESYSPATH, &got);
        if (got) {
            expect_str("save result", got, want);
            CoTaskMemFree(got);
        }
        IShellItem_Release(r);
    }
    if (c) {
        BOOL on = TRUE;
        IFileDialogCustomize_GetCheckButtonState(c, 100, &on);
        expect("check button state after Show", on, FALSE);
        IFileDialogCustomize_Release(c);
    }
    IFileSaveDialog_Unadvise(d, cookie);
    IFileSaveDialog_Release(d);
    if (f) {
        IShellItem_Release(f);
    }
    // None left: still S_FALSE (runs 5 and 6).
    if (can_unload) {
        expect("DllCanUnloadNow after", can_unload(), S_FALSE);
    }
}

// OK with a NULL lpstrFile or lpLogFont: unobserved, so last, as Windows
// may fault inside the dialog where no handler reaches. minwine writes
// the rest and returns TRUE (D756, inferred).
static void test_null_buffers_ok(void) {
    OPENFILENAMEW o;
    long long r;
    init_ofn(&o, OFN_FILEMUSTEXIST);
    o.lpstrFile = NULL;
    reset_drive(L"a.txt", IDOK);
    printf("observe open no buffer OK begins\n");
    GUARD("open no buffer OK", r, GetOpenFileNameW(&o));
    DWORD e = CommDlgExtendedError();
    printf("observe open no buffer OK %lld error 0x%lx title %ls nFileOffset at the name %d\n", r, e, title,
           o.nFileOffset == wcslen(dir) + 1);
    expect("open no buffer OK", r, 1);
    expect("open no buffer OK error", e, 0);
    expect_str("open no buffer OK title", title, L"a.txt");
    back_to_start();

    CHOOSEFONTW cf;
    memset(&cf, 0, sizeof cf);
    cf.lStructSize = sizeof cf;
    cf.Flags = CF_SCREENFONTS | CF_ENABLEHOOK;
    cf.lpfnHook = font_hook;
    screen_face();
    fdrive.mode = 6;
    printf("observe font no LOGFONT OK begins\n");
    GUARD("font no LOGFONT OK", r, ChooseFontW(&cf));
    e = CommDlgExtendedError();
    printf("observe font no LOGFONT OK %lld error 0x%lx iPointSize %d\n", r, e, cf.iPointSize);
    expect("font no LOGFONT OK", r, 1);
    expect("font no LOGFONT OK error", e, 0);
    expect("font no LOGFONT OK size", cf.iPointSize, 120);
}

// ------------------------------------------------------------ the faulting calls

// The calls Windows faults on inside comdlg32 (runs 2 to 5). A fault there
// unwinds out of the call past whatever it set up: run 5 left a thread
// timer in the queue after the colour test, and a child that ran on from
// it ended in 0xC0000409 at the next dialogs (D759). So they run only in
// child processes, never in the case's own process.

// ChooseColorW with lpCustColors NULL faults before any dialog callback
// (run 2: the fault reached this handler).
static void test_color_fault(void) {
    CHOOSECOLORW cc;
    long long r0;
    memset(&cc, 0, sizeof cc);
    cc.lStructSize = sizeof cc;
    cc.lpCustColors = NULL;
    cc.Flags = CC_ENABLEHOOK;
    cc.lpfnHook = color_hook;
    cdrive.mode = 4;
    cdrive.cc = &cc;
    cdrive.init_param = 0;
    GUARD("color no custom colours", r0, ChooseColorW(&cc));
    check("color no custom colours faults", r0 == FAULTED);
    check("color no custom colours before the dialog", cdrive.init_param == 0);
}

static void test_printdlgex_fault(void) {
    long long hr;
    GUARD("PrintDlgExW NULL", hr, PrintDlgExW(NULL));
    check("PrintDlgExW NULL faults", hr == FAULTED);
}

// The module an address is in, by file name ("none" outside any).
static void module_of(ULONG_PTR a, char *out, int n) {
    HMODULE m = NULL;
    WCHAR p[MAX_PATH];
    snprintf(out, n, "none");
    if (a && GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                                (LPCWSTR)a, &m) &&
        m) {
        DWORD k = GetModuleFileNameW(m, p, MAX_PATH);
        p[k < MAX_PATH ? k : MAX_PATH - 1] = 0;
        const WCHAR *b = wcsrchr(p, L'\\');
        b = b ? b + 1 : p;
        snprintf(out, n, "%ls", b);
    }
}

// A message as an observe line: the timer procedure's module for
// WM_TIMER, the window's class when it is alive.
static void show_msg(const char *what, const MSG *m) {
    char where[MAX_PATH] = "";
    if (m->message == WM_TIMER && m->lParam) {
        char mod[MAX_PATH];
        module_of((ULONG_PTR)m->lParam, mod, MAX_PATH);
        snprintf(where, sizeof where, " timer procedure in %s", mod);
    }
    char cls[64] = "";
    if (m->hwnd && IsWindow(m->hwnd)) {
        GetClassNameA(m->hwnd, cls, sizeof cls);
    }
    printf("observe %s msg 0x%x wp 0x%llx window %s%s%s%s\n", what, m->message, (unsigned long long)m->wParam,
           !m->hwnd ? "none" : IsWindow(m->hwnd) ? "alive" : "gone", cls[0] ? " class " : "", cls, where);
}

// Dispatches what is in the queue for half a second, each message
// printed first.
static void test_pump(void) {
    DWORD begun = GetTickCount();
    int n = 0;
    while (GetTickCount() - begun < 500 && n < 50) {
        MSG m;
        if (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) {
            show_msg("pump dispatches", &m);
            n++;
            TranslateMessage(&m);
            DispatchMessageW(&m);
        } else {
            Sleep(10);
        }
    }
    printf("observe pump dispatched %d\n", n);
}

// ------------------------------------------------------------ the tests, by name

static void test_font_without_3(void) {
    font_mode_mask = 0x7;
    test_font();
    font_mode_mask = 0xF;
}

static void test_font_only_3(void) {
    font_mode_mask = 0x8;
    test_font();
    font_mode_mask = 0xF;
}

// ChooseFontA's call of runs 2 and 3 (variant 3), in this process.
static void test_font_a_here(void) {
    font_a_child(3);
}

static const struct {
    const char *name;
    void (*run)(void);
} tests[] = {
    {"print", test_print},
    {"ofn-errors", test_ofn_errors},
    {"open-single", test_open_single},
    {"open-multi", test_open_multi},
    {"save", test_save},
    {"open-a", test_open_a},
    {"color", test_color},
    {"font", test_font},
    {"font-without-3", test_font_without_3},
    {"font-only-3", test_font_only_3},
    {"font-a-here", test_font_a_here},
    {"shell-item", test_shell_item},
    {"com-open", test_com_open},
    {"com-save", test_com_save},
    {"null-buffers", test_null_buffers_ok},
    {"color-fault", test_color_fault},
    {"printdlgex-fault", test_printdlgex_fault},
    {"pump", test_pump},
};

// What a test leaves in the thread's queue (a hook's posted message may
// outlive its dialog): GetQueueStatus' messages, and the first one.
static void queue_after(const char *name) {
    DWORD q = GetQueueStatus(QS_ALLINPUT);
    MSG m;
    if (PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE)) {
        char what[96];
        snprintf(what, sizeof what, "queue after %s 0x%lx first", name, (unsigned long)HIWORD(q));
        show_msg(what, &m);
    } else {
        printf("observe queue after %s 0x%lx empty\n", name, (unsigned long)HIWORD(q));
    }
}

static void run_test(const char *name) {
    for (size_t i = 0; i < sizeof tests / sizeof tests[0]; i++) {
        if (strcmp(tests[i].name, name) == 0) {
            tests[i].run();
            queue_after(name);
            return;
        }
    }
    printf("FAIL no test %s\n", name);
    fails++;
}

// The tests of `names` in a child process ("run <names>"), its exit code
// printed and, if `checked`, checked; the parent goes on whatever the
// child does.
static void in_child_process(const char *what, const WCHAR *names, int checked) {
    if (!self_path[0]) {
        DWORD n = GetModuleFileNameW(NULL, self_path, MAX_PATH);
        self_path[n < MAX_PATH ? n : MAX_PATH - 1] = 0;
    }
    WCHAR arg[256];
    _snwprintf(arg, 256, L"run %ls", names);
    arg[255] = 0;
    printf("observe child %s begins\n", what);
    long long code = run_child(arg);
    printf("observe child %s exit %s\n", what, exit_text(code));
    if (checked) {
        char label[96];
        snprintf(label, sizeof label, "child %s exit", what);
        expect(label, code, 0);
    }
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc >= 3 && strcmp(argv[1], "fontA") == 0) {
        return font_a_child(atoi(argv[2]));
    }
    if (argc >= 2 && strcmp(argv[1], "run") == 0) {
        in_child = 1;
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        setup();
        expect("CoInitializeEx", CoInitializeEx(NULL, COINIT_APARTMENTTHREADED), S_OK);
        for (int i = 2; i < argc; i++) {
            run_test(argv[i]);
        }
        CoUninitialize();
        printf("child failures %d\n", fails);
        return fails;
    }
    setup();
    expect("CoInitializeEx", CoInitializeEx(NULL, COINIT_APARTMENTTHREADED), S_OK);
    static const char *const before[] = {"print", "ofn-errors", "open-single", "open-multi", "save",
                                         "open-a", "color",      "font",        "shell-item"};
    for (size_t i = 0; i < sizeof before / sizeof before[0]; i++) {
        run_test(before[i]);
    }
    // The calls Windows faults on, in child processes: alone (what the
    // fault leaves in the queue), then dispatching it, then a dialog test
    // after it. Windows' ChooseColorW leaves a live #32770 window behind
    // its fault, and the next dialog in that process ends in 0xC000041D
    // (run 6): that child's exit is Windows' evidence, printed, not
    // checked; minwine faults before it makes a window (D760).
    in_child_process("color-fault", L"color-fault", 1);
    in_child_process("color-fault then pump", L"color-fault pump", 1);
    in_child_process("color-fault then font", L"color-fault font", 0);
    in_child_process("printdlgex-fault", L"printdlgex-fault", 1);
    in_child_process("printdlgex-fault then pump", L"printdlgex-fault pump", 1);
    in_child_process("printdlgex-fault then font", L"printdlgex-fault font", 1);
    // Runs 2 to 4 ended in 0xC000041D at the first dialog after test_font,
    // run 4 at the COM open test; with the faulting calls out of this
    // process the rest runs here again, last (D759; run 6 ran it to the
    // end).
    static const char *const after[] = {"com-open", "com-save", "null-buffers"};
    for (size_t i = 0; i < sizeof after / sizeof after[0]; i++) {
        run_test(after[i]);
    }
    CoUninitialize();
    printf("t46_comdlg32: %d failures\n", fails);
    return fails;
}
