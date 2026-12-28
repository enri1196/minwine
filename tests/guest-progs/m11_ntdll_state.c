// level: crt
// cflags: -fms-extensions
//
// M11, D1426, self-checking (D49, oracle = no): the state of the process that
// ntdll keeps (current directory, environment, parameters, heaps) when threads
// change it at once, and when a pointer of the program's faults.
//
// With the argument `own`: what Windows itself does not pass (native run
// 52263261089). It writes a variable's value while it holds the PEB's lock.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
NT(ULONG, RtlGetFullPathName_U, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NT(ULONG, RtlGetCurrentDirectory_U, ULONG, WCHAR *);
NT(ULONG, RtlTryAcquirePebLock, void);
NT(void, RtlReleasePebLock, void);
NT(LONG, RtlQueryEnvironmentVariable, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlQueryEnvironmentVariable_U, void *, STRING16 *, STRING16 *);
NT(LONG, RtlExpandEnvironmentStrings_U, void *, STRING16 *, STRING16 *, ULONG *);
NT(LONG, RtlCreateProcessParametersEx, void **, STRING16 *, STRING16 *, STRING16 *, STRING16 *, void *, STRING16 *,
   STRING16 *, STRING16 *, STRING16 *, ULONG);
NT(LONG, RtlCreateEnvironment, BOOLEAN, void **);
NT(BOOLEAN, RtlValidateProcessHeaps, void);
#define GET(name) name##_t name = (name##_t)nt(#name)

static void set(STRING16 *s, WCHAR *text) {
    s->Buffer = text, s->Length = (USHORT)(2 * wcslen(text)), s->MaximumLength = s->Length + 2;
}

// ------------------------------------------------------- the current directory

/// Two directories, one with a short and one with a long name, and the paths of
/// the file `x` in them.
static WCHAR dirs[2][MAX_PATH], files[2][MAX_PATH];
static volatile LONG over;

static void make_dirs(void) {
    WCHAR temp[MAX_PATH];
    GetTempPathW(MAX_PATH, temp);
    swprintf(dirs[0], MAX_PATH, L"%lss%lu", temp, GetCurrentProcessId());
    swprintf(dirs[1], MAX_PATH, L"%lsa-directory-with-a-longer-name-and-more-of-it-and-more-of-it-and-more-of-it-%lu", temp, GetCurrentProcessId());
    for (int i = 0; i < 2; i++) {
        CreateDirectoryW(dirs[i], NULL);
        // As the system itself says it.
        SetCurrentDirectoryW(dirs[i]);
        GetCurrentDirectoryW(MAX_PATH, dirs[i]);
        swprintf(files[i], MAX_PATH, L"%ls\\x", dirs[i]);
    }
}

static void remove_dirs(void) {
    SetCurrentDirectoryW(L"C:\\");
    for (int i = 0; i < 2; i++) RemoveDirectoryW(dirs[i]);
}

static DWORD WINAPI moves(void *unused) {
    (void)unused;
    for (int i = 0; !over; i++) SetCurrentDirectoryW(dirs[i & 1]);
    return 0;
}

static void full_path_race(void) {
    GET(RtlGetFullPathName_U);
    int bad = 0, seen[2] = {0};
    size_t first = 0;
    make_dirs();
    HANDLE t = start(moves, NULL);
    DWORD end = GetTickCount() + 4000;
    while (GetTickCount() < end) {
        WCHAR got[MAX_PATH] = L"";
        RtlGetFullPathName_U(L"x", sizeof got, got, NULL);
        int which = !wcscmp(got, files[0]) ? 0 : !wcscmp(got, files[1]) ? 1 : -1;
        if (which >= 0) seen[which]++;
        else if (!bad++) first = wcslen(got);
    }
    over = 1;
    ends(t, 10000);
    remove_dirs();
    SAY(!bad, "%d of %d paths are in neither directory, the first has %zu characters and not %zu or %zu", bad, bad + seen[0] + seen[1], first, wcslen(files[0]), wcslen(files[1]));
    check(!bad, "directory.full-path");
}

/// A load that finds its DLL only in the current directory, which moves between
/// two that both have it.
static void load_race(void) {
    WCHAR from[MAX_PATH], to[2][MAX_PATH];
    int missing = 0, loads = 0;
    make_dirs();
    GetSystemDirectoryW(from, MAX_PATH);
    wcscat(from, L"\\version.dll");
    for (int i = 0; i < 2; i++) {
        swprintf(to[i], MAX_PATH, L"%ls\\m11here.dll", dirs[i]);
        if (!CopyFileW(from, to[i], FALSE)) return check(FALSE, "directory.copy");
    }
    HANDLE t = start(moves, NULL);
    DWORD end = GetTickCount() + 6000;
    while (GetTickCount() < end) {
        HMODULE m = LoadLibraryW(L"m11here.dll");
        loads++;
        if (m) FreeLibrary(m);
        else missing++;
    }
    over = 1;
    ends(t, 10000);
    for (int i = 0; i < 2; i++) DeleteFileW(to[i]);
    remove_dirs();
    SAY(!missing, "%d of %d loads found no DLL", missing, loads);
    check(!missing, "directory.load");
}

// ------------------------------------------------------- the PEB's lock

static DWORD WINAPI tries_lock(void *got) {
    GET(RtlTryAcquirePebLock);
    GET(RtlReleasePebLock);
    if ((*(ULONG *)got = RtlTryAcquirePebLock() & 0xFF)) RtlReleasePebLock();
    return 0;
}

/// Can another thread take the PEB's lock?
static BOOL lock_is_free(void) {
    ULONG got = 0;
    HANDLE t = start(tries_lock, &got);
    ends(t, 10000);
    CloseHandle(t);
    return got;
}

#define AFTER(statement, what)                                                  \
    do {                                                                        \
        GUARD(statement);                                                       \
        check(lock_is_free(), what);                                            \
    } while (0)

/// A call whose pointer is bad and whose exception the program answers does not
/// keep the PEB's lock.
static void faults_directory(void) {
    GET(RtlGetCurrentDirectory_U);
    AFTER(RtlGetCurrentDirectory_U(400, no_page()), "fault.current-directory");
}

static WCHAR variable[] = L"m11state";

static void faults_query(void) {
    GET(RtlQueryEnvironmentVariable);
    WCHAR value[8];
    SIZE_T n = 0;
    SetEnvironmentVariableW(variable, L"value");
    AFTER(RtlQueryEnvironmentVariable(NULL, no_page(), 8, value, 8, &n), "fault.query-name");
}

static void faults_query_value(void) {
    GET(RtlQueryEnvironmentVariable);
    SIZE_T n = 0;
    SetEnvironmentVariableW(variable, L"value");
    AFTER(RtlQueryEnvironmentVariable(NULL, variable, 8, no_page(), 8, &n), "fault.query-value");
}

static void faults_query_counted(void) {
    GET(RtlQueryEnvironmentVariable_U);
    STRING16 name, value = {0, 16, no_page()};
    set(&name, variable);
    SetEnvironmentVariableW(variable, L"value");
    AFTER(RtlQueryEnvironmentVariable_U(NULL, &name, &value), "fault.query-counted");
}

static void faults_expand(void) {
    GET(RtlExpandEnvironmentStrings_U);
    STRING16 source;
    WCHAR text[] = L"%m11state%";
    ULONG n;
    set(&source, text);
    AFTER(RtlExpandEnvironmentStrings_U(NULL, &source, no_page(), &n), "fault.expand");
}

static void faults_parameters(void) {
    GET(RtlCreateProcessParametersEx);
    STRING16 image, bad = {200, 200, no_page()};
    void *made;
    WCHAR text[] = L"C:\\x.exe";
    set(&image, text);
    AFTER(RtlCreateProcessParametersEx(&made, &image, NULL, NULL, &bad, NULL, NULL, NULL, NULL, NULL, 0), "fault.parameters");
}

/// The handler of a fault in the program's buffer waits for a thread that wants
/// the state too.
static HANDLE other;
static BOOL other_ended;

static DWORD WINAPI wants_state(void *unused) {
    WCHAR v[64];
    (void)unused;
    GetEnvironmentVariableW(L"SystemRoot", v, 64);
    GetFullPathNameW(L"x", 64, v, NULL);
    GetCurrentDirectoryW(64, v);
    return 0;
}

static void asks_other(void) {
    other = start(wants_state, NULL);
    other_ended = ends(other, 3000);
}

static void handler_directory(void) {
    GET(RtlGetCurrentDirectory_U);
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    arm(p, PAGE_NOACCESS, asks_other);
    RtlGetCurrentDirectory_U(4096, (WCHAR *)p);
    BOOL ok = faults == 1 && other_ended && p[2] == ':';
    SAY(ok, "faults %d the other thread ends %d", faults, other_ended);
    check(ok, "handler.current-directory");
}

static void handler_query(void) {
    GET(RtlQueryEnvironmentVariable);
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    SIZE_T n = 0;
    SetEnvironmentVariableW(variable, L"value");
    arm(p, PAGE_NOACCESS, asks_other);
    LONG s = RtlQueryEnvironmentVariable(NULL, variable, 8, (WCHAR *)p, 2048, &n);
    BOOL ok = faults == 1 && other_ended && !s && n == 5 && !wcscmp((WCHAR *)p, L"value");
    SAY(ok, "faults %d the other thread ends %d status %#lx", faults, other_ended, s);
    check(ok, "handler.query-value");
}

// ------------------------------------------------------- the heap's lock

/// A thread that needs memory waits for the heap that another one holds. It does
/// not hold the state of the process meanwhile: the holder may need that.
static WCHAR long_name[5000];
static HANDLE begun;

static DWORD WINAPI queries_long(void *unused) {
    WCHAR v[8];
    (void)unused;
    SetEvent(begun);
    GetEnvironmentVariableW(long_name, v, 8);
    return 0;
}

static DWORD WINAPI holds_heap(void *unused) {
    (void)unused;
    HeapLock(GetProcessHeap());
    HANDLE t = start(queries_long, NULL);
    WaitForSingleObject(begun, 5000);
    Sleep(300);
    wants_state(NULL);
    HeapUnlock(GetProcessHeap());
    return !ends(t, 10000);
}

static void heap_then_state(void) {
    begun = event(TRUE);
    for (int i = 0; i < 4999; i++) long_name[i] = L'n';
    BOOL ok = ends(start(holds_heap, NULL), 10000);
    SAY(ok, "the thread that holds the heap waits for one that waits for the heap");
    check(ok, "heap.lock-then-state");
}

// ------------------------------------------------------- the heaps

static volatile LONG made;

static DWORD WINAPI makes_heaps(void *unused) {
    (void)unused;
    while (!over) {
        HANDLE h = HeapCreate(0, 0, 0);
        if (h) HeapAlloc(h, 0, 100), HeapDestroy(h), InterlockedIncrement(&made);
    }
    return 0;
}

static void validates_heaps(void) {
    GET(RtlValidateProcessHeaps);
    int bad = 0, n = 0;
    HANDLE t[2];
    for (int i = 0; i < 2; i++) t[i] = start(makes_heaps, NULL);
    DWORD end = GetTickCount() + 4000;
    for (; GetTickCount() < end; n++) bad += !RtlValidateProcessHeaps();
    over = 1;
    WaitForMultipleObjects(2, t, TRUE, 10000);
    BOOL ok = !bad && made > 10;
    SAY(ok, "%d of %d answers are FALSE, %ld heaps made", bad, n, made);
    check(ok, "heaps.validate");
}

static void many_heaps(void) {
    static HANDLE h[300], list[400];
    int missing = 0, unlisted = 0;
    DWORD before = GetProcessHeaps(0, NULL);
    for (int i = 0; i < 300; i++) missing += !(h[i] = HeapCreate(0, 0, 0));
    DWORD n = GetProcessHeaps(400, list);
    for (int i = 0; i < 300; i++) {
        BOOL there = FALSE;
        for (DWORD k = 0; k < n && k < 400; k++) there |= list[k] == h[i];
        unlisted += !there;
    }
    for (int i = 0; i < 300; i++) if (h[i]) HeapDestroy(h[i]);
    BOOL ok = !missing && !unlisted && n == before + 300 && GetProcessHeaps(0, NULL) == before;
    SAY(ok, "%d of 300 not made, %d not listed", missing, unlisted);
    check(ok, "heaps.many");
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"directory-full-path", full_path_race, FALSE},
        {"directory-load", load_race, FALSE},
        {"fault-directory", faults_directory, FALSE},
        {"fault-query-name", faults_query, FALSE},
        {"fault-query-value", faults_query_value, FALSE},
        {"fault-query-counted", faults_query_counted, FALSE},
        {"fault-expand", faults_expand, FALSE},
        {"fault-parameters", faults_parameters, FALSE},
        {"handler-directory", handler_directory, FALSE},
        {"handler-query", handler_query, TRUE},
        {"heap-then-state", heap_then_state, FALSE},
        {"heaps-validate", validates_heaps, FALSE},
        {"heaps-many", many_heaps, FALSE},
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
