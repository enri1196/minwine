// level: crt
// link: advapi32 ole32 user32
// cflags: -fms-extensions
//
// What shcore.dll answers where Microsoft Learn is silent (D1466): a line per
// question, to compare a native run with minwine. It says nothing of right or wrong.
// Each group runs in a thread of its own, since a call may never return.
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

/// Nothing is there.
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

/// The value of `call`, or the exception.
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

/// What any stream answers. It is at its start, and has ten bytes or more if `full`.
static void stream(const char *name, IStream *s) {
    char a[64];
    ULONG n;
    ULARGE_INTEGER at, got, put;
    void *other;
    STATSTG t;
    printf("-- %s\n", name);
    state("new", s);
    n = 99;
    ASK("read 4", s->lpVtbl->Read(s, a, 4, &n));
    printf("count: %lu\n", n);
    ASK("read 0", s->lpVtbl->Read(s, a, 0, &n));
    ASK("read without a count", s->lpVtbl->Read(s, a, 1, NULL));
    n = 99;
    ASK("read 64", s->lpVtbl->Read(s, a, 64, &n));
    printf("count: %lu\n", n);
    n = 99;
    ASK("read at the end", s->lpVtbl->Read(s, a, 1, &n));
    printf("count: %lu\n", n);
    at.QuadPart = 77;
    ASK("seek before the start", IStream_Seek(s, by(-1), STREAM_SEEK_SET, &at));
    printf("answer: %lld\n", at.QuadPart);
    state("then", s);
    at.QuadPart = 77;
    ASK("seek back past the start", IStream_Seek(s, by(-1000), STREAM_SEEK_CUR, &at));
    printf("answer: %lld\n", at.QuadPart);
    state("then", s);
    ASK("seek from nowhere", IStream_Seek(s, by(1), 7, &at));
    state("then", s);
    ASK("seek past the end", IStream_Seek(s, by(5), STREAM_SEEK_END, &at));
    state("then", s);
    ASK("read past the end", s->lpVtbl->Read(s, a, 1, &n));
    ASK("seek 2 GB", IStream_Seek(s, by(0x80000000LL), STREAM_SEEK_SET, &at));
    state("then", s);
    ASK("seek 4 GB", IStream_Seek(s, by(0x100000003LL), STREAM_SEEK_SET, &at));
    state("then", s);
    ASK("seek home", IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL));
    ASK("commit", IStream_Commit(s, STGC_DEFAULT));
    ASK("revert", IStream_Revert(s));
    ASK("lock", IStream_LockRegion(s, size_of(0), size_of(1), LOCK_WRITE));
    ASK("unlock", IStream_UnlockRegion(s, size_of(0), size_of(1), LOCK_WRITE));
    memset(&t, 0x55, sizeof t);
    ASK("stat", s->lpVtbl->Stat(s, &t, STATFLAG_DEFAULT));
    printf("type %lu, mode %lx, locks %lx, clsid %lx, state %lx, reserved %lx, time %d, name %ls\n", t.type, t.grfMode,
        t.grfLocksSupported, t.clsid.Data1, t.grfStateBits, t.reserved, t.mtime.dwHighDateTime ? 1 : 0,
        t.pwcsName && t.pwcsName != (void *)(ULONG_PTR)0x5555555555555555ULL ? wcsrchr(t.pwcsName, '\\') ? wcsrchr(t.pwcsName, '\\') : t.pwcsName
                                                                             : L"(none)");
    printf("whole path: %d\n", t.pwcsName && wcschr(t.pwcsName, ':') ? 1 : 0);
    memset(&t, 0x55, sizeof t);
    ASK("stat without a name", s->lpVtbl->Stat(s, &t, STATFLAG_NONAME));
    printf("name: %d\n", t.pwcsName != NULL);
    ASK("stat of an unknown flag", s->lpVtbl->Stat(s, &t, 8));
    ASK("stat to NULL", s->lpVtbl->Stat(s, NULL, STATFLAG_NONAME));
    ASK("clone to NULL", IStream_Clone(s, NULL));
    ASK("query to NULL", IStream_QueryInterface(s, &IID_IStream, NULL));
    other = a;
    ASK("query of an IStorage", IStream_QueryInterface(s, &IID_IStorage, &other));
    printf("out: %d\n", other != NULL);
    other = NULL;
    ASK("query of an ISequentialStream", IStream_QueryInterface(s, &IID_ISequentialStream, &other));
    if (other) IUnknown_Release((IUnknown *)other);
    IStream *twin = (IStream *)a;
    IStream_Seek(s, by(3), STREAM_SEEK_SET, NULL);
    ASK("clone", IStream_Clone(s, &twin));
    printf("out: %d\n", twin == NULL ? 0 : twin == (IStream *)a ? -1 : 1);
    if (twin && twin != (IStream *)a) {
        state("clone", twin);
        IStream_Release(twin);
    }
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    got.QuadPart = put.QuadPart = 77;
    ASK("copy to NULL", IStream_CopyTo(s, NULL, size_of(4), &got, &put));
    printf("counts: %lld %lld\n", got.QuadPart, put.QuadPart);
    state("then", s);
    got.QuadPart = put.QuadPart = 77;
    ASK("copy nothing", IStream_CopyTo(s, s, size_of(0), &got, &put));
    printf("counts: %lld %lld\n", got.QuadPart, put.QuadPart);
}

static void write_to(const char *name, IStream *s) {
    ULONG n = 99;
    printf("-- writing to %s\n", name);
    ASK("write", s->lpVtbl->Write(s, "XYZ", 3, &n));
    printf("count: %lu\n", n);
    state("then", s);
    n = 99;
    ASK("write nothing", s->lpVtbl->Write(s, "XYZ", 0, &n));
    printf("count: %lu\n", n);
    ASK("set size", IStream_SetSize(s, size_of(5)));
    state("then", s);
    ASK("set a larger size", IStream_SetSize(s, size_of(20)));
    state("then", s);
    ASK("set size back", IStream_SetSize(s, size_of(10)));
}

static IStream *full(int size) {
    F(IStream *, SHCreateMemStream, (const BYTE *, UINT));
    static BYTE b[20000];
    for (int i = 0; i < 20000; i++) b[i] = (BYTE)(i * 7 + i / 256);
    return pSHCreateMemStream(b, size);
}

static void memory(void) {
    F(IStream *, SHCreateMemStream, (const BYTE *, UINT));
    IStream *s = full(10);
    stream("memory", s);
    write_to("memory", s);
    IStream_Seek(s, by(0x7FFFFFFELL), STREAM_SEEK_SET, NULL);
    ASK("write past 2 GB", s->lpVtbl->Write(s, "abcdef", 6, NULL));
    printf("length: %lld\n", length(s));
    ASK("size of 2 GB", IStream_SetSize(s, size_of(0x100000000ULL)));
    printf("length: %lld\n", length(s));
    IStream_Release(s);
    s = pSHCreateMemStream(NULL, 0);
    stream("empty memory", s);
    IStream_Release(s);
    ASK("memory of a bad address", pSHCreateMemStream(BAD, 4) != NULL);
}

static BOOL right(IStream *s, int size) {
    static BYTE back[20000];
    ULONG n = 0;
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    s->lpVtbl->Read(s, back, size, &n);
    for (int i = 0; i < (int)n; i++)
        if (back[i] != (BYTE)(i * 7 + i / 256)) return i;
    return n;
}

static void copies(void) {
    ULARGE_INTEGER got, put;
    IStream *s = full(10000), *twin = NULL;
    printf("-- copies\n");
    IStream_Clone(s, &twin);
    state("clone", twin);
    got.QuadPart = put.QuadPart = 77;
    ASK("10000 of a stream into its clone", IStream_CopyTo(s, twin, size_of(25000), &got, &put));
    printf("counts: %lld %lld, right: %d\n", got.QuadPart, put.QuadPart, right(s, 10000));
    state("clone", twin);
    IStream_Release(twin);
    IStream_Release(s);
    s = full(10000);
    got.QuadPart = put.QuadPart = 77;
    ASK("a stream into itself", IStream_CopyTo(s, s, size_of(25000), &got, &put));
    printf("counts: %lld %lld\n", got.QuadPart, put.QuadPart);
    state("then", s);
    printf("right: %d\n", right(s, 20000));
    IStream_Seek(s, by(9990), STREAM_SEEK_SET, NULL);
    twin = full(0);
    ASK("copy without counts", IStream_CopyTo(s, twin, size_of(25), NULL, NULL));
    state("source", s);
    state("target", twin);
    IStream_Release(twin);
    IStream_Release(s);
}

static void read_bad(void) {
    char a[4] = {0};
    ULONG n = 0;
    IStream *s = full(10);
    printf("-- a bad address, then the same thread again\n");
    ASK("read", s->lpVtbl->Read(s, BAD, 3, &n));
    printf("again:");
    fflush(stdout);
    s->lpVtbl->Read(s, a, 2, &n);
    printf(" %d %d\n", a[0], a[1]);
}

static void read_bad_count(void) {
    char a[4] = {0};
    ULONG n = 0;
    IStream *s = full(10);
    ASK("read with a bad count", s->lpVtbl->Read(s, a, 3, BAD));
    printf("again:");
    fflush(stdout);
    s->lpVtbl->Read(s, a, 2, &n);
    printf(" %d %d\n", a[0], a[1]);
}

static void write_bad(void) {
    IStream *s = full(10);
    ASK("write", s->lpVtbl->Write(s, BAD, 3, NULL));
    printf("again:");
    fflush(stdout);
    state("", s);
}

static void copy_bad(void) {
    IStream *s = full(10), *t = full(0);
    ASK("copy with a bad count", IStream_CopyTo(s, t, size_of(4), BAD, NULL));
    printf("again:");
    fflush(stdout);
    state("", s);
    state("target", t);
}

static void clone_bad(void) {
    IStream *s = full(10);
    ASK("clone to a bad address", IStream_Clone(s, BAD));
    printf("again:");
    fflush(stdout);
    state("", s);
    printf("left: %lu\n", IStream_Release(s));
}

static WCHAR path[MAX_PATH + 40];

static void files(void) {
    F(HRESULT, SHCreateStreamOnFileEx, (LPCWSTR, DWORD, DWORD, BOOL, IStream *, IStream **));
    F(HRESULT, SHCreateStreamOnFileW, (LPCWSTR, DWORD, IStream **));
    IStream *s = NULL;
    ULONG n = 99;
    char a[8];
    ASK("make a file", pSHCreateStreamOnFileEx(path, STGM_CREATE | STGM_READWRITE, 0, FALSE, NULL, &s));
    if (!s) return;
    s->lpVtbl->Write(s, "0123456789", 10, NULL);
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    stream("a file", s);
    write_to("a file", s);
    IStream *t = full(0);
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    ASK("copy a file", IStream_CopyTo(s, t, size_of(100), NULL, NULL));
    state("target", t);
    IStream_Release(t);
    IStream_Release(s);
    s = NULL;
    ASK("a file to read", pSHCreateStreamOnFileW(path, STGM_READ, &s));
    if (!s) return;
    ASK("write there", s->lpVtbl->Write(s, "x", 1, &n));
    printf("count: %lu\n", n);
    ASK("set its size", IStream_SetSize(s, size_of(1)));
    ASK("read to a bad address", s->lpVtbl->Read(s, BAD, 2, &n));
    state("then", s);
    IStream_Release(s);
    s = NULL;
    ASK("a file to write", pSHCreateStreamOnFileW(path, STGM_WRITE, &s));
    if (!s) return;
    n = 99;
    ASK("read there", s->lpVtbl->Read(s, a, 1, &n));
    printf("count: %lu\n", n);
    ASK("write from a bad address", s->lpVtbl->Write(s, BAD, 2, &n));
    IStream_Release(s);
    static const DWORD modes[] = {3, STGM_TRANSACTED, STGM_CONVERT, 0x50, 0x70, STGM_SIMPLE, STGM_PRIORITY, STGM_NOSCRATCH, STGM_NOSNAPSHOT, STGM_DIRECT_SWMR, STGM_FAILIFTHERE,
        STGM_CREATE, STGM_READWRITE | STGM_TRANSACTED, STGM_READWRITE | STGM_CONVERT, 0x100, 0x80, 0x80000000};
    for (int i = 0; i < (int)(sizeof modes / sizeof *modes); i++) {
        char label[40];
        s = (IStream *)a;
        sprintf(label, "mode %lx", modes[i]);
        ASK(label, pSHCreateStreamOnFileEx(path, modes[i], 0, FALSE, NULL, &s));
        printf("out: %d\n", s == NULL ? 0 : s == (IStream *)a ? -1 : 1);
        if (s && s != (IStream *)a) IStream_Release(s);
        s = (IStream *)a;
        sprintf(label, "mode %lx by the old function", modes[i]);
        ASK(label, pSHCreateStreamOnFileW(path, modes[i], &s));
        printf("out: %d\n", s == NULL ? 0 : s == (IStream *)a ? -1 : 1);
        if (s && s != (IStream *)a) IStream_Release(s);
    }
    ASK("no path", pSHCreateStreamOnFileEx(NULL, STGM_READ, 0, FALSE, NULL, &s));
    ASK("no path by the old function", pSHCreateStreamOnFileW(NULL, STGM_READ, &s));
    ASK("an empty path", pSHCreateStreamOnFileW(L"", STGM_READ, &s));
    ASK("no out", pSHCreateStreamOnFileEx(path, STGM_READ, 0, FALSE, NULL, NULL));
    ASK("no out by the old function", pSHCreateStreamOnFileW(path, STGM_READ, NULL));
    ASK("a bad out", pSHCreateStreamOnFileEx(path, STGM_READ | STGM_SHARE_EXCLUSIVE, 0, FALSE, NULL, BAD));
    HANDLE h = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    printf("then the file is free: %d\n", h != INVALID_HANDLE_VALUE);
    if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    ASK("a bad out by the old function", pSHCreateStreamOnFileW(path, STGM_READ | STGM_SHARE_EXCLUSIVE, BAD));
    h = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    printf("then the file is free: %d\n", h != INVALID_HANDLE_VALUE);
    if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
    DeleteFileW(path);
}

#define KEY L"Software\\m11-shcore-probe"

static void value(const char *label, const WCHAR *name) {
    BYTE b[64];
    DWORD size = sizeof b, type = 99;
    HKEY key;
    LSTATUS r = RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &key);
    if (r) {
        printf("%s: no key\n", label);
        return;
    }
    r = RegQueryValueExW(key, name, NULL, &type, b, &size);
    printf("%s: %ld type %ld size %ld:", label, r, r ? 0 : type, r ? 0 : size);
    for (DWORD i = 0; !r && i < size && i < 24; i++) printf(" %02x", b[i]);
    printf("\n");
    RegCloseKey(key);
}

static void values(void) {
    F(IStream *, SHOpenRegStream2W, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    F(IStream *, SHOpenRegStreamW, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    HKEY key;
    IStream *s;
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    RegSetValueExW(key, L"v", 0, REG_BINARY, (const BYTE *)"0123456789", 10);
    RegSetValueExW(key, L"text", 0, REG_SZ, (const BYTE *)L"abc", 8);
    s = pSHOpenRegStream2W(HKEY_CURRENT_USER, KEY, L"v", STGM_READWRITE);
    printf("a value: %d\n", s != NULL);
    if (s) {
        stream("a value", s);
        write_to("a value", s);
        value("before the release", L"v");
        IStream_Commit(s, STGC_DEFAULT);
        value("after a commit", L"v");
        IStream_Release(s);
        value("after the release", L"v");
    }
    s = pSHOpenRegStream2W(key, NULL, L"text", STGM_READ);
    printf("a text: %d\n", s != NULL);
    if (s) {
        state("text", s);
        ASK("write to one for reading", s->lpVtbl->Write(s, "x", 1, NULL));
        IStream_Release(s);
        value("then", L"text");
    }
    s = pSHOpenRegStream2W(key, NULL, L"text", STGM_WRITE);
    printf("a text to write: %d\n", s != NULL);
    if (s) {
        char a[4];
        state("text", s);
        ASK("read from one for writing", s->lpVtbl->Read(s, a, 1, NULL));
        IStream_Release(s);
        value("nothing written", L"text");
    }
    s = pSHOpenRegStream2W(key, NULL, L"text", STGM_WRITE);
    if (s) {
        s->lpVtbl->Write(s, "yz", 2, NULL);
        IStream_Release(s);
        value("written", L"text");
    }
    s = pSHOpenRegStream2W(key, NULL, L"v", STGM_READWRITE);
    if (s) {
        IStream_SetSize(s, size_of(0));
        IStream_Release(s);
        value("cut to nothing", L"v");
    }
    static const DWORD modes[] = {0, 1, 2, 3, STGM_CREATE | STGM_WRITE, STGM_SHARE_EXCLUSIVE, STGM_TRANSACTED};
    for (int i = 0; i < (int)(sizeof modes / sizeof *modes); i++) {
        s = pSHOpenRegStream2W(HKEY_CURRENT_USER, KEY L"\\below", L"x", modes[i]);
        printf("mode %lx of nothing: %d, ", modes[i], s != NULL);
        if (s) IStream_Release(s);
        HKEY sub = NULL;
        printf("key made: %d\n", RegOpenKeyExW(key, L"below", 0, KEY_READ, &sub) == 0);
        if (sub) RegCloseKey(sub), RegDeleteKeyW(key, L"below");
        s = pSHOpenRegStreamW(HKEY_CURRENT_USER, KEY L"\\below", L"x", modes[i]);
        printf("by the old function: %d\n", s != NULL);
        if (s) {
            state("it", s);
            ASK("write", s->lpVtbl->Write(s, "x", 1, NULL));
            IStream_Release(s);
        }
        RegDeleteKeyW(key, L"below");
    }
    s = pSHOpenRegStream2W(key, NULL, NULL, STGM_WRITE);
    printf("no name: %d\n", s != NULL);
    if (s) {
        s->lpVtbl->Write(s, "d", 1, NULL);
        IStream_Release(s);
        value("the default value", NULL);
    }
    s = pSHOpenRegStream2W(NULL, NULL, L"v", STGM_READ);
    printf("no key: %d\n", s != NULL);
    s = pSHOpenRegStreamW(NULL, NULL, L"v", STGM_READ);
    printf("no key by the old function: %d\n", s != NULL);
    RegCloseKey(key);
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
}

static void texts_in_streams(void) {
    F(HRESULT, IStream_WriteStr, (IStream *, LPCWSTR));
    F(HRESULT, IStream_ReadStr, (IStream *, LPWSTR *));
    F(HRESULT, IStream_Read, (IStream *, void *, ULONG));
    F(HRESULT, IStream_Write, (IStream *, const void *, ULONG));
    F(HRESULT, IStream_Copy, (IStream *, IStream *, DWORD));
    F(HRESULT, IStream_Size, (IStream *, ULARGE_INTEGER *));
    F(HRESULT, IStream_Reset, (IStream *));
    BYTE b[64] = {0};
    ULONG n = 0;
    WCHAR *out = (WCHAR *)b;
    IStream *s = full(0), *t = full(3);
    printf("-- texts in streams\n");
    ASK("write a text", pIStream_WriteStr(s, L"ab"));
    ASK("write an empty text", pIStream_WriteStr(s, L""));
    ASK("write no text", pIStream_WriteStr(s, NULL));
    ASK("reset", pIStream_Reset(s));
    s->lpVtbl->Read(s, b, 64, &n);
    printf("bytes:");
    for (ULONG i = 0; i < n; i++) printf(" %02x", b[i]);
    printf("\n");
    pIStream_Reset(s);
    for (int i = 0; i < 4; i++) {
        out = (WCHAR *)b;
        ASK("read a text", pIStream_ReadStr(s, &out));
        printf("text: %ls\n", out == NULL ? L"(null)" : out == (WCHAR *)b ? L"(unchanged)" : out);
        if (out && out != (WCHAR *)b) CoTaskMemFree(out);
    }
    IStream_SetSize(s, size_of(0));
    pIStream_Reset(s);
    pIStream_Write(s, "\xFF\xFF\xFF\x7F" "abcd", 8);
    pIStream_Reset(s);
    out = (WCHAR *)b;
    ASK("read a text of 2 G", pIStream_ReadStr(s, &out));
    printf("out: %d\n", out == NULL ? 0 : out == (WCHAR *)b ? -1 : 1);
    IStream_SetSize(s, size_of(0));
    pIStream_Reset(s);
    pIStream_Write(s, "\3\0\0\0" "a\0b\0", 8);
    pIStream_Reset(s);
    out = (WCHAR *)b;
    ASK("read a text that ends early", pIStream_ReadStr(s, &out));
    printf("out: %d\n", out == NULL ? 0 : out == (WCHAR *)b ? -1 : 1);
    ASK("read more than there is", pIStream_Read(t, b, 5));
    state("then", t);
    pIStream_Reset(t);
    ASK("copy more than there is", pIStream_Copy(t, s, 5));
    state("source", t);
    pIStream_Reset(t);
    ASK("copy nothing", pIStream_Copy(t, s, 0));
    ASK("size to a bad address", pIStream_Size(t, BAD));
    IStream_Release(s);
    IStream_Release(t);
}

static void texts(void) {
    F(HRESULT, SHStrDupW, (LPCWSTR, WCHAR **));
    F(HRESULT, SHStrDupA, (LPCSTR, WCHAR **));
    F(int, SHAnsiToAnsi, (LPCSTR, LPSTR, int));
    F(int, SHUnicodeToUnicode, (LPCWSTR, LPWSTR, int));
    F(int, SHAnsiToUnicode, (LPCSTR, LPWSTR, int));
    F(int, SHUnicodeToAnsi, (LPCWSTR, LPSTR, int));
    WCHAR w[16] = L"0123456789", *out = w;
    char a[16] = "0123456789";
    printf("-- texts\n");
    ASK("duplicate no text", pSHStrDupW(NULL, &out));
    printf("out: %d\n", out == NULL ? 0 : out == w ? -1 : 1);
    out = w;
    ASK("duplicate no ANSI text", pSHStrDupA(NULL, &out));
    printf("out: %d\n", out == NULL ? 0 : out == w ? -1 : 1);
    ASK("duplicate to NULL", pSHStrDupW(L"x", NULL));
    out = w;
    ASK("duplicate a bad text", pSHStrDupW(BAD, &out));
    printf("out: %d\n", out == NULL ? 0 : out == w ? -1 : 1);
#define TEXTS(label, call, buffer, format)                                                                             \
    ASK(label, call);                                                                                                  \
    printf("buffer: " format "\n", buffer)
    TEXTS("A to A of nothing", pSHAnsiToAnsi(NULL, a, 8), a, "%s");
    TEXTS("W to W of nothing", pSHUnicodeToUnicode(NULL, w, 8), w, "%ls");
    lstrcpyA(a, "0123"), lstrcpyW(w, L"0123");
    TEXTS("A to W of nothing", pSHAnsiToUnicode(NULL, w, 8), w, "%ls");
    TEXTS("W to A of nothing", pSHUnicodeToAnsi(NULL, a, 8), a, "%s");
    lstrcpyA(a, "0123"), lstrcpyW(w, L"0123");
    TEXTS("A to A, no room", pSHAnsiToAnsi("xy", a, 0), a, "%s");
    TEXTS("W to W, less than no room", pSHUnicodeToUnicode(L"xy", w, -1), w, "%ls");
    TEXTS("A to A, room for 1", pSHAnsiToAnsi("xy", a, 1), a, "%s");
    TEXTS("W to W, cut", pSHUnicodeToUnicode(L"xyz", w, 3), w, "%ls");
    TEXTS("A to W, cut", pSHAnsiToUnicode("xyz", w, 3), w, "%ls");
    TEXTS("W to A, cut", pSHUnicodeToAnsi(L"xyz", a, 3), a, "%s");
    ASK("A to A to NULL", pSHAnsiToAnsi("xy", NULL, 5));
    ASK("W to A to NULL", pSHUnicodeToAnsi(L"xy", NULL, 5));
}

static void lines(void) {
    F(WCHAR **, CommandLineToArgvW, (LPCWSTR, int *));
    int n = 77;
    printf("-- lines\n");
    SetLastError(1);
    ASK("no line", pCommandLineToArgvW(NULL, &n) != NULL);
    printf("error %lu, count %d\n", GetLastError(), n);
    SetLastError(1);
    ASK("no count", pCommandLineToArgvW(L"a b", NULL) != NULL);
    printf("error %lu\n", GetLastError());
    ASK("a bad count", pCommandLineToArgvW(L"a b", BAD) != NULL);
    ASK("a bad line", pCommandLineToArgvW(BAD, &n) != NULL);
}

static DWORD WINAPI waits(void *event) {
    WaitForSingleObject(event, 5000);
    return 7;
}
static DWORD WINAPI returns(void *data) {
    (void)data;
    return 3;
}

static void threads(void) {
    F(HRESULT, SHCreateThreadRef, (LONG *, IUnknown **));
    F(HRESULT, SHSetThreadRef, (IUnknown *));
    F(HRESULT, SHGetThreadRef, (IUnknown **));
    F(HRESULT, SHReleaseThreadRef, (void));
    F(BOOL, SHCreateThread, (LPTHREAD_START_ROUTINE, void *, DWORD, LPTHREAD_START_ROUTINE));
    F(BOOL, SHCreateThreadWithHandle, (LPTHREAD_START_ROUTINE, void *, DWORD, LPTHREAD_START_ROUTINE, HANDLE *));
    LONG count = 5;
    IUnknown *ref = (IUnknown *)&count, *got = (IUnknown *)&count;
    HANDLE thread = (HANDLE)&count, event = CreateEventW(NULL, TRUE, FALSE, NULL);
    DWORD exit = 0;
    printf("-- threads\n");
    ASK("release no reference", pSHReleaseThreadRef());
    ASK("get no reference", pSHGetThreadRef(&got));
    printf("out: %d\n", got == NULL ? 0 : -1);
    ASK("get to NULL", pSHGetThreadRef(NULL));
    ASK("a reference without a count", pSHCreateThreadRef(NULL, &ref));
    printf("out: %d\n", ref == NULL ? 0 : -1);
    ASK("a reference to NULL", pSHCreateThreadRef(&count, NULL));
    printf("count: %ld\n", count);
    ASK("a reference", pSHCreateThreadRef(&count, &ref));
    printf("count: %ld\n", count);
    ASK("set it", pSHSetThreadRef(ref));
    printf("count: %ld\n", count);
    ASK("get it to a bad address", pSHGetThreadRef(BAD));
    printf("count: %ld\n", count);
    ASK("a thread that holds it", pSHCreateThreadWithHandle(waits, event, 2, NULL, &thread));
    printf("count: %ld\n", count);
    SetEvent(event);
    WaitForSingleObject(thread, 5000);
    GetExitCodeThread(thread, &exit);
    printf("count: %ld, code %lu\n", count, exit);
    CloseHandle(thread);
    ASK("query it for an IStream", IUnknown_QueryInterface(ref, &IID_IStream, (void **)&got));
    ASK("release it", pSHReleaseThreadRef());
    printf("count: %ld\n", count);
    ASK("release it again", pSHReleaseThreadRef());
    ASK("a thread that would hold it", pSHCreateThread(returns, NULL, 2, NULL));
    ASK("a thread that holds the process", pSHCreateThread(returns, NULL, 4, NULL));
    ASK("a thread to a bad address", pSHCreateThreadWithHandle(returns, NULL, 0, NULL, BAD));
}

static void unloaded(void) {
    F(BOOL, SHCreateThreadWithHandle, (LPTHREAD_START_ROUTINE, void *, DWORD, LPTHREAD_START_ROUTINE, HANDLE *));
    HANDLE thread = NULL, event = CreateEventW(NULL, TRUE, FALSE, NULL);
    DWORD exit = 0;
    printf("-- shcore unloaded\n");
    pSHCreateThreadWithHandle(waits, event, 0, NULL, &thread);
    printf("loaded: %d\n", GetModuleHandleW(L"shcore.dll") != NULL);
    int n = 0;
    while (n < 20 && GetModuleHandleW(L"shcore.dll") && FreeLibrary(core)) n++;
    printf("freed %s, loaded: %d\n", n < 20 ? "at last" : "in vain", GetModuleHandleW(L"shcore.dll") != NULL);
    fflush(stdout);
    SetEvent(event);
    WaitForSingleObject(thread, 5000);
    GetExitCodeThread(thread, &exit);
    printf("code %lu, loaded: %d\n", exit, GetModuleHandleW(L"shcore.dll") != NULL);
    core = LoadLibraryW(L"shcore.dll");
}

static void scaling(void) {
    F(HRESULT, GetProcessDpiAwareness, (HANDLE, int *));
    F(HRESULT, GetDpiForMonitor, (HMONITOR, int, UINT *, UINT *));
    F(HRESULT, GetScaleFactorForMonitor, (HMONITOR, int *));
    F(int, GetScaleFactorForDevice, (int));
    int v = 77;
    UINT x = 77;
    HANDLE own = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, GetCurrentProcessId());
    HANDLE whole = OpenProcess(PROCESS_ALL_ACCESS, FALSE, GetCurrentProcessId());
    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    printf("-- scaling\n");
    ASK("awareness", pGetProcessDpiAwareness(NULL, &v));
    int known = v;
#define AWARE(label, process)                                                                                          \
    v = 77;                                                                                                            \
    ASK(label, pGetProcessDpiAwareness(process, &v));                                                                  \
    printf("the same: %d, %d\n", v == known, v == known ? 0 : v)
    AWARE("awareness of the own process", own);
    AWARE("awareness by a handle of all rights", whole);
    AWARE("awareness of an event", event);
    AWARE("awareness of no handle", (HANDLE)0x1230);
    AWARE("awareness of a thread", GetCurrentThread());
    STARTUPINFOW start = {.cb = sizeof start};
    PROCESS_INFORMATION info;
    WCHAR line[] = L"cmd.exe /c exit";
    if (CreateProcessW(NULL, line, NULL, NULL, FALSE, CREATE_SUSPENDED, NULL, NULL, &start, &info)) {
        v = 77;
        ASK("awareness of a child", pGetProcessDpiAwareness(info.hProcess, &v));
        printf("value: %d\n", v);
        TerminateProcess(info.hProcess, 0);
        CloseHandle(info.hProcess);
        CloseHandle(info.hThread);
    }
    ASK("awareness to NULL", pGetProcessDpiAwareness(NULL, NULL));
    ASK("dots of no monitor", pGetDpiForMonitor(NULL, 0, &x, &x));
    ASK("dots to one NULL", pGetDpiForMonitor(NULL, 0, &x, NULL));
    ASK("scale of no monitor", pGetScaleFactorForMonitor(NULL, &v));
    ASK("scale of a device", pGetScaleFactorForDevice(0));
    ASK("scale of an unknown device", pGetScaleFactorForDevice(9));
}

static void registry(void) {
    F(LSTATUS, SHDeleteEmptyKeyW, (HKEY, LPCWSTR));
    F(LSTATUS, SHDeleteKeyW, (HKEY, LPCWSTR));
    F(LSTATUS, SHCopyKeyW, (HKEY, LPCWSTR, HKEY, DWORD));
    F(LSTATUS, SHGetValueW, (HKEY, LPCWSTR, LPCWSTR, DWORD *, void *, DWORD *));
    F(LSTATUS, SHSetValueW, (HKEY, LPCWSTR, LPCWSTR, DWORD, const void *, DWORD));
    F(LSTATUS, SHDeleteValueW, (HKEY, LPCWSTR, LPCWSTR));
    F(LSTATUS, SHQueryValueExW, (HKEY, LPCWSTR, DWORD *, DWORD *, void *, DWORD *));
    F(LSTATUS, SHRegGetPathW, (HKEY, LPCWSTR, LPCWSTR, LPWSTR, DWORD));
    F(LSTATUS, SHRegSetPathW, (HKEY, LPCWSTR, LPCWSTR, LPCWSTR, DWORD));
    F(HKEY, SHRegDuplicateHKey, (HKEY));
    F(int, SHRegGetIntW, (HKEY, LPCWSTR, int));
    F(LSTATUS, SHRegGetValueW, (HKEY, LPCWSTR, LPCWSTR, DWORD, DWORD *, void *, DWORD *));
    F(LSTATUS, SHRegGetValueFromHKCUHKLM, (LPCWSTR, LPCWSTR, DWORD, DWORD *, void *, DWORD *));
    F(LSTATUS, SHEnumKeyExW, (HKEY, DWORD, LPWSTR, DWORD *));
    HKEY key, sub, dup;
    WCHAR w[MAX_PATH];
    DWORD size, type, seven = 7;
    printf("-- registry\n");
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    RegCreateKeyExW(key, L"full\\below", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &sub, NULL);
    RegCloseKey(sub);
    ASK("delete a full key as empty", pSHDeleteEmptyKeyW(key, L"full"));
    ASK("delete what is not there as empty", pSHDeleteEmptyKeyW(key, L"none"));
    ASK("delete no subkey as empty", pSHDeleteEmptyKeyW(key, NULL));
    ASK("delete an empty name as empty", pSHDeleteEmptyKeyW(key, L""));
    ASK("the key is there", RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &sub));
    RegCloseKey(sub);
    RegCloseKey(key);
    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    RegCreateKeyExW(key, L"full\\below", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &sub, NULL);
    RegCloseKey(sub);
    ASK("copy what is not there", pSHCopyKeyW(key, L"none", key, 0));
    RegCreateKeyExW(key, L"copy", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &sub, NULL);
    ASK("copy", pSHCopyKeyW(key, L"full", sub, 0));
    ASK("copied", RegOpenKeyExW(sub, L"below", 0, KEY_READ, &dup));
    RegCloseKey(dup);
    RegCloseKey(sub);
    ASK("set in a key that is not there", pSHSetValueW(key, L"made", L"n", REG_DWORD, &seven, 4));
    ASK("set nothing", pSHSetValueW(key, L"made", L"empty", REG_SZ, NULL, 0));
    ASK("set a text without its NUL", pSHSetValueW(key, L"made", L"open", REG_SZ, L"abc", 6));
    size = sizeof w, type = 99, memset(w, 0x55, sizeof w);
    ASK("get it", pSHGetValueW(key, L"made", L"open", &type, w, &size));
    printf("type %lu, size %lu, end %x\n", type, size, w[3]);
    size = 4;
    ASK("get it with little room", pSHGetValueW(key, L"made", L"open", &type, w, &size));
    printf("size %lu\n", size);
    ASK("get only its size", pSHGetValueW(key, L"made", L"open", NULL, NULL, &size));
    printf("size %lu\n", size);
    ASK("get data without a size", pSHGetValueW(key, L"made", L"open", NULL, w, NULL));
    ASK("get whether it is there", pSHGetValueW(key, L"made", L"open", NULL, NULL, NULL));
    ASK("get what is not there", pSHGetValueW(key, L"made", L"none", NULL, NULL, NULL));
    RegSetValueExW(key, L"var", 0, REG_EXPAND_SZ, (const BYTE *)L"%M11NONE%x", 22);
    RegSetValueExW(key, L"var2", 0, REG_EXPAND_SZ, (const BYTE *)L"%SystemDrive%", 28);
    size = sizeof w, type = 99;
    ASK("get a variable", pSHQueryValueExW(key, L"var", NULL, &type, w, &size));
    printf("type %lu, size %lu, %ls\n", type, size, w);
    size = sizeof w, type = 99;
    ASK("get a drive", pSHQueryValueExW(key, L"var2", NULL, &type, w, &size));
    printf("type %lu, size %lu, %d\n", type, size, w[0] != '%');
    size = 0;
    ASK("get the size of a drive", pSHQueryValueExW(key, L"var2", NULL, NULL, NULL, &size));
    printf("size %lu\n", size);
    ASK("get with something reserved", pSHQueryValueExW(key, L"var", &seven, NULL, NULL, NULL));
    ASK("delete a value", pSHDeleteValueW(key, L"made", L"open"));
    ASK("delete it again", pSHDeleteValueW(key, L"made", L"open"));
    ASK("delete in no key", pSHDeleteValueW(key, L"none", L"open"));
    ASK("a path of a number", pSHRegGetPathW(key, L"made", L"n", w, 0));
    ASK("a path to NULL", pSHRegGetPathW(key, L"made", L"empty", NULL, 0));
    ASK("set no path", pSHRegSetPathW(key, L"made", L"path", NULL, 0));
    ASK("set a path", pSHRegSetPathW(key, L"made", L"path", L"Z:\\nowhere\\x", 0));
    size = sizeof w;
    ASK("read it", RegGetValueW(key, L"made", L"path", RRF_RT_ANY | RRF_NOEXPAND, &type, w, &size));
    printf("type %lu, size %lu\n", type, size);
    for (int i = 0; i < 270; i++) path[i] = 'p';
    path[270] = 0;
    ASK("set a path of 270", pSHRegSetPathW(key, L"made", L"long", path, 0));
    ASK("read a path of 270", pSHRegGetPathW(key, L"made", L"long", w, 0));
    dup = pSHRegDuplicateHKey(key);
    printf("duplicate: %d %d\n", dup != NULL, dup == key);
    if (dup) RegCloseKey(dup);
    dup = pSHRegDuplicateHKey(HKEY_CURRENT_USER);
    printf("duplicate of a root: %d %d\n", dup != NULL, dup == HKEY_CURRENT_USER);
    if (dup) RegCloseKey(dup);
    printf("duplicate of none: %d\n", pSHRegDuplicateHKey(NULL) != NULL);
    printf("duplicate of a bad one: %d\n", pSHRegDuplicateHKey((HKEY)0x12344) != NULL);
    static const struct {
        const WCHAR *name;
        const WCHAR *text;
    } ints[] = {{L"i1", L"12"}, {L"i2", L"-12x"}, {L"i3", L" 12"}, {L"i4", L"0x1f"}, {L"i5", L"x"}, {L"i6", L""}, {L"i7", L"12                                             "}};
    for (int i = 0; i < 7; i++) {
        RegSetValueExW(key, ints[i].name, 0, REG_SZ, (const BYTE *)ints[i].text, 2 * lstrlenW(ints[i].text) + 2);
        printf("int %d: %d\n", i, pSHRegGetIntW(key, ints[i].name, 55));
    }
    RegSetValueExW(key, L"d", 0, REG_DWORD, (const BYTE *)&seven, 4);
    RegSetValueExW(key, L"b", 0, REG_BINARY, (const BYTE *)&seven, 4);
    printf("int of a DWORD: %d, of bytes: %d, of nothing: %d\n", pSHRegGetIntW(key, L"d", 55), pSHRegGetIntW(key, L"b", 55), pSHRegGetIntW(key, L"none", 55));
    size = 4;
    ASK("both roots", pSHRegGetValueFromHKCUHKLM(KEY, L"d", 0xFFFF, &type, &seven, &size));
    size = 2;
    ASK("both roots, little room", pSHRegGetValueFromHKCUHKLM(KEY, L"d", 0xFFFF, &type, &seven, &size));
    printf("size %lu\n", size);
    size = 2;
    ASK("both roots, nothing", pSHRegGetValueFromHKCUHKLM(KEY, L"none", 0xFFFF, &type, &seven, &size));
    printf("size %lu\n", size);
    ASK("a wrong type", pSHRegGetValueW(key, NULL, L"d", 2, &type, w, &size));
    ASK("no type", pSHRegGetValueW(key, NULL, L"d", 0, &type, w, &size));
    ASK("in safe mode", pSHRegGetValueW(key, NULL, L"d", 0xFFFF | 0x20000, NULL, NULL, NULL));
    size = 2;
    ASK("a key's name with little room", pSHEnumKeyExW(key, 0, w, &size));
    printf("size %lu\n", size);
    ASK("delete no subkey", pSHDeleteKeyW(key, NULL));
    ASK("the key is there", RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &sub));
    RegCloseKey(sub);
    ASK("below it", RegOpenKeyExW(key, L"full", 0, KEY_READ, &sub));
    RegCloseKey(key);
    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    ASK("delete an empty name", pSHDeleteKeyW(key, L""));
    ASK("the key is there", RegOpenKeyExW(HKEY_CURRENT_USER, KEY, 0, KEY_READ, &sub));
    RegCloseKey(sub);
    RegCloseKey(key);
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
}

static DWORD WINAPI run(void *group) {
    ((void (*)(void))group)();
    return 0;
}

int main(void) {
    static void (*const groups[])(void) = {memory, copies, read_bad, read_bad_count, write_bad, copy_bad, clone_bad, files, values,
        texts_in_streams, texts, lines, threads, scaling, registry, unloaded};
    setvbuf(stdout, NULL, _IONBF, 0);
    core = LoadLibraryW(L"shcore.dll");
    GetTempPathW(MAX_PATH, path);
    lstrcatW(path, L"m11-shcore-probe.txt");
    for (int i = 0; i < (int)(sizeof groups / sizeof *groups); i++) {
        HANDLE t = CreateThread(NULL, 0, run, (void *)groups[i], 0, NULL);
        if (WaitForSingleObject(t, 15000) != WAIT_OBJECT_0) printf(" (does not return)\n");
        CloseHandle(t);
    }
    printf("end\n");
    ExitProcess(0);
}
