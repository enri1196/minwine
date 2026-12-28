// level: crt
// link: advapi32 user32
// cflags: -fms-extensions
//
// What shlwapi.dll promises when another thread changes a text or uses the same object
// during the call, and when a pointer is bad (D1467). Checked by the program itself
// (D49): each line is `label: ok` or `label: FAIL`, and the exit code says whether one
// failed. An argument chooses the checks whose labels have it.
//
// m11_shlwapi_strict.c has the checks where Windows itself loses memory or takes a file for a
// folder (run C44 of docs/m11-evidence/typed) or ends the program when two threads share an
// object (run C46), and those of message boxes and of a window procedure that faults: minwine's
// own promise, and nothing to ask Windows.
#ifndef STRICT
#define STRICT 0
#endif
#include "m11_shlwapi_ask.h"
#include <shlguid.h>
#include <shtypes.h>

static int fails;
#define KEY L"Software\\m11-shlwapi-races"
#define CLASS L"Software\\Classes\\"

static void check(const char *what, long long wrong) {
    if (wrong) printf("%s: FAIL (%lld)\n", what, wrong);
    else printf("%s: ok\n", what);
    fails += wrong != 0;
}

static const char *chosen = "";
#define WANTED(what) (strstr(what, chosen) != NULL)
#define OURS(what) (STRICT && WANTED(what))
#define SAME(what) (!STRICT && WANTED(what))

static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}

static LSTATUS set(const WCHAR *key, const WCHAR *name, const WCHAR *text, DWORD bytes) {
    HKEY k;
    LSTATUS r = RegCreateKeyExW(HKEY_CURRENT_USER, key, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL);
    if (r) return r;
    r = RegSetValueExW(k, name, 0, REG_SZ, (const BYTE *)text, bytes);
    RegCloseKey(k);
    return r;
}
#define SET(key, name, text) set(key, name, text, sizeof text)

// ------------------------------------------------------------- texts that change

static volatile LONG stop;
static void (*change)(int);

static DWORD WINAPI changer(void *data) {
    (void)data;
    for (int i = 0; !stop; i++) {
        change(i & 1);
        for (volatile int wait = 0; wait < 20; wait++) {}
    }
    return 0;
}

/// Run `call` `times` times while `how` goes on changing what it reads: how often it was
/// wrong.
static int during(int (*call)(void), int times, void (*how)(int)) {
    int wrong = 0;
    change = how, stop = 0;
    HANDLE t = CreateThread(NULL, 0, changer, NULL, 0, NULL);
    DWORD until = GetTickCount() + 8000;
    for (int i = 0; i < times && GetTickCount() < until; i++) wrong += call();
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    return wrong;
}

static WCHAR text[80];
static void shorter(int odd) { *(volatile WCHAR *)&text[4] = odd ? 0 : 'x'; }

/// The text is one of 4 or of 64 characters, and so is its copy.
static int compact_wrong(void) {
    F(BOOL, PathCompactPathExW, (LPWSTR, LPCWSTR, UINT, DWORD));
    WCHAR out[200];
    if (!pPathCompactPathExW(out, text, 200, 0)) return 1;
    int n = lstrlenW(out);
    for (int i = 0; i < n; i++)
        if (out[i] != 'x') return 1;
    return n != 4 && n != 64;
}

static WCHAR place[MAX_PATH + 40], file[MAX_PATH + 40];
static int letter;
static void other_place(int odd) { *(volatile WCHAR *)&place[letter] = odd ? 'a' : 'b'; }

/// `a…` is a folder and `b…` a file, which is no folder to make one of the system's.
static int folder_wrong(void) {
    F(BOOL, PathMakeSystemFolderW, (LPCWSTR));
    pPathMakeSystemFolderW(place);
    if (!(GetFileAttributesW(file) & FILE_ATTRIBUTE_READONLY)) return 0;
    SetFileAttributesW(file, FILE_ATTRIBUTE_NORMAL);
    return 1;
}

static HKEY extension;
static WCHAR content[200];

/// The value's text is the same, but its size is not.
static void other_size(int odd) {
    RegSetValueExW(extension, L"Content Type", 0, REG_SZ, (const BYTE *)content, odd ? 400 : 22);
}
static int content_wrong(void) {
    F(BOOL, PathIsContentTypeW, (LPCWSTR, LPCWSTR));
    return !pPathIsContentTypeW(L"C:\\x.m11races", L"text/plain");
}

static void changing(void) {
    for (int i = 0; i < 64; i++) text[i] = 'x';
    if (SAME("a path to shorten")) check("a path to shorten", during(compact_wrong, 100000, shorter));

    GetTempPathW(MAX_PATH, place);
    letter = lstrlenW(place);
    lstrcatW(place, L"a-m11-shlwapi-races");
    lstrcpyW(file, place);
    file[letter] = 'b';
    CreateDirectoryW(place, NULL);
    CloseHandle(CreateFileW(file, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL));
    if (OURS("a folder that becomes a file")) check("a folder that becomes a file", during(folder_wrong, 20000, other_place));
    SetFileAttributesW(file, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(file);
    place[letter] = 'a';
    SetFileAttributesW(place, FILE_ATTRIBUTE_NORMAL);
    RemoveDirectoryW(place);

    lstrcpyW(content, L"text/plain");
    for (int i = 11; i < 200; i++) content[i] = 'y';
    RegCreateKeyExW(HKEY_CURRENT_USER, CLASS L".m11races", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &extension, NULL);
    other_size(0);
    if (SAME("a value that grows")) check("a value that grows", during(content_wrong, 20000, other_size));
    RegCloseKey(extension);
    RegDeleteKeyW(HKEY_CURRENT_USER, CLASS L".m11races");
}

// ---------------------------------------------------------- one object, two threads

static volatile LONG turn, done;
static void (*together)(void);

static DWORD WINAPI second(void *data) {
    (void)data;
    for (LONG at = 0;;) {
        while (turn == at) YieldProcessor();
        at = turn;
        if (at < 0) return 0;
        together();
        InterlockedIncrement(&done);
    }
}

/// `call` from two threads at the same time.
static void both(void (*call)(void)) {
    together = call, done = 0;
    InterlockedIncrement(&turn);
    call();
    while (!done) YieldProcessor();
}

static IQueryAssociations *asks;

static void init(void) { asks->lpVtbl->Init(asks, 0, L".m11races", NULL, NULL); }
static void init_and_ask(void) {
    WCHAR out[100];
    DWORD n = 100;
    init();
    asks->lpVtbl->GetString(asks, 0, ASSOCSTR_COMMAND, NULL, out, &n);
}

static HRESULT made(void) {
    F(HRESULT, AssocCreate, (CLSID, REFIID, void **));
    return pAssocCreate(CLSID_QueryAssociations, &IID_IQueryAssociations, (void **)&asks);
}

/// Each `Init` closes the keys of the one before it.
static int inits(void) {
    if (made()) return -1;
    init();
    DWORD had = handles();
    for (int i = 0; i < 5000; i++) both(init_and_ask);
    DWORD has = handles();
    init();
    asks->lpVtbl->Release(asks);
    return has > had + 5 ? (int)(has - had) : has + 5 < had ? -1 : 0;
}

static void classes(void) {
    SET(CLASS L".m11races", NULL, L"m11races");
    SET(CLASS L"m11races", NULL, L"A document of these checks");
    SET(CLASS L"m11races\\shell\\open\\command", NULL, L"C:\\some\\program.exe \"%1\"");
}

static void no_classes(void) {
    RegDeleteTreeW(HKEY_CURRENT_USER, CLASS L".m11races");
    RegDeleteTreeW(HKEY_CURRENT_USER, CLASS L"m11races");
}

static void sharing(void) {
    HANDLE t = CreateThread(NULL, 0, second, NULL, 0, NULL);
    if (OURS("two that start a query")) check("two that start a query", inits());
    turn = -1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}

// ---------------------------------------------------------------- bad pointers

/// The bytes that the program's blocks take.
static SIZE_T used(void) {
    PROCESS_HEAP_ENTRY e = {0};
    SIZE_T n = 0;
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e))
        if (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) n += e.cbData;
    HeapUnlock(GetProcessHeap());
    return n;
}

static FILETIME now;
static WCHAR longer[] = L"C:\\a folder with a name\\another folder with a name\\and a file.txt";

static void bad_size(void) {
    F(LPWSTR, StrFormatByteSizeW, (LONGLONG, LPWSTR, UINT));
    pStrFormatByteSizeW(1234567, BAD, 50);
}
static void bad_kb(void) {
    F(LPSTR, StrFormatKBSizeA, (LONGLONG, LPSTR, UINT));
    pStrFormatKBSizeA(1234567890, BAD, 50);
}
static void bad_date(void) {
    F(int, SHFormatDateTimeW, (const FILETIME *, DWORD *, LPWSTR, UINT));
    pSHFormatDateTimeW(&now, NULL, BAD, 100);
}
static void bad_item(void) {
    F(HRESULT, StrRetToBufW, (STRRET *, void *, LPWSTR, UINT));
    STRRET s = {.uType = STRRET_CSTR};
    lstrcpyA(s.cStr, "the name of an item");
    pStrRetToBufW(&s, NULL, BAD, 100);
}
static void bad_owned(void) {
    F(HRESULT, StrRetToBufW, (STRRET *, void *, LPWSTR, UINT));
    void *(WINAPI * alloc)(SIZE_T) = (void *)GetProcAddress(GetModuleHandleW(L"combase.dll"), "CoTaskMemAlloc");
    STRRET s = {.uType = STRRET_WSTR};
    s.pOleStr = alloc(sizeof longer);
    memcpy(s.pOleStr, longer, sizeof longer);
    pStrRetToBufW(&s, NULL, BAD, 100);
}
static void bad_compact(void) {
    F(BOOL, PathCompactPathExW, (LPWSTR, LPCWSTR, UINT, DWORD));
    pPathCompactPathExW(BAD, longer, 200, 0);
}
static void bad_list(void) {
    F(BOOL, PathFindOnPathW, (LPWSTR, LPCWSTR *));
    WCHAR name[MAX_PATH] = L"a-program-that-is-not-there-m11.exe";
    LPCWSTR others[2] = {BAD, NULL};
    pPathFindOnPathW(name, others);
}
static void bad_out(void) {
    F(HRESULT, AssocQueryStringW, (DWORD, DWORD, LPCWSTR, LPCWSTR, LPWSTR, DWORD *));
    DWORD n = 100;
    pAssocQueryStringW(0, ASSOCSTR_COMMAND, L".m11races", NULL, BAD, &n);
}
static void bad_count(void) {
    F(HRESULT, AssocQueryStringW, (DWORD, DWORD, LPCWSTR, LPCWSTR, LPWSTR, DWORD *));
    WCHAR out[100];
    pAssocQueryStringW(0, ASSOCSTR_COMMAND, L".m11races", NULL, out, BAD);
}
static HKEY class_key;
static void bad_key_count(void) {
    F(HRESULT, AssocQueryStringByKeyW, (DWORD, DWORD, HKEY, LPCWSTR, LPWSTR, DWORD *));
    WCHAR out[100];
    pAssocQueryStringByKeyW(0, ASSOCSTR_COMMAND, class_key, NULL, out, BAD);
}
static void bad_object_count(void) {
    WCHAR out[100];
    asks->lpVtbl->GetString(asks, 0, ASSOCSTR_COMMAND, NULL, out, BAD);
}
static void bad_extra(void) {
    F(HRESULT, AssocQueryStringA, (DWORD, DWORD, LPCSTR, LPCSTR, LPSTR, DWORD *));
    char out[100];
    DWORD n = 100;
    pAssocQueryStringA(0, ASSOCSTR_COMMAND, ".m11races", BAD, out, &n);
}
static void bad_object_out(void) {
    DWORD n = 100;
    asks->lpVtbl->GetString(asks, 0, ASSOCSTR_COMMAND, NULL, BAD, &n);
}
static void bad_key_out(void) {
    F(HRESULT, AssocQueryKeyW, (DWORD, DWORD, LPCWSTR, LPCWSTR, HKEY *));
    pAssocQueryKeyW(0, ASSOCKEY_CLASS, L".m11races", NULL, BAD);
}
static void bad_type(void) {
    F(HRESULT, AssocGetPerceivedType, (LPCWSTR, DWORD *, DWORD *, LPWSTR *));
    DWORD flags;
    pAssocGetPerceivedType(L".txt", BAD, &flags, NULL);
}
static void bad_data(void) {
    F(HANDLE, SHAllocShared, (const void *, DWORD, DWORD));
    pSHAllocShared(BAD, 100, GetCurrentProcessId());
}
static HUSKEY parent;
static void bad_name(void) {
    F(LONG, SHRegCreateUSKeyW, (LPCWSTR, REGSAM, HUSKEY, HUSKEY *, DWORD));
    HUSKEY out;
    pSHRegCreateUSKeyW(BAD, KEY_READ, parent, &out, SHREGSET_FORCE_HKCU);
}
static void bad_title(void) {
    F(int, SHMessageBoxCheckW, (HWND, LPCWSTR, LPCWSTR, UINT, int, LPCWSTR));
    pSHMessageBoxCheckW(NULL, longer, BAD, MB_OK, 0, L"m11 shlwapi races");
}

/// A dialog with an item whose procedure faults when it is asked for its font.
static HWND dialog;
static LRESULT CALLBACK no_font(HWND w, UINT m, WPARAM a, LPARAM b) {
    if (m == WM_GETFONT) return *(volatile int *)BAD;
    return DefWindowProcW(w, m, a, b);
}
static void bad_font(void) {
    F(void, PathSetDlgItemPathW, (HWND, int, LPCWSTR));
    pPathSetDlgItemPathW(dialog, 40, longer);
}

static void guarded(void (*call)(void)) { GUARDED(call()); }

/// What 50 faults of `call` leave behind, but for a little that the first may set up.
static void leaves(const char *what, void (*call)(void), SIZE_T each) {
    if (!WANTED(what)) return;
    guarded(call);
    SIZE_T had = used();
    DWORD before = handles();
    for (int i = 0; i < 50; i++) guarded(call);
    DWORD after = handles();
    SIZE_T has = used();
    check(what, has > had + 25 * each ? (long long)(has - had) : after > before + 5 ? after - before : 0);
}

static DWORD WINAPI starts(void *data) {
    (void)data;
    init();
    return 7;
}

/// A title that another thread cuts is a shorter title, and no other box.
static WCHAR title[64];
static void cut_title(int odd) { *(volatile WCHAR *)&title[8] = odd ? 0 : 'x'; }
static int title_wrong(void) {
    F(int, SHMessageBoxCheckW, (HWND, LPCWSTR, LPCWSTR, UINT, int, LPCWSTR));
    return pSHMessageBoxCheckW(NULL, L"text", title, MB_YESNO, 5, L"m11 shlwapi races") != IDYES;
}
static volatile LONG pressing;
static DWORD WINAPI presses(void *data) {
    DWORD pid;
    (void)data;
    for (; pressing; Sleep(1))
        for (HWND w = NULL; (w = FindWindowExW(NULL, w, L"#32770", NULL)) != NULL;)
            if (GetWindowThreadProcessId(w, &pid) && pid == GetCurrentProcessId()) PostMessageW(w, WM_COMMAND, IDYES, 0);
    return 0;
}

static void windows(void) {
    WNDCLASSW c = {.lpfnWndProc = no_font, .lpszClassName = L"m11-no-font", .hInstance = GetModuleHandleW(NULL)};
    RegisterClassW(&c);
    dialog = CreateWindowExW(0, L"STATIC", L"", WS_POPUP, 0, 0, 200, 100, NULL, NULL, NULL, NULL);
    CreateWindowExW(0, L"m11-no-font", L"", WS_CHILD, 0, 0, 120, 20, dialog, (HMENU)(INT_PTR)40, c.hInstance, NULL);
    leaves("an item without a font", bad_font, 40);
    DWORD drawn = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
    for (int i = 0; i < 50; i++) guarded(bad_font);
    DWORD draws = GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS);
    if (OURS("an item without a font, its DC")) check("an item without a font, its DC", draws > drawn + 5 ? draws - drawn : 0);
    DestroyWindow(dialog);
    leaves("a box's title that is bad", bad_title, 50);
    if (!OURS("a box's title that changes")) return;
    for (int i = 0; i < 63; i++) title[i] = 'x';
    pressing = 1;
    HANDLE t = CreateThread(NULL, 0, presses, NULL, 0, NULL);
    check("a box's title that changes", during(title_wrong, 200, cut_title));
    pressing = 0;
    WaitForSingleObject(t, INFINITE), CloseHandle(t);
}

/// Before `Init`, where Windows faults (run C43), there is nothing to say.
static void before_init(void) {
    WCHAR out[100];
    DWORD n = 100;
    if (!OURS("an object before its start") || made()) return;
    HRESULT r = 0;
    GUARDED(r = asks->lpVtbl->GetString(asks, 0, ASSOCSTR_COMMAND, NULL, out, &n));
    check("an object before its start", fault ? fault : r != HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION) ? r : 0);
    asks->lpVtbl->Release(asks);
}

static void faulting(void) {
    F(LONG, SHRegCreateUSKeyW, (LPCWSTR, REGSAM, HUSKEY, HUSKEY *, DWORD));
    F(LONG, SHRegCloseUSKey, (HUSKEY));
    DWORD n = 0;
    LoadLibraryW(L"combase.dll");
    GetSystemTimeAsFileTime(&now);
    if (STRICT) {
        leaves("no place for a name of its own", bad_owned, 20);
        leaves("no place for a command", bad_out, 20);
        leaves("no place for a command's length", bad_count, 20);
        RegOpenKeyExW(HKEY_CURRENT_USER, CLASS L"m11races", 0, KEY_READ, &class_key);
        leaves("no place for the length by a key", bad_key_count, 20);
        RegCloseKey(class_key);
        leaves("shared data that is bad", bad_data, 100);
        pSHRegCreateUSKeyW(KEY, KEY_READ, NULL, &parent, SHREGSET_FORCE_HKCU);
        leaves("a key's name that is bad", bad_name, 20);
        pSHRegCloseUSKey(parent);
        RegDeleteKeyW(HKEY_CURRENT_USER, KEY);
        if (made() == S_OK) {
            init();
            leaves("no place for an object's length", bad_object_count, 20);
            asks->lpVtbl->Release(asks);
        }
        before_init();
        windows();
        return;
    }
    leaves("no place for a size", bad_size, 8);
    leaves("no place for a size in KB", bad_kb, 8);
    leaves("no place for a date", bad_date, 20);
    leaves("no place for an item's name", bad_item, 20);
    leaves("no place for a shorter path", bad_compact, 50);
    leaves("a folder of the list that is bad", bad_list, 50);
    leaves("a verb that is bad", bad_extra, 10);
    leaves("no place for a class's key", bad_key_out, 10);
    leaves("no place for a type", bad_type, 5);
    if (made() == S_OK) {
        init();
        leaves("no place for an object's command", bad_object_out, 20);
        HANDLE t = CreateThread(NULL, 0, starts, NULL, 0, NULL);
        check("the object after all that", WaitForSingleObject(t, 3000) != WAIT_OBJECT_0 || !GetExitCodeThread(t, &n) || n != 7);
        CloseHandle(t);
        asks->lpVtbl->Release(asks);
    }
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1) chosen = argv[1];
    shl = LoadLibraryW(L"shlwapi.dll");
    changing();
    classes();
    faulting();
    sharing();
    no_classes();
    printf("failures: %d\n", fails);
    return fails != 0;
}
