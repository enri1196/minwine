// level: crt
// cflags: -fms-extensions -Wno-unused-function
//
// M11, D1431: what Windows answers when a function table, an exception's record or
// context, a vectored handler's list or an extended context is bad, changes, or goes
// away while it is used. Observation only: it prints no addresses. Each part runs in a
// process of its own, since some of them end it.
#include <stddef.h>

#include "m11_ntdll_parts.h"

typedef void *P;
typedef ULONG_PTR U;
#define F(name, ...) ((U(NTAPI *)(__VA_ARGS__))nt(#name))
#define ST(name, ...) ((ULONG(NTAPI *)(__VA_ARGS__))nt(#name))
#define B(name, ...) ((BYTE(NTAPI *)(__VA_ARGS__))nt(#name))

static volatile U got;
/// `call`, and what came of it: its answer, or the exception it raised.
#define ASK(what, call)                                                         \
    do {                                                                        \
        got = 0;                                                                \
        CAUGHT(got = (U)(call));                                                \
        if (raised) printf("%s raises %#lx\n", what, raised);                   \
        else printf("%s gives %#llx\n", what, (unsigned long long)got);         \
        fflush(stdout);                                                         \
    } while (0)
#define ASK_BOOL(what, call) ASK(what, (call) != 0)
#define WRITTEN(what, place, was) printf("  %s %s\n", what, (place) == (was) ? "is as it was" : "is written"), fflush(stdout)

static BYTE *at_end(SIZE_T n) {
    SIZE_T room = (n + 4095) & ~(SIZE_T)4095;
    BYTE *p = VirtualAlloc(NULL, room + 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(p + room, 4096, PAGE_NOACCESS, &old);
    return p + room - n;
}
static void *read_only(const void *from, SIZE_T n) {
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    if (from) memcpy(p, from, n);
    VirtualProtect(p, 8192, PAGE_READONLY, &old);
    return p;
}

#ifdef _WIN64
// ------------------------------------------------------- function tables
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
static U look(BYTE *pc, U *base) { return F(RtlLookupFunctionEntry, U, U *, P)((U)pc, base, NULL); }
static void find(const char *what, BYTE *pc, BYTE *base_of, RF *t) {
    U base = 0x77, e = 0;
    CAUGHT(e = look(pc, &base));
    if (raised) printf("%s raises %#lx\n", what, raised);
    else printf("%s: entry %lld, base %s\n", what, e ? (long long)((RF *)e - t) : -1LL, base == (U)base_of ? "of the table" : base == 0x77 ? "not written" : base ? "another" : "0");
    fflush(stdout);
}

static void tables(void) {
    BYTE *p = functions();
    RF t[8];
    P g = (P)0x77;
    entries(t, 0, 8);
    ASK("add.no-entries", B(RtlAddFunctionTable, RF *, DWORD, U)(t, 0, (U)p));
    find("add.no-entries.lookup", p + 4, p, t);
    ASK("delete.no-entries", B(RtlDeleteFunctionTable, RF *)(t));
    ASK("add.null", B(RtlAddFunctionTable, RF *, DWORD, U)(NULL, 0, (U)p));
    ASK("delete.null", B(RtlDeleteFunctionTable, RF *)(NULL));
    ASK("add.null-one", B(RtlAddFunctionTable, RF *, DWORD, U)(NULL, 1, (U)p));
    ASK("delete.unknown", B(RtlDeleteFunctionTable, RF *)(t));
    // An unsorted table; two tables for one code.
    RF u[3] = {t[5], t[1], t[3]};
    ASK("add.unsorted", B(RtlAddFunctionTable, RF *, DWORD, U)(u, 3, (U)p));
    find("unsorted.first", p + 5 * 16 + 4, p, u), find("unsorted.last", p + 3 * 16 + 4, p, u), find("unsorted.gap", p + 2 * 16 + 4, p, u);
    ASK("add.second", B(RtlAddFunctionTable, RF *, DWORD, U)(t, 8, (U)p));
    find("two-tables", p + 3 * 16 + 4, p, u);
    find("two-tables.gap-of-the-first", p + 2 * 16 + 4, p, t);
    ASK("add.twice", B(RtlAddFunctionTable, RF *, DWORD, U)(t, 8, (U)p));
    ASK("delete.once", B(RtlDeleteFunctionTable, RF *)(t));
    ASK("delete.twice", B(RtlDeleteFunctionTable, RF *)(t));
    ASK("delete.thrice", B(RtlDeleteFunctionTable, RF *)(t));
    ASK("delete.unsorted", B(RtlDeleteFunctionTable, RF *)(u));
    // Growable tables.
    ASK("growable.no-entries", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(&g, t, 0, 8, (U)p, (U)p + 0x9000));
    printf("  handle %s\n", g == (P)0x77 ? "not written" : g ? "given" : "NULL");
    find("growable.empty", p + 4, p, t);
    if (g && g != (P)0x77) {
        ASK("grow.4", (F(RtlGrowFunctionTable, P, DWORD)(g, 4), 0));
        find("grow.4.last", p + 3 * 16 + 4, p, t), find("grow.4.behind", p + 4 * 16 + 4, p, t);
        ASK("grow.2", (F(RtlGrowFunctionTable, P, DWORD)(g, 2), 0));
        find("grow.2.third", p + 2 * 16 + 4, p, t);
        ASK("delete-as-plain", B(RtlDeleteFunctionTable, RF *)(t));
        find("delete-as-plain.lookup", p + 4, p, t);
    }
    g = (P)0x77;
    ASK("growable.count-over-maximum", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(&g, t, 8, 4, (U)p, (U)p + 0x9000));
    WRITTEN("handle", g, (P)0x77);
    ASK("growable.maximum-0", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(&g, t, 0, 0, (U)p, (U)p + 0x9000));
    WRITTEN("handle", g, (P)0x77);
    ASK("growable.empty-range", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(&g, t, 1, 8, (U)p, (U)p));
    WRITTEN("handle", g, (P)0x77);
    ASK("callback.bits", B(RtlInstallFunctionTableCallback, U, U, DWORD, P, P, P)((U)p, (U)p, 0x9000, (P)1, NULL, NULL));
    ASK("callback.no-function", B(RtlInstallFunctionTableCallback, U, U, DWORD, P, P, P)((U)p | 3, (U)p, 0x9000, NULL, NULL, NULL));
    ASK("callback.delete", B(RtlDeleteFunctionTable, U)((U)p | 3));
}

static void grow_over(void) {
    BYTE *p = functions();
    RF t[8];
    P g = NULL;
    entries(t, 0, 8);
    ASK("growable.2-of-4", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(&g, t, 2, 4, (U)p, (U)p + 0x9000));
    ASK("grow.over-maximum", (F(RtlGrowFunctionTable, P, DWORD)(g, 6), 0));
    find("grow.over-maximum.sixth", p + 5 * 16 + 4, p, t);
    ASK("growable.delete", (F(RtlDeleteGrowableFunctionTable, P)(g), 0));
    find("growable.deleted", p + 4, p, t);
}

/// Entries, or places for an answer, that cannot be read or written.
static void bad_tables(void) {
    BYTE *p = functions(), *q = functions(), *r = functions();
    RF *none = no_page(), *half = (RF *)at_end(4 * sizeof(RF));
    P g = (P)0x77, *fixed = read_only(NULL, 0);
    entries(half, 0, 4);
    ASK("bad.add", B(RtlAddFunctionTable, RF *, DWORD, U)(none, 2, (U)p));
    find("bad.add.lookup", p + 4, p, none);
    ASK("bad.add.half", B(RtlAddFunctionTable, RF *, DWORD, U)(half, 8, (U)p));
    find("bad.add.half.lookup", p + 4, p, half);
    ASK("bad.delete.half", B(RtlDeleteFunctionTable, RF *)(half));
    ASK("bad.growable.half", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(&g, half, 4, 8, (U)q, (U)q + 0x9000));
    WRITTEN("handle", g, (P)0x77);
    if (g && g != (P)0x77) {
        ASK("bad.grow", (F(RtlGrowFunctionTable, P, DWORD)(g, 8), 0));
        find("bad.grow.lookup.first", q + 4, q, half);
        ASK("bad.growable.delete", (F(RtlDeleteGrowableFunctionTable, P)(g), 0));
    }
    entries(half, 0, 4);
    ASK("bad.growable.place", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(fixed, half, 4, 8, (U)r, (U)r + 0x9000));
    find("bad.growable.place.lookup", r + 4, r, half);
    ASK("bad.growable.null-place", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(NULL, half, 4, 8, (U)r, (U)r + 0x9000));
    ASK("bad.lookup.base", (look(r + 4, (P)fixed), 0));
    ASK("bad.lookup.null-base", (look(r + 4, NULL), 0));
    DWORD length = 0x77;
    U base = 0x77;
    ASK_BOOL("lookup-table.none", F(RtlLookupFunctionTable, U, U *, DWORD *)((U)r + 0x10000000, &base, &length));
    printf("  base %#llx, length %#lx\n", (unsigned long long)base, length);
}

static DWORD WINAPI add_one(P arg) {
    static RF t[1];
    entries(t, 0, 1);
    B(RtlAddFunctionTable, RF *, DWORD, U)(t, 1, (U)arg);
    return 0;
}
/// Is the list of tables free, after a table that could not be read was added, grown or asked for?
static void after(const char *what) {
    HANDLE h = start(add_one, functions());
    printf("%s: the list is %s\n", what, ends(h, 5000) ? "free" : "locked"), fflush(stdout);
}
static void unreadable(void) {
    BYTE *p = functions();
    RF *t = (RF *)VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    entries(t, 0, 4);
    ASK("gone.add", B(RtlAddFunctionTable, RF *, DWORD, U)(t, 4, (U)p));
    VirtualProtect(t, 1, PAGE_NOACCESS, &old);
    find("gone.lookup", p + 4, p, t);
    after("gone.lookup");
    ASK("gone.delete", B(RtlDeleteFunctionTable, RF *)(t));
}
static LONG CALLBACK count_faults(EXCEPTION_POINTERS *e) {
    static int n;
    if (e->ExceptionRecord->ExceptionCode != STATUS_ACCESS_VIOLATION) return EXCEPTION_CONTINUE_SEARCH;
    n++;
    if (n < 4) printf("  exception %d: reads %s\n", n, e->ExceptionRecord->ExceptionInformation[1] ? "the table" : "NULL"), fflush(stdout);
    if (n == 40) printf("  no end\n"), fflush(stdout), TerminateProcess(GetCurrentProcess(), 0);
    return EXCEPTION_CONTINUE_SEARCH;
}
/// A fault in generated code whose table, or whose unwind information, cannot be read.
static void unreadable_fault(BOOL table) {
    BYTE *p = functions();
    RF *t = (RF *)VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    entries(t, 0, 4);
    B(RtlAddFunctionTable, RF *, DWORD, U)(t, 4, (U)p);
    AddVectoredExceptionHandler(1, count_faults);
    VirtualProtect(table ? (P)t : (P)(p + INFO_AT), 1, PAGE_NOACCESS, &old);
    ASK("fault", (((void (*)(void))p)(), 0));
    after("fault");
}
static void unreadable_table(void) { unreadable_fault(TRUE); }
static void unreadable_info(void) { unreadable_fault(FALSE); }

// ------------------------------------------------------- virtual unwinding
static HANDLE waiting;
static DWORD WINAPI sleeper(P arg) { SetEvent(waiting); for (;;) Sleep(1000); return 0; }

static void unwinds(void) {
    BYTE *p = functions();
    RF f = {0, 16, INFO_AT};
    U stack[16] = {0}, frame = 0x77, base;
    P data = (P)0x77;
    CONTEXT c = {0};
    for (int i = 0; i < 16; i++) stack[i] = 0x1000 + i;
    // Unwind data that no table names, with a stack that is the program's own memory.
    U *heap = HeapAlloc(GetProcessHeap(), 0, sizeof stack);
    memcpy(heap, stack, sizeof stack);
    c.Rsp = (U)heap;
    ASK_BOOL("unwind.private", F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, (U)p, (U)p + 4, &f, &c, &data, &frame, NULL));
    printf("  rip %#llx, rsp %+lld, frame %+lld\n", c.Rip, (long long)(c.Rsp - (U)heap), frame == 0x77 ? -1LL : (long long)(frame - (U)heap));
    // A stack that cannot be read.
    U *none = no_page();
    c.Rsp = (U)none, c.Rip = 0x77, frame = 0x77, data = (P)0x77;
    ASK_BOOL("unwind.no-stack", F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, (U)p, (U)p + 4, &f, &c, &data, &frame, NULL));
    printf("  rip %#llx, rsp %+lld, frame %s, data %s\n", c.Rip, (long long)(c.Rsp - (U)none), frame == 0x77 ? "not written" : "written", data == (P)0x77 ? "not written" : "written");
    // An entry, and unwind information, that cannot be read.
    ASK_BOOL("unwind.no-entry", F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, (U)p, (U)p + 4, (P)none, &c, &data, &frame, NULL));
    ASK_BOOL("unwind.no-context", F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, (U)p, (U)p + 4, &f, (P)none, &data, &frame, NULL));
    c.Rsp = (U)heap;
    ASK_BOOL("unwind.no-places", F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, (U)p, (U)p + 4, &f, &c, (P)none, (P)none, NULL));
    // Another thread's stack.
    waiting = event(FALSE);
    HANDLE h = start(sleeper, NULL);
    WaitForSingleObject(waiting, 5000), Sleep(100);
    SuspendThread(h);
    c.ContextFlags = CONTEXT_FULL;
    printf("other-thread.context %s\n", GetThreadContext(h, &c) ? "yes" : "no");
    int n = 0;
    BOOL ours = FALSE;
    for (; n < 64 && c.Rip; n++) {
        U rsp = c.Rsp;
        RF *e = (RF *)look((BYTE *)c.Rip, &base);
        ours |= base == (U)GetModuleHandleA(NULL);
        if (e) F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, base, c.Rip, e, &c, &data, &frame, NULL);
        else c.Rip = *(U *)c.Rsp, c.Rsp += 8;
        if (c.Rsp <= rsp) break;
    }
    printf("other-thread: the walk passes the thread's function %s and ends %s\n", ours ? "yes" : "no", !c.Rip ? "at the thread's start" : "before");
    ResumeThread(h);
}

/// Arguments of RtlAddGrowableFunctionTable that make no sense, each in a process of its own.
static void growable(const char *what, DWORD count, DWORD most, DWORD range) {
    BYTE *p = functions();
    RF t[8];
    P g = (P)0x77;
    entries(t, 0, 8);
    ASK(what, ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(&g, t, count, most, (U)p, (U)p + range));
    WRITTEN("handle", g, (P)0x77);
    find("  lookup", p + 4, p, t);
}
static void grow_args1(void) { growable("growable.count-over-maximum", 8, 4, 0x9000); }
static void grow_args2(void) { growable("growable.maximum-0", 0, 0, 0x9000); }
static void grow_args3(void) { growable("growable.empty-range", 1, 8, 0); }
static void grow_args4(void) {
    BYTE *r = functions();
    static RF t[8];
    P *fixed = read_only(NULL, 0);
    entries(t, 0, 8);
    ASK("growable.bad-place", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(fixed, t, 4, 8, (U)r, (U)r + 0x9000));
    find("growable.bad-place.lookup", r + 4, r, t);
    ASK("lookup.bad-base", (look(r + 4, (P)fixed), 0));
    ASK("lookup.null-base", (look(r + 4, NULL), 0));
    DWORD length = 0x77;
    U base = 0x77;
    ASK_BOOL("lookup-table.none", F(RtlLookupFunctionTable, U, U *, DWORD *)((U)r + 0x10000000, &base, &length));
    printf("  base %s, length %#lx\n", base == 0x77 ? "not written" : base ? "another" : "0", length);
    ASK_BOOL("lookup-table.no-places", F(RtlLookupFunctionTable, U, U *, DWORD *)((U)grow_args4, (U *)fixed, (DWORD *)fixed));
}
static void grow_args5(void) {
    BYTE *r = functions();
    RF t[8];
    entries(t, 0, 8);
    ASK("growable.null-place", ST(RtlAddGrowableFunctionTable, P *, RF *, DWORD, DWORD, U, U)(NULL, t, 4, 8, (U)r, (U)r + 0x9000));
    find("growable.null-place.lookup", r + 4, r, t);
}
static void grow_args6(void) {
    BYTE *p = functions();
    ASK("callback.bits", B(RtlInstallFunctionTableCallback, U, U, DWORD, P, P, P)((U)p, (U)p, 0x9000, (P)1, NULL, NULL));
    ASK("callback.no-function", B(RtlInstallFunctionTableCallback, U, U, DWORD, P, P, P)((U)p | 3, (U)p, 0x9000, NULL, NULL, NULL));
    ASK("callback.delete", B(RtlDeleteFunctionTable, U)((U)p | 3));
}

/// Unwind information that makes no sense, and RtlVirtualUnwind2's places.
static void bad_info(void) {
    static const BYTE bad[][12] = {{3, 4, 1, 0, 4, 0x42}, {0, 4, 1, 0, 4, 0x42}, {1, 4, 1, 0, 4, 7}, {1, 4, 1, 0, 4, 1}, {1, 4, 1, 0, 4, 3}, {1, 4, 0xFE, 0, 4, 0x42}};
    static const char *const what[] = {"unwind.version-3", "unwind.version-0", "unwind.opcode-7", "unwind.too-few-codes", "unwind.frame-without-register", "unwind.zero-codes"};
    BYTE *p = functions();
    RF f = {0, 16, INFO_AT};
    U *stack = VirtualAlloc(NULL, 0x20000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), frame;
    P data;
    CONTEXT c;
    for (int i = 0; i < 6; i++) {
        memset(&c, 0, sizeof c), memset(p + INFO_AT, 0, 1024), memcpy(p + INFO_AT, bad[i], 12);
        c.Rsp = (U)stack, c.Rip = 0x77, frame = 0x77, data = (P)0x77;
        ASK_BOOL(what[i], F(RtlVirtualUnwind, DWORD, U, U, RF *, CONTEXT *, P *, U *, P)(0, (U)p, (U)p + 5, &f, &c, &data, &frame, NULL));
        printf("  rip %#llx, rsp %+lld, frame %s\n", c.Rip, (long long)(c.Rsp - (U)stack), frame == 0x77 ? "not written" : "written");
    }
}
static void unwind2(void) {
    typedef ULONG(NTAPI *V2)(DWORD, U, U, RF *, CONTEXT *, BOOLEAN *, P *, U *, P, U *, U *, P *, DWORD);
    V2 v = (V2)nt("RtlVirtualUnwind2");
    if (!v) { printf("no RtlVirtualUnwind2\n"); return; }
    BYTE *p = functions();
    RF f = {0, 16, INFO_AT};
    U stack[16] = {0}, frame = 0x77, *none = no_page();
    P data = (P)0x77, h = (P)0x77;
    CONTEXT c = {0};
#define GO(what, sp, m, d, e, hh)                                                                  \
    c.Rsp = (U)(sp), c.Rip = 0x77;                                                                  \
    ASK(what, v(0, (U)p, (U)p + 4, &f, &c, m, d, e, NULL, NULL, NULL, hh, 0));                      \
    printf("  rip %s\n", c.Rip == 0x77 ? "is as it was" : "is written")
    GO("unwind2", stack, NULL, &data, &frame, &h);
    GO("unwind2.no-stack", none, NULL, &data, &frame, &h);
    GO("unwind2.no-data", stack, NULL, (P)none, &frame, &h);
    GO("unwind2.no-frame", stack, NULL, &data, none, &h);
    GO("unwind2.no-handler", stack, NULL, &data, &frame, (P)none);
    GO("unwind2.null-places", stack, NULL, NULL, NULL, NULL);
}

static void walks(void) {
    P frames[8] = {0}, *none = no_page();
    DWORD hash = 0x77;
    ASK("backtrace.bad-place", F(RtlCaptureStackBackTrace, DWORD, DWORD, P, DWORD *)(0, 4, none, &hash) & 0xFFFF);
    ASK("backtrace.bad-hash", F(RtlCaptureStackBackTrace, DWORD, DWORD, P, DWORD *)(0, 1, frames, (P)none) & 0xFFFF);
    ASK("backtrace.null", F(RtlCaptureStackBackTrace, DWORD, DWORD, P, DWORD *)(0, 1, NULL, NULL) & 0xFFFF);
    ASK("backtrace.none", F(RtlCaptureStackBackTrace, DWORD, DWORD, P, DWORD *)(0, 0, frames, &hash) & 0xFFFF);
    printf("  hash %#lx\n", hash);
    ASK("chain.bad-place", ST(RtlWalkFrameChain, P, DWORD, DWORD)(none, 4, 0));
    ASK("chain.none", ST(RtlWalkFrameChain, P, DWORD, DWORD)(frames, 0, 0));
}
#endif

// ------------------------------------------------------- images
static void images(void) {
    P none = no_page(), base = (P)0x77;
    ASK_BOOL("header.bad-place", F(RtlPcToFileHeader, P, P)((P)images, none));
    ASK_BOOL("header.null-place", F(RtlPcToFileHeader, P, P)((P)images, NULL));
    ASK_BOOL("header.no-image", F(RtlPcToFileHeader, P, P)(&base, &base));
    printf("  base %s\n", base ? "not NULL" : "NULL");
}

// ------------------------------------------------------- vectored handlers
static P handle[4];
static char order[64];
static int at_order;
static P added;
static void note(char c) { if (at_order < 60) order[at_order++] = c; }
static int does;
#define MINE 0xE0000042
static LONG CALLBACK late(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode == MINE) note('L'); return EXCEPTION_CONTINUE_SEARCH; }
static LONG CALLBACK first(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != MINE) return EXCEPTION_CONTINUE_SEARCH;
    note('1');
    if (does == 1) note(RemoveVectoredExceptionHandler(handle[1]) ? 'r' : 'x');
    if (does == 2) added = AddVectoredExceptionHandler(0, late), note(added ? 'a' : 'x');
    if (does == 3) note(RemoveVectoredExceptionHandler(handle[0]) ? 'r' : 'x');
    if (does == 4) added = AddVectoredExceptionHandler(1, late), note(added ? 'a' : 'x');
    return EXCEPTION_CONTINUE_SEARCH;
}
static LONG CALLBACK second(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode == MINE) note('2'); return EXCEPTION_CONTINUE_SEARCH; }
static LONG CALLBACK third(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != MINE) return EXCEPTION_CONTINUE_SEARCH;
    note('3');
    return EXCEPTION_CONTINUE_EXECUTION;
}
static LONG CALLBACK goes_on(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode == MINE) note('c'); return EXCEPTION_CONTINUE_SEARCH; }

static void vectored(void) {
    static const char *const what[] = {"plain", "remove-the-next", "add-at-the-end", "remove-itself", "add-at-the-front"};
    P cont = AddVectoredContinueHandler(1, goes_on);
    for (does = 0; does < 5; does++) {
        handle[0] = AddVectoredExceptionHandler(0, first), handle[1] = AddVectoredExceptionHandler(0, second), handle[2] = AddVectoredExceptionHandler(0, third);
        at_order = 0, added = NULL;
        memset(order, 0, sizeof order);
        RaiseException(MINE, 0, 0, NULL);
        printf("vectored.%s: %s\n", what[does], order);
        at_order = 0, does += 100;
        memset(order, 0, sizeof order);
        RaiseException(MINE, 0, 0, NULL);
        does -= 100;
        printf("  the next exception: %s\n", order);
        for (int i = 0; i < 3; i++) RemoveVectoredExceptionHandler(handle[i]);
        if (added) RemoveVectoredExceptionHandler(added);
    }
    P h = AddVectoredExceptionHandler(0, late);
    ASK("vectored.remove-from-the-other-list", RemoveVectoredContinueHandler(h));
    ASK("vectored.remove", RemoveVectoredExceptionHandler(h));
    ASK("vectored.remove-null", RemoveVectoredExceptionHandler(NULL));
    ASK("vectored.remove-no-handle", RemoveVectoredExceptionHandler(&h));
    RemoveVectoredContinueHandler(cont);
    ASK_BOOL("vectored.null-handler", h = AddVectoredExceptionHandler(0, NULL));
    ASK("vectored.remove-null-handler", RemoveVectoredExceptionHandler(h));
    int n = 0;
    while (n < 300 && AddVectoredExceptionHandler(0, late)) n++;
    printf("vectored.many: %d of 300\n", n);
}

/// A handler that the first of three adds at the end, when none of them ends the search.
static LONG CALLBACK last(EXCEPTION_POINTERS *e) { if (e->ExceptionRecord->ExceptionCode == MINE) note('3'); return EXCEPTION_CONTINUE_SEARCH; }
static void vectored_end(void) {
    for (does = 2; does <= 4; does += 2) {
        P a = AddVectoredExceptionHandler(0, first), b = AddVectoredExceptionHandler(0, second), c = AddVectoredExceptionHandler(0, last);
        at_order = 0;
        memset(order, 0, sizeof order);
        CAUGHT(RaiseException(MINE, 0, 0, NULL));
        printf("vectored.add-at-the-%s: %s\n", does == 2 ? "end" : "front", order);
        RemoveVectoredExceptionHandler(a), RemoveVectoredExceptionHandler(b), RemoveVectoredExceptionHandler(c), RemoveVectoredExceptionHandler(added);
    }
}

/// A handler that is taken out while it runs on another thread.
static HANDLE in_handler, go_on, removed;
static LONG CALLBACK stays(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode != MINE) return EXCEPTION_CONTINUE_SEARCH;
    SetEvent(in_handler), WaitForSingleObject(go_on, 20000);
    return EXCEPTION_CONTINUE_EXECUTION;
}
static DWORD WINAPI raiser(P arg) { RaiseException(MINE, 0, 0, NULL); return 0; }
static DWORD WINAPI remover(P h) { return RemoveVectoredExceptionHandler(h); }
static void vectored_wait(void) {
    in_handler = event(FALSE), go_on = event(FALSE), removed = event(FALSE);
    P h = AddVectoredExceptionHandler(1, stays);
    HANDLE a = start(raiser, NULL);
    WaitForSingleObject(in_handler, 10000);
    HANDLE b = start(remover, h);
    printf("vectored.remove-while-it-runs: %s\n", ends(b, 1000) ? "does not wait" : "waits");
    SetEvent(go_on);
    printf("  the handler's thread %s\n", ends(a, 10000) ? "ends" : "stands");
    ends(b, 10000);
    DWORD r = 0x77;
    GetExitCodeThread(b, &r);
    printf("  removed: %lu\n", r);
}

// ------------------------------------------------------- contexts and records
static DWORD WINAPI sleeps(P arg) { Sleep(INFINITE); return 0; }
static void contexts(void) {
    P none = no_page();
    HANDLE h = start(sleeps, NULL);
    CONTEXT *fixed = NULL, c;
    memset(&c, 0, sizeof c);
    c.ContextFlags = CONTEXT_FULL;
    fixed = read_only(&c, sizeof c);
    Sleep(50);
    ASK("get.self.no-place", ST(NtGetContextThread, HANDLE, P)(GetCurrentThread(), none));
    ASK("get.self.read-only", ST(NtGetContextThread, HANDLE, P)(GetCurrentThread(), fixed));
    ASK("get.self.null", ST(NtGetContextThread, HANDLE, P)(GetCurrentThread(), NULL));
    ASK("get.other.no-place", ST(NtGetContextThread, HANDLE, P)(h, none));
    ASK("get.other.read-only", ST(NtGetContextThread, HANDLE, P)(h, fixed));
    ASK("get.bad-handle.no-place", ST(NtGetContextThread, HANDLE, P)((HANDLE)0x7778, none));
    ASK("set.self.no-context", ST(NtSetContextThread, HANDLE, P)(GetCurrentThread(), none));
    ASK("set.self.null", ST(NtSetContextThread, HANDLE, P)(GetCurrentThread(), NULL));
    ASK("set.other.no-context", ST(NtSetContextThread, HANDLE, P)(h, none));
    ASK("continue.no-context", ST(NtContinue, P, BYTE)(none, 0));
    ASK("continue.null", ST(NtContinue, P, BYTE)(NULL, 0));
    EXCEPTION_RECORD r = {MINE};
    ASK("raise.no-record", ST(NtRaiseException, P, P, BYTE)(none, &c, 1));
    ASK("raise.no-context", ST(NtRaiseException, P, P, BYTE)(&r, none, 1));
}
static void raise_record(void) {
    P none = no_page();
    EXCEPTION_RECORD r = {MINE}, *fixed = read_only(&r, sizeof r);
    ASK("rtl-raise.no-record", (F(RtlRaiseException, P)(none), 0));
    ASK("rtl-raise.read-only-record", (F(RtlRaiseException, P)(fixed), 0));
}
static void raise_many(void) {
    EXCEPTION_RECORD r = {MINE};
    r.NumberParameters = 16;
    ASK("rtl-raise.16-parameters", (F(RtlRaiseException, P)(&r), 0));
}

/// What a copy takes and what it leaves, by which bytes of the target change.
static void copy_of(const char *what, DWORD to_flags, DWORD flags, BYTE to, BYTE from) {
    static __declspec(align(64)) BYTE d[2048], s[2048];
    memset(d, to, sizeof d), memset(s, from, sizeof s);
    CONTEXT *dc = (P)d, *sc = (P)s;
    dc->ContextFlags = to_flags, sc->ContextFlags = flags;
    ASK(what, ST(RtlCopyContext, P, DWORD, P)(dc, flags, sc));
    printf("  flags %#lx; changed:", dc->ContextFlags);
    dc->ContextFlags = 0;
    memset(&dc->ContextFlags, to, 4);
    for (int i = 0, in = 0; i <= (int)sizeof d; i++) {
        int now = i < (int)sizeof d && d[i] != to;
        if (now != in) printf(now ? " %#x" : "-%#x", i), in = now;
    }
    printf("\n");
}
#ifdef _WIN64
#define ARCH 0x100000
#else
#define ARCH 0x10000
#endif
static void copies(void) {
    copy_of("copy.control", ARCH | 0xF, ARCH | 1, 0xCC, 0x11);
    copy_of("copy.integer", ARCH | 0xF, ARCH | 2, 0xCC, 0x11);
    copy_of("copy.segments", ARCH | 0xF, ARCH | 4, 0xCC, 0x11);
    copy_of("copy.floating", ARCH | 0xF, ARCH | 8, 0xCC, 0x11);
    copy_of("copy.debug", ARCH | 0x1F, ARCH | 0x10, 0xCC, 0x11);
    copy_of("copy.all", ARCH | 0x1F, ARCH | 0x1F, 0xCC, 0x11);
    copy_of("copy.not-in-the-target", ARCH | 1, ARCH | 3, 0xCC, 0x11);
    copy_of("copy.none", ARCH | 0xF, ARCH, 0xCC, 0x11);
    copy_of("copy.other-architecture", ARCH | 0xF, 0x400000 | 1, 0xCC, 0x11);
    // Contexts that end after the parts that the flags name.
    static __declspec(align(64)) BYTE whole[2048];
    CONTEXT *w = (P)whole;
    SIZE_T size = offsetof(CONTEXT, ContextFlags) + 4 + 64;
#ifdef _WIN64
    size = offsetof(CONTEXT, FltSave);
#else
    size = offsetof(CONTEXT, ExtendedRegisters);
#endif
    size = (size + 63) & ~(SIZE_T)63;
    CONTEXT *part = (P)at_end(size);
    memset(part, 0, size);
    w->ContextFlags = part->ContextFlags = ARCH | 3;
    ASK("copy.short-source", ST(RtlCopyContext, P, DWORD, P)(w, ARCH | 3, part));
    ASK("copy.short-target", ST(RtlCopyContext, P, DWORD, P)(part, ARCH | 3, w));
    P none = no_page();
    ASK("copy.no-source", ST(RtlCopyContext, P, DWORD, P)(w, ARCH | 3, none));
    ASK("copy.no-target", ST(RtlCopyContext, P, DWORD, P)(none, ARCH | 3, w));
}

static void extended(void) {
    static __declspec(align(64)) BYTE buffer[4096];
    P none = no_page(), e = (P)0x77;
    DWORD length = 0x77, size = 0x77;
    U mask = 0x77;
    ASK("length.no-place", ST(RtlGetExtendedContextLength, DWORD, P)(ARCH | 0xF, none));
    ASK("length", ST(RtlGetExtendedContextLength, DWORD, P)(ARCH | 0xF, &length));
    printf("  length %#lx\n", length);
    length = 0x77;
    ASK("length.bad-flags", ST(RtlGetExtendedContextLength, DWORD, P)(0x1, &length));
    printf("  length %#lx\n", length);
    ASK("initialize.no-buffer", ST(RtlInitializeExtendedContext, P, DWORD, P)(none, ARCH | 0xF, &e));
    WRITTEN("context", e, (P)0x77);
    ASK("initialize.no-place", ST(RtlInitializeExtendedContext, P, DWORD, P)(buffer, ARCH | 0xF, none));
    e = (P)0x77;
    ASK("initialize.bad-flags", ST(RtlInitializeExtendedContext, P, DWORD, P)(buffer, 1, &e));
    WRITTEN("context", e, (P)0x77);
    ASK("initialize", ST(RtlInitializeExtendedContext, P, DWORD, P)(buffer, ARCH | 0xF, &e));
    ASK_BOOL("legacy", F(RtlLocateLegacyContext, P, DWORD *)(e, &size));
    printf("  length %#lx\n", size);
    ASK_BOOL("legacy.no-place", F(RtlLocateLegacyContext, P, DWORD *)(e, NULL));
    ASK_BOOL("legacy.bad-place", F(RtlLocateLegacyContext, P, DWORD *)(e, none));
    ASK_BOOL("legacy.no-context", F(RtlLocateLegacyContext, P, DWORD *)(none, &size));
    size = 0x77;
    ASK_BOOL("feature.0", F(RtlLocateExtendedFeature, P, DWORD, DWORD *)(e, 0, &size));
    printf("  length %#lx\n", size), size = 0x77;
    ASK_BOOL("feature.1", F(RtlLocateExtendedFeature, P, DWORD, DWORD *)(e, 1, &size));
    printf("  length %#lx\n", size), size = 0x77;
    ASK_BOOL("feature.2", F(RtlLocateExtendedFeature, P, DWORD, DWORD *)(e, 2, &size));
    printf("  length %#lx\n", size);
    ASK_BOOL("feature.no-context", F(RtlLocateExtendedFeature, P, DWORD, DWORD *)(none, 1, &size));
    ASK("mask", ((ULONGLONG(NTAPI *)(P))nt("RtlGetExtendedFeaturesMask"))(e) != 0);
    ASK("mask.no-context", ((ULONGLONG(NTAPI *)(P))nt("RtlGetExtendedFeaturesMask"))(none) != 0);
    ASK("mask.set.no-context", (((void(NTAPI *)(P, ULONGLONG))nt("RtlSetExtendedFeaturesMask"))(none, 4), 0));
    ASK("copy-extended.no-source", ST(RtlCopyExtendedContext, P, DWORD, P)(e, ARCH | 3, none));
    ASK("copy-extended.no-target", ST(RtlCopyExtendedContext, P, DWORD, P)(none, ARCH | 3, e));
    ASK("copy-extended", ST(RtlCopyExtendedContext, P, DWORD, P)(e, ARCH | 3, e));
    (void)mask;
}

// ------------------------------------------------------- the thread's frames
static void frames_of_teb(void) {
    P none = no_page();
    struct { ULONG flags; P previous, context; } f = {0};
    ASK("frame.push.bad", (F(RtlPushFrame, P)(none), 0));
    ASK_BOOL("frame.after-bad", F(RtlGetFrame, void)());
    F(RtlPushFrame, P)(&f);
    ASK("frame.pop.bad", (F(RtlPopFrame, P)(none), 0));
    printf("  the first is ours: %s\n", F(RtlGetFrame, void)() == (U)&f ? "yes" : "no");
    F(RtlPopFrame, P)(&f);
    ASK("jump-target.no-place", ST(RtlGuardCheckLongJumpTarget, P, DWORD, P)((P)images, 0, none));
}

#ifndef _WIN64
// ------------------------------------------------------- the registrations of a thread
static struct frame32 ring[2];
static int passes;
static EXCEPTION_DISPOSITION pass(EXCEPTION_RECORD *e, void *frame, CONTEXT *c, void *d) {
    if (++passes < 4) printf("  handler call %d\n", passes), fflush(stdout);
    if (passes == 1000) printf("  no end\n"), fflush(stdout), TerminateProcess(GetCurrentProcess(), 0);
    return ExceptionContinueSearch;
}
static void chain_ring(void) {
    struct frame32 a, b;
    a.next = &b, a.handler = pass, b.next = &a, b.handler = pass;
    __writefsdword(0, (DWORD)&a);
    RaiseException(MINE, 0, 0, NULL);
    printf("chain.ring: continues\n");
}
/// A registration below the one that it names, and one above.
static struct frame32 *put(struct frame32 *at, P next) { at->next = next, at->handler = pass; return at; }
static void chain_order(BOOL up) {
    struct frame32 f[4], *outer = (P)__readfsdword(0);
    // Up: 0, 1, 2, as compilers have them. Down: 2, 1, 0.
    put(&f[up ? 2 : 0], outer), put(&f[1], &f[up ? 2 : 0]), put(&f[up ? 0 : 2], &f[1]);
    __writefsdword(0, (DWORD)&f[up ? 0 : 2]);
    RaiseException(MINE, 0, 0, NULL);
    printf("chain.order: continues\n");
}
static void chain_up(void) { chain_order(TRUE); }
static void chain_down(void) { chain_order(FALSE); }
static void chain_self(void) {
    struct frame32 a;
    put(&a, &a);
    __writefsdword(0, (DWORD)&a);
    RaiseException(MINE, 0, 0, NULL);
    printf("chain.self: continues\n");
}
static void walks(void) {
    P frames[8] = {0}, *none = no_page();
    DWORD hash = 0x77;
    ASK("backtrace.bad-place", F(RtlCaptureStackBackTrace, DWORD, DWORD, P, DWORD *)(0, 4, none, &hash) & 0xFFFF);
    ASK("backtrace.bad-hash", F(RtlCaptureStackBackTrace, DWORD, DWORD, P, DWORD *)(0, 1, frames, (P)none) & 0xFFFF);
    ASK("backtrace.none", F(RtlCaptureStackBackTrace, DWORD, DWORD, P, DWORD *)(0, 0, frames, &hash) & 0xFFFF);
    printf("  hash %#lx\n", hash);
    ASK("chain.bad-place", ST(RtlWalkFrameChain, P, DWORD, DWORD)(none, 4, 0));
    ASK("chain.none", ST(RtlWalkFrameChain, P, DWORD, DWORD)(frames, 0, 0));
}
static void chain_bad(void) {
    struct frame32 a;
    a.next = no_page(), a.handler = pass;
    __writefsdword(0, (DWORD)&a);
    RaiseException(MINE, 0, 0, NULL);
    printf("chain.bad: continues\n");
}
static void chain_outside(void) {
    struct frame32 *a = (P)HeapAlloc(GetProcessHeap(), 0, sizeof *a);
    a->next = (P)__readfsdword(0), a->handler = pass;
    __writefsdword(0, (DWORD)a);
    RaiseException(MINE, 0, 0, NULL);
    printf("chain.outside: continues\n");
}
#endif

static const Part parts[] = {
#ifdef _WIN64
    {"tables", tables}, {"grow_over", grow_over}, {"bad_tables", bad_tables}, {"unreadable", unreadable}, {"unreadable_table", unreadable_table},
    {"unreadable_info", unreadable_info}, {"unwinds", unwinds}, {"walks", walks},
    {"grow_args1", grow_args1}, {"grow_args2", grow_args2}, {"grow_args3", grow_args3}, {"grow_args4", grow_args4}, {"grow_args5", grow_args5},
    {"grow_args6", grow_args6}, {"bad_info", bad_info}, {"unwind2", unwind2},
#else
    {"chain_ring", chain_ring}, {"chain_self", chain_self}, {"chain_up", chain_up}, {"chain_down", chain_down}, {"walks", walks}, {"chain_bad", chain_bad}, {"chain_outside", chain_outside},
#endif
    {"images", images}, {"vectored", vectored}, {"vectored_end", vectored_end}, {"vectored_wait", vectored_wait}, {"contexts", contexts}, {"raise_record", raise_record},
    {"raise_many", raise_many}, {"copies", copies}, {"extended", extended}, {"frames_of_teb", frames_of_teb},
};
int main(int argc, char **argv) { return run_parts(parts, sizeof parts / sizeof *parts, argc, argv); }
