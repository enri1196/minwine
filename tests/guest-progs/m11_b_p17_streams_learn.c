// level: crt
// link: shlwapi advapi32 ole32 shell32
//
// M11, D1324: shlwapi's streams, threads and shared memory where Learn and Wine
// differ or Wine has nothing, and what minwine infers where Learn is silent.
// The "observe" lines, and every check whose name begins "inferred", are for a
// native run to confirm.
// The checks of bad addresses are the last, since a stream stays locked after
// them on Windows and the program hangs there (run 52106714478, D1418). Those
// before them were corrected by runs 52335025985 and 52336642996 (D1466).
#define COBJMACROS
#define _WIN32_IE 0x0700
#include <initguid.h>
#include <objbase.h>
#include <shlobj.h>
#include "m11_b_p17.h"
// The macros of the same names call the methods, and hide the functions.
#undef IStream_Read
#undef IStream_Write
WINBASEAPI HRESULT WINAPI IStream_Read(IStream *, void *, ULONG);
WINBASEAPI HRESULT WINAPI IStream_Write(IStream *, const void *, ULONG);

static char a[64];
static WCHAR file[MAX_PATH];
static ULONG n;
static ULARGE_INTEGER at;

static LARGE_INTEGER by(LONGLONG v) {
    LARGE_INTEGER l;
    l.QuadPart = v;
    return l;
}

static void memory(void) {
    IStream *s = SHCreateMemStream((const BYTE *)"abcdef", 6), *twin = NULL;
    // One of the two S_FALSE of Learn's remarks is another answer on Windows
    // (run 52106714478).
    HRESULT some = (IStream_Seek(s, by(4), STREAM_SEEK_SET, NULL), s->lpVtbl->Read(s, a, 10, &n));
    check("mem-end-count", n == 2);
    HRESULT end = s->lpVtbl->Read(s, a, 1, &n);
    check("mem-end", n == 0 && IStream_Reset(s) == S_OK);
    observe("mem-end some", some);
    observe("mem-end none", end);
    // A clone has its own position in the same bytes, which starts where the
    // stream's is (runs 52106714478 and 52335025985).
    IStream_Read(s, a, 2);
    check("clone", IStream_Clone(s, &twin) == S_OK && twin);
    memset(a, 0, sizeof a);
    check("clone-place", IStream_Read(twin, a, 2) == S_OK && same_a(a, "cd"));
    check("clone-write", IStream_Write(twin, "XY", 2) == S_OK && IStream_Seek(s, by(4), STREAM_SEEK_SET, NULL) == S_OK
        && IStream_Read(s, a, 2) == S_OK && same_a(a, "XY"));
    // Copying into a clone: neither may wait for the other.
    IStream_Seek(s, by(0), STREAM_SEEK_SET, NULL);
    ULARGE_INTEGER got, put;
    check("copy-to-clone", IStream_CopyTo(s, twin, (ULARGE_INTEGER){.QuadPart = 3}, &got, &put) == S_OK && got.QuadPart == 3
        && put.QuadPart == 3 && IStream_Size(s, &at) == S_OK && at.QuadPart == 9);
    check("seek-before", IStream_Seek(s, by(-20), STREAM_SEEK_CUR, &at) == STG_E_INVALIDFUNCTION);
    IStream_Seek(s, by(3), STREAM_SEEK_SET, NULL);
    check("seek-after", IStream_Seek(s, by(12), STREAM_SEEK_SET, &at) == S_OK && IStream_Write(s, "!", 1) == S_OK
        && IStream_Size(s, &at) == S_OK && at.QuadPart == 13);
    memset(a, 7, sizeof a);
    check("gap", IStream_Seek(s, by(9), STREAM_SEEK_SET, NULL) == S_OK && IStream_Read(s, a, 4) == S_OK
        && !memcmp(a, "\0\0\0!", 4));
    check("locks", IStream_LockRegion(s, at, at, LOCK_WRITE) == E_NOTIMPL);
    HGLOBAL global;
    check("no-hglobal", GetHGlobalFromStream(s, &global) != S_OK);
    check("released", IStream_Release(s) == 0);
    memset(a, 0, sizeof a);
    check("clone-lives", IStream_Reset(twin) == S_OK && IStream_Read(twin, a, 3) == S_OK && same_a(a, "abc"));
    IStream_Release(twin);

    s = SHCreateMemStream(NULL, 0);
    IStream_Write(s, "xyz", 3);
    IStream_Reset(s);
    twin = SHCreateMemStream(NULL, 0);
    memset(a, 0, sizeof a);
    check("copy", IStream_Copy(s, twin, 2) == S_OK && IStream_Size(twin, &at) == S_OK && at.QuadPart == 2 && IStream_Reset(twin) == S_OK
        && IStream_Read(twin, a, 2) == S_OK && same_a(a, "xy"));
    check("inferred copy-short", IStream_Copy(s, twin, 5) == E_FAIL);
    IStream_Release(twin);
    IStream_Release(s);
    s = SHCreateMemStream(NULL, 8);
    observe("NULL with a count", s ? (IStream_Size(s, &at), (long long)at.QuadPart) : -1);
    if (s) IStream_Release(s);

    IStream *(WINAPI * number)(const BYTE *, UINT) = (void *)GetProcAddress(GetModuleHandleW(L"shlwapi.dll"), MAKEINTRESOURCEA(12));
    s = number ? number((const BYTE *)"q", 1) : NULL;
    check("ordinal 12", s && IStream_Size(s, &at) == S_OK && at.QuadPart == 1);
    if (s) IStream_Release(s);
}

static IStream *shared;
static char *nowhere;

/// A call with a bad address ends its thread, as a crash handler that drops a
/// failed job does.
static LONG CALLBACK drop(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode == EXCEPTION_ACCESS_VIOLATION) ExitThread(3);
    return EXCEPTION_CONTINUE_SEARCH;
}

static DWORD WINAPI misuse(void *how) {
    void *handler = AddVectoredExceptionHandler(1, drop);
    (void)handler;
    switch ((INT_PTR)how) {
    case 0: shared->lpVtbl->Read(shared, nowhere, 2, NULL); break;
    case 1: shared->lpVtbl->Write(shared, nowhere, 2, NULL); break;
    case 2: shared->lpVtbl->Seek(shared, by(0), STREAM_SEEK_SET, (ULARGE_INTEGER *)nowhere); break;
    case 3: shared->lpVtbl->Stat(shared, (STATSTG *)nowhere, STATFLAG_NONAME); break;
    default: shared->lpVtbl->Read(shared, a, 1, (ULONG *)nowhere);
    }
    return 0;
}

static DWORD WINAPI use(void *data) {
    (void)data;
    return shared->lpVtbl->Seek(shared, by(0), STREAM_SEEK_SET, NULL) == S_OK && shared->lpVtbl->Read(shared, a, 1, &n) == S_OK ? 7 : 1;
}

static DWORD ends(LPTHREAD_START_ROUTINE f, void *data) {
    DWORD code = 0;
    HANDLE t = CreateThread(NULL, 0, f, data, 0, NULL);
    if (WaitForSingleObject(t, 10000) != WAIT_OBJECT_0) return 0xDEAD;
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    return code;
}

/// A bad address of one thread does not lock the stream for the others: on
/// Windows it does (run 52106714478), and each "after" fails there and takes ten
/// seconds; minwine does better.
static void faults(void) {
    char what[32];
    nowhere = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    shared = SHCreateMemStream((const BYTE *)"abcdef", 6);
    for (INT_PTR i = 0; i < 5; i++) {
        DWORD code = ends(misuse, (void *)i);
        sprintf(what, "fault-%d", (int)i);
        // Whether it is an exception or an error is not documented.
        check(what, code == 3 || code == 0);
        sprintf(what, "fault-%d-after", (int)i);
        check(what, ends(use, NULL) == 7);
    }
    IStream_Release(shared);
}

/// More than fits where small reads and writes go.
static void large(void) {
    static BYTE big[3000], back[3000];
    for (int i = 0; i < 3000; i++) big[i] = (BYTE)(i * 7);
    IStream *s = SHCreateMemStream(NULL, 0);
    check("large", s->lpVtbl->Write(s, big, 3000, &n) == S_OK && n == 3000 && IStream_Reset(s) == S_OK
        && s->lpVtbl->Read(s, back, 3000, &n) == S_OK && n == 3000 && !memcmp(big, back, 3000));
    IStream_Release(s);
}

static void strings(void) {
    IStream *s = SHCreateMemStream(NULL, 0);
    WCHAR *text = NULL;
    check("write-str", IStream_WriteStr(s, L"heather") == S_OK && IStream_WriteStr(s, L"") == S_OK && IStream_Reset(s) == S_OK);
    check("read-str", IStream_ReadStr(s, &text) == S_OK && same_w(text, L"heather"));
    CoTaskMemFree(text);
    check("read-str-empty", IStream_ReadStr(s, &text) == S_OK && same_w(text, L""));
    CoTaskMemFree(text);
    check("read-str-end", IStream_ReadStr(s, &text) != S_OK && !text);
    IStream_Size(s, &at);
    observe("bytes of heather and an empty string", at.QuadPart);
    IStream_Release(s);

    s = SHCreateMemStream(NULL, 0);
    ITEMIDLIST *list = ILCreateFromPathW(L"C:\\"), *back = NULL;
    check("write-pidl", list && IStream_WritePidl(s, list) == S_OK && IStream_Reset(s) == S_OK);
    check("read-pidl", IStream_ReadPidl(s, &back) == S_OK && back && ILGetSize(back) == ILGetSize(list)
        && !memcmp(back, list, ILGetSize(list)));
    CoTaskMemFree(back);
    check("read-pidl-end", IStream_ReadPidl(s, &back) != S_OK && !back);
    IStream_Size(s, &at);
    observe("bytes before a list", (long long)at.QuadPart - ILGetSize(list));
    // A list that runs past its size.
    IStream_Reset(s);
    IStream_Write(s, "\4\0\0\0\x20\0\0\0", 8);
    IStream_Reset(s);
    check("read-pidl-bad", IStream_ReadPidl(s, &back) != S_OK && !back);
    CoTaskMemFree(list);
    IStream_Release(s);
}

static void files(void) {
    IStream *s = NULL, *twin = NULL;
    GetTempPathW(MAX_PATH, file);
    lstrcatW(file, L"p17-streams-learn.txt");
    DeleteFileW(file);
    check("new", SHCreateStreamOnFileEx(file, STGM_CREATE | STGM_WRITE | STGM_SHARE_EXCLUSIVE, 0, FALSE, NULL, &s) == S_OK);
    IStream_Write(s, "granite", 7);
    // Windows answers that there is nothing to read (run 52343760193).
    check("write-only", s->lpVtbl->Read(s, a, 1, &n) == STG_E_ACCESSDENIED && n == 0);
    HANDLE other = CreateFileW(file, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);
    check("exclusive", other == INVALID_HANDLE_VALUE && GetLastError() == ERROR_SHARING_VIOLATION);
    IStream_Release(s);
    check("read-only", SHCreateStreamOnFileEx(file, STGM_READ, 0, FALSE, NULL, &s) == S_OK
        && s->lpVtbl->Write(s, "x", 1, &n) == STG_E_ACCESSDENIED);
    STATSTG stat;
    check("stat-name", IStream_Stat(s, &stat, STATFLAG_DEFAULT) == S_OK && stat.pwcsName && stat.cbSize.QuadPart == 7
        && stat.grfMode == STGM_READ && stat.mtime.dwHighDateTime);
    observe("the name is the whole path", stat.pwcsName && !lstrcmpiW(stat.pwcsName, file));
    CoTaskMemFree(stat.pwcsName);
    check("stat-no-name", IStream_Stat(s, &stat, STATFLAG_NONAME) == S_OK && stat.type == STGTY_STREAM && !stat.pwcsName);
    memset(a, 0, sizeof a);
    check("file-clone", IStream_Clone(s, &twin) == E_NOTIMPL && !twin && IStream_Release(s) == 0);
    // The flag is accepted and does nothing.
    check("temporary", SHCreateStreamOnFileEx(file, STGM_CREATE | STGM_READWRITE | STGM_DELETEONRELEASE, 0, FALSE, NULL, &s) == S_OK
        && IStream_Release(s) == 0 && GetFileAttributesW(file) != INVALID_FILE_ATTRIBUTES);
    // minwine has no transacted streams, and says so.
    s = NULL;
    HRESULT r = SHCreateStreamOnFileEx(file, STGM_CREATE | STGM_WRITE | STGM_TRANSACTED, 0, FALSE, NULL, &s);
    check("transacted", r == S_OK || (r == STG_E_INVALIDFLAG && !s));
    if (s) IStream_Release(s);
    DeleteFileW(file);
}

static void values(void) {
    HKEY key;
    DWORD size = sizeof a;
    static const WCHAR name[] = L"Software\\p17-streams-learn";
    IStream *s = SHOpenRegStream2W(HKEY_CURRENT_USER, name, L"v", STGM_WRITE);
    check("reg-key-made", s && RegOpenKeyExW(HKEY_CURRENT_USER, name, 0, KEY_ALL_ACCESS, &key) == 0);
    if (!s) return;
    IStream_Write(s, "12", 2);
    // Only the last Release writes the value.
    check("reg-commit", IStream_Commit(s, STGC_DEFAULT) == S_OK && RegQueryValueExW(key, L"v", NULL, NULL, NULL, NULL) == ERROR_FILE_NOT_FOUND);
    IStream_Release(s);
    s = SHOpenRegStream2W(key, NULL, L"v", STGM_READWRITE);
    check("reg-both", s && IStream_Size(s, &at) == S_OK && at.QuadPart == 2 && IStream_Read(s, a, 2) == S_OK
        && IStream_Write(s, "34", 2) == S_OK && IStream_Release(s) == 0);
    size = sizeof a;
    check("reg-both-written", RegQueryValueExW(key, L"v", NULL, NULL, (BYTE *)a, &size) == 0 && size == 4 && !memcmp(a, "1234", 4));
    s = SHOpenRegStream2W(key, NULL, L"none", STGM_READ);
    check("reg-no-value", s && IStream_Size(s, &at) == S_OK && at.QuadPart == 0);
    if (s) IStream_Release(s);
    s = SHOpenRegStreamW(key, NULL, L"none", STGM_READ);
    check("reg-old-no-value", s && IStream_Size(s, &at) == S_OK && at.QuadPart == 0);
    if (s) IStream_Release(s);
    RegCloseKey(key);
    // The old function answers with a stream of nothing, which has no size.
    s = SHOpenRegStreamW(HKEY_CURRENT_USER, L"Software\\p17-streams-learn\\none", L"v", STGM_READ);
    check("reg-old-no-key", s && IStream_Size(s, &at) != S_OK && IStream_Release(s) == 1);
    s = SHOpenRegStreamW((HKEY)0x12344, L"x", L"v", STGM_READ);
    check("reg-bad-key", s && IStream_Size(s, &at) != S_OK);
    SHDeleteKeyW(HKEY_CURRENT_USER, name);
}

static HANDLE go;
static LONG alive = 1;

static DWORD WINAPI child(void *data) {
    WaitForSingleObject(go, 10000);
    IUnknown_Release((IUnknown *)data);
    return 0;
}

// A counted thread that hands its reference to another one and returns.
static DWORD WINAPI parent(void *data) {
    IUnknown *ref = NULL;
    (void)data;
    if (SHGetThreadRef(&ref) != S_OK || !ref || !SHCreateThread(child, ref, 0, NULL)) return 1;
    return 5;
}

static DWORD WINAPI held(void *data) {
    WaitForSingleObject(go, 10000);
    (void)data;
    return 0;
}

static LRESULT CALLBACK proc(HWND window, UINT message, WPARAM wide, LPARAM l) {
    return message == WM_APP ? 77 : DefWindowProcW(window, message, wide, l);
}

static DWORD WINAPI sends(void *data) {
    return (DWORD)SendMessageW((HWND)data, WM_APP, 0, 0);
}

static LONG answer;

static DWORD WINAPI sender(void *data) {
    answer = (LONG)sends(data);
    return 0;
}

static DWORD WINAPI nothing(void *data) {
    (void)data;
    return 0;
}

static DWORD callback_thread;

static DWORD WINAPI first(void *data) {
    callback_thread = InterlockedExchange((LONG *)data, 1) ? 0 : GetCurrentThreadId();
    return 9;
}

static DWORD WINAPI second(void *data) {
    return *(LONG *)data == 1 && callback_thread == GetCurrentThreadId() ? 21 : 0;
}

static void threads(void) {
    HANDLE thread = NULL;
    DWORD code = 0;
    LONG step = 0;
    check("with-handle", SHCreateThreadWithHandle(second, &step, CTF_COINIT_MTA, first, &thread) && thread && step == 1);
    check("with-handle-code", WaitForSingleObject(thread, 10000) == WAIT_OBJECT_0 && GetExitCodeThread(thread, &code) && code == 21);
    CloseHandle(thread);
    go = CreateEventW(NULL, TRUE, FALSE, NULL);
    check("counted", SHCreateThreadWithHandle(parent, NULL, CTF_REF_COUNTED, NULL, &thread));
    check("counted-waits", WaitForSingleObject(thread, 200) == WAIT_TIMEOUT);
    SetEvent(go);
    check("counted-ends", WaitForSingleObject(thread, 10000) == WAIT_OBJECT_0 && GetExitCodeThread(thread, &code) && code == 5);
    CloseHandle(thread);

    // The new thread holds the creating thread's reference while it runs.
    ResetEvent(go);
    IUnknown *ref = NULL;
    SHCreateThreadRef(&alive, &ref);
    SHSetThreadRef(ref);
    check("holds-creator", SHCreateThreadWithHandle(held, NULL, CTF_THREAD_REF, NULL, &thread) && alive == 2);
    SetEvent(go);
    WaitForSingleObject(thread, 10000);
    check("lets-go", alive == 1);
    CloseHandle(thread);
    // It gives back what CTF_THREAD_REF gave this thread, not what was set.
    check("release-ref", SHReleaseThreadRef() == S_FALSE && alive == 1);
    check("release-ref-last", SHSetThreadRef(NULL) == S_OK && IUnknown_Release(ref) == 0 && alive == 0);

    // "The message will get to the intended window" while the caller waits.
    WNDCLASSW class = {.lpfnWndProc = proc, .hInstance = GetModuleHandleW(NULL), .lpszClassName = L"p17-streams"};
    RegisterClassW(&class);
    HWND window = CreateWindowExW(0, L"p17-streams", L"", 0, 0, 0, 1, 1, HWND_MESSAGE, NULL, class.hInstance, NULL);
    check("sent-while-waiting", window && SHCreateThread(nothing, window, 0, sender) == TRUE && answer == 77);
    answer = 0;
    check("sent-with-com", CoInitialize(NULL) == S_OK && SHCreateThread(nothing, window, CTF_WAIT_ALLOWCOM, sender) && answer == 77);
    CoUninitialize();
    check("no-reentrancy", SHCreateThread(nothing, NULL, CTF_WAIT_NO_REENTRANCY | CTF_NOADDREFLIB | CTF_KEYBOARD_LOCALE, nothing));
    DestroyWindow(window);

    BOOL(WINAPI * number)(LPTHREAD_START_ROUTINE, void *, DWORD, LPTHREAD_START_ROUTINE, HANDLE *) =
        (void *)GetProcAddress(GetModuleHandleW(L"shlwapi.dll"), MAKEINTRESOURCEA(615));
    check("ordinal 615", number && number(nothing, NULL, CTF_OLEINITIALIZE, NULL, &thread)
        && WaitForSingleObject(thread, 10000) == WAIT_OBJECT_0 && CloseHandle(thread));
}

static void others(int argc) {
    WCHAR w[8] = L"old", *copy = w;
    check("no-source", SHAnsiToUnicode(NULL, w, 8) == 1 && !w[0]);
    check("no-room", SHUnicodeToAnsi(L"x", a, 0) == 0 && SHUnicodeToUnicode(L"x", w, 0) == 0);
    check("a-to-w-cut", SHAnsiToUnicode("willow", w, 4) == 4 && same_w(w, L"wil"));
    memset(a, 0, sizeof a);
    check("a-to-a-cut", SHAnsiToAnsi("rowan", a, 3) == 0 && same_a(a, "ro"));
    check("w-to-w-cut", SHUnicodeToUnicode(L"rowan", w, 5) == 0 && same_w(w, L"rowa"));
    check("inferred dup-none", SHStrDupW(NULL, &copy) == E_INVALIDARG && !copy);

    // Memory of another process, and what is not memory.
    WCHAR line[MAX_PATH + 8] = L"\"";
    STARTUPINFOW start = {.cb = sizeof start};
    PROCESS_INFORMATION info;
    (void)argc;
    GetModuleFileNameW(NULL, line + 1, MAX_PATH);
    lstrcatW(line, L"\" wait");
    if (CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &start, &info)) {
        HANDLE h = SHAllocShared("fern", 5, info.dwProcessId);
        char *p = SHLockShared(h, info.dwProcessId);
        // minwine cannot put a handle into another process, and says so.
        check("shared-other", h ? same_a(p, "fern") && SHUnlockShared(p) : !p);
        // No handle is freed with TRUE as well (C43 probe2, "free another's that is none").
        check("shared-other-free", SHFreeShared(h, info.dwProcessId) && !SHLockShared(h, info.dwProcessId));
        observe("memory for another process", h != NULL);
        TerminateProcess(info.hProcess, 0);
        CloseHandle(info.hProcess);
        CloseHandle(info.hThread);
    } else {
        check("child", 0);
    }
    // Memory of 0 bytes is memory (C43 probe2, "share 0 of no data").
    HANDLE empty = SHAllocShared(NULL, 0, GetCurrentProcessId());
    void *view = SHLockShared(empty, GetCurrentProcessId());
    check("shared-empty", empty && view && SHUnlockShared(view) && SHFreeShared(empty, GetCurrentProcessId()));
    check("shared-nobody", !SHAllocShared("x", 1, 0xFFFFFFF0) && !SHLockShared((HANDLE)4, 0xFFFFFFF0));
}

int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) {
        Sleep(20000);
        return 0;
    }
    setvbuf(stdout, NULL, _IONBF, 0);
    memory();
    large();
    strings();
    files();
    values();
    threads();
    others(argc);
    faults();
    printf("failures: %d\n", fails);
    return fails != 0;
}
