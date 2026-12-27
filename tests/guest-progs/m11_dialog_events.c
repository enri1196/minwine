// level: kernel32-only
// link: user32 comdlg32 ole32 shell32
//
// M11 (D1345, D1346): what a program hears from comdlg32's file dialogs.
// Self-checking (the case has `oracle = no`): it prints "FAIL <check>" for each
// check that does not hold and exits with the number of failures.
// `m11_wow64_dialog_events` is the same program built for x86.
//
//   select    a file chosen in the list of a dialog for one file, then of one
//             for several (D1345). The list is minwine's own list box, which
//             has the ID that dlgs.h gives it; Windows' is a list view, so
//             native run r2 (52106714478, D1419) waited in the first dialog
//             until its time was up: nothing here is confirmed by it
//   unadvise  an event sink that removes itself and another one during an
//             event: none is called after Unadvise or released while its
//             method runs (D1346)
//
// No path is printed.

#define _WIN32_WINNT 0x0A00
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <commdlg.h>
#include <dlgs.h>
#include <shobjidl.h>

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

static WCHAR dir[MAX_PATH];

static void path_of(WCHAR *to, const WCHAR *leaf) {
    lstrcpyW(to, dir);
    lstrcatW(to, L"\\");
    lstrcatW(to, leaf);
}

static void make_file(const WCHAR *leaf) {
    WCHAR p[MAX_PATH];
    path_of(p, leaf);
    CloseHandle(CreateFileW(p, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0));
}

// ------------------------------------------------------------ select

static int several, selections;
static WCHAR name_shown[MAX_PATH];

static UINT_PTR CALLBACK hook(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)wp;
    if (msg != WM_NOTIFY) {
        return 0;
    }
    HWND dlg = GetParent(h);
    switch (((NMHDR *)lp)->code) {
    case CDN_FOLDERCHANGE: {
        HWND list = GetDlgItem(dlg, lst1);
        if (several) {
            SendMessageW(list, LB_SETSEL, TRUE, 0);
            SendMessageW(list, LB_SETSEL, TRUE, 1);
        } else {
            SendMessageW(list, LB_SETCURSEL, 1, 0);
        }
        PostMessageW(dlg, WM_COMMAND, MAKEWPARAM(lst1, LBN_SELCHANGE), (LPARAM)list);
        PostMessageW(dlg, WM_COMMAND, IDOK, 0);
        break;
    }
    case CDN_SELCHANGE:
        selections++;
        SendMessageW(dlg, CDM_GETSPEC, MAX_PATH, (LPARAM)name_shown);
        break;
    }
    return 0;
}

static void select_files(void) {
    for (several = 0; several < 2; several++) {
        WCHAR file[MAX_PATH * 2], want[MAX_PATH];
        OPENFILENAMEW o;
        memset(file, 0, sizeof file);
        memset(&o, 0, sizeof o);
        o.lStructSize = sizeof o;
        o.lpstrFile = file;
        o.nMaxFile = MAX_PATH * 2;
        o.lpstrInitialDir = dir;
        o.Flags = OFN_EXPLORER | OFN_ENABLEHOOK | (several ? OFN_ALLOWMULTISELECT : 0);
        o.lpfnHook = hook;
        selections = 0;
        name_shown[0] = 0;
        check(several ? "select several" : "select one", GetOpenFileNameW(&o));
        check("select: one CDN_SELCHANGE", selections == 1);
        if (several) {
            check("select several: names", lstrcmpW(name_shown, L"\"a.txt\" \"b.txt\"") == 0);
            check("select several: folder", lstrcmpW(file, dir) == 0);
            check("select several: first", lstrcmpW(file + lstrlenW(dir) + 1, L"a.txt") == 0);
            check("select several: second", lstrcmpW(file + lstrlenW(dir) + 7, L"b.txt") == 0);
        } else {
            path_of(want, L"b.txt");
            check("select one: name", lstrcmpW(name_shown, L"b.txt") == 0);
            check("select one: file", lstrcmpW(file, want) == 0);
        }
    }
}

// ------------------------------------------------------------ unadvise

// An event sink. Its memory outlives its last reference, so that a call after
// that shows.
typedef struct {
    IFileDialogEvents events;
    LONG refs;
    DWORD cookie;
    int removed;       // Unadvise has answered
    int calls;         // events heard
    int calls_removed; // of them, after Unadvise
    int calls_dead;    // calls of any method after the last Release
} Sink;

static Sink sinks[3];
static IFileDialog *dialog;
static int held_after_unadvise;

static Sink *called(IFileDialogEvents *t) {
    Sink *s = (Sink *)t;
    if (s->refs == 0) {
        s->calls_dead++;
    }
    return s;
}

static HRESULT heard(IFileDialogEvents *t) {
    Sink *s = called(t);
    s->calls++;
    s->calls_removed += s->removed;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE s_query(IFileDialogEvents *t, REFIID iid, void **o) {
    (void)iid;
    called(t);
    *o = 0;
    return E_NOINTERFACE;
}

static ULONG STDMETHODCALLTYPE s_add_ref(IFileDialogEvents *t) {
    return ++called(t)->refs;
}

static ULONG STDMETHODCALLTYPE s_release(IFileDialogEvents *t) {
    return --called(t)->refs;
}

static HRESULT STDMETHODCALLTYPE s_ok(IFileDialogEvents *t, IFileDialog *d) {
    (void)d;
    return heard(t);
}

static HRESULT STDMETHODCALLTYPE s_changing(IFileDialogEvents *t, IFileDialog *d, IShellItem *i) {
    (void)d;
    (void)i;
    return heard(t);
}

static void unadvise(Sink *s) {
    check("unadvise", IFileDialog_Unadvise(dialog, s->cookie) == S_OK);
    s->removed = 1;
}

static HRESULT STDMETHODCALLTYPE s_change(IFileDialogEvents *t, IFileDialog *d) {
    heard(t);
    if ((Sink *)t == &sinks[0] && !sinks[0].removed) {
        unadvise(&sinks[0]);
        // The dialog still holds the sink whose method this is.
        held_after_unadvise = sinks[0].refs > 0;
        unadvise(&sinks[1]);
        IOleWindow *w = 0;
        HWND h = 0;
        IFileDialog_QueryInterface(d, &IID_IOleWindow, (void **)&w);
        IOleWindow_GetWindow(w, &h);
        IOleWindow_Release(w);
        PostMessageW(h, WM_COMMAND, IDCANCEL, 0);
    }
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE s_simple(IFileDialogEvents *t, IFileDialog *d) {
    (void)d;
    return heard(t);
}

static HRESULT STDMETHODCALLTYPE s_share(IFileDialogEvents *t, IFileDialog *d, IShellItem *i,
                                         FDE_SHAREVIOLATION_RESPONSE *r) {
    (void)d;
    (void)i;
    (void)r;
    return heard(t);
}

static HRESULT STDMETHODCALLTYPE s_overwrite(IFileDialogEvents *t, IFileDialog *d, IShellItem *i,
                                             FDE_OVERWRITE_RESPONSE *r) {
    (void)d;
    (void)i;
    (void)r;
    return heard(t);
}

static IFileDialogEventsVtbl table = {s_query,  s_add_ref, s_release, s_ok,     s_changing,
                                      s_change, s_simple,  s_share,   s_simple, s_overwrite};

static void unadvise_in_an_event(void) {
    IShellItem *folder = 0;
    HRESULT r = CoCreateInstance(&CLSID_FileOpenDialog, 0, CLSCTX_INPROC_SERVER, &IID_IFileDialog, (void **)&dialog);
    check("unadvise: a dialog", r == S_OK);
    if (r != S_OK) {
        return;
    }
    if (SHCreateItemFromParsingName(dir, 0, &IID_IShellItem, (void **)&folder) == S_OK) {
        IFileDialog_SetFolder(dialog, folder);
        IShellItem_Release(folder);
    }
    for (int i = 0; i < 3; i++) {
        sinks[i].events.lpVtbl = &table;
        sinks[i].refs = 1;
        check("unadvise: advise", IFileDialog_Advise(dialog, &sinks[i].events, &sinks[i].cookie) == S_OK);
        // The dialog's reference is the last one.
        IFileDialogEvents_Release(&sinks[i].events);
    }
    check("unadvise: show", IFileDialog_Show(dialog, 0) == HRESULT_FROM_WIN32(ERROR_CANCELLED));
    check("unadvise: the sink that removes itself is held", held_after_unadvise);
    check("unadvise: it hears nothing more", sinks[0].calls_removed == 0);
    check("unadvise: the one it removed hears nothing more", sinks[1].calls_removed == 0);
    check("unadvise: the other one hears", sinks[2].calls > 0);
    check("unadvise: both are released", sinks[0].refs == 0 && sinks[1].refs == 0);
    check("unadvise: the other one is not", sinks[2].refs == 1);
    IFileDialog_Release(dialog);
    check("unadvise: it is released with the dialog", sinks[2].refs == 0);
    for (int i = 0; i < 3; i++) {
        check("unadvise: no call after the last Release", sinks[i].calls_dead == 0);
    }
}

void entry(void) {
    GetCurrentDirectoryW(MAX_PATH - 40, dir);
    if (dir[lstrlenW(dir) - 1] == L'\\') {
        dir[lstrlenW(dir) - 1] = 0;
    }
    lstrcatW(dir, L"\\m11events");
    CreateDirectoryW(dir, 0);
    make_file(L"a.txt");
    make_file(L"b.txt");
    CoInitializeEx(0, COINIT_APARTMENTTHREADED);
    select_files();
    unadvise_in_an_event();
    WCHAR p[MAX_PATH];
    path_of(p, L"a.txt");
    DeleteFileW(p);
    path_of(p, L"b.txt");
    DeleteFileW(p);
    SetCurrentDirectoryW(L"C:\\");
    check("tidy", RemoveDirectoryW(dir));
    CoUninitialize();
    out(failures ? "m11_dialog_events: failed\r\n" : "m11_dialog_events: ok\r\n");
    ExitProcess(failures);
}
