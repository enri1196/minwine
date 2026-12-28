// level: crt
// link: advapi32 ole32 user32
// cflags: -fms-extensions
//
// shcore.dll as native runs C37 (52335025985), C38 (52336642996), C39 (52337483558) and
// C40 (52343760193) of its probes show it (D1466); C40 ran this program too. Checked by the program itself (D49): each line is
// `label: ok` or `label: FAIL`, and the exit code says whether one failed.
#define COBJMACROS
#include <initguid.h>
#include <objbase.h>
#include <stdio.h>
#include <windows.h>
#undef IStream_Read
#undef IStream_Write
#ifdef __i386__
#include "seh32.h"
#endif

static HMODULE core;
static int fails;
#define F(ret, name, args) ret(WINAPI *p##name) args = (void *)GetProcAddress(core, #name)
#define BAD ((void *)0x10)
#define KEY L"Software\\m11-shcore-repairs"

/// Whether `call` faults.
#ifdef __i386__
#define FAULTS(call)                                                                                                   \
    ({                                                                                                                 \
        struct frame32 f_;                                                                                             \
        volatile int faulted_ = 1;                                                                                     \
        if (GUARD32(f_)) {                                                                                             \
            call;                                                                                                      \
            faulted_ = 0;                                                                                              \
        }                                                                                                              \
        unguard32(&f_);                                                                                                \
        faulted_;                                                                                                      \
    })
#else
#define FAULTS(call)                                                                                                   \
    ({                                                                                                                 \
        volatile int faulted_ = 1;                                                                                     \
        __try {                                                                                                        \
            call;                                                                                                      \
            faulted_ = 0;                                                                                              \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
        }                                                                                                              \
        faulted_;                                                                                                      \
    })
#endif

static void check(const char *what, int right) {
    printf("%s: %s\n", what, right ? "ok" : "FAIL");
    fails += !right;
}

static LARGE_INTEGER by(LONGLONG v) { return (LARGE_INTEGER){.QuadPart = v}; }
static ULARGE_INTEGER size_of(ULONGLONG v) { return (ULARGE_INTEGER){.QuadPart = v}; }

static LONGLONG place(IStream *s) {
    ULARGE_INTEGER at = {.QuadPart = 77};
    return IStream_Seek(s, by(0), STREAM_SEEK_CUR, &at) == S_OK ? (LONGLONG)at.QuadPart : -1;
}
static LONGLONG length(IStream *s) {
    STATSTG t = {0};
    return s->lpVtbl->Stat(s, &t, STATFLAG_NONAME) == S_OK ? (LONGLONG)t.cbSize.QuadPart : -1;
}
static BOOL at(IStream *s, LONGLONG where, LONGLONG size) { return place(s) == where && length(s) == size; }
static BOOL go(IStream *s, LONGLONG to) { return IStream_Seek(s, by(to), STREAM_SEEK_SET, NULL) == S_OK; }

// ------------------------------------------------------------- a target of our own

static int writes;
static ULONG first;
static HRESULT answer;

static HRESULT WINAPI o_query(IStream *s, REFIID iid, void **out) { (void)s, (void)iid, *out = NULL; return E_NOINTERFACE; }
static ULONG WINAPI o_count(IStream *s) { (void)s; return 1; }
static HRESULT WINAPI o_write(IStream *s, const void *b, ULONG n, ULONG *put) {
    (void)s, (void)b;
    if (!writes++) first = n;
    if (put) *put = n / 2;
    return answer;
}
static IStreamVtbl methods = {.QueryInterface = o_query, .AddRef = o_count, .Release = o_count, .Write = o_write};
static IStream half = {&methods};

// ------------------------------------------------------------------------ streams

static void memory(void) {
    F(IStream *, SHCreateMemStream, (const BYTE *, UINT));
    IStream *s = pSHCreateMemStream((const BYTE *)"0123456789", 10), *twin = NULL;
    char b[40];
    ULONG n = 99;
    ULARGE_INTEGER where = {.QuadPart = 77}, got = {.QuadPart = 77}, put = {.QuadPart = 77};
    check("mem: some of what is asked for is a success", go(s, 5) && s->lpVtbl->Read(s, b, 40, &n) == S_OK && n == 5);
    check("mem: none of it is not", s->lpVtbl->Read(s, b, 1, &n) == S_FALSE && n == 0 && s->lpVtbl->Read(s, b, 0, NULL) == S_OK);
    check("mem: seek before the start", IStream_Seek(s, by(-11), STREAM_SEEK_CUR, &where) == STG_E_INVALIDFUNCTION
        && where.QuadPart == 77 && at(s, 10, 10));
    check("mem: seek from nowhere", IStream_Seek(s, by(1), 7, &where) == STG_E_INVALIDPARAMETER && where.QuadPart == 77);
    check("mem: seek to 2 GB", IStream_Seek(s, by(0x80000000LL), STREAM_SEEK_SET, &where) == STG_E_INVALIDFUNCTION && at(s, 10, 10));
    check("mem: seek over 4 GB", IStream_Seek(s, by(0x100000003LL), STREAM_SEEK_SET, &where) == S_OK && where.QuadPart == 3);
    check("mem: revert and locks", IStream_Revert(s) == E_NOTIMPL && IStream_LockRegion(s, size_of(0), size_of(1), LOCK_WRITE) == E_NOTIMPL
        && IStream_UnlockRegion(s, size_of(0), size_of(1), LOCK_WRITE) == E_NOTIMPL && IStream_Commit(s, 0) == S_OK);
    check("mem: stat and clone to NULL", FAULTS(s->lpVtbl->Stat(s, NULL, STATFLAG_NONAME)) && FAULTS(IStream_Clone(s, NULL)));
    check("mem: a clone is where the stream is", IStream_Clone(s, &twin) == S_OK && at(twin, 3, 10));
    check("mem: a clone writes to the same bytes", twin->lpVtbl->Write(twin, "XY", 2, NULL) == S_OK && at(s, 3, 10)
        && s->lpVtbl->Read(s, b, 2, NULL) == S_OK && !memcmp(b, "XY", 2));
    IStream_Release(twin);
    check("mem: a size leaves the position", go(s, 7) && IStream_SetSize(s, size_of(5)) == S_OK && at(s, 7, 5)
        && IStream_SetSize(s, size_of(8)) == S_OK && s->lpVtbl->Read(s, b, 4, &n) == S_OK && n == 1 && !b[0]);
    check("mem: past the end the bytes between are 0", go(s, 12) && s->lpVtbl->Write(s, "z", 1, NULL) == S_OK && length(s) == 13 && go(s, 8)
        && s->lpVtbl->Read(s, b, 5, &n) == S_OK && n == 5 && !memcmp(b, "\0\0\0\0z", 5));
    check("mem: only the low half of a size", IStream_SetSize(s, size_of(0x100000005ULL)) == S_OK && length(s) == 5);
    IStream_Release(s);

    static BYTE big[10000], back[20000];
    for (int i = 0; i < 10000; i++) big[i] = (BYTE)(i * 7 + i / 256);
    s = pSHCreateMemStream(big, 10000);
    check("mem: into itself", IStream_CopyTo(s, s, size_of(25000), &got, &put) == S_OK && got.QuadPart == 10000 && put.QuadPart == 10000
        && at(s, 20000, 10000));
    IStream_Clone(s, &twin);
    go(s, 0), go(twin, 0);
    check("mem: into its clone", IStream_CopyTo(s, twin, size_of(25000), &got, &put) == S_OK && got.QuadPart == 10000 && put.QuadPart == 10000
        && at(twin, 10000, 10000) && go(s, 0) && s->lpVtbl->Read(s, back, 10000, NULL) == S_OK && !memcmp(big, back, 10000));
    IStream_Release(twin);
    writes = 0, answer = S_OK, go(s, 0);
    check("mem: one write to the target", IStream_CopyTo(s, &half, size_of(9000), &got, &put) == S_OK && writes == 1 && first == 9000
        && got.QuadPart == 9000 && put.QuadPart == 4500 && place(s) == 9000);
    writes = 0, answer = S_FALSE, go(s, 0);
    check("mem: the target's answer", IStream_CopyTo(s, &half, size_of(10), &got, &put) == S_FALSE && place(s) == 10);
    IStream_Release(s);
}

static WCHAR path[MAX_PATH + 40];

static void fill(const char *text) {
    DWORD n;
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, text, lstrlenA(text), &n, NULL);
    CloseHandle(h);
}

/// The answer of `SHCreateStreamOnFileEx`, or of the old function, with this mode.
static HRESULT opens(DWORD mode, BOOL old) {
    F(HRESULT, SHCreateStreamOnFileEx, (LPCWSTR, DWORD, DWORD, BOOL, IStream *, IStream **));
    F(HRESULT, SHCreateStreamOnFileW, (LPCWSTR, DWORD, IStream **));
    IStream *s = NULL;
    HRESULT r = old ? pSHCreateStreamOnFileW(path, mode, &s) : pSHCreateStreamOnFileEx(path, mode, 0, FALSE, NULL, &s);
    if (s) IStream_Release(s);
    return s || r ? r : E_UNEXPECTED;
}

static void files(void) {
    F(HRESULT, SHCreateStreamOnFileEx, (LPCWSTR, DWORD, DWORD, BOOL, IStream *, IStream **));
    HRESULT invalid = E_INVALIDARG, negative = HRESULT_FROM_WIN32(ERROR_NEGATIVE_SEEK);
    IStream *s = NULL, *twin = (IStream *)path;
    ULARGE_INTEGER where = {.QuadPart = 77};
    STATSTG t = {0};
    char b[16];
    ULONG n = 99;
    fill("0123456789");
    if (pSHCreateStreamOnFileEx(path, STGM_READWRITE, 0, FALSE, NULL, &s) != S_OK) return check("file", 0);
    go(s, 5);
    check("file: some of what is asked for is no success", s->lpVtbl->Read(s, b, 16, &n) == S_FALSE && n == 5);
    check("file: none of it is not", s->lpVtbl->Read(s, b, 1, &n) == S_FALSE && n == 0);
    check("file: seek before the start", IStream_Seek(s, by(-11), STREAM_SEEK_CUR, &where) == negative && where.QuadPart == 77 && at(s, 10, 10));
    check("file: seek from nowhere", IStream_Seek(s, by(1), 7, &where) == invalid && where.QuadPart == 77);
    check("file: no revert and no clone", IStream_Revert(s) == E_NOTIMPL && IStream_Clone(s, &twin) == E_NOTIMPL && !twin);
    check("file: the name without its folder", s->lpVtbl->Stat(s, &t, STATFLAG_DEFAULT) == S_OK && !lstrcmpW(t.pwcsName, L"m11-shcore-repairs.txt")
        && t.type == STGTY_STREAM && t.grfMode == STGM_READWRITE && t.reserved == FILE_ATTRIBUTE_ARCHIVE);
    CoTaskMemFree(t.pwcsName);
    check("file: stat to NULL", s->lpVtbl->Stat(s, NULL, STATFLAG_NONAME) == STG_E_INVALIDPOINTER);
    HANDLE h = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    check("file: a write lock", IStream_LockRegion(s, size_of(0), size_of(2), LOCK_WRITE) == S_OK && ReadFile(h, b, 2, &n, NULL)
        && SetFilePointer(h, 0, NULL, FILE_BEGIN) == 0 && !WriteFile(h, "ab", 2, &n, NULL)
        && IStream_UnlockRegion(s, size_of(0), size_of(2), LOCK_WRITE) == S_OK);
    check("file: an exclusive lock", IStream_LockRegion(s, size_of(0), size_of(2), LOCK_EXCLUSIVE) == S_OK && !ReadFile(h, b, 2, &n, NULL)
        && IStream_LockRegion(s, size_of(0), size_of(2), LOCK_EXCLUSIVE) == STG_E_LOCKVIOLATION
        && IStream_UnlockRegion(s, size_of(0), size_of(2), LOCK_EXCLUSIVE) == S_OK
        && IStream_UnlockRegion(s, size_of(0), size_of(2), LOCK_EXCLUSIVE) == STG_E_LOCKVIOLATION);
    CloseHandle(h);
    IStream_Release(s);

    static const DWORD modes[] = {3, 0x10000, 0x20000, 0x50, 0x70, 0x8000000, 0x40000, 0x100000, 0x200000, 0x400000, 0x100, 0x80, 0x80000000};
    // Which of them the new and the old function refuse.
    static const BYTE refused[][2] = {{1, 0}, {1, 1}, {0, 1}, {0, 0}, {0, 0}, {0, 1}, {0, 1}, {0, 1}, {0, 1}, {0, 1}, {0, 1}, {0, 1}, {0, 1}};
    int wrong = 0;
    for (int i = 0; i < 13; i++)
        for (int old = 0; old < 2; old++)
            if (opens(modes[i], old) != (refused[i][old] ? invalid : S_OK)) printf("mode %lx, old %d: %lx\n", modes[i], old, opens(modes[i], old)), wrong++;
    check("file: modes", !wrong);
    // Others may delete it whatever the sharing says, but not when it is exclusive.
    pSHCreateStreamOnFileEx(path, STGM_READWRITE | STGM_SHARE_DENY_WRITE, 0, FALSE, NULL, &s);
    h = CreateFileW(path, DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    check("file: others may delete", h != INVALID_HANDLE_VALUE);
    CloseHandle(h);
    IStream_Release(s);
    pSHCreateStreamOnFileEx(path, STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, FALSE, NULL, &s);
    h = CreateFileW(path, DELETE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    check("file: unless it is exclusive", h == INVALID_HANDLE_VALUE);
    IStream_Release(s);
    // A target that cannot take the pointer to the stream leaves no open file.
    check("file: no place for the stream", FAULTS(pSHCreateStreamOnFileEx(path, STGM_READWRITE | STGM_SHARE_EXCLUSIVE, 0, FALSE, NULL, BAD)));
    DeleteFileW(path);
}

// ----------------------------------------------------------------------- registry

static BOOL is(HKEY key, const WCHAR *name, DWORD type, const void *bytes, DWORD size) {
    BYTE b[64];
    DWORD n = sizeof b, kind;
    return !RegQueryValueExW(key, name, NULL, &kind, b, &n) && kind == type && n == size && !memcmp(b, bytes, n);
}

static void values(HKEY key) {
    F(IStream *, SHOpenRegStream2W, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    F(IStream *, SHOpenRegStreamW, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    IStream *s, *twin = NULL;
    ULONG n = 99;
    char b[8];
    RegSetValueExW(key, L"v", 0, REG_SZ, (const BYTE *)L"abc", 8);
    s = pSHOpenRegStream2W(key, NULL, L"v", STGM_READWRITE);
    s->lpVtbl->Write(s, "X", 1, NULL);
    IStream_Commit(s, 0);
    check("value: a commit writes nothing", is(key, L"v", REG_SZ, L"abc", 8));
    IStream_Clone(s, &twin);
    IStream_Release(s);
    check("value: nor does a release while a clone is left", is(key, L"v", REG_SZ, L"abc", 8));
    twin->lpVtbl->Write(twin, "Y", 1, NULL);
    IStream_Release(twin);
    check("value: the last one does", is(key, L"v", REG_BINARY, "XYb\0c\0\0\0", 8));
    s = pSHOpenRegStream2W(key, NULL, L"v", STGM_WRITE);
    check("value: opened for writing it is empty", at(s, 0, 0) && s->lpVtbl->Read(s, b, 1, &n) == S_FALSE);
    IStream_Release(s);
    check("value: and without a byte it goes", RegQueryValueExW(key, L"v", NULL, NULL, NULL, NULL) == ERROR_FILE_NOT_FOUND);
    s = pSHOpenRegStream2W(key, NULL, L"none", STGM_READ);
    check("value: none is an empty stream", s && at(s, 0, 0));
    if (s) IStream_Release(s);
    check("value: no key", !pSHOpenRegStream2W(key, L"none", L"v", STGM_READ));
    s = pSHOpenRegStreamW(key, L"none", L"v", STGM_READ);
    check("value: no key by the old function", s && s == pSHOpenRegStreamW((HKEY)0x12344, NULL, L"v", STGM_READ)
        && s->lpVtbl->Write(s, "x", 1, &n) == E_NOTIMPL && !n && IStream_AddRef(s) == 2 && IStream_Release(s) == 1 && IStream_Release(s) == 1);
}

static void registry(void) {
    F(int, SHRegGetIntW, (HKEY, LPCWSTR, int));
    F(LSTATUS, SHRegGetPathW, (HKEY, LPCWSTR, LPCWSTR, LPWSTR, DWORD));
    F(LSTATUS, SHQueryValueExW, (HKEY, LPCWSTR, DWORD *, DWORD *, void *, DWORD *));
    F(LSTATUS, SHRegSetPathW, (HKEY, LPCWSTR, LPCWSTR, LPCWSTR, DWORD));
    F(LSTATUS, SHDeleteKeyW, (HKEY, LPCWSTR));
    HKEY key, sub;
    WCHAR w[MAX_PATH] = L"";
    DWORD seven = 7, size = 4, type, number = 0x420041;
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    values(key);
    static const struct {
        const WCHAR *text;
        int is;
    } ints[] = {{L"-12", 55}, {L"+12", 55}, {L"12x", 12}, {L"1 2", 1}, {L"007", 7}, {L"0x1F", 0}, {L"\t12", 55}, {L"99999999999", 1215752191},
        {L"1234567890123456789012345678", 55}, {L"", 55}};
    int wrong = 0;
    for (int i = 0; i < 10; i++) {
        RegSetValueExW(key, L"i", 0, REG_SZ, (const BYTE *)ints[i].text, 2 * lstrlenW(ints[i].text) + 2);
        int got = pSHRegGetIntW(key, L"i", 55);
        if (got != ints[i].is) printf("int %d: %d\n", i, got), wrong++;
    }
    check("registry: numbers", !wrong);
    RegSetValueExW(key, L"p", 0, REG_DWORD, (const BYTE *)&number, 4);
    check("registry: a path of a number", pSHRegGetPathW(key, NULL, L"p", w, 0) == 0 && w[0] == 'A' && w[1] == 'B');
    check("registry: a path to NULL", pSHRegGetPathW(key, NULL, L"p", NULL, 0) == 0);
    check("registry: something reserved", pSHQueryValueExW(key, L"p", &seven, &type, w, &size) == 0 && type == REG_DWORD && seven == 7);
    check("registry: set no path", FAULTS(pSHRegSetPathW(key, NULL, L"q", NULL, 0)));
    RegCreateKeyExW(key, L"below", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &sub, NULL);
    RegCloseKey(sub);
    check("registry: without a name what is below goes", pSHDeleteKeyW(key, NULL) == 0 && RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &sub) == 0
        && RegOpenKeyExW(key, L"below", 0, KEY_READ, &sub) == ERROR_FILE_NOT_FOUND);
    check("registry: with an empty name the key too", pSHDeleteKeyW(key, L"") == 0
        && RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &sub) == ERROR_FILE_NOT_FOUND);
    RegCloseKey(key);
}

// -------------------------------------------------------------- texts, lines, threads

static void texts(void) {
    F(HRESULT, IStream_WriteStr, (IStream *, LPCWSTR));
    F(HRESULT, IStream_ReadStr, (IStream *, WCHAR **));
    F(HRESULT, IStream_Copy, (IStream *, IStream *, DWORD));
    F(IStream *, SHCreateMemStream, (const BYTE *, UINT));
    F(int, SHAnsiToAnsi, (LPCSTR, LPSTR, int));
    F(int, SHUnicodeToUnicode, (LPCWSTR, LPWSTR, int));
    F(int, SHAnsiToUnicode, (LPCSTR, LPWSTR, int));
    F(int, SHUnicodeToAnsi, (LPCWSTR, LPSTR, int));
    IStream *s = pSHCreateMemStream(NULL, 0);
    WCHAR w[8] = L"ppp", *text = NULL;
    char a[8] = "ppp", b[16] = {0};
    check("text: its length has 16 bits", pIStream_WriteStr(s, L"ab") == S_OK && length(s) == 6 && go(s, 0)
        && s->lpVtbl->Read(s, b, 6, NULL) == S_OK && !memcmp(b, "\2\0a\0b\0", 6));
    check("text: read again", go(s, 0) && pIStream_ReadStr(s, &text) == S_OK && !lstrcmpW(text, L"ab"));
    CoTaskMemFree(text);
    writes = 0, answer = S_OK, go(s, 0);
    check("text: one write for a copy", pIStream_Copy(s, &half, 6) == E_FAIL && writes == 1 && first == 6);
    IStream_Release(s);
    check("text: cut to the same width", pSHAnsiToAnsi("xyz", a, 3) == 0 && !strcmp(a, "xy") && pSHUnicodeToUnicode(L"xyz", w, 3) == 0
        && !lstrcmpW(w, L"xy"));
    check("text: cut to the other", pSHAnsiToUnicode("xyz", w, 2) == 2 && !lstrcmpW(w, L"x") && pSHUnicodeToAnsi(L"xyz", a, 2) == 2 && !strcmp(a, "x"));
    check("text: none", pSHAnsiToUnicode(NULL, w, 8) == 1 && !w[0] && pSHUnicodeToAnsi(NULL, a, 8) == 1 && !a[0]);
    lstrcpyW(w, L"ppp"), lstrcpyA(a, "ppp");
    check("text: less than no room", pSHUnicodeToUnicode(L"xy", w, -1) == 0 && !w[0] && pSHAnsiToAnsi("xy", a, -1) == 0 && !a[0]);
    lstrcpyW(w, L"ppp"), lstrcpyA(a, "ppp");
    check("text: nor for the other width", pSHAnsiToUnicode("xy", w, -1) == 0 && !w[0] && pSHUnicodeToAnsi(L"xy", a, -1) == 0 && !a[0]);
    check("text: missing ones", FAULTS(pSHAnsiToAnsi(NULL, a, 8)) && FAULTS(pSHUnicodeToUnicode(L"xy", NULL, 5)) && pSHAnsiToUnicode("xy", NULL, 5) == 0);
}

static LONG count = 5;
static IUnknown *outer;
static HRESULT got, gave, again;

static DWORD WINAPI inside(void *data) {
    F(HRESULT, SHGetThreadRef, (IUnknown **));
    F(HRESULT, SHReleaseThreadRef, (void));
    IUnknown *ref = NULL;
    (void)data;
    got = pSHGetThreadRef(&ref);
    gave = pSHReleaseThreadRef();
    again = pSHReleaseThreadRef();
    return count;
}

static void threads(void) {
    F(HRESULT, SHCreateThreadRef, (LONG *, IUnknown **));
    F(HRESULT, SHSetThreadRef, (IUnknown *));
    F(HRESULT, SHGetThreadRef, (IUnknown **));
    F(HRESULT, SHReleaseThreadRef, (void));
    F(BOOL, SHCreateThreadWithHandle, (LPTHREAD_START_ROUTINE, void *, DWORD, LPTHREAD_START_ROUTINE, HANDLE *));
    HANDLE t = NULL;
    DWORD code = 99;
    pSHCreateThreadRef(&count, &outer);
    check("thread: a reference is not counted when it is set", pSHSetThreadRef(outer) == S_OK && count == 1);
    check("thread: nor given back by its own thread", pSHReleaseThreadRef() == S_FALSE && count == 1);
    check("thread: no place for it", FAULTS(pSHGetThreadRef(BAD)) && count == 1);
    pSHCreateThreadWithHandle(inside, NULL, 2, NULL, &t);
    WaitForSingleObject(t, 10000);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    // CTF_THREAD_REF: the new thread has none of its own, and gives the creator's back.
    check("thread: gives the creator's back once", got == E_NOINTERFACE && gave == S_OK && again == S_FALSE && code == 1 && count == 1);
    t = (HANDLE)&count;
    check("thread: not in two apartments", !pSHCreateThreadWithHandle(inside, NULL, 0x1008, NULL, &t) && t == (HANDLE)&count);
    pSHSetThreadRef(NULL);
    check("thread: the last reference", IUnknown_Release(outer) == 0 && count == 0);
}

static void scaling(void) {
    F(HRESULT, GetProcessDpiAwareness, (HANDLE, int *));
    F(HRESULT, GetDpiForMonitor, (HMONITOR, int, UINT *, UINT *));
    HMONITOR monitor = MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY);
    int own = 77, by_handle = 78;
    UINT x = 77, y = 77;
    HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    check("dpi: the own process by a handle", pGetProcessDpiAwareness(NULL, &own) == S_OK && pGetProcessDpiAwareness(h, &by_handle) == S_OK && own == by_handle);
    CloseHandle(h);
    check("dpi: one place missing", pGetDpiForMonitor(monitor, 0, &x, NULL) == HRESULT_FROM_WIN32(ERROR_INVALID_ADDRESS)
        && pGetDpiForMonitor(monitor, 0, NULL, &y) == HRESULT_FROM_WIN32(ERROR_INVALID_ADDRESS) && x == 77 && y == 77);
    check("dpi: no monitor", pGetDpiForMonitor(NULL, 0, &x, NULL) == HRESULT_FROM_WIN32(ERROR_INVALID_HANDLE));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    core = LoadLibraryW(L"shcore.dll");
    GetTempPathW(MAX_PATH, path);
    lstrcatW(path, L"m11-shcore-repairs.txt");
    memory();
    files();
    registry();
    texts();
    threads();
    scaling();
    printf("failures: %d\n", fails);
    return fails != 0;
}
