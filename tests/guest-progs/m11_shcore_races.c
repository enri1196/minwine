// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// What shcore.dll promises when another thread changes a text during the call, when a
// pointer is bad, and when shcore itself goes (D1466). Checked by the program itself
// (D49): each line is `label: ok` or `label: FAIL`, and the exit code says whether one
// failed. An argument chooses the checks whose labels have it, since a DLL that writes
// past its blocks ends the program.
#include <initguid.h>
#include <objbase.h>
#include <stdio.h>
#include <windows.h>
#ifdef __i386__
#include "seh32.h"
#endif

static HMODULE core;
static int fails;
#define F(ret, name, args) ret(WINAPI *p##name) args = (void *)GetProcAddress(core, #name)
#define BAD ((void *)0x10)
#define KEY L"Software\\m11-shcore-races"

#ifdef __i386__
#define FAULTS(call)                                                                                                   \
    do {                                                                                                               \
        struct frame32 f_;                                                                                             \
        if (GUARD32(f_)) {                                                                                             \
            call;                                                                                                      \
        }                                                                                                              \
        unguard32(&f_);                                                                                                \
    } while (0)
#else
#define FAULTS(call)                                                                                                   \
    do {                                                                                                               \
        __try {                                                                                                        \
            call;                                                                                                      \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                                                                       \
        }                                                                                                              \
    } while (0)
#endif

static void check(const char *what, long long wrong) {
    if (wrong) printf("%s: FAIL (%lld)\n", what, wrong);
    else printf("%s: ok\n", what);
    fails += wrong != 0;
}

static const char *chosen = "";
#define WANTED(what) (strstr(what, chosen) != NULL)

static WCHAR path[MAX_PATH + 40];

// ------------------------------------------------------------- texts that change

static volatile WCHAR *flips;
static WCHAR one, other;
static volatile LONG stop;

static DWORD WINAPI flipper(void *data) {
    (void)data;
    while (!stop) {
        *flips = one;
        for (volatile int i = 0; i < 20; i++) {}
        *flips = other;
        for (volatile int i = 0; i < 20; i++) {}
    }
    return 0;
}

/// Run `call` `times` times while `*at` changes between the two: how often it was wrong.
static int during(int (*call)(void), int times, volatile WCHAR *at, WCHAR a, WCHAR b) {
    int wrong = 0;
    flips = at, one = a, other = b, stop = 0;
    HANDLE t = CreateThread(NULL, 0, flipper, NULL, 0, NULL);
    DWORD until = GetTickCount() + 8000;
    for (int i = 0; i < times && GetTickCount() < until; i++) wrong += call();
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    return wrong;
}

static WCHAR line[512];

static int argv_wrong(void) {
    F(WCHAR **, CommandLineToArgvW, (LPCWSTR, int *));
    int n = 0, wrong = 0;
    WCHAR **v = pCommandLineToArgvW(line, &n);
    if (!v) return 1;
    char *end = (char *)v + LocalSize(v);
    for (int i = 0; i < n && !wrong; i++) wrong = (char *)v[i] < (char *)(v + n + 1) || (char *)v[i] >= end;
    if (!wrong) wrong = v[n] != NULL || (n != 1 && n != 101) || v[0][0] != 'a' || v[0][1] != 0;
    // One that was written past is not freed: that would end the program.
    if (!wrong) LocalFree(v);
    return wrong;
}

static WCHAR text[80];
static char ansi[80];

/// Is `copy` a text of 4 or 64 characters, within its block?
static int copy_wrong(WCHAR *copy) {
    if (!copy) return 1;
    SIZE_T room = HeapSize(GetProcessHeap(), 0, copy) / 2, n = 0;
    while (n < room && copy[n]) n++;
    int wrong = n == room || (n != 4 && n != 64);
    HeapFree(GetProcessHeap(), 0, copy);
    return wrong;
}

static int dup_wrong(void) {
    F(HRESULT, SHStrDupW, (LPCWSTR, WCHAR **));
    WCHAR *copy = NULL;
    pSHStrDupW(text, &copy);
    return copy_wrong(copy);
}

static int dup_ansi_wrong(void) {
    F(HRESULT, SHStrDupA, (LPCSTR, WCHAR **));
    WCHAR *copy = NULL;
    pSHStrDupA(ansi, &copy);
    return copy_wrong(copy);
}

static HKEY key;

static int stored_wrong(void) {
    F(LSTATUS, SHRegSetPathW, (HKEY, LPCWSTR, LPCWSTR, LPCWSTR, DWORD));
    WCHAR back[80];
    DWORD size = sizeof back;
    pSHRegSetPathW(key, NULL, L"path", text, 0);
    return RegQueryValueExW(key, L"path", NULL, NULL, (BYTE *)back, &size) || size < 2 || back[size / 2 - 1] != 0;
}

static WCHAR name[8] = L"a0";

static int value_wrong(void) {
    F(IStream *, SHOpenRegStream2W, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    char c = 0;
    IStream *s = pSHOpenRegStream2W(key, NULL, name, STGM_READWRITE);
    if (!s) return 1;
    s->lpVtbl->Read(s, &c, 1, NULL);
    s->lpVtbl->Seek(s, (LARGE_INTEGER){.QuadPart = 0}, STREAM_SEEK_SET, NULL);
    s->lpVtbl->Write(s, &c, 1, NULL);
    s->lpVtbl->Release(s);
    int wrong = 0;
    for (const WCHAR *each = L"ab"; *each; each++) {
        WCHAR own[3] = {*each, '0', 0};
        DWORD size = 1;
        char is = 0;
        RegQueryValueExW(key, own, NULL, NULL, (BYTE *)&is, &size);
        if (is != (char)*each) {
            wrong = 1, is = (char)*each;
            RegSetValueExW(key, own, 0, REG_BINARY, (const BYTE *)&is, 1);
        }
    }
    return wrong;
}

static WCHAR file[MAX_PATH + 40];

static int file_wrong(void) {
    F(HRESULT, SHCreateStreamOnFileEx, (LPCWSTR, DWORD, DWORD, BOOL, IStream *, IStream **));
    HRESULT(WINAPI * free_it)(void *) = (void *)GetProcAddress(GetModuleHandleW(L"combase.dll"), "CoTaskMemFree");
    IStream *s = NULL;
    STATSTG stat = {0};
    if (pSHCreateStreamOnFileEx(file, STGM_READ, 0, FALSE, NULL, &s) != S_OK) return 1;
    s->lpVtbl->Stat(s, &stat, STATFLAG_DEFAULT);
    s->lpVtbl->Release(s);
    // Windows gives the name without its folder (run C37).
    WCHAR *last = stat.pwcsName ? wcsrchr(stat.pwcsName, '\\') : NULL;
    last = last ? last + 1 : stat.pwcsName;
    int wrong = !last || stat.cbSize.QuadPart != (last[0] == 'a' ? 1 : 2);
    free_it(stat.pwcsName);
    return wrong;
}

static void write_file(const WCHAR *at, int size) {
    DWORD n;
    HANDLE h = CreateFileW(at, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, "xy", (DWORD)size, &n, NULL);
    CloseHandle(h);
}

static void changing(void) {
    line[0] = 'a';
    for (int i = 0; i < 100; i++) line[2 + 2 * i] = 'b', line[3 + 2 * i] = ' ';
    if (WANTED("a command line")) check("a command line", during(argv_wrong, 20000, &line[1], 0, ' '));

    for (int i = 0; i < 64; i++) text[i] = 'x', ansi[i] = 'x';
    if (WANTED("a text to copy")) check("a text to copy", during(dup_wrong, 100000, &text[4], 0, 'x'));
    // Two characters are written and the first of them changes.
    if (WANTED("an ANSI text to copy")) check("an ANSI text to copy", during(dup_ansi_wrong, 100000, (WCHAR *)&ansi[4], 'x' << 8, 'x' | 'x' << 8));

    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    text[0] = 'Z', text[1] = ':', text[2] = '\\';
    if (WANTED("a path for the registry")) check("a path for the registry", during(stored_wrong, 20000, &text[6], 0, 'x'));
    RegSetValueExW(key, L"a0", 0, REG_BINARY, (const BYTE *)"a", 1);
    RegSetValueExW(key, L"b0", 0, REG_BINARY, (const BYTE *)"b", 1);
    if (WANTED("the name of a value")) check("the name of a value", during(value_wrong, 5000, &name[0], 'a', 'b'));
    RegCloseKey(key);
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);

    GetTempPathW(MAX_PATH, file);
    int at = lstrlenW(file);
    lstrcatW(file, L"a-m11-shcore-races.txt");
    write_file(file, 1);
    file[at] = 'b';
    write_file(file, 2);
    if (WANTED("the name of a file")) check("the name of a file", during(file_wrong, 5000, &file[at], 'a', 'b'));
    DeleteFileW(file);
    file[at] = 'a';
    DeleteFileW(file);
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

static BYTE *edge;
static IStream *stream;

static void bad_source(void) {
    F(IStream *, SHCreateMemStream, (const BYTE *, UINT));
    pSHCreateMemStream(edge - 8000, 16000);
}
static void bad_stat(void) { stream->lpVtbl->Stat(stream, BAD, STATFLAG_DEFAULT); }
static void bad_clone(void) { stream->lpVtbl->Clone(stream, BAD); }
static void bad_write(void) { stream->lpVtbl->Write(stream, edge - 8000, 16000, NULL); }
static void bad_read(void) { stream->lpVtbl->Read(stream, edge - 100, 1000, NULL); }
static void bad_count(void) {
    F(WCHAR **, CommandLineToArgvW, (LPCWSTR, int *));
    pCommandLineToArgvW(line, BAD);
}
static void bad_name(void) {
    F(IStream *, SHOpenRegStream2A, (HKEY, LPCSTR, LPCSTR, DWORD));
    pSHOpenRegStream2A(HKEY_CURRENT_USER, "Software\\Some\\Long\\Name\\Of\\A\\Key\\That\\Is\\Not\\There", BAD, STGM_READ);
}
static void bad_out(void) {
    F(HRESULT, SHCreateStreamOnFileEx, (LPCWSTR, DWORD, DWORD, BOOL, IStream *, IStream **));
    pSHCreateStreamOnFileEx(path, STGM_READ, 0, FALSE, NULL, BAD);
}
static void bad_reference(void) {
    F(HRESULT, SHCreateThreadRef, (LONG *, IUnknown **));
    IUnknown *got;
    pSHCreateThreadRef(BAD, &got);
}

static void guarded(void (*call)(void)) { FAULTS(call()); }

/// What 50 faults of `call` leave behind, but for a little that the first may set up.
static void leaves(const char *what, void (*call)(void), SIZE_T each) {
    DWORD before, after;
    if (!WANTED(what)) return;
    guarded(call);
    SIZE_T had = used();
    GetProcessHandleCount(GetCurrentProcess(), &before);
    for (int i = 0; i < 50; i++) guarded(call);
    GetProcessHandleCount(GetCurrentProcess(), &after);
    SIZE_T has = used();
    check(what, has > had + 25 * each ? (long long)(has - had) : after > before + 5 ? after - before : 0);
}

static void faulting(void) {
    F(IStream *, SHCreateMemStream, (const BYTE *, UINT));
    F(HRESULT, SHCreateStreamOnFileEx, (LPCWSTR, DWORD, DWORD, BOOL, IStream *, IStream **));
    F(HRESULT, SHCreateThreadRef, (LONG *, IUnknown **));
    F(HRESULT, SHSetThreadRef, (IUnknown *));
    F(HRESULT, SHGetThreadRef, (IUnknown **));
    LONG count = 0;
    IUnknown *ref = NULL;
    DWORD old;
    edge = (BYTE *)VirtualAlloc(NULL, 0x20000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) + 0x10000;
    VirtualProtect(edge, 0x10000, PAGE_NOACCESS, &old);
    leaves("a source that ends early", bad_source, 1000);
    line[1] = ' ';
    leaves("no place for the arguments' count", bad_count, 200);
    leaves("a second text that is bad", bad_name, 50);
    leaves("no place for a file's stream", bad_out, 50);
    leaves("a reference without a count", bad_reference, 10);
    pSHCreateStreamOnFileEx(path, STGM_READ, 0, FALSE, NULL, &stream);
    leaves("no place for a file's data", bad_stat, 20);
    stream->lpVtbl->Release(stream);
    pSHCreateThreadRef(&count, &ref);
    pSHSetThreadRef(ref);
    FAULTS(pSHGetThreadRef(BAD));
    check("no place for the thread's reference", count - 1);
    pSHSetThreadRef(NULL);
    ref->lpVtbl->Release(ref);
    // Each call on a stream in a thread of its own would say whether the stream is still
    // locked; the next group does that.
    stream = pSHCreateMemStream(edge - 2000, 2000);
    leaves("no place for a clone", bad_clone, 20);
    leaves("bytes to write that end early", bad_write, 1000);
    leaves("a place to read to that ends early", bad_read, 100);
}

static DWORD WINAPI uses(void *data) {
    BYTE b[4];
    ULONG n = 0;
    (void)data;
    stream->lpVtbl->Read(stream, b, 4, &n);
    return n;
}

static void unlocked(void) {
    DWORD n = 0;
    HANDLE t = CreateThread(NULL, 0, uses, NULL, 0, NULL);
    check("the stream after all that", WaitForSingleObject(t, 3000) != WAIT_OBJECT_0 || !GetExitCodeThread(t, &n) || n != 4);
    CloseHandle(t);
}

// ------------------------------------------------------------- shcore itself goes

static BOOL gone(void) {
    for (int i = 0; i < 20 && GetModuleHandleW(L"shcore.dll"); i++) FreeLibrary(core);
    return !GetModuleHandleW(L"shcore.dll");
}

static void unloading(void) {
    int bad = 0;
    if (!WANTED("shcore loaded over and over")) return;
    gone();
    for (int i = 0; i < 1200 && !bad; i++) {
        core = LoadLibraryW(L"shcore.dll");
        F(HRESULT, SHSetThreadRef, (IUnknown *));
        bad = pSHSetThreadRef(NULL) != S_OK ? i + 1 : 0;
        FreeLibrary(core);
    }
    check("shcore loaded over and over", bad);
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1) chosen = argv[1];
    core = LoadLibraryW(L"shcore.dll");
    LoadLibraryW(L"combase.dll");
    GetTempPathW(MAX_PATH, path);
    lstrcatW(path, L"m11-shcore-races.txt");
    write_file(path, 2);
    changing();
    faulting();
    unlocked();
    DeleteFileW(path);
    unloading();
    printf("failures: %d\n", fails);
    return fails != 0;
}
