// level: crt
// link: shlwapi advapi32 ole32
//
// M11, D1324: shlwapi's streams over memory, a file and a registry value, its
// IStream helpers, thread references, string conversions and shared memory, by
// Learn's page of each. What Wine answers differently or lacks, and what
// minwine infers, is in m11_b_p17_streams_learn.c.
#define COBJMACROS
#define _WIN32_IE 0x0700
#include <initguid.h>
#include <objbase.h>
#include "m11_b_p17.h"
// The macros of the same names call the methods, and hide the functions.
#undef IStream_Read
#undef IStream_Write
WINBASEAPI HRESULT WINAPI IStream_Read(IStream *, void *, ULONG);
WINBASEAPI HRESULT WINAPI IStream_Write(IStream *, const void *, ULONG);

#define KEY L"Software\\p17-streams"
#define KEY_A "Software\\p17-streams"

static char a[64];
static WCHAR w[64], file[MAX_PATH];
static ULONG n;
static ULARGE_INTEGER at;

static LARGE_INTEGER by(LONGLONG v) {
    LARGE_INTEGER l;
    l.QuadPart = v;
    return l;
}

static void memory(void) {
    IStream *s = SHCreateMemStream((const BYTE *)"orchard", 7), *again = NULL, *empty = SHCreateMemStream(NULL, 0);
    check("mem", s && empty);
    memset(a, 0, sizeof a);
    check("mem-read", IStream_Read(s, a, 3) == S_OK && same_a(a, "orc"));
    check("mem-seek", IStream_Seek(s, by(2), STREAM_SEEK_CUR, &at) == S_OK && at.QuadPart == 5);
    memset(a, 0, sizeof a);
    s->lpVtbl->Read(s, a, 10, &n);
    check("mem-end", n == 2 && same_a(a, "rd"));
    check("mem-write", IStream_Write(s, "s and lanes", 11) == S_OK);
    check("mem-size", IStream_Size(s, &at) == S_OK && at.QuadPart == 18);
    check("mem-reset", IStream_Reset(s) == S_OK && IStream_Read(s, a, 18) == S_OK && !memcmp(a, "orchards and lanes", 18));
    IStream_Write(empty, "orchards", 8);
    check("read-short", IStream_Read(empty, a, 1) == E_FAIL);
    check("set-size", IStream_SetSize(empty, (ULARGE_INTEGER){.QuadPart = 3}) == S_OK && IStream_Size(empty, &at) == S_OK
        && at.QuadPart == 3);
    check("query", IStream_QueryInterface(s, &IID_IStream, (void **)&again) == S_OK && again == s && IStream_Release(again) == 1);
    check("query-none", IStream_QueryInterface(s, &IID_IStorage, (void **)&again) == E_NOINTERFACE && !again);
    check("release", IStream_Release(s) == 0 && IStream_Release(empty) == 0);
}

static void files(void) {
    IStream *s = NULL;
    HRESULT none = HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND);
    GetTempPathW(MAX_PATH, file);
    lstrcatW(file, L"p17-streams.txt");
    DeleteFileW(file);
    check("file-none", SHCreateStreamOnFileW(file, STGM_READ, &s) == none && !s);
    check("file-ex-none", SHCreateStreamOnFileEx(file, STGM_READWRITE, 0, FALSE, NULL, &s) == none && !s);
    check("file-new", SHCreateStreamOnFileEx(file, STGM_WRITE, FILE_ATTRIBUTE_NORMAL, TRUE, NULL, &s) == S_OK && s);
    check("file-write", IStream_Write(s, "copper", 6) == S_OK);
    IStream_Release(s);
    s = NULL;
    check("file-there", SHCreateStreamOnFileEx(file, STGM_WRITE, 0, TRUE, NULL, &s) == HRESULT_FROM_WIN32(ERROR_FILE_EXISTS) && !s);
    check("file-open", SHCreateStreamOnFileW(file, STGM_READWRITE | STGM_SHARE_DENY_NONE, &s) == S_OK);
    memset(a, 0, sizeof a);
    check("file-read", IStream_Read(s, a, 6) == S_OK && same_a(a, "copper") && IStream_Size(s, &at) == S_OK && at.QuadPart == 6);
    check("file-seek", IStream_Seek(s, by(-3), STREAM_SEEK_END, &at) == S_OK && at.QuadPart == 3);
    check("file-over", IStream_Write(s, "s", 1) == S_OK && IStream_Reset(s) == S_OK && IStream_Read(s, a, 6) == S_OK
        && same_a(a, "copser"));
    check("file-cut", IStream_SetSize(s, (ULARGE_INTEGER){.QuadPart = 4}) == S_OK && IStream_Size(s, &at) == S_OK && at.QuadPart == 4);
    IStream_Release(s);
    char narrow[MAX_PATH];
    WideCharToMultiByte(CP_ACP, 0, file, -1, narrow, MAX_PATH, NULL, NULL);
    check("file-again", SHCreateStreamOnFileA(narrow, STGM_CREATE | STGM_WRITE, &s) == S_OK && IStream_Size(s, &at) == S_OK
        && at.QuadPart == 0);
    IStream_Release(s);
    DeleteFileW(file);
}

static void values(void) {
    HKEY key;
    RegCreateKeyExW(HKEY_CURRENT_USER, KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL);
    RegSetValueExW(key, L"blob", 0, REG_BINARY, (const BYTE *)"\1\2\3\4\5", 5);
    IStream *s = SHOpenRegStream2W(HKEY_CURRENT_USER, KEY, L"blob", STGM_READ);
    check("reg-read", s && IStream_Read(s, a, 5) == S_OK && !memcmp(a, "\1\2\3\4\5", 5));
    if (s) IStream_Release(s);
    s = SHOpenRegStream2A(HKEY_CURRENT_USER, KEY_A, "made", STGM_WRITE);
    check("reg-write", s && IStream_Write(s, "\7\7\7", 3) == S_OK);
    if (s) IStream_Release(s);
    DWORD size = sizeof a, type = 0;
    check("reg-written", RegQueryValueExW(key, L"made", NULL, &type, (BYTE *)a, &size) == 0 && type == REG_BINARY && size == 3
        && !memcmp(a, "\7\7\7", 3));
    s = SHOpenRegStreamA(key, NULL, "made", STGM_READ);
    check("reg-old", s && IStream_Size(s, &at) == S_OK && at.QuadPart == 3);
    if (s) IStream_Release(s);
    s = SHOpenRegStreamW(HKEY_CURRENT_USER, KEY L"\\none", L"blob", STGM_READ);
    // Not an empty stream with a size on Windows (run 52106714478), which does
    // not show what else.
    observe("reg-old-none", s && IStream_Size(s, &at) == S_OK && at.QuadPart == 0);
    if (s) IStream_Release(s);
    check("reg-none", !SHOpenRegStream2W(HKEY_CURRENT_USER, KEY L"\\none", L"blob", STGM_READ));
    RegCloseKey(key);
    check("reg-cleanup", SHDeleteKeyW(HKEY_CURRENT_USER, KEY) == 0);
}

static LONG calls, order[2];
static DWORD callback_thread;
static HRESULT com = E_FAIL;

static DWORD WINAPI started(void *data) {
    order[0] = InterlockedIncrement((LONG *)data);
    callback_thread = GetCurrentThreadId();
    return 9;
}

static DWORD WINAPI body(void *data) {
    APTTYPE type;
    APTTYPEQUALIFIER qualifier;
    com = CoGetApartmentType(&type, &qualifier);
    order[1] = InterlockedIncrement((LONG *)data);
    return 21;
}

static void threads(void) {
    check("thread", SHCreateThread(body, &calls, 0, started));
    check("callback-first", order[0] == 1 && callback_thread && callback_thread != GetCurrentThreadId());
    while (InterlockedCompareExchange(&calls, 0, 0) != 2) Sleep(1);
    check("thread-no-com", com == CO_E_NOTINITIALIZED);
    calls = 0;
    check("thread-com", SHCreateThread(body, &calls, CTF_COINIT | CTF_INSIST, NULL));
    while (InterlockedCompareExchange(&calls, 0, 0) != 1) Sleep(1);
    check("com", com == S_OK);

    LONG count = 0;
    IUnknown *ref = NULL, *got = (IUnknown *)&count;
    check("ref-none", SHGetThreadRef(&got) == E_NOINTERFACE);
    check("ref", SHCreateThreadRef(&count, &ref) == S_OK && ref && count == 1);
    check("ref-set", SHSetThreadRef(ref) == S_OK && count == 1);
    check("ref-get", SHGetThreadRef(&got) == S_OK && got == ref && count == 2);
    check("ref-release", IUnknown_Release(got) == 1 && count == 1);
    check("ref-unset", SHSetThreadRef(NULL) == S_OK && SHGetThreadRef(&got) == E_NOINTERFACE);
    check("ref-last", IUnknown_Release(ref) == 0 && count == 0);
}

static void texts(void) {
    check("a-to-w", SHAnsiToUnicode("willow", w, 64) == 7 && same_w(w, L"willow"));
    check("w-to-a", SHUnicodeToAnsi(L"willow", a, 64) == 7 && same_a(a, "willow"));
    check("w-to-a-cut", SHUnicodeToAnsi(L"willow", a, 3) == 3 && same_a(a, "wi"));
    check("a-to-a", SHAnsiToAnsi("birch", a, 64) == 6 && same_a(a, "birch"));
    check("w-to-w", SHUnicodeToUnicode(L"birch", w, 64) == 6 && same_w(w, L"birch"));
    WCHAR *copy = NULL;
    check("dup-w", SHStrDupW(L"larch", &copy) == S_OK && same_w(copy, L"larch"));
    CoTaskMemFree(copy);
    check("dup-a", SHStrDupA("larch", &copy) == S_OK && same_w(copy, L"larch"));
    CoTaskMemFree(copy);
}

static void shared(void) {
    DWORD pid = GetCurrentProcessId();
    HANDLE h = SHAllocShared("moss", 5, pid);
    char *p = SHLockShared(h, pid);
    check("shared", h && same_a(p, "moss"));
    if (p) p[0] = 'b';
    check("shared-unlock", SHUnlockShared(p));
    p = SHLockShared(h, pid);
    check("shared-again", same_a(p, "boss") && SHUnlockShared(p));
    check("shared-free", SHFreeShared(h, pid));
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    memory();
    files();
    values();
    threads();
    texts();
    shared();
    printf("failures: %d\n", fails);
    return fails != 0;
}
