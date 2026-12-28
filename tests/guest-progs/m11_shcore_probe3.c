// level: crt
// link: advapi32 ole32 user32
// cflags: -fms-extensions
//
// What run C38 left open about shcore.dll (D1466): a line per question, to compare a
// native run with minwine. It says nothing of right or wrong.
#define COBJMACROS
#include <initguid.h>
#include <objbase.h>
#include <stdio.h>
#include <windows.h>
#ifdef __i386__
#include "seh32.h"
#endif

static HMODULE core;
#define F(ret, name, args) ret(WINAPI *p##name) args = (void *)GetProcAddress(core, #name)
#define BAD ((void *)0x10)

static DWORD code;
#ifdef __i386__
#define TRY(call)                                                                                                      \
    do {                                                                                                               \
        struct frame32 f_;                                                                                             \
        code = 0;                                                                                                      \
        if (GUARD32(f_)) {                                                                                             \
            call;                                                                                                      \
        } else {                                                                                                       \
            code = f_.code;                                                                                            \
        }                                                                                                              \
        unguard32(&f_);                                                                                                \
    } while (0)
#else
#define TRY(call)                                                                                                      \
    do {                                                                                                               \
        code = 0;                                                                                                      \
        __try {                                                                                                        \
            call;                                                                                                      \
        } __except (code = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                            \
        }                                                                                                              \
    } while (0)
#endif
#define ASK(label, call)                                                                                               \
    do {                                                                                                               \
        volatile long long v_ = 0;                                                                                     \
        TRY(v_ = (long long)(call));                                                                                   \
        if (code) printf("%s: exception %08lx\n", label, code);                                                        \
        else printf("%s: %llx\n", label, v_ & 0xFFFFFFFF);                                                             \
    } while (0)

static LARGE_INTEGER by(LONGLONG v) { return (LARGE_INTEGER){.QuadPart = v}; }
static ULARGE_INTEGER size_of(ULONGLONG v) { return (ULARGE_INTEGER){.QuadPart = v}; }

static LONGLONG place(IStream *s) {
    ULARGE_INTEGER at = {.QuadPart = 0};
    IStream_Seek(s, by(0), STREAM_SEEK_CUR, &at);
    return at.QuadPart;
}
static LONGLONG length(IStream *s) {
    STATSTG t = {0};
    HRESULT r = s->lpVtbl->Stat(s, &t, STATFLAG_NONAME);
    return r ? -1 : (LONGLONG)t.cbSize.QuadPart;
}
static void state(const char *label, IStream *s) { printf("%s: at %lld of %lld\n", label, place(s), length(s)); }
static void home(IStream *s) { IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL); }

static IStream *full(int size) {
    F(IStream *, SHCreateMemStream, (const BYTE *, UINT));
    static BYTE b[200000];
    for (int i = 0; i < 200000; i++) b[i] = (BYTE)(i * 7 + i / 256);
    return pSHCreateMemStream(b, size);
}

// ------------------------------------------------------------- a stream of its own

/// Tells what it is asked for, and does `mode`: 0 all, 1 half and S_OK, 2 half and
/// S_FALSE, 3 fails after 3 bytes, 4 nothing and S_OK.
static struct own {
    IStreamVtbl *table;
    int mode, calls;
    ULONG left;
} own;

static HRESULT STDMETHODCALLTYPE o_query(IStream *s, REFIID id, void **out) {
    (void)id;
    *out = s;
    return S_OK;
}
static ULONG STDMETHODCALLTYPE o_count(IStream *s) {
    (void)s;
    return 1;
}
static HRESULT o_do(ULONG n, ULONG *done, const char *what) {
    if (own.calls++ < 8) printf(" %s %lu%s", what, n, done ? "" : " (no count)");
    int mode = own.calls > 40 ? 0 : own.mode;
    ULONG m = mode == 0 ? n : mode == 3 ? 3 : mode == 4 ? 0 : n / 2;
    if (*what == 'r') m = m < own.left ? m : own.left, own.left -= m;
    if (done) *done = m;
    return mode == 2 ? S_FALSE : mode == 3 ? STG_E_MEDIUMFULL : S_OK;
}
static HRESULT STDMETHODCALLTYPE o_read(IStream *s, void *to, ULONG n, ULONG *done) {
    (void)s;
    memset(to, 'r', n);
    return o_do(n, done, "read");
}
static HRESULT STDMETHODCALLTYPE o_write(IStream *s, const void *from, ULONG n, ULONG *done) {
    (void)s, (void)from;
    return o_do(n, done, "write");
}
static HRESULT STDMETHODCALLTYPE o_seek(IStream *s, LARGE_INTEGER to, DWORD how, ULARGE_INTEGER *at) {
    (void)s;
    printf(" seek %lld %lu%s", to.QuadPart, how, at ? "" : " (no answer)");
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE o_stat(IStream *s, STATSTG *t, DWORD flag) {
    (void)s;
    printf(" stat %lu", flag);
    memset(t, 0, sizeof *t);
    t->cbSize.QuadPart = 0x123456789;
    return own.mode == 3 ? E_ACCESSDENIED : S_OK;
}
static IStreamVtbl o_table = {.QueryInterface = o_query, .AddRef = o_count, .Release = o_count, .Read = o_read, .Write = o_write, .Seek = o_seek, .Stat = o_stat};
static IStream *mine(int mode, ULONG left) {
    own.table = &o_table, own.mode = mode, own.calls = 0, own.left = left;
    return (IStream *)&own;
}

static WCHAR path[MAX_PATH + 40];

static IStream *a_file(DWORD mode) {
    F(HRESULT, SHCreateStreamOnFileEx, (LPCWSTR, DWORD, DWORD, BOOL, IStream *, IStream **));
    IStream *s = NULL;
    HRESULT r = pSHCreateStreamOnFileEx(path, mode, 0, FALSE, NULL, &s);
    if (!s) printf("no stream: %lx\n", r);
    return s;
}

static void copies_from(const char *what, IStream *s) {
    for (int mode = 0; mode < 5; mode++) {
        ULARGE_INTEGER got = {.QuadPart = 77}, put = {.QuadPart = 77};
        home(s);
        printf("-- %s to a stream of kind %d:", what, mode);
        TRY(printf("\nanswer %lx", IStream_CopyTo(s, mine(mode, 0), size_of(100000), &got, &put)));
        if (code) printf(" exception %lx", code);
        printf(", counts %lld %lld, ", got.QuadPart, put.QuadPart);
        state("then", s);
    }
}

static void copies(void) {
    F(HRESULT, IStream_Copy, (IStream *, IStream *, DWORD));
    F(HRESULT, IStream_Read, (IStream *, void *, ULONG));
    F(HRESULT, IStream_Write, (IStream *, const void *, ULONG));
    F(HRESULT, IStream_Size, (IStream *, ULARGE_INTEGER *));
    F(HRESULT, IStream_Reset, (IStream *));
    F(HRESULT, IStream_WriteStr, (IStream *, LPCWSTR));
    F(HRESULT, IStream_ReadStr, (IStream *, LPWSTR *));
    char b[64];
    IStream *s = full(70000), *f = a_file(STGM_CREATE | STGM_READWRITE);
    copies_from("memory", s);
    home(s);
    IStream_CopyTo(s, f, size_of(70000), NULL, NULL);
    copies_from("a file", f);
    IStream_Release(f);
    f = a_file(STGM_READ);
    ULARGE_INTEGER got = {.QuadPart = 77}, put = {.QuadPart = 77};
    home(s);
    ASK("memory to a file for reading", IStream_CopyTo(s, f, size_of(10), &got, &put));
    printf("counts %lld %lld, ", got.QuadPart, put.QuadPart);
    state("then", s);
    IStream_Release(f);
    for (int mode = 0; mode < 5; mode++) {
        ULARGE_INTEGER size = {.QuadPart = 77};
        WCHAR *out = (WCHAR *)b;
        printf("-- a stream of kind %d\n", mode);
        home(s);
        ASK(" IStream_Copy to it", pIStream_Copy(s, mine(mode, 0), 20000));
        ASK(" IStream_Copy from it", pIStream_Copy(mine(mode, 100000), s, 20000));
        ASK(" IStream_Copy of too few", pIStream_Copy(mine(mode, 5000), s, 20000));
        ASK(" IStream_Read", pIStream_Read(mine(mode, 100), b, 10));
        ASK(" IStream_Write", pIStream_Write(mine(mode, 0), b, 10));
        ASK(" IStream_Read of nothing", pIStream_Read(mine(mode, 100), b, 0));
        ASK(" IStream_Size", pIStream_Size(mine(mode, 0), &size));
        printf("size %llx\n", size.QuadPart);
        ASK(" IStream_Reset", pIStream_Reset(mine(mode, 0)));
        ASK(" IStream_WriteStr", pIStream_WriteStr(mine(mode, 0), L"abc"));
        ASK(" IStream_WriteStr of none", pIStream_WriteStr(mine(mode, 0), NULL));
        ASK(" IStream_ReadStr", pIStream_ReadStr(mine(mode, 100000), &out));
        printf("out %d\n", out == NULL ? 0 : out == (WCHAR *)b ? -1 : 1);
    }
    IStream_Release(s);
    static WCHAR text[70001];
    for (int i = 0; i < 70000; i++) text[i] = 'a';
    static const int lengths[] = {32767, 32768, 65534, 65535, 65536, 70000};
    for (int i = 0; i < 6; i++) {
        WCHAR *out = NULL;
        s = full(0);
        text[lengths[i]] = 0;
        printf("%d characters: ", lengths[i]);
        ASK("write", pIStream_WriteStr(s, text));
        text[lengths[i]] = 'a';
        printf("length %lld, ", length(s));
        home(s);
        ASK("read", pIStream_ReadStr(s, &out));
        printf("text: %d\n", out ? lstrlenW(out) : -1);
        IStream_Release(s);
    }
}

#define KEY L"Software\\m11-shcore-probe3"

/// The stream that SHOpenRegStream gives without a key.
static void nothing(void) {
    F(IStream *, SHOpenRegStreamW, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    IStream *s = pSHOpenRegStreamW(HKEY_CURRENT_USER, L"Software\\m11-shcore-none", L"x", STGM_READ);
    IStream *t = pSHOpenRegStreamW((HKEY)0x12344, NULL, L"y", STGM_READ);
    BYTE b[16];
    ULONG n = 99;
    printf("-- the stream of no key: %d, the same: %d\n", s != NULL, s == t);
    if (!s) return;
    STATSTG stat;
    ULARGE_INTEGER at = {.QuadPart = 77}, got = {.QuadPart = 77};
    memset(&stat, 0x55, sizeof stat);
    ASK("stat", s->lpVtbl->Stat(s, &stat, STATFLAG_DEFAULT));
    printf("type %lx size %llx\n", stat.type, stat.cbSize.QuadPart);
    ASK("read", s->lpVtbl->Read(s, b, 4, &n));
    printf("count %lu\n", n);
    ASK("read without a count", s->lpVtbl->Read(s, b, 4, NULL));
    ASK("read none", s->lpVtbl->Read(s, b, 0, &n));
    n = 99;
    ASK("write", s->lpVtbl->Write(s, b, 4, &n));
    printf("count %lu\n", n);
    ASK("write none", s->lpVtbl->Write(s, b, 0, &n));
    ASK("seek", IStream_Seek(s, by(5), STREAM_SEEK_SET, &at));
    printf("at %lld\n", at.QuadPart);
    at.QuadPart = 77;
    ASK("seek back", IStream_Seek(s, by(-5), STREAM_SEEK_SET, &at));
    printf("at %lld\n", at.QuadPart);
    ASK("seek from nowhere", IStream_Seek(s, by(0), 9, &at));
    ASK("seek without an answer", IStream_Seek(s, by(0), 0, NULL));
    ASK("set size", IStream_SetSize(s, size_of(5)));
    ASK("copy", IStream_CopyTo(s, mine(0, 0), size_of(5), &at, &got));
    printf("counts %lld %lld\n", at.QuadPart, got.QuadPart);
    ASK("copy without counts", IStream_CopyTo(s, NULL, size_of(5), NULL, NULL));
    ASK("commit", IStream_Commit(s, 0));
    ASK("revert", IStream_Revert(s));
    ASK("lock", IStream_LockRegion(s, size_of(0), size_of(1), 1));
    ASK("unlock", IStream_UnlockRegion(s, size_of(0), size_of(1), 1));
    t = (IStream *)b;
    ASK("clone", IStream_Clone(s, &t));
    printf("out %d\n", t == NULL ? 0 : t == (IStream *)b ? -1 : t == s ? 2 : 1);
    IUnknown *other = NULL;
    ASK("an IStream", IStream_QueryInterface(s, &IID_IStream, (void **)&other));
    ASK("an ISequentialStream", IStream_QueryInterface(s, &IID_ISequentialStream, (void **)&other));
    ASK("an IStorage", IStream_QueryInterface(s, &IID_IStorage, (void **)&other));
    printf("counts: %lu", IStream_AddRef(s));
    printf(" %lu", IStream_AddRef(s));
    printf(" %lu", IStream_Release(s));
    printf(" %lu\n", IStream_Release(s));
    ASK("an IStream after the last release", IStream_QueryInterface(s, &IID_IStream, (void **)&other));
}

static void registry(void) {
    F(int, SHRegGetIntW, (HKEY, LPCWSTR, int));
    F(IStream *, SHOpenRegStream2W, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    F(IStream *, SHOpenRegStreamW, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    HKEY key, only;
    printf("-- registry\n");
    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    for (int length = 11; length < 32; length++) {
        WCHAR text[40];
        for (int i = 0; i < length; i++) text[i] = '0';
        text[length - 1] = '7', text[length] = 0;
        RegSetValueExW(key, L"i", 0, REG_SZ, (const BYTE *)text, 2 * length + 2);
        int with = pSHRegGetIntW(key, L"i", 55);
        RegSetValueExW(key, L"i", 0, REG_SZ, (const BYTE *)text, 2 * length);
        printf("int of %d digits: %d, without a NUL: %d\n", length, with, pSHRegGetIntW(key, L"i", 55));
    }
    static const DWORD numbers[] = {0x35, 0x00360035, 0x3A, 0x2F, 0x39, 0x0030};
    for (int i = 0; i < 6; i++) {
        RegSetValueExW(key, L"i", 0, REG_DWORD, (const BYTE *)&numbers[i], 4);
        printf("int of the DWORD %lx: %d", numbers[i], pSHRegGetIntW(key, L"i", 55));
        RegSetValueExW(key, L"i", 0, REG_BINARY, (const BYTE *)&numbers[i], 4);
        printf(", of its bytes: %d\n", pSHRegGetIntW(key, L"i", 55));
    }
    // A key that can only be read.
    RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &only);
    IStream *s = pSHOpenRegStream2W(only, NULL, L"i", STGM_READWRITE);
    printf("to write by a key for reading: %d\n", s != NULL);
    if (s) {
        s->lpVtbl->Write(s, "x", 1, NULL);
        printf("released: %lu\n", IStream_Release(s));
        BYTE b[8];
        DWORD size = 8, type = 0;
        RegQueryValueExW(key, L"i", NULL, &type, b, &size);
        printf("then: type %lu, size %lu\n", type, size);
    }
    s = pSHOpenRegStream2W(only, L"sub", L"i", STGM_WRITE);
    printf("below it: %d\n", s != NULL);
    if (s) IStream_Release(s);
    s = pSHOpenRegStreamW(key, L"sub2", L"i", STGM_WRITE);
    if (s) IStream_Release(s);
    printf("a key made for nothing: %ld\n", RegDeleteKeyW(key, L"sub2"));
    RegCloseKey(only);
    RegCloseKey(key);
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
}

static DWORD WINAPI returns(void *data) {
    (void)data;
    return 3;
}

static void threads(void) {
    F(BOOL, SHCreateThreadWithHandle, (LPTHREAD_START_ROUTINE, void *, DWORD, LPTHREAD_START_ROUTINE, HANDLE *));
    static const DWORD flags[] = {0x1008, 0x1800, 0x1808, 0x1009, 0x10000, 0x40, 0x200, 0x240};
    printf("-- threads\n");
    for (int i = 0; i < 8; i++) {
        HANDLE t = (HANDLE)&i;
        SetLastError(1);
        BOOL r = pSHCreateThreadWithHandle(returns, NULL, flags[i], i > 4 ? returns : NULL, &t);
        printf("flags %lx: %d, error %lu, handle %d\n", flags[i], r, r ? 0 : GetLastError(), t == NULL ? 0 : t == (HANDLE)&i ? -1 : 1);
        if (r) WaitForSingleObject(t, 5000), CloseHandle(t);
    }
}

static void more(void) {
    F(int, SHAnsiToAnsi, (LPCSTR, LPSTR, int));
    IStream *s = full(10);
    ULARGE_INTEGER got = {.QuadPart = 77}, put = {.QuadPart = 77};
    char a[8] = "ppppppp";
    printf("-- more\n");
    ASK("copy with a size over 4 GB", IStream_CopyTo(s, mine(0, 0), size_of(0x100000002ULL), &got, &put));
    printf("counts %lld %lld\n", got.QuadPart, put.QuadPart);
    home(s);
    got.QuadPart = put.QuadPart = 77;
    ASK("copy of all", IStream_CopyTo(s, mine(0, 0), size_of(~0ULL), &got, &put));
    printf("counts %lld %lld\n", got.QuadPart, put.QuadPart);
    IStream_Seek(s, by(100), STREAM_SEEK_SET, NULL);
    ASK("copy past the end", IStream_CopyTo(s, mine(0, 0), size_of(5), &got, &put));
    printf("calls %d, counts %lld %lld\n", own.calls, got.QuadPart, put.QuadPart);
    IStream_Release(s);
    printf("cut: %d", pSHAnsiToAnsi("ab\x80 cd", a, 4));
    for (int i = 0; i < 8; i++) printf(" %x", (BYTE)a[i]);
    printf("\n");
    // A file stream keeps what it was told to do for later on Windows: who hears of an error?
    s = a_file(STGM_CREATE | STGM_READWRITE);
    if (!s) return;
    IStream_LockRegion(s, size_of(0), size_of(~0ULL), LOCK_EXCLUSIVE);
    IStream_UnlockRegion(s, size_of(0), size_of(~0ULL), LOCK_EXCLUSIVE);
    ASK("lock none", IStream_LockRegion(s, size_of(0), size_of(0), LOCK_EXCLUSIVE));
    ASK("unlock none", IStream_UnlockRegion(s, size_of(0), size_of(0), LOCK_EXCLUSIVE));
    ASK("lock past 4 GB", IStream_LockRegion(s, size_of(0x100000000ULL), size_of(0x100000000ULL), LOCK_EXCLUSIVE));
    ASK("unlock past 4 GB", IStream_UnlockRegion(s, size_of(0x100000000ULL), size_of(0x100000000ULL), LOCK_EXCLUSIVE));
    ASK("write nowhere", s->lpVtbl->Write(s, NULL, 0, NULL));
    ASK("read none", s->lpVtbl->Read(s, NULL, 0, NULL));
    ASK("seek to the most", IStream_Seek(s, by(0x7FFFFFFFFFFFFFFFLL), STREAM_SEEK_SET, &got));
    printf("at %llx\n", got.QuadPart);
    ASK("one more", IStream_Seek(s, by(1), STREAM_SEEK_CUR, &got));
    IStream_Release(s);
    DeleteFileW(path);
}

static DWORD WINAPI run(void *group) {
    ((void (*)(void))group)();
    return 0;
}

int main(void) {
    static void (*const groups[])(void) = {nothing, registry, threads, more, copies};
    setvbuf(stdout, NULL, _IONBF, 0);
    core = LoadLibraryW(L"shcore.dll");
    GetTempPathW(MAX_PATH, path);
    lstrcatW(path, L"m11-shcore-probe3.txt");
    for (int i = 0; i < (int)(sizeof groups / sizeof *groups); i++) {
        HANDLE t = CreateThread(NULL, 0, run, (void *)groups[i], 0, NULL);
        if (WaitForSingleObject(t, 15000) != WAIT_OBJECT_0) {
            // The next group would use what this one still does.
            printf(" (does not return)\n");
            break;
        }
        CloseHandle(t);
    }
    DeleteFileW(path);
    printf("end\n");
    ExitProcess(0);
}
