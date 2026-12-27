// What P14's programs share (D1318): the checks' counting and small COM
// helpers. Every program prints one line for each check and exits with
// their failures.
#ifndef M11_B_P14_H
#define M11_B_P14_H
#define COBJMACROS
#define INITGUID
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <ole2.h>

#define UNUSED __attribute__((unused))

static int fails;
static const GUID zero_guid UNUSED;

static UNUSED void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

/// The call answers `want`.
static UNUSED void result(const char *what, HRESULT got, HRESULT want) {
    if (got == want)
        printf("%s: ok\n", what);
    else
        printf("%s: FAIL (%08lx, not %08lx)\n", what, (unsigned long)got, (unsigned long)want);
    fflush(stdout);
    fails += got != want;
}

/// A rule Microsoft does not document: what this system answers, for a
/// native run to compare.
static UNUSED void observe(const char *what, unsigned long value) {
    printf("observe %s: %08lx\n", what, value);
    fflush(stdout);
}

/// Release what a variable holds and clear it: after a call that failed there
/// may be nothing in it, or the mark a check put there.
#define DROP(p)                                                                                                         \
    do {                                                                                                               \
        IUnknown *gone_ = (IUnknown *)(p);                                                                             \
        (p) = NULL;                                                                                                    \
        if (gone_ && gone_ != (IUnknown *)-1) IUnknown_Release(gone_);                                                 \
    } while (0)

// Parts of a program: when a call crashes, the rest of its part is lost, but
// not the parts after it; another thread just ends. In native run r1
// (51923981536) one call each ended nine programs early.
static void *part_back[5];
static const char *part_name;
static DWORD part_thread;
static UNUSED void part_leave(void) { __builtin_longjmp(part_back, 1); }
static UNUSED void part_end_thread(void) { ExitThread(1); }
static UNUSED LONG WINAPI part_crash(EXCEPTION_POINTERS *e) {
    if (!part_name) return EXCEPTION_CONTINUE_SEARCH;
    void (*go)(void) = GetCurrentThreadId() == part_thread ? part_leave : part_end_thread;
    HMODULE m = NULL;
    WCHAR path[MAX_PATH] = L"?";
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       e->ExceptionRecord->ExceptionAddress, &m);
    if (m) GetModuleFileNameW(m, path, MAX_PATH);
    WCHAR *name = wcsrchr(path, '\\');
    printf("%s: CRASHED (%08lx in %ls)\n", part_name, (unsigned long)e->ExceptionRecord->ExceptionCode,
           name ? name + 1 : path);
    fflush(stdout);
    fails++;
#ifdef _WIN64
    e->ContextRecord->Rip = (DWORD64)(ULONG_PTR)go;
    e->ContextRecord->Rsp = (e->ContextRecord->Rsp & ~15ull) - 0x28;
#else
    e->ContextRecord->Eip = (DWORD)(ULONG_PTR)go;
    e->ContextRecord->Esp = (e->ContextRecord->Esp & ~15ul) - 4;
#endif
    return EXCEPTION_CONTINUE_EXECUTION;
}
static UNUSED __attribute__((noinline)) void part(const char *name, void (*run)(void)) {
    SetUnhandledExceptionFilter(part_crash);
    part_thread = GetCurrentThreadId();
    part_name = name;
    if (!__builtin_setjmp(part_back)) run();
    part_name = NULL;
}

static UNUSED int finish(void) {
    printf("failures: %d\n", fails);
    return fails != 0;
}

/// The references an object has.
static UNUSED ULONG refs(void *object) {
    IUnknown *u = object;
    IUnknown_AddRef(u);
    return IUnknown_Release(u);
}

/// A name in the temporary directory, whose own name is the long one: a file
/// moniker may turn a short one into it. The file is not there.
static UNUSED const WCHAR *temp_name(const WCHAR *name) {
    static WCHAR path[4][MAX_PATH], dir[MAX_PATH];
    static int next;
    WCHAR *p = path[next++ & 3];
    GetTempPathW(MAX_PATH - 40, dir);
    DWORD n = GetLongPathNameW(dir, p, MAX_PATH - 40);
    if (!n || n >= MAX_PATH - 40) wcscpy(p, dir);
    wcscat(p, name);
    DeleteFileW(p);
    return p;
}
#endif
