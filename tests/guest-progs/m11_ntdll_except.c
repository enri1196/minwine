// level: crt
// cflags: -fms-extensions -Wno-unused-function
//
// M11, D1431: ntdll's exceptions, function tables and unwinding when a table of the
// program is bad or goes away, when another thread changes what is walked, and when the
// stack is another thread's. The argument `own` runs the parts whose rule is minwine's own.
#include <stddef.h>

#include "m11_ntdll_parts.h"

typedef void *P;
typedef ULONG_PTR U;
#define F(name, ...) ((U(NTAPI *)(__VA_ARGS__))nt(#name))
#define ST(name, ...) ((ULONG(NTAPI *)(__VA_ARGS__))nt(#name))
#define B(name, ...) ((BYTE(NTAPI *)(__VA_ARGS__))nt(#name))
#ifdef _WIN64
#define ARCH 0x100000
#else
#define ARCH 0x10000
#endif
static volatile LONG stop, looked;
static volatile U got;
/// `call` raises `code`, or with `code` 0 gives `answer`.
#define ANSWERS(what, code, answer, call)                                                                     \
    do {                                                                                                      \
        got = 0;                                                                                              \
        CAUGHT(got = (U)(call));                                                                              \
        BOOL ok_ = raised == (code) && (raised || got == (U)(answer));                                        \
        SAY(ok_, "raises %#lx, gives %#llx", (unsigned long)raised, (unsigned long long)got), check(ok_, what); \
    } while (0)

static BYTE *at_end(SIZE_T n) {
    SIZE_T room = (n + 4095) & ~(SIZE_T)4095;
    BYTE *p = VirtualAlloc(NULL, room + 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(p + room, 4096, PAGE_NOACCESS, &old);
    return p + room - n;
}

#ifdef _WIN64
typedef RUNTIME_FUNCTION RF;
// sub rsp, 0x28; mov eax, [0]; add rsp, 0x28; ret
static const BYTE code[] = {0x48, 0x83, 0xEC, 0x28, 0x8B, 4, 0x25, 0, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0xC3};
static const BYTE info[] = {1, 4, 1, 0, 4, 0x42, 0, 0};
#define INFO_AT 0x8000
/// 0x800 functions of 16 bytes, one after another, and their unwind information.
static BYTE *functions(void) {
    BYTE *p = VirtualAlloc(NULL, 0x10000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    for (int i = 0; i < 0x800; i++) memcpy(p + i * 16, code, 16);
    memcpy(p + INFO_AT, info, sizeof info);
    return p;
}
static void entries(RF *t, DWORD first, DWORD n) {
    for (DWORD i = 0; i < n; i++) t[i] = (RF){(first + i) * 16, (first + i) * 16 + 16, INFO_AT};
}
static RF *look(BYTE *pc) {
    U base = 0;
    return (RF *)F(RtlLookupFunctionEntry, U, U *, P)((U)pc, &base, NULL);
}
static DWORD WINAPI add_one(P arg) {
    static RF t[1];
    entries(t, 0, 1);
    return !B(RtlAddFunctionTable, RF *, DWORD, U)(t, 1, (U)arg);
}
static BOOL list_is_free(void) { return ends(start(add_one, functions()), 5000); }

/// Entries behind the first ones that nobody can read: growing the table is no exception,
/// and leaves the list free.
static void grows(void) {
    BYTE *p = functions();
    RF *t = (RF *)at_end(4 * sizeof(RF));
    P g = NULL;
    entries(t, 0, 4);
    check(!ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(&g, t, 4, 64, (U)p, (U)p + 0x9000), "grow.added");
    CAUGHT(F(RtlGrowFunctionTable, P, DWORD)(g, 8));
    SAY(!raised, "raises %#lx", raised), check(!raised, "grow.reads-no-entry");
    check(list_is_free(), "grow.list-is-free");
}

/// A thread looks entries up while another takes the table away and frees it, as a program
/// does that throws its generated code away. After RtlDeleteFunctionTable nothing reads it.
static BYTE *region;
static volatile LONG bad_looks;
static DWORD WINAPI looker(P arg) {
    while (!stop) {
        U base;
        CAUGHT(F(RtlLookupFunctionEntry, U, U *, P)((U)region + 0x7FF4, &base, NULL));
        if (raised) InterlockedIncrement(&bad_looks), stop = 1;
        InterlockedIncrement(&looked);
    }
    return 0;
}
static void deletes(void) {
    enum { N = 0x800 };
    region = functions();
    HANDLE h[3];
    for (int i = 0; i < 3; i++) h[i] = start(looker, NULL);
    int rounds = 0;
    for (DWORD t = GetTickCount(); !stop && GetTickCount() - t < 4000; rounds++) {
        RF *t2 = VirtualAlloc(NULL, N * sizeof(RF), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        entries(t2, 0, N);
        RF first = t2[0];
        t2[0] = t2[1], t2[1] = first; // Not sorted: a lookup reads them all.
        B(RtlAddFunctionTable, RF *, DWORD, U)(t2, N, (U)region);
        for (volatile int i = rounds % 7 * 500; i > 0; i--) {}
        B(RtlDeleteFunctionTable, RF *)(t2);
        VirtualFree(t2, 0, MEM_RELEASE);
    }
    stop = 1;
    for (int i = 0; i < 3; i++) ends(h[i], 10000);
    SAY(!bad_looks, "a lookup raised in round %d", rounds), check(!bad_looks && looked > 8, "delete.nothing-reads-the-table-after");
}

/// The caller's frames, with unwind data and a stack that only the arguments name.
static void unwinds(void) {
    BYTE *p = functions();
    RF f = {0, 16, INFO_AT};
    U *stack = HeapAlloc(GetProcessHeap(), 0, 16 * sizeof(U)), frame = 0;
    P data;
    CONTEXT c = {0};
    for (int i = 0; i < 16; i++) stack[i] = 0x1000 + i;
    c.Rsp = (U)stack;
    F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, (U)p, (U)p + 4, &f, &c, &data, &frame, NULL);
    check(c.Rip == 0x1005 && c.Rsp == (U)stack + 0x30 && frame == (U)stack, "unwind.data-of-the-arguments");
}

/// What a debugger, a profiler or a crash reporter does: the stack of a thread that is held.
static HANDLE waiting;
static DWORD WINAPI sleeper(P arg) { SetEvent(waiting); for (;;) Sleep(1000); return 0; }
static void other_thread(void) {
    waiting = event(FALSE);
    HANDLE h = start(sleeper, NULL);
    CONTEXT c = {.ContextFlags = CONTEXT_FULL};
    BOOL ours = FALSE;
    int n = 0;
    ends(waiting, 5000), Sleep(100), SuspendThread(h);
    GetThreadContext(h, &c);
    for (; n < 64 && c.Rip; n++) {
        U rsp = c.Rsp, base, frame;
        P data;
        RF *e = (RF *)F(RtlLookupFunctionEntry, U, U *, P)(c.Rip, &base, NULL);
        ours |= base == (U)GetModuleHandleA(NULL);
        if (e) F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, base, c.Rip, e, &c, &data, &frame, NULL);
        else c.Rip = *(U *)c.Rsp, c.Rsp += 8;
        if (c.Rsp <= rsp) break;
    }
    SAY(ours && !c.Rip, "%d frames, our function %s", n, ours ? "among them" : "not"), check(ours && !c.Rip, "unwind.other-thread");
}

/// What Windows answers (run A48).
static void tables(void) {
    BYTE *p = functions();
    RF t[8], *none = no_page();
    P g = NULL;
    U base = 0x77;
    entries(t, 0, 8);
    CAUGHT(F(RtlLookupFunctionEntry, U, U *, P)((U)p + 4, &base, NULL));
    check(!raised && base == 0x77, "lookup.none-writes-no-base");
    ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(&g, t, 3, 4, (U)p, (U)p + 0x9000);
    ANSWERS("grow.fewer-raises", 0xC000000D, 0, (F(RtlGrowFunctionTable, P, DWORD)(g, 2), 0));
    ANSWERS("grow.over-the-maximum", 0, 0, (F(RtlGrowFunctionTable, P, DWORD)(g, 6), 0));
    check(look(p + 5 * 16) == t + 5, "grow.over-the-maximum-is-found");
    ANSWERS("delete.growable-by-its-entries", 0, 1, B(RtlDeleteFunctionTable, RF *)(t));
    check(!look(p + 4), "delete.growable-is-gone");
    // A stack, or a place, that cannot be read or written.
    RF f = {0, 16, INFO_AT};
    CONTEXT c = {.Rsp = (U)none, .Rip = 0x77};
    U frame = 0;
    P data;
    ANSWERS("unwind.no-stack-raises", STATUS_ACCESS_VIOLATION, 0, F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, (U)p, (U)p + 4, &f, &c, &data, &frame, NULL));
    DWORD hash = 0x77;
    ANSWERS("backtrace.no-place", 0, 0, F(RtlCaptureStackBackTrace, DWORD, DWORD, P, DWORD *)(0, 4, (P)none, &hash) & 0xFFFF);
    ANSWERS("backtrace.none", 0, 0, F(RtlCaptureStackBackTrace, DWORD, DWORD, P, DWORD *)(0, 0, (P)none, &hash) & 0xFFFF);
    check(hash == 0x77, "backtrace.none-writes-no-hash");
    ANSWERS("chain.no-place", 0, 0, ST(RtlWalkFrameChain, P, DWORD, DWORD)((P)none, 4, 0));
}

/// Added tables that cannot be read, or whose handle cannot be given, leave nothing.
/// Windows' own keep a block.
static void adds_own(void) {
    BYTE *p = functions();
    RF *none = no_page();
    LEAVES_NOTHING("add.no-entries-there", B(RtlAddFunctionTable, RF *, DWORD, U)(none, 2, (U)p));
    RF t[4];
    entries(t, 0, 4);
    LEAVES_NOTHING("growable.no-place", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)((P)none, t, 4, 8, (U)p, (U)p + 0x9000));
    check(!look(p + 4), "growable.no-place-no-table");
}

#endif

/// How a process of its own ends that runs `part`, which is none of the list.
static DWORD ends_with(const char *part) {
    char path[MAX_PATH], line[MAX_PATH + 60];
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 1;
    GetModuleFileNameA(NULL, path, sizeof path);
    sprintf(line, "\"%s\" part %s", path, part);
    if (!CreateProcessA(path, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return code;
    if (!ends(pi.hProcess, 20000)) TerminateProcess(pi.hProcess, 2), ends(pi.hProcess, 10000);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
    return code;
}

#ifdef _WIN64
/// A fault in generated code whose table, or unwind information, cannot be read: the
/// program hears of its fault, once, and ends with it.
static int heard;
static LONG CALLBACK count_faults(EXCEPTION_POINTERS *e) {
    BOOL fault = e->ExceptionRecord->ExceptionCode == STATUS_ACCESS_VIOLATION && !e->ExceptionRecord->ExceptionInformation[1];
    if (++heard > 1 || !fault) TerminateProcess(GetCurrentProcess(), 3);
    return EXCEPTION_CONTINUE_SEARCH;
}
static void fault_in(BOOL table) {
    BYTE *p = functions();
    RF *t = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    entries(t, 0, 4);
    B(RtlAddFunctionTable, RF *, DWORD, U)(t, 4, (U)p);
    AddVectoredExceptionHandler(1, count_faults);
    VirtualProtect(table ? (P)t : (P)(p + INFO_AT), 1, PAGE_NOACCESS, &old);
    ((void (*)(void))p)();
}
static void unreadable(void) {
    DWORD table = ends_with("bad_table"), info = ends_with("bad_info");
    SAY(table == STATUS_ACCESS_VIOLATION, "exit code %#lx", table), check(table == STATUS_ACCESS_VIOLATION, "fault.bad-table-heard-once");
    SAY(info == STATUS_ACCESS_VIOLATION, "exit code %#lx", info), check(info == STATUS_ACCESS_VIOLATION, "fault.bad-info-heard-once");
}
#endif

// ------------------------------------------------------- vectored handlers
#define MINE 0xE0000042
static char order[64];
static int at_order, does;
static P handle[3], added;
static LONG note(EXCEPTION_POINTERS *e, char c) {
    if (e->ExceptionRecord->ExceptionCode == MINE && at_order < 60) order[at_order++] = c;
    return EXCEPTION_CONTINUE_SEARCH;
}
static LONG CALLBACK late(EXCEPTION_POINTERS *e) { return note(e, 'L'); }
static LONG CALLBACK second(EXCEPTION_POINTERS *e) { return note(e, '2'); }
static LONG CALLBACK third(EXCEPTION_POINTERS *e) { return note(e, '3'); }
static LONG CALLBACK changes(EXCEPTION_POINTERS *e) {
    note(e, '1');
    if (does == 'r') RemoveVectoredExceptionHandler(handle[1]);
    if (does == 's') RemoveVectoredExceptionHandler(handle[0]);
    if (does == 'f') added = AddVectoredExceptionHandler(1, late);
    return EXCEPTION_CONTINUE_SEARCH;
}
/// An exception's handlers are the list as it is when the one before has returned: a handler
/// may rely on not being called once it is taken out, for its DLL may be gone.
static void vectored(void) {
    static const struct { int does; const char *what, *order; } asks[] = {
        {'-', "vectored.order", "123"}, {'r', "vectored.removed-is-not-called", "13"}, {'s', "vectored.removes-itself", "123"},
        {'f', "vectored.added-in-front-is-not-called", "123"}};
    for (int i = 0; i < 4; i++) {
        handle[0] = AddVectoredExceptionHandler(0, changes), handle[1] = AddVectoredExceptionHandler(0, second), handle[2] = AddVectoredExceptionHandler(0, third);
        does = asks[i].does, at_order = 0;
        memset(order, 0, sizeof order);
        CAUGHT(RaiseException(MINE, 0, 0, NULL));
        BOOL ok = !strcmp(order, asks[i].order);
        SAY(ok, "%s", order), check(ok, asks[i].what);
        for (int k = 0; k < 3; k++) RemoveVectoredExceptionHandler(handle[k]);
    }
    RemoveVectoredExceptionHandler(added);
    static P many[300];
    int n = 0, gone = 0;
    while (n < 300 && (many[n] = AddVectoredExceptionHandler(0, late))) n++;
    at_order = 0;
    CAUGHT(RaiseException(MINE, 0, 0, NULL));
    for (int i = 0; i < n; i++) gone += RemoveVectoredExceptionHandler(many[i]) != 0;
    SAY(n == 300 && gone == 300, "%d added, %d removed", n, gone), check(n == 300 && gone == 300 && at_order == 60, "vectored.300-handlers");
}
/// Handlers come and go on two threads while two others raise.
static LONG CALLBACK goes_on(EXCEPTION_POINTERS *e) { return e->ExceptionRecord->ExceptionCode == MINE ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH; }
static DWORD WINAPI adder(P arg) {
    while (!stop) {
        P a = AddVectoredExceptionHandler(1, second), b = AddVectoredExceptionHandler(0, third);
        if (!RemoveVectoredExceptionHandler(a) || !RemoveVectoredExceptionHandler(b)) return 1;
    }
    return 0;
}
static DWORD WINAPI raiser(P arg) {
    while (!stop) RaiseException(MINE, 0, 0, NULL), InterlockedIncrement(&looked);
    return 0;
}
static void vectored_race(void) {
    AddVectoredExceptionHandler(0, goes_on);
    HANDLE h[4];
    DWORD code = 0;
    for (int i = 0; i < 4; i++) h[i] = start(i < 2 ? adder : raiser, NULL);
    Sleep(2000);
    stop = 1;
    for (int i = 0; i < 4; i++) {
        DWORD c = 1;
        if (ends(h[i], 10000)) GetExitCodeThread(h[i], &c);
        code |= c;
    }
    check(!code && looked > 8, "vectored.handlers-come-and-go");
}

// ------------------------------------------------------- contexts
static DWORD WINAPI sleeps(P arg) { Sleep(INFINITE); return 0; }
static void contexts(void) {
    P none = no_page();
    HANDLE me = GetCurrentThread(), other = start(sleeps, NULL), bad = (HANDLE)0x7778;
    CONTEXT c = {.ContextFlags = CONTEXT_FULL}, *fixed = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    EXCEPTION_RECORD r = {MINE};
    DWORD old;
    *fixed = c;
    VirtualProtect(fixed, 8192, PAGE_READONLY, &old);
    ANSWERS("context.get.no-place", 0, STATUS_ACCESS_VIOLATION, ST(NtGetContextThread, HANDLE, P)(me, none));
    ANSWERS("context.get.read-only", 0, STATUS_ACCESS_VIOLATION, ST(NtGetContextThread, HANDLE, P)(me, fixed));
    ANSWERS("context.get.null", 0, STATUS_ACCESS_VIOLATION, ST(NtGetContextThread, HANDLE, P)(me, NULL));
    ANSWERS("context.get.other.no-place", 0, STATUS_ACCESS_VIOLATION, ST(NtGetContextThread, HANDLE, P)(other, none));
    ANSWERS("context.get.no-thread", 0, 0xC0000008, ST(NtGetContextThread, HANDLE, P)(bad, none));
    ANSWERS("context.set.none", 0, STATUS_ACCESS_VIOLATION, ST(NtSetContextThread, HANDLE, P)(me, none));
    ANSWERS("context.set.other.none", 0, STATUS_ACCESS_VIOLATION, ST(NtSetContextThread, HANDLE, P)(other, none));
    ANSWERS("context.get", 0, 0, ST(NtGetContextThread, HANDLE, P)(me, &c));
    ANSWERS("continue.none", 0, STATUS_ACCESS_VIOLATION, ST(NtContinue, P, BYTE)(none, 0));
    ANSWERS("raise.no-record", 0, STATUS_ACCESS_VIOLATION, ST(NtRaiseException, P, P, BYTE)(none, &c, 1));
    ANSWERS("raise.no-context", 0, STATUS_ACCESS_VIOLATION, ST(NtRaiseException, P, P, BYTE)(&r, none, 1));
}
/// A context that ends behind the parts that the flags name.
static void copies(void) {
    static __declspec(align(64)) BYTE whole[2048];
    CONTEXT *w = (P)whole;
#ifdef _WIN64
    SIZE_T size = offsetof(CONTEXT, FltSave);
#else
    SIZE_T size = offsetof(CONTEXT, ExtendedRegisters);
#endif
    CONTEXT *part = (P)at_end((size + 63) & ~(SIZE_T)63);
    w->ContextFlags = part->ContextFlags = ARCH | 3;
    ANSWERS("copy.short-source", 0, 0, ST(RtlCopyContext, P, DWORD, P)(w, ARCH | 3, part));
    ANSWERS("copy.short-target", 0, 0, ST(RtlCopyContext, P, DWORD, P)(part, ARCH | 3, w));
}

#ifndef _WIN64
/// Registrations that name each other: the search for a handler ends, and so does the process.
static int passes;
static EXCEPTION_DISPOSITION pass(EXCEPTION_RECORD *e, void *frame, CONTEXT *c, void *d) {
    if (++passes == 1000) TerminateProcess(GetCurrentProcess(), 1);
    return ExceptionContinueSearch;
}
static void ring(void) {
    struct frame32 a = {.handler = pass}, b = {.next = &a, .handler = pass};
    a.next = &b;
    __writefsdword(0, (DWORD)&a);
    RaiseException(MINE, 0, 0, NULL);
}
static void rings(void) {
    DWORD code = ends_with("ring");
    SAY(code == MINE, "exit code %#lx", code), check(code == MINE, "chain.ring-ends");
}
#endif

/// While one thread loads and frees a DLL, the others find the program's own code: an
/// exception that comes then is dispatched as any other.
static volatile LONG lost;
static DWORD WINAPI finder(P arg) {
    P base;
    while (!stop) {
        for (int i = 0; i < 1000; i++) {
            if (!F(RtlPcToFileHeader, P, P)((P)check, &base)) InterlockedIncrement(&lost), stop = 1;
#ifdef _WIN64
            if (!look((BYTE *)check + 8)) InterlockedIncrement(&lost), stop = 1;
#endif
        }
        InterlockedIncrement(&looked);
    }
    return 0;
}
static DWORD WINAPI loader(P arg) {
    while (!stop) FreeLibrary(LoadLibraryA("version.dll"));
    return 0;
}
static void loads(void) {
    HANDLE h[9];
    stop = looked = 0;
    for (int i = 0; i < 9; i++) h[i] = start(i ? finder : loader, NULL);
    for (DWORD t = GetTickCount(); !stop && GetTickCount() - t < 10000;) Sleep(10);
    stop = 1;
    for (int i = 0; i < 9; i++) ends(h[i], 10000);
    SAY(!lost && looked > 8, "%ld lost, %ld looks", lost, looked), check(!lost && looked > 8, "load.code-is-found");
}

#ifdef _WIN64
/// The same, for sure: the table of images as a thread leaves it that writes it and gets no
/// processor for a while (its third word is odd meanwhile). Here nobody else writes it.
static DWORD WINAPI finds(P found) { return *(P *)found = look((BYTE *)check + 8), 0; }
static void load_held(void) {
    volatile LONG *table = (volatile LONG *)nt("KiUserInvertedFunctionTable");
    P found = NULL;
    HANDLE h = CreateThread(NULL, 0, finds, &found, CREATE_SUSPENDED, NULL);
    table[2]++;
    ResumeThread(h);
    ends(h, 100);
    table[2]++;
    check(ends(h, 10000) && found, "load.code-is-found-later");
}
#endif

static const Part parts[] = {
#ifdef _WIN64
    {"tables", tables}, {"grows", grows}, {"unwinds", unwinds}, {"other_thread", other_thread},
    {"deletes", deletes, TRUE}, {"adds_own", adds_own, TRUE}, {"unreadable", unreadable, TRUE},
    {"load_held", load_held, TRUE},
#else
    {"rings", rings},
#endif
    {"vectored", vectored}, {"vectored_race", vectored_race}, {"contexts", contexts}, {"copies", copies}, {"loads", loads},
};
int main(int argc, char **argv) {
#ifdef _WIN64
    if (argc == 3 && !strncmp(argv[2], "bad_", 4)) fault_in(!strcmp(argv[2], "bad_table"));
#else
    if (argc == 3 && !strcmp(argv[2], "ring")) ring();
#endif
    return run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
}
