// level: crt
// link: dbghelp
// cflags: -fno-omit-frame-pointer -fno-optimize-sibling-calls
//
// M11 (D1358): dbghelp.dll at its edges, in both widths (the 32-bit program,
// m11_wow64_dbghelp_edges.c, includes this file): the walk of another thread's
// stack and of a broken one, threads that write a dump at once, a dump and
// a lookup while modules come and go, a dump of a thread whose stack pointer
// points nowhere, and what the symbol functions refuse. What could hang or
// fault runs in a process of its own. Self-checking (oracle = no): "FAIL" and
// the exit code. No Windows run was made: an "observe" line is a question to
// the first one.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
// After windows.h.
#include <dbghelp.h>

#ifdef _WIN64
#define MACHINE IMAGE_FILE_MACHINE_AMD64
#define PC(c) ((c).Rip)
#define SP(c) ((c).Rsp)
#define FP(c) ((c).Rbp)
#else
#define MACHINE IMAGE_FILE_MACHINE_I386
#define PC(c) ((c).Eip)
#define SP(c) ((c).Esp)
#define FP(c) ((c).Ebp)
#endif

// A module nothing here uses, to load and free.
#define GUEST "sensapi.dll"

static int fails, checks;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    checks++;
    fails += !ok;
}

static void observe(const char *what, long v) {
    printf("observe %s: %ld\n", what, v);
    fflush(stdout);
}

// ------------------------------------------------------------ parts in a process of their own

#define HUNG 0xDEAD

// Exit code of this program run with `part`; HUNG after `ms`.
static DWORD child(const char *part, DWORD ms) {
    char self[MAX_PATH], line[MAX_PATH + 64];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(line, sizeof line, "\"%s\" %s", self, part);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
        return HUNG + 1;
    DWORD code = HUNG;
    if (WaitForSingleObject(pi.hProcess, ms) == WAIT_OBJECT_0)
        GetExitCodeProcess(pi.hProcess, &code);
    else
        TerminateProcess(pi.hProcess, 1), WaitForSingleObject(pi.hProcess, 5000);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return code;
}

static void part(const char *what, const char *name, DWORD ms) {
    DWORD code = child(name, ms);
    if (code)
        printf("  %s: %s, code %#lx\n", name, code == HUNG ? "does not end" : "ends", code);
    check(what, code == 0);
}

// ------------------------------------------------------------ walks

static HANDLE never;
static volatile LONG waiting;
static void *volatile waits_ret, *volatile deep_ret;

__declspec(noinline) static void waits(void) {
    waits_ret = __builtin_return_address(0);
    waiting = 1;
    WaitForSingleObject(never, INFINITE);
    waiting = 2;
}

__declspec(noinline) static int deep(int n) {
    volatile char room[64];
    room[0] = (char)n;
    if (n == 0) {
        deep_ret = __builtin_return_address(0);
        waits();
    } else {
        deep(n - 1);
    }
    return room[0];
}

static DWORD WINAPI blocks(void *p) {
    (void)p;
    return deep(8) + 1;
}

// A thread that waits in `waits`, below nine calls of `deep`.
static HANDLE blocked(DWORD *id) {
    never = CreateEventA(0, 0, 0, 0);
    waiting = 0;
    HANDLE t = CreateThread(0, 0, blocks, 0, 0, id);
    while (!waiting)
        Sleep(0);
    Sleep(20);
    return t;
}

static int let_go(HANDLE t) {
    SetEvent(never);
    int ok = WaitForSingleObject(t, 30000) == WAIT_OBJECT_0 && waiting == 2;
    CloseHandle(t);
    CloseHandle(never);
    return ok;
}

#define MAX 200

static int walk(HANDLE thread, CONTEXT *c, DWORD64 *pc) {
    STACKFRAME64 f = {0};
    f.AddrPC.Offset = PC(*c), f.AddrPC.Mode = AddrModeFlat;
    f.AddrFrame.Offset = FP(*c), f.AddrFrame.Mode = AddrModeFlat;
    f.AddrStack.Offset = SP(*c), f.AddrStack.Mode = AddrModeFlat;
    int n = 0;
    while (n < MAX && StackWalk64(MACHINE, GetCurrentProcess(), thread, &f, c, NULL, SymFunctionTableAccess64,
                                  SymGetModuleBase64, NULL))
        pc[n++] = f.AddrPC.Offset;
    return n;
}

static int count(const DWORD64 *pc, int n, void *what) {
    int k = 0;
    for (int i = 0; i < n; i++)
        k += pc[i] == (DWORD64)(ULONG_PTR)what;
    return k;
}

// An address with no memory behind it, 64 KiB of it on both sides.
static char *nowhere(void) {
    char *p = VirtualAlloc(NULL, 1 << 20, MEM_RESERVE, PAGE_NOACCESS);
    return p + (1 << 19);
}

static void walks(void) {
    HANDLE t = blocked(NULL);
    static DWORD64 pc[MAX];
    CONTEXT c = {.ContextFlags = CONTEXT_FULL};
    SuspendThread(t);
    BOOL got = GetThreadContext(t, &c);
    int n = walk(t, &c, pc);
    ResumeThread(t);
    check("another thread's walk ends", got && n > 0 && n < MAX);
    check("the function that waits returns to its caller", count(pc, n, waits_ret) == 1);
    check("and that one to its own, eight calls deep", count(pc, n, deep_ret) == 8);
    check("the thread goes on", let_go(t));

    CONTEXT own;
    RtlCaptureContext(&own);
    n = walk(GetCurrentThread(), &own, pc);
    check("this thread's own walk ends", n > 0 && n < MAX);
    observe("its frames", n);
    part("a stack pointer that points nowhere, in a function", "walk-function", 20000);
    part("the same outside any function", "walk-leaf", 20000);
}

// The walk of a context that is broken: it ends, wherever that is.
static int walk_broken(void *pc_at) {
    static DWORD64 pc[MAX];
    CONTEXT c;
    RtlCaptureContext(&c);
    PC(c) = (ULONG_PTR)pc_at;
    SP(c) = (ULONG_PTR)nowhere();
    FP(c) = SP(c) + 64;
    int n = walk(GetCurrentThread(), &c, pc);
    return n >= 1 && n < 3 && pc[0] == (DWORD64)(ULONG_PTR)pc_at ? 0 : 100 + n;
}

// ------------------------------------------------------------ dumps

static unsigned char d[32 << 20];
static DWORD size;

static const void *stream(ULONG32 type) {
    const MINIDUMP_HEADER *h = (const void *)d;
    const MINIDUMP_DIRECTORY *e = (const void *)(d + h->StreamDirectoryRva);
    for (ULONG32 i = 0; i < h->NumberOfStreams; i++)
        if (e[i].StreamType == type && e[i].Location.Rva + e[i].Location.DataSize <= size)
            return d + e[i].Location.Rva;
    return NULL;
}

static HANDLE dump_file(DWORD flags) {
    char dir[MAX_PATH], path[MAX_PATH];
    GetTempPathA(MAX_PATH, dir);
    snprintf(path, sizeof path, "%sm11_dbghelp_%lu_%lu.dmp", dir, GetCurrentProcessId(), GetCurrentThreadId());
    return CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE | flags, NULL);
}

static BOOL write_dump(HANDLE f, MINIDUMP_EXCEPTION_INFORMATION *e) {
    return MiniDumpWriteDump(GetCurrentProcess(), GetCurrentProcessId(), f, MiniDumpNormal, e, NULL, NULL);
}

// Write a dump and read it back into `d`.
static BOOL dump(MINIDUMP_EXCEPTION_INFORMATION *e) {
    HANDLE f = dump_file(0);
    BOOL ok = write_dump(f, e);
    SetFilePointer(f, 0, NULL, FILE_BEGIN);
    size = 0;
    ReadFile(f, d, sizeof d, &size, NULL);
    CloseHandle(f);
    return ok && size > sizeof(MINIDUMP_HEADER) && ((MINIDUMP_HEADER *)d)->Signature == MINIDUMP_SIGNATURE;
}

static const MINIDUMP_THREAD *thread_of(DWORD id) {
    const MINIDUMP_THREAD_LIST *l = stream(ThreadListStream);
    for (ULONG32 i = 0; l && i < l->NumberOfThreads; i++)
        if (l->Threads[i].ThreadId == id)
            return &l->Threads[i];
    return NULL;
}

// Every module's name is a path that ends in an extension.
static int names_read(void) {
    const MINIDUMP_MODULE_LIST *l = stream(ModuleListStream);
    if (!l || l->NumberOfModules < 4)
        return 0;
    for (ULONG32 i = 0; i < l->NumberOfModules; i++) {
        MINIDUMP_MODULE m;
        memcpy(&m, (const char *)l + 4 + i * sizeof m, sizeof m);
        if (m.ModuleNameRva + 4 > size)
            return 0;
        const MINIDUMP_STRING *s = (const void *)(d + m.ModuleNameRva);
        ULONG32 n = s->Length / 2;
        if (n < 8 || n > MAX_PATH || s->Buffer[1] != L':' || s->Buffer[n - 4] != L'.' || !m.SizeOfImage)
            return 0;
    }
    return 1;
}

static DWORD WINAPI nothing(void *p) {
    return p != NULL;
}

static void dumps(void) {
    // A thread whose registers are broken, as a crash can leave them.
    DWORD id;
    HANDLE t = CreateThread(0, 0, nothing, 0, CREATE_SUSPENDED, &id);
    CONTEXT c = {.ContextFlags = CONTEXT_FULL}, broken;
    GetThreadContext(t, &c);
    broken = c;
    SP(broken) = (ULONG_PTR)nowhere();
    BOOL set = SetThreadContext(t, &broken);
    BOOL ok = dump(NULL);
    const MINIDUMP_THREAD *o = ok ? thread_of(id) : NULL;
    check("a dump with a thread whose stack pointer points nowhere", set && ok);
    check("that thread is there, without a stack", o && o->Stack.Memory.DataSize == 0 && o->SuspendCount == 1);
    const MINIDUMP_THREAD *me = ok ? thread_of(GetCurrentThreadId()) : NULL;
    check("this one has its own", me && me->Stack.Memory.DataSize > 0);
    SP(broken) = (ULONG_PTR)VirtualAlloc(NULL, 1 << 16, MEM_COMMIT | MEM_RESERVE, PAGE_NOACCESS) + 4096;
    SetThreadContext(t, &broken);
    check("the same with memory nothing may read", dump(NULL) && (o = thread_of(id)) && o->Stack.Memory.DataSize == 0);
    SetThreadContext(t, &c);
    ResumeThread(t);
    check("the thread ends as it would have", WaitForSingleObject(t, 30000) == WAIT_OBJECT_0);
    CloseHandle(t);

    HANDLE f = dump_file(FILE_FLAG_OVERLAPPED);
    ok = write_dump(f, NULL);
    DWORD high = 0, low = GetFileSize(f, &high);
    observe("a dump into a file for overlapped input and output", ok);
    check("it is whole, if it was written", !ok || low > 4096);
    CloseHandle(f);

    part("an exception without its pointers", "dump-null", 20000);
    part("four threads that write a dump at once", "dump-at-once", 60000);
    part("a dump while modules come and go", "dump-modules", 60000);
    part("a dump while the loader lock's owner waits for it", "dump-loader", 30000);
}

static int dump_null(void) {
    MINIDUMP_EXCEPTION_INFORMATION e = {GetCurrentThreadId(), NULL, FALSE};
    observe("a dump of an exception without its pointers", dump(&e));
    return 0;
}

static DWORD WINAPI writes(void *p) {
    int bad = 0;
    for (int i = 0; i < 40; i++) {
        HANDLE f = dump_file(0);
        bad += !write_dump(f, NULL);
        CloseHandle(f);
    }
    return p != NULL || bad;
}

static int dump_at_once(void) {
    HANDLE t[4];
    DWORD bad = 0;
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(0, 0, writes, 0, 0, 0);
    WaitForMultipleObjects(4, t, TRUE, INFINITE);
    for (int i = 0; i < 4; i++) {
        DWORD code = 1;
        GetExitCodeThread(t[i], &code);
        bad += code != 0;
    }
    return bad;
}

static volatile LONG stop;

static DWORD WINAPI comes_and_goes(void *p) {
    LONG n = 0;
    while (!stop) {
        HMODULE m = LoadLibraryA(GUEST);
        FreeLibrary(m);
        n++;
    }
    *(LONG *)p = n;
    return 0;
}

static int dump_modules(void) {
    LONG n = 0;
    HANDLE t = CreateThread(0, 0, comes_and_goes, &n, 0, 0);
    int bad = 0;
    for (int i = 0; i < 150; i++)
        bad += !dump(NULL) || !names_read();
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    if (bad)
        printf("  %d of 150 dumps have a module that is none\n", bad);
    return bad != 0 || n == 0;
}

typedef LONG(NTAPI *LOCK)(ULONG, ULONG *, ULONG_PTR *);
typedef LONG(NTAPI *UNLOCK)(ULONG, ULONG_PTR);

static volatile LONG ready, dumped;
static HANDLE start, done;

static DWORD WINAPI dumps_when_told(void *p) {
    ready = 1;
    WaitForSingleObject(start, INFINITE);
    dumped = dump(NULL) ? 1 : 2;
    SetEvent(done);
    return p != NULL;
}

// A crash in a DLL's entry point, which another thread writes the dump of.
static int dump_loader(void) {
    HMODULE ntdll = GetModuleHandleA("ntdll.dll");
    LOCK lock = (LOCK)(void *)GetProcAddress(ntdll, "LdrLockLoaderLock");
    UNLOCK unlock = (UNLOCK)(void *)GetProcAddress(ntdll, "LdrUnlockLoaderLock");
    start = CreateEventA(0, 0, 0, 0), done = CreateEventA(0, 0, 0, 0);
    HANDLE w = CreateThread(0, 0, dumps_when_told, 0, 0, 0);
    // A thread needs the lock itself as it begins and as it ends.
    while (!ready)
        Sleep(0);
    ULONG_PTR cookie;
    lock(0, NULL, &cookie);
    SetEvent(start);
    WaitForSingleObject(done, 20000);
    LONG seen = dumped;
    unlock(0, cookie);
    WaitForSingleObject(w, 20000);
    return seen == 1 ? 0 : 9 + seen;
}

// ------------------------------------------------------------ symbols

static void symbols(void) {
    HANDLE p = GetCurrentProcess();
    static union {
        SYMBOL_INFO s;
        char room[sizeof(SYMBOL_INFO) + 256];
    } u;
    static IMAGEHLP_MODULE64 m;
    HMODULE k = GetModuleHandleA("kernelbase.dll");
    DWORD64 at = (DWORD64)(ULONG_PTR)GetProcAddress(k, "GetTickCount"), off = 99;
    u.s.SizeOfStruct = sizeof(SYMBOL_INFO), u.s.MaxNameLen = 256;
    check("an export by its address", SymFromAddr(p, at, &off, &u.s) && !strcmp(u.s.Name, "GetTickCount") && off == 0
                                          && u.s.Address == at && u.s.ModBase == (DWORD64)(ULONG_PTR)k);
    check("no module at 0", SymGetModuleBase64(p, 0) == 0);
    SetLastError(0);
    check("no symbol at 0", !SymFromAddr(p, 0, &off, &u.s) && GetLastError() == ERROR_MOD_NOT_FOUND);
    // An address no program of this width has.
    DWORD64 far_off = at | (sizeof(void *) == 4 ? 0x100000000ull : 0x100000000000000ull);
    check("no module past the program's addresses", SymGetModuleBase64(p, far_off) == 0);
    check("no symbol there", !SymFromAddr(p, far_off, &off, &u.s));
    m.SizeOfStruct = sizeof m;
    check("no module there", !SymGetModuleInfo64(p, far_off, &m));
    part("a symbol without a place for it", "symbol-null", 20000);
    part("symbols of a module that comes and goes", "symbol-modules", 60000);
}

static int symbol_null(void) {
    SymInitialize(GetCurrentProcess(), NULL, FALSE);
    SetLastError(0);
    void *at = GetProcAddress(GetModuleHandleA("kernelbase.dll"), "GetTickCount");
    BOOL ok = SymFromAddr(GetCurrentProcess(), (DWORD64)(ULONG_PTR)at, NULL, NULL);
    observe("a symbol without a place for it", ok);
    observe("its error", (long)GetLastError());
    return ok;
}

static int symbol_modules(void) {
    HANDLE p = GetCurrentProcess();
    SymInitialize(p, NULL, FALSE);
    HMODULE m = LoadLibraryA(GUEST);
    DWORD64 at = (DWORD64)(ULONG_PTR)GetProcAddress(m, "IsNetworkAlive");
    FreeLibrary(m);
    LONG n = 0;
    HANDLE t = CreateThread(0, 0, comes_and_goes, &n, 0, 0);
    int seen = 0, wrong = 0;
    ULONGLONG end = GetTickCount64() + 4000;
    while (GetTickCount64() < end) {
        union {
            SYMBOL_INFO s;
            char room[sizeof(SYMBOL_INFO) + 64];
        } u = {.s = {.SizeOfStruct = sizeof(SYMBOL_INFO), .MaxNameLen = 64}};
        IMAGEHLP_MODULE64 i = {.SizeOfStruct = sizeof i};
        if (SymFromAddr(p, at, NULL, &u.s)) {
            seen++;
            wrong += strcmp(u.s.Name, "IsNetworkAlive") != 0;
        }
        if (SymGetModuleInfo64(p, at, &i))
            wrong += _stricmp(i.ModuleName, "sensapi") != 0 || !i.NumSyms;
    }
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    if (wrong || !seen)
        printf("  %d symbols, %d wrong, %ld loads\n", seen, wrong, n);
    return wrong != 0 || n == 0 || !seen;
}

int main(int argc, char **argv) {
    const char *a = argc > 1 ? argv[1] : "";
    if (!strcmp(a, "walk-function"))
        return walk_broken((char *)walks + 40);
    if (!strcmp(a, "walk-leaf"))
        return walk_broken(VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
    if (!strcmp(a, "dump-null"))
        return dump_null();
    if (!strcmp(a, "dump-at-once"))
        return dump_at_once();
    if (!strcmp(a, "dump-modules"))
        return dump_modules();
    if (!strcmp(a, "dump-loader"))
        return dump_loader();
    if (!strcmp(a, "symbol-null"))
        return symbol_null();
    if (!strcmp(a, "symbol-modules"))
        return symbol_modules();
    SymInitialize(GetCurrentProcess(), NULL, FALSE);
    if (!*a || !strcmp(a, "walks"))
        walks();
    if (!*a || !strcmp(a, "dumps"))
        dumps();
    if (!*a || !strcmp(a, "symbols"))
        symbols();
    SymCleanup(GetCurrentProcess());
    printf("m11 dbghelp edges: %d ok, %d failures\n", checks - fails, fails);
    return fails != 0;
}
