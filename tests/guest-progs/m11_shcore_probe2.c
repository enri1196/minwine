// level: crt
// link: advapi32 ole32 user32
// cflags: -fms-extensions
//
// What run C37 left open about shcore.dll (D1466): a line per question, to compare a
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

/// The bytes of a stream from its start, leaving it at its end.
static void bytes(const char *label, IStream *s) {
    BYTE b[40];
    ULONG n = 0;
    home(s);
    HRESULT r = s->lpVtbl->Read(s, b, sizeof b, &n);
    printf("%s: %lx, %lu:", label, r, n);
    for (ULONG i = 0; i < n && i < 40; i++) printf(" %02x", b[i]);
    printf("\n");
}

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
    ULONG m = own.mode == 0 ? n : own.mode == 3 ? 3 : own.mode == 4 ? 0 : n / 2;
    if (*what == 'r') m = m < own.left ? m : own.left, own.left -= m;
    if (done) *done = m;
    return own.mode == 2 ? S_FALSE : own.mode == 3 ? STG_E_MEDIUMFULL : S_OK;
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

static WCHAR path[MAX_PATH + 40], dir[MAX_PATH];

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

// ------------------------------------------------------------------------- memory

static void memory(void) {
    F(IStream *, SHCreateMemStream, (const BYTE *, UINT));
    ULONG n;
    BYTE b[128] = {0};
    IStream *s = full(10), *t = NULL, *u = NULL;
    printf("-- memory\n");
    IStream_SetSize(s, size_of(5));
    IStream_SetSize(s, size_of(12));
    bytes("smaller, then larger", s);
    IStream_Seek(s, by(16), STREAM_SEEK_SET, NULL);
    s->lpVtbl->Write(s, "z", 1, NULL);
    bytes("written past the end", s);
    IStream_Seek(s, by(4), STREAM_SEEK_SET, NULL);
    IStream_Clone(s, &t);
    IStream_Seek(s, by(2), STREAM_SEEK_SET, NULL);
    t->lpVtbl->Write(t, "TT", 2, NULL);
    state("the clone", t);
    state("the original", s);
    bytes("the original's", s);
    IStream_SetSize(t, size_of(3));
    bytes("after the clone cut it", s);
    IStream_Clone(t, &u);
    state("a clone's clone", u);
    IStream_Seek(u, by(50), STREAM_SEEK_SET, NULL);
    u->lpVtbl->Write(u, "U", 1, NULL);
    printf("lengths: %lld %lld %lld\n", length(s), length(t), length(u));
    printf("released: %lu\n", IStream_Release(s));
    printf("lengths: %lld %lld\n", length(t), length(u));
    IStream_Release(t);
    bytes("the last one", u);
    printf("counts: %lu", IStream_AddRef(u));
    printf(" %lu\n", IStream_Release(u));
    IStream_Seek(u, by(50), STREAM_SEEK_SET, NULL);
    static const struct {
        LONGLONG by;
        DWORD how;
    } seeks[] = {{5, 0}, {0x7FFFFFFF, 1}, {0x7FFFFFFF, 0}, {1, 1}, {-1, 1}, {0x7FFFFFFF, 2}, {-51, 2}, {-52, 2}, {0x80000000LL, 0}, {0xFFFFFFFFLL, 0}, {0x1FFFFFFFFLL, 0},
        {0x100000001LL, 0}, {0x100000001LL, 1}, {-0x100000000LL, 0}, {-0x100000000LL, 1}, {-0x1FFFFFFFFLL, 0}, {0x7FFFFFFFFFFFFFFFLL, 0}, {0, 3}, {0, 0xFFFFFFFF}};
    for (int i = 0; i < (int)(sizeof seeks / sizeof *seeks); i++) {
        ULARGE_INTEGER at = {.QuadPart = 0x7700000077ULL};
        HRESULT r = IStream_Seek(u, by(seeks[i].by), seeks[i].how, &at);
        printf("seek %llx by %lx: %lx, %llx\n", seeks[i].by, seeks[i].how, r, at.QuadPart);
    }
    ASK("a size over 4 GB", IStream_SetSize(u, size_of(0x100000005ULL)));
    state("then", u);
    home(u);
    ASK("read far too much", u->lpVtbl->Read(u, b, 0xFFFFFFFF, &n));
    printf("count: %lu\n", n);
    ASK("read none to nowhere", u->lpVtbl->Read(u, NULL, 0, NULL));
    ASK("write none from nowhere", u->lpVtbl->Write(u, NULL, 0, NULL));
    ASK("copy with a size over 4 GB", IStream_CopyTo(u, mine(0, 0), size_of(0x100000002ULL), NULL, NULL));
    static const IID ids[] = {{0x00000003, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}}, {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}},
        {0x0000010c, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}}, {0x00000109, 0, 0, {0xC0, 0, 0, 0, 0, 0, 0, 0x46}}, {0x905a0fe1, 0xbc53, 0x11df, {0x8c, 0x49, 0, 0x1e, 0x4f, 0xc6, 0x86, 0xda}}};
    for (int i = 0; i < 5; i++) {
        IUnknown *other = NULL;
        printf("interface %d: %lx\n", i, IStream_QueryInterface(u, &ids[i], (void **)&other));
        if (other) IUnknown_Release(other);
    }
    IStream_Release(u);
    s = pSHCreateMemStream(NULL, 8);
    printf("no bytes, but 8: %d\n", s != NULL);
    if (s) bytes("they", s), IStream_Release(s);
    s = pSHCreateMemStream(BAD, 0);
    printf("0 bytes of a bad address: %d\n", s != NULL);
    if (s) IStream_Release(s);
}

// -------------------------------------------------------------------------- files

static void content(const char *label) {
    char b[40] = {0};
    DWORD n = 0;
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        printf("%s: no file, %lu\n", label, GetLastError());
        return;
    }
    BOOL r = ReadFile(h, b, 39, &n, NULL);
    printf("%s: %d, %lu, %s\n", label, r, GetFileSize(h, NULL), b);
    CloseHandle(h);
}

static void fill(const char *text) {
    DWORD n;
    HANDLE h = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, CREATE_ALWAYS, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        printf("cannot fill: %lu\n", GetLastError());
        return;
    }
    WriteFile(h, text, lstrlenA(text), &n, NULL);
    CloseHandle(h);
}

static void name_of(const char *label, IStream *s) {
    STATSTG t = {0};
    HRESULT r = s->lpVtbl->Stat(s, &t, STATFLAG_DEFAULT);
    WCHAR *last = t.pwcsName ? wcsrchr(t.pwcsName, '\\') : NULL;
    printf("%s: %lx, %s%ls, mode %lx, attributes %lx\n", label, r, last ? "...\\" : "", last ? last + 1 : t.pwcsName ? t.pwcsName : L"(none)", t.grfMode, t.reserved);
    CoTaskMemFree(t.pwcsName);
}

static void files(void) {
    F(HRESULT, SHCreateStreamOnFileEx, (LPCWSTR, DWORD, DWORD, BOOL, IStream *, IStream **));
    F(HRESULT, SHCreateStreamOnFileW, (LPCWSTR, DWORD, IStream **));
    IStream *s;
    char b[16] = {0};
    ULONG n;
    printf("-- files\n");
    fill("0123456789");
    if (!(s = a_file(STGM_READWRITE))) return;
    s->lpVtbl->Read(s, b, 2, &n);
    HANDLE h = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    printf("another handle: %d\n", h != INVALID_HANDLE_VALUE);
    SetFilePointer(h, 2, NULL, FILE_BEGIN);
    WriteFile(h, "xy", 2, &n, NULL);
    s->lpVtbl->Read(s, b, 2, &n);
    printf("read after a change from outside: %.2s\n", b);
    s->lpVtbl->Write(s, "AB", 2, NULL);
    content("after a write");
    ASK("commit", IStream_Commit(s, 0));
    content("after a commit");
    s->lpVtbl->Write(s, "CD", 2, NULL);
    IStream_Seek(s, by(0), STREAM_SEEK_CUR, NULL);
    content("after a write and a seek");
    s->lpVtbl->Write(s, "EF", 2, NULL);
    printf("length by Stat: %lld\n", length(s));
    s->lpVtbl->Read(s, b, 2, &n);
    content("after a write and a read");
    static const DWORD kinds[] = {LOCK_WRITE, LOCK_EXCLUSIVE, LOCK_ONLYONCE, 0, 8};
    for (int i = 0; i < 5; i++) {
        printf("lock of kind %lu: ", kinds[i]);
        ASK("lock", IStream_LockRegion(s, size_of(0), size_of(2), kinds[i]));
        SetFilePointer(h, 0, NULL, FILE_BEGIN);
        printf(" another reads: %d", ReadFile(h, b, 2, &n, NULL));
        SetFilePointer(h, 0, NULL, FILE_BEGIN);
        printf(" and writes: %d\n", WriteFile(h, "01", 2, &n, NULL));
        ASK(" lock again", IStream_LockRegion(s, size_of(0), size_of(2), kinds[i]));
        ASK(" unlock", IStream_UnlockRegion(s, size_of(0), size_of(2), kinds[i]));
        ASK(" unlock again", IStream_UnlockRegion(s, size_of(0), size_of(2), kinds[i]));
        ASK(" once more", IStream_UnlockRegion(s, size_of(0), size_of(2), kinds[i]));
    }
    CloseHandle(h);
    IStream_Release(s);
    content("at last");

    fill("0123456789");
    if (!(s = a_file(STGM_READ))) return;
    s->lpVtbl->Read(s, b, 3, &n);
    ASK("a smaller size for reading", IStream_SetSize(s, size_of(4)));
    state("then", s);
    ASK("a larger size for reading", IStream_SetSize(s, size_of(40)));
    state("then", s);
    n = 99;
    ASK("write for reading", s->lpVtbl->Write(s, "abc", 3, &n));
    printf("count: %lu, ", n);
    state("then", s);
    ASK("commit for reading", IStream_Commit(s, 0));
    IStream_Release(s);
    content("unchanged");
    if (!(s = a_file(STGM_WRITE))) return;
    n = 99;
    ASK("read for writing", s->lpVtbl->Read(s, b, 3, &n));
    printf("count: %lu, ", n);
    state("then", s);
    ULARGE_INTEGER got = {.QuadPart = 77}, put = {.QuadPart = 77};
    ASK("copy for writing", IStream_CopyTo(s, mine(0, 0), size_of(3), &got, &put));
    printf("counts: %lld %lld\n", got.QuadPart, put.QuadPart);
    IStream_Release(s);

    static const struct {
        DWORD mode, attributes;
        BOOL create;
        const char *what;
    } opens[] = {{STGM_READWRITE | STGM_TRANSACTED, 0, FALSE, "transacted"}, {STGM_WRITE | STGM_TRANSACTED, 0, FALSE, "transacted, writing"}, {STGM_READWRITE | STGM_CONVERT, 0, FALSE, "converted"},
        {STGM_READWRITE | 0x50, 0, FALSE, "share 50"}, {STGM_READWRITE | 0x60, 0, FALSE, "share 60"}, {STGM_READWRITE | 0x70, 0, FALSE, "share 70"}, {STGM_READWRITE, 0, FALSE, "share 0"},
        {STGM_READWRITE | 0x10, 0, FALSE, "share 10"}, {STGM_READWRITE | 0x20, 0, FALSE, "share 20"}, {STGM_READWRITE | 0x30, 0, FALSE, "share 30"}, {STGM_READWRITE | 0x40, 0, FALSE, "share 40"},
        {STGM_CREATE | STGM_READWRITE | STGM_TRANSACTED, 0, TRUE, "created, transacted"}, {STGM_CREATE | STGM_READWRITE, FILE_ATTRIBUTE_HIDDEN, TRUE, "created, hidden"},
        {STGM_READWRITE, 0, TRUE, "there, to be created"}, {STGM_READWRITE | STGM_DELETEONRELEASE, 0, FALSE, "deleted on release"}, {STGM_CREATE, 0, FALSE, "created, reading"},
        {STGM_CREATE | STGM_READWRITE, FILE_ATTRIBUTE_NORMAL, FALSE, "created over a hidden one"}};
    for (int i = 0; i < (int)(sizeof opens / sizeof *opens); i++) {
        char label[60];
        s = NULL;
        if (i != 16) SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
        if (i != 16) fill("0123456789");
        else SetFileAttributesW(path, FILE_ATTRIBUTE_HIDDEN);
        ASK(opens[i].what, pSHCreateStreamOnFileEx(path, opens[i].mode, opens[i].attributes, opens[i].create, NULL, &s));
        if (!s) continue;
        name_of(" stat", s);
        printf(" others may:");
        for (int k = 0; k < 3; k++) {
            static const DWORD access[] = {GENERIC_READ, GENERIC_WRITE, DELETE};
            h = CreateFileW(path, access[k], FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
            printf(" %d", h != INVALID_HANDLE_VALUE);
            if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
        }
        printf("\n");
        ASK(" write", s->lpVtbl->Write(s, "abc", 3, &n));
        state(" then", s);
        content(" after a write");
        ASK(" revert", IStream_Revert(s));
        content(" after a revert");
        ASK(" commit", IStream_Commit(s, 0));
        content(" after a commit");
        home(s);
        s->lpVtbl->Write(s, "de", 2, &n);
        IStream_Release(s);
        sprintf(label, " after the release (attributes %lx)", GetFileAttributesW(path));
        content(label);
    }
    SetFileAttributesW(path, FILE_ATTRIBUTE_NORMAL);
    fill("0123456789");
    s = NULL;
    ASK("mode 3 by the old function", pSHCreateStreamOnFileW(path, 3, &s));
    if (s) {
        name_of(" stat", s);
        n = 99;
        ASK(" read", s->lpVtbl->Read(s, b, 1, &n));
        printf(" count %lu\n", n);
        ASK(" write", s->lpVtbl->Write(s, "abc", 3, &n));
        IStream_Release(s);
        content(" then");
    }
    WCHAR loud[MAX_PATH + 40];
    lstrcpyW(loud, path);
    CharUpperW(loud);
    s = NULL;
    pSHCreateStreamOnFileW(loud, STGM_READ, &s);
    if (s) name_of("in capitals", s), IStream_Release(s);
    WCHAR was[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, was);
    SetCurrentDirectoryW(dir);
    s = NULL;
    pSHCreateStreamOnFileW(L".\\m11-shcore-probe2.txt", STGM_READ, &s);
    if (s) name_of("a relative path", s), IStream_Release(s);
    s = NULL;
    pSHCreateStreamOnFileW(L"m11-shcore-probe2.txt", STGM_READ, &s);
    if (s) name_of("a bare name", s), IStream_Release(s);
    SetCurrentDirectoryW(was);
    DeleteFileW(path);
    s = (IStream *)b;
    ASK("a file that is not there", pSHCreateStreamOnFileW(path, STGM_READ, &s));
    ASK("by the new function", pSHCreateStreamOnFileEx(path, STGM_READWRITE, 0, FALSE, NULL, &s));
    printf("out: %d\n", s == NULL ? 0 : s == (IStream *)b ? -1 : 1);
    SetLastError(0);
    ASK("CreateFile of an empty path", CreateFileW(L"", GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL) == INVALID_HANDLE_VALUE);
    printf("error %lu\n", GetLastError());
    ASK("a folder", pSHCreateStreamOnFileW(dir, STGM_READ, &s));
    IStream *t = full(1);
    s = NULL;
    ASK("with a template", pSHCreateStreamOnFileEx(path, STGM_CREATE | STGM_WRITE, 0, TRUE, t, &s));
    if (s) IStream_Release(s);
    IStream_Release(t);
    DeleteFileW(path);
}

// ------------------------------------------------------------------------- values

#define KEY L"Software\\m11-shcore-probe2"

static void value(const char *label, HKEY key, const WCHAR *name) {
    BYTE b[64];
    DWORD size = sizeof b, type = 99;
    LSTATUS r = RegQueryValueExW(key, name, NULL, &type, b, &size);
    printf("%s: %ld type %ld size %ld:", label, r, r ? 0 : type, r ? 0 : size);
    for (DWORD i = 0; !r && i < size && i < 24; i++) printf(" %02x", b[i]);
    printf("\n");
}

static void values(void) {
    F(IStream *, SHOpenRegStream2W, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    F(IStream *, SHOpenRegStreamW, (HKEY, LPCWSTR, LPCWSTR, DWORD));
    HKEY key;
    IStream *s, *t;
    BYTE b[16];
    ULONG n;
    printf("-- values\n");
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    static const DWORD modes[] = {STGM_READWRITE, 3, STGM_READ, STGM_READWRITE | STGM_CREATE};
    for (int i = 0; i < 4; i++) {
        printf("mode %lx\n", modes[i]);
        RegSetValueExW(key, L"v", 0, REG_SZ, (const BYTE *)L"abc", 8);
        if (!(s = pSHOpenRegStream2W(key, NULL, L"v", modes[i]))) continue;
        STATSTG stat = {0};
        s->lpVtbl->Stat(s, &stat, STATFLAG_DEFAULT);
        printf(" mode by Stat %lx, name %d\n", stat.grfMode, stat.pwcsName != NULL);
        bytes(" it", s);
        IStream_Release(s);
        value(" only read", key, L"v");
        RegSetValueExW(key, L"v", 0, REG_SZ, (const BYTE *)L"abc", 8);
        s = pSHOpenRegStream2W(key, NULL, L"v", modes[i]);
        RegSetValueExW(key, L"v", 0, REG_SZ, (const BYTE *)L"other", 12);
        IStream_Release(s);
        value(" changed by another meanwhile", key, L"v");
        s = pSHOpenRegStream2W(key, NULL, L"v", modes[i]);
        IStream_SetSize(s, size_of(4));
        IStream_Release(s);
        value(" cut", key, L"v");
    }
    RegSetValueExW(key, L"v", 0, REG_BINARY, (const BYTE *)"0123", 4);
    s = pSHOpenRegStream2W(key, NULL, L"v", STGM_READWRITE);
    if (s) {
        t = NULL;
        IStream_Clone(s, &t);
        t->lpVtbl->Write(t, "ab", 2, NULL);
        printf("released: %lu\n", IStream_Release(s));
        value("with a clone left", key, L"v");
        t->lpVtbl->Write(t, "c", 1, NULL);
        printf("released: %lu\n", IStream_Release(t));
        value("without", key, L"v");
    }
    s = pSHOpenRegStream2W(key, NULL, L"none", STGM_READWRITE);
    printf("no value: %d\n", s != NULL);
    if (s) IStream_Release(s);
    value("nor afterwards", key, L"none");
    s = pSHOpenRegStream2W(key, NULL, L"none", STGM_READ);
    printf("no value for reading: %d\n", s != NULL);

    printf("-- the stream of nothing\n");
    s = pSHOpenRegStreamW(key, NULL, L"none", STGM_READ);
    t = pSHOpenRegStreamW(key, NULL, L"none", STGM_READ);
    printf("it: %d, the same: %d\n", s != NULL, s == t);
    if (s) {
        STATSTG stat;
        ULARGE_INTEGER at = {.QuadPart = 77}, got = {.QuadPart = 77};
        memset(&stat, 0x55, sizeof stat);
        ASK("stat", s->lpVtbl->Stat(s, &stat, STATFLAG_DEFAULT));
        printf("type %lx size %llx\n", stat.type, stat.cbSize.QuadPart);
        n = 99;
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
        ASK("seek back", IStream_Seek(s, by(-5), STREAM_SEEK_SET, &at));
        printf("at %lld\n", at.QuadPart);
        ASK("set size", IStream_SetSize(s, size_of(5)));
        at.QuadPart = 77;
        ASK("copy", IStream_CopyTo(s, mine(0, 0), size_of(5), &at, &got));
        printf("counts %lld %lld\n", at.QuadPart, got.QuadPart);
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
        printf(" %lu", IStream_Release(s));
        printf(" %lu\n", IStream_Release(s));
    }
    // A key that cannot be a key: what the old function answers.
    printf("a bad key: %d", pSHOpenRegStreamW((HKEY)0x12344, NULL, L"v", STGM_READ) != NULL);
    printf(" %d\n", pSHOpenRegStreamW((HKEY)0x12344, NULL, L"v", STGM_WRITE) != NULL);
    s = pSHOpenRegStream2W(key, L"sub", L"v", STGM_WRITE);
    if (s) {
        s->lpVtbl->Write(s, "x", 1, NULL);
        printf("the key deleted meanwhile: %ld\n", RegDeleteKeyW(key, L"sub"));
        ASK("release", IStream_Release(s));
        HKEY sub = NULL;
        printf("the key: %ld\n", RegOpenKeyExW(key, L"sub", 0, KEY_READ, &sub));
        if (sub) RegCloseKey(sub);
    }
    RegCloseKey(key);
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
}

// ------------------------------------------------------------------------ threads

static LONG count;
static IUnknown *outer;

static DWORD WINAPI inside(void *what) {
    F(HRESULT, SHGetThreadRef, (IUnknown **));
    F(HRESULT, SHReleaseThreadRef, (void));
    F(HRESULT, SHSetThreadRef, (IUnknown *));
    IUnknown *got = NULL;
    APTTYPE type = 77;
    APTTYPEQUALIFIER how = 77;
    HRESULT r = CoGetApartmentType(&type, &how);
    printf(" COM %lx %d %d\n", r, r ? 0 : type, r ? 0 : how);
    ASK(" get", pSHGetThreadRef(&got));
    printf(" out %d, count %ld\n", got == NULL ? 0 : got == outer ? 2 : 1, count);
    if (got) printf(" release what was got: %lu\n", IUnknown_Release(got));
    ASK(" give up", pSHReleaseThreadRef());
    printf(" count %ld\n", count);
    ASK(" give up again", pSHReleaseThreadRef());
    got = NULL;
    ASK(" get", pSHGetThreadRef(&got));
    if (got) IUnknown_Release(got);
    if (what) {
        LONG own = 0;
        IUnknown *ref = NULL;
        F(HRESULT, SHCreateThreadRef, (LONG *, IUnknown **));
        pSHCreateThreadRef(&own, &ref);
        pSHSetThreadRef(ref);
        ASK(" give up one of its own", pSHReleaseThreadRef());
        printf(" count %ld\n", own);
        pSHSetThreadRef(NULL);
    }
    return 3;
}

static DWORD WINAPI late_release(void *ref) {
    Sleep(200);
    printf("released by another: %lu\n", IUnknown_Release((IUnknown *)ref));
    return 0;
}

static void threads(void) {
    F(HRESULT, SHCreateThreadRef, (LONG *, IUnknown **));
    F(HRESULT, SHSetThreadRef, (IUnknown *));
    F(BOOL, SHCreateThreadWithHandle, (LPTHREAD_START_ROUTINE, void *, DWORD, LPTHREAD_START_ROUTINE, HANDLE *));
    static const DWORD flags[] = {0, 2, 0x20, 0x22, 8, 0x1000, 0x800, 0x808, 0x1008, 0x10, 4, 0x2000};
    printf("-- threads\n");
    pSHCreateThreadRef(&count, &outer);
    pSHSetThreadRef(outer);
    for (int i = 0; i < 12; i++) {
        HANDLE t = NULL;
        DWORD exit = 0;
        printf("flags %lx\n", flags[i]);
        ASK("made", pSHCreateThreadWithHandle(inside, i < 4 ? (void *)1 : NULL, flags[i], NULL, &t));
        printf("ended: %lu", WaitForSingleObject(t, 10000));
        GetExitCodeThread(t, &exit);
        printf(", code %lu, count %ld\n", exit, count);
        CloseHandle(t);
    }
    IUnknown *other = NULL;
    printf("kinds: %lx", IUnknown_QueryInterface(outer, &IID_IUnknown, (void **)&other));
    printf(" %d, count %ld\n", other == outer, count);
    if (other) IUnknown_Release(other);
    // The last reference goes while this thread waits for messages.
    MSG m;
    PeekMessageW(&m, NULL, 0, 0, PM_NOREMOVE);
    HANDLE t = CreateThread(NULL, 0, late_release, outer, 0, NULL);
    DWORD r = MsgWaitForMultipleObjects(0, NULL, FALSE, 2000, QS_ALLINPUT);
    printf("woken: %lu", r);
    while (PeekMessageW(&m, NULL, 0, 0, PM_REMOVE)) printf(", message %x to %d", m.message, m.hwnd != NULL);
    printf(", count %ld\n", count);
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    pSHSetThreadRef(NULL);
}

// --------------------------------------------------------------- registry and texts

static void registry(void) {
    F(int, SHRegGetIntW, (HKEY, LPCWSTR, int));
    F(LSTATUS, SHRegGetPathW, (HKEY, LPCWSTR, LPCWSTR, LPWSTR, DWORD));
    F(LSTATUS, SHRegGetPathA, (HKEY, LPCSTR, LPCSTR, LPSTR, DWORD));
    F(LSTATUS, SHQueryValueExW, (HKEY, LPCWSTR, DWORD *, DWORD *, void *, DWORD *));
    F(LSTATUS, SHDeleteEmptyKeyW, (HKEY, LPCWSTR));
    HKEY key;
    printf("-- registry\n");
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    static const WCHAR *const ints[] = {L"-12", L"+12", L"12x", L"1 2", L"0", L"007", L"0x1F", L"9x", L"99999999999", L"4294967297", L"2147483648", L"\t12", L"%M11N%", L"\xFF11\xFF12", L"\x0661",
        L"1234567890123456789012345678", L"0000000000000000000000000000001", L"00000000000000000000000000000001", L"000000000000000000000000000000001", L"0000000000000000000000000000000000000001", L"/", L":", L"5"};
    for (int i = 0; i < (int)(sizeof ints / sizeof *ints); i++) {
        RegSetValueExW(key, L"i", 0, REG_SZ, (const BYTE *)ints[i], 2 * lstrlenW(ints[i]) + 2);
        printf("int %d (%d characters): %d\n", i, lstrlenW(ints[i]), pSHRegGetIntW(key, L"i", 55));
    }
    SetEnvironmentVariableW(L"M11N", L"34");
    RegSetValueExW(key, L"i", 0, REG_EXPAND_SZ, (const BYTE *)L"%M11N%", 14);
    printf("int of a variable: %d\n", pSHRegGetIntW(key, L"i", 55));
    RegSetValueExW(key, L"i", 0, REG_MULTI_SZ, (const BYTE *)L"7\0", 6);
    printf("int of many texts: %d\n", pSHRegGetIntW(key, L"i", 55));
    RegSetValueExW(key, L"i", 0, REG_SZ, (const BYTE *)L"78", 4);
    printf("int without a NUL: %d\n", pSHRegGetIntW(key, L"i", 55));

    static const struct {
        DWORD type;
        const void *data;
        DWORD size;
    } paths[] = {{REG_DWORD, "\x41\x00\x42\x00", 4}, {REG_BINARY, "a\0b\0c\0\0", 8}, {REG_BINARY, "a\0b\0c\0", 6}, {REG_MULTI_SZ, L"x\0y\0", 10}, {REG_EXPAND_SZ, L"%M11N%\\x", 18}, {REG_SZ, L"%M11N%\\x", 18}, {REG_SZ, L"", 2}, {REG_SZ, NULL, 0}};
    for (int i = 0; i < 8; i++) {
        WCHAR w[MAX_PATH];
        char a[MAX_PATH];
        memset(w, 0x55, sizeof w), memset(a, 0x55, sizeof a);
        RegSetValueExW(key, L"p", 0, paths[i].type, paths[i].data, paths[i].size);
        printf("path %d: %lx", i, pSHRegGetPathW(key, NULL, L"p", w, 0));
        for (int k = 0; k < 10; k++) printf(" %x", w[k]);
        printf(", ANSI: %lx", pSHRegGetPathA(key, NULL, "p", a, 0));
        for (int k = 0; k < 10; k++) printf(" %x", (BYTE)a[k]);
        printf("\n");
    }
    WCHAR w[MAX_PATH] = L"zz";
    printf("path of nothing: %lx, %x\n", pSHRegGetPathW(key, NULL, L"none", w, 0), w[0]);
    DWORD seven = 7, size = 4, type;
    RegSetValueExW(key, L"d", 0, REG_DWORD, (const BYTE *)&size, 4);
    printf("something reserved: %lx", pSHQueryValueExW(key, L"d", &seven, &type, w, &size));
    printf(", type %lu, size %lu, reserved %lu\n", type, size, seven);
    printf("a bad reserved: ");
    ASK("query", pSHQueryValueExW(key, L"d", BAD, &type, w, &size));
    HKEY sub;
    RegCreateKeyExW(key, L"empty", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &sub, NULL);
    printf("an empty key without a name: %lx", pSHDeleteEmptyKeyW(sub, NULL));
    printf(", then with an empty one: %lx\n", pSHDeleteEmptyKeyW(sub, L""));
    RegCloseKey(sub);
    RegCloseKey(key);
    RegDeleteTreeW(HKEY_CURRENT_USER, KEY);
}

static void texts(void) {
    F(int, SHAnsiToAnsi, (LPCSTR, LPSTR, int));
    F(int, SHUnicodeToUnicode, (LPCWSTR, LPWSTR, int));
    F(int, SHAnsiToUnicode, (LPCSTR, LPWSTR, int));
    F(int, SHUnicodeToAnsi, (LPCWSTR, LPSTR, int));
    F(int, SHUnicodeToAnsiCP, (UINT, LPCWSTR, LPSTR, int));
    F(int, SHAnsiToUnicodeCP, (UINT, LPCSTR, LPWSTR, int));
    F(HRESULT, SHStrDupA, (LPCSTR, WCHAR **));
    printf("-- texts, exports %d %d\n", pSHUnicodeToAnsiCP != NULL, pSHAnsiToUnicodeCP != NULL);
    for (int room = 0; room < 5; room++) {
        char a[8] = "ppppppp";
        WCHAR w[8] = L"ppppppp";
        printf("room %d: %d %s", room, pSHAnsiToAnsi("xyz", a, room), a);
        printf(", %d %ls", pSHUnicodeToUnicode(L"xyz", w, room), w);
        lstrcpyW(w, L"ppppppp"), lstrcpyA(a, "ppppppp");
        printf(", %d %ls", pSHAnsiToUnicode("xyz", w, room), w);
        printf(", %d %s\n", pSHUnicodeToAnsi(L"xyz", a, room), a);
    }
    char a[8] = "ppppppp";
    WCHAR w[8] = L"ppppppp";
    printf("no text: %d", pSHAnsiToUnicode(NULL, w, 1));
    printf(" %x, %d", w[0], pSHUnicodeToAnsi(NULL, a, 1));
    printf(" %x\n", a[0]);
    printf("no text, no room: %d", pSHAnsiToUnicode(NULL, w, 0));
    printf(" %d\n", pSHUnicodeToAnsi(NULL, a, 0));
    ASK("A to W to NULL", pSHAnsiToUnicode("xy", NULL, 5));
    ASK("A to W to NULL, no room", pSHAnsiToUnicode("xy", NULL, 0));
    ASK("W to W to NULL", pSHUnicodeToUnicode(L"xy", NULL, 5));
    ASK("A to A to NULL, no room", pSHAnsiToAnsi("xy", NULL, 0));
    ASK("A to A of nothing, no room", pSHAnsiToAnsi(NULL, a, 0));
    memset(a, 0x55, sizeof a);
    printf("cut before one that ANSI lacks: %d", pSHUnicodeToAnsi(L"a\x4E00" L"b", a, 3));
    printf(" %x %x %x %x\n", (BYTE)a[0], (BYTE)a[1], (BYTE)a[2], (BYTE)a[3]);
    WCHAR *out = NULL;
    ASK("duplicate high ANSI", pSHStrDupA("a\x80\xE9", &out));
    if (out) printf("%x %x %x %x\n", out[0], out[1], out[2], out[3]), CoTaskMemFree(out);
}

static void scaling(void) {
    F(HRESULT, GetProcessDpiAwareness, (HANDLE, int *));
    F(HRESULT, SetProcessDpiAwareness, (int));
    F(HRESULT, GetDpiForMonitor, (HMONITOR, int, UINT *, UINT *));
    F(HRESULT, GetScaleFactorForMonitor, (HMONITOR, int *));
    F(int, GetScaleFactorForDevice, (int));
    HMONITOR m = MonitorFromPoint((POINT){0, 0}, MONITOR_DEFAULTTOPRIMARY);
    UINT x = 77, y = 77;
    int v = 77;
    printf("-- scaling\n");
    for (int kind = 0; kind < 4; kind++) {
        printf("kind %d: ", kind);
        x = y = 77;
        ASK("no y", pGetDpiForMonitor(m, kind, &x, NULL));
        printf(" x changed: %d, ", x != 77);
        ASK("no x", pGetDpiForMonitor(m, kind, NULL, &y));
        printf(" y changed: %d, ", y != 77);
        ASK("neither", pGetDpiForMonitor(m, kind, NULL, NULL));
        ASK(" a bad y", pGetDpiForMonitor(m, kind, &x, BAD));
        x = y = 77;
        ASK(" no monitor", pGetDpiForMonitor(NULL, kind, &x, &y));
        printf(" changed: %d %d\n", x != 77, y != 77);
    }
    ASK("scale to a bad address", pGetScaleFactorForMonitor(m, BAD));
    ASK("scale of a device 1", pGetScaleFactorForDevice(1));
    WCHAR self[MAX_PATH + 10];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    lstrcatW(self, L" child");
    static const DWORD rights[] = {PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ, SYNCHRONIZE};
    for (int kind = 0; kind < 2; kind++) {
        STARTUPINFOW start = {.cb = sizeof start};
        PROCESS_INFORMATION info;
        if (!CreateProcessW(NULL, self, NULL, NULL, FALSE, kind ? 0 : CREATE_SUSPENDED, NULL, NULL, &start, &info)) {
            printf("no child: %lu\n", GetLastError());
            break;
        }
        if (kind) Sleep(1500);
        v = 77;
        ASK(kind ? "awareness of a child that runs" : "awareness of a child that has not begun", pGetProcessDpiAwareness(info.hProcess, &v));
        printf(" value %d\n", v);
        for (int i = 0; kind && i < 4; i++) {
            HANDLE h = OpenProcess(rights[i], FALSE, info.dwProcessId);
            v = 77;
            printf(" by right %d: ", i);
            ASK("answer", pGetProcessDpiAwareness(h, &v));
            printf("  value %d\n", v);
            CloseHandle(h);
        }
        TerminateProcess(info.hProcess, 0);
        WaitForSingleObject(info.hProcess, 5000);
        v = 77;
        ASK(" when it has ended", pGetProcessDpiAwareness(info.hProcess, &v));
        printf(" value %d\n", v);
        CloseHandle(info.hProcess);
        CloseHandle(info.hThread);
    }
    HANDLE own = OpenProcess(SYNCHRONIZE, FALSE, GetCurrentProcessId());
    v = 77;
    ASK("its own by a handle that may only wait", pGetProcessDpiAwareness(own, &v));
    printf(" value %d\n", v);
    ASK("set an unknown awareness", pSetProcessDpiAwareness(3));
    ASK("set an awareness below 0", pSetProcessDpiAwareness(-1));
}

static DWORD WINAPI run(void *group) {
    ((void (*)(void))group)();
    return 0;
}

int main(int argc, char **argv) {
    static void (*const groups[])(void) = {memory, copies, files, values, threads, registry, texts, scaling};
    (void)argv;
    setvbuf(stdout, NULL, _IONBF, 0);
    core = LoadLibraryW(L"shcore.dll");
    if (argc > 1) {
        // The child: aware of each monitor, if it can be.
        F(HRESULT, SetProcessDpiAwareness, (int));
        pSetProcessDpiAwareness(2);
        Sleep(20000);
        return 0;
    }
    GetTempPathW(MAX_PATH, dir);
    lstrcpyW(path, dir);
    lstrcatW(path, L"m11-shcore-probe2.txt");
    for (int i = 0; i < (int)(sizeof groups / sizeof *groups); i++) {
        HANDLE t = CreateThread(NULL, 0, run, (void *)groups[i], 0, NULL);
        if (WaitForSingleObject(t, 25000) != WAIT_OBJECT_0) printf(" (does not return)\n");
        CloseHandle(t);
    }
    printf("end\n");
    ExitProcess(0);
}
