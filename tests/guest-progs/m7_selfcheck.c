// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M7: what the pinned Wine (11.20) does differently from Windows, checked
// by the program itself (D49): STATUS_NONCONTINUABLE_EXCEPTION chains the
// exception that was continued, and the vectored continue handlers run
// after a vectored or a frame handler continues an exception (Wine never
// calls them). A division fault with a nonzero divisor (INT_MIN / -1, a
// quotient too large) is STATUS_INTEGER_OVERFLOW, a zero divisor
// STATUS_INTEGER_DIVIDE_BY_ZERO (Wine reports the latter for both, D85).
// Also debug registers (D1656, m11_debug_registers), and another running
// thread's context (D1106). Also RtlVirtualUnwind's context pointers (the step
// 7 audit's §D unit 7: the winnt.h layout, not a native observation). Also
// the dynamic function tables a program sees through
// RtlGetFunctionTableListHead (the step 7 audit's §D unit 8: phnt's
// DYNAMIC_FUNCTION_TABLE layout, not a native observation). It
// prints "FAIL <check>" for each
// check that does not hold and exits with the number of failures. The
// case has `oracle = no`.

#include "k32.h"

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static DWORD chained_code, chained_flags, outer_flags;

static int continue_only(EXCEPTION_POINTERS *ep, DWORD c) {
    return ep->ExceptionRecord->ExceptionCode == c ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH;
}

static int note_chain(EXCEPTION_POINTERS *ep) {
    EXCEPTION_RECORD *r = ep->ExceptionRecord;
    outer_flags = r->ExceptionFlags;
    if (r->ExceptionRecord) {
        chained_code = r->ExceptionRecord->ExceptionCode;
        chained_flags = r->ExceptionRecord->ExceptionFlags;
    }
    return EXCEPTION_EXECUTE_HANDLER;
}

static int vectored_calls, continue_calls;
static DWORD continue_code;

static LONG CALLBACK vectored(EXCEPTION_POINTERS *ep) {
    vectored_calls++;
    return ep->ExceptionRecord->ExceptionCode == 0xE0000001 ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH;
}

static LONG CALLBACK on_continue(EXCEPTION_POINTERS *ep) {
    continue_calls++;
    continue_code = ep->ExceptionRecord->ExceptionCode;
    return EXCEPTION_CONTINUE_SEARCH;
}

// Each division faults with #DE in its own function, with the divisor in
// a register or in memory.
__attribute__((noinline)) static void idiv_reg32(int n, int d) {
    __asm__ volatile("cltd\n\tidivl %1" : "+a"(n) : "r"(d) : "edx");
}

__attribute__((noinline)) static void idiv_mem64(long long n, volatile long long *d) {
    __asm__ volatile("cqto\n\tidivq %1" : "+a"(n) : "m"(*d) : "rdx");
}

// EDX:EAX = 1:0 over d: the quotient does not fit in 32 bits for d = 1.
__attribute__((noinline)) static void div_reg32_wide(unsigned d) {
    __asm__ volatile("movl $1, %%edx\n\txorl %%eax, %%eax\n\tdivl %0" : : "r"(d) : "eax", "edx");
}

// div cl: only the low byte of ECX is the divisor.
__attribute__((noinline)) static void div_cl(unsigned ecx) {
    __asm__ volatile("movl $7, %%eax\n\tdivb %%cl" : : "c"(ecx) : "eax");
}

__attribute__((noinline)) static void idiv_mem32(int n, volatile int *d) {
    __asm__ volatile("cltd\n\tidivl %1" : "+a"(n) : "m"(*d) : "edx");
}

static volatile long long minus_one64 = -1;
static volatile int zero32;

static DWORD division_fault(int which) {
    DWORD code = 0;
    __try {
        switch (which) {
        case 0: idiv_reg32((int)0x80000000, -1); break;
        case 1: idiv_mem64((long long)0x8000000000000000ull, &minus_one64); break;
        case 2: div_reg32_wide(1); break;
        case 3: div_cl(0x100); break;
        case 4: idiv_mem32(7, &zero32); break;
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        code = GetExceptionCode();
    }
    return code;
}

// RtlVirtualUnwind's ContextPointers (the step 7 audit's §D unit 7): the
// KNONVOLATILE_CONTEXT_POINTERS layout is winnt.h's (IntegerContext[3] is
// Rbx, FloatingContext[6] is Xmm6), and each slot of a register the
// function saved points at the value the unwound context took. The
// layout is the SDK's and the pointers are the documented contract; this
// is not a native observation.
static int rbx_slot_found, rbx_slot_matches, xmm6_slot_found, xmm6_slot_matches;

__attribute__((noinline)) static void saves_nonvolatiles(void) {
    // The clobbers make the prologue save RBX and XMM6.
    __asm__ volatile("" ::: "rbx", "xmm6");
    CONTEXT c;
    RtlCaptureContext(&c);
    DWORD64 base = 0;
    PRUNTIME_FUNCTION f = RtlLookupFunctionEntry(c.Rip, &base, 0);
    if (!f)
        return;
    KNONVOLATILE_CONTEXT_POINTERS p;
    for (unsigned i = 0; i < sizeof p; i++)
        ((char *)&p)[i] = 0;
    void *data = 0;
    DWORD64 frame = 0;
    RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, c.Rip, f, &c, &data, &frame, &p);
    rbx_slot_found = p.IntegerContext[3] != 0;
    rbx_slot_matches = rbx_slot_found && *p.IntegerContext[3] == c.Rbx;
    xmm6_slot_found = p.FloatingContext[6] != 0;
    xmm6_slot_matches = xmm6_slot_found && p.FloatingContext[6]->Low == c.Xmm6.Low &&
                        p.FloatingContext[6]->High == c.Xmm6.High;
}

// DYNAMIC_FUNCTION_TABLE (x64) as phnt's ntrtl.h lays it out: what a
// program walking the list RtlGetFunctionTableListHead returns reads. The
// layout is phnt's and minwine's tree nodes are its own choice (D683 item
// 7: it keeps no tree, so they stay zero); this is not a native
// observation.
typedef struct {
    LIST_ENTRY ListEntry;
    PRUNTIME_FUNCTION FunctionTable;
    LARGE_INTEGER TimeStamp;
    DWORD64 MinimumAddress;
    DWORD64 MaximumAddress;
    DWORD64 BaseAddress;
    PGET_RUNTIME_FUNCTION_CALLBACK Callback;
    PVOID Context;
    PWSTR OutOfProcessCallbackDll;
    DWORD Type; // FUNCTION_TABLE_TYPE: RF_SORTED 0, RF_UNSORTED 1, RF_CALLBACK 2
    ULONG EntryCount;
    ULONG_PTR TreeNodeMin[3]; // RTL_BALANCED_NODE
    ULONG_PTR TreeNodeMax[3];
} DYN_TABLE;
_Static_assert(sizeof(DYN_TABLE) == 0x88, "DYNAMIC_FUNCTION_TABLE is 0x88 bytes");
_Static_assert(__builtin_offsetof(DYN_TABLE, Type) == 0x50, "Type at 0x50");
_Static_assert(__builtin_offsetof(DYN_TABLE, TreeNodeMax) == 0x70, "TreeNodeMax at 0x70");

// Two entries out of address order (an unsorted table), and a growable
// table's room, sorted: one entry at first, then two, then five, which is more
// than the maximum it is given.
static RUNTIME_FUNCTION unsorted_entries[2] = {{0x200, 0x280, 0x800}, {0x100, 0x180, 0x810}};
static RUNTIME_FUNCTION growable_entries[5] = {
    {0x100, 0x140, 0x800}, {0x140, 0x1C0, 0x810}, {0x1C0, 0x200, 0x800}, {0x200, 0x240, 0x800}, {0x240, 0x280, 0x800}};
static RUNTIME_FUNCTION callback_entry = {0x100, 0x180, 0x800};

static PRUNTIME_FUNCTION CALLBACK table_callback(DWORD64 pc, PVOID context) {
    (void)pc;
    return context;
}

static DYN_TABLE *find_table(LIST_ENTRY *head, void *function_table) {
    for (LIST_ENTRY *e = head->Flink; e != head; e = e->Flink)
        if (((DYN_TABLE *)e)->FunctionTable == function_table)
            return (DYN_TABLE *)e;
    return 0;
}

static int tree_nodes_zero(const DYN_TABLE *t) {
    for (int i = 0; i < 3; i++)
        if (t->TreeNodeMin[i] || t->TreeNodeMax[i])
            return 0;
    return 1;
}

static void dynamic_function_tables(void) {
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    LIST_ENTRY *(NTAPI * list_head)(void) = (void *)GetProcAddress(nt, "RtlGetFunctionTableListHead");
    DWORD(NTAPI * add_growable)(PVOID *, PRUNTIME_FUNCTION, DWORD, DWORD, ULONG_PTR, ULONG_PTR) =
        (void *)GetProcAddress(nt, "RtlAddGrowableFunctionTable");
    VOID(NTAPI * grow)(PVOID, DWORD) = (void *)GetProcAddress(nt, "RtlGrowFunctionTable");
    VOID(NTAPI * delete_growable)(PVOID) = (void *)GetProcAddress(nt, "RtlDeleteGrowableFunctionTable");
    expect("dynamic tables: the ntdll exports", list_head && add_growable && grow && delete_growable);
    if (!(list_head && add_growable && grow && delete_growable))
        return;
    char *base = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    char *cb_base = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    char *g_base = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    LIST_ENTRY *head = list_head();

    RtlAddFunctionTable(unsorted_entries, 2, (DWORD64)base);
    DWORD64 cb_id = (DWORD64)cb_base | 3;
    RtlInstallFunctionTableCallback(cb_id, (DWORD64)cb_base, 0x400, table_callback, &callback_entry, L"x.dll");
    PVOID growable = 0;
    DWORD status = add_growable(&growable, growable_entries, 1, 4, (ULONG_PTR)g_base, (ULONG_PTR)g_base + 0x400);
    expect("growable table: added", status == 0 && growable);

    DYN_TABLE *u = find_table(head, unsorted_entries);
    expect("dynamic tables: the unsorted table is listed", u != 0);
    if (u) {
        expect("unsorted table: Type RF_UNSORTED", u->Type == 1);
        expect("unsorted table: EntryCount", u->EntryCount == 2);
        expect("unsorted table: BaseAddress", u->BaseAddress == (DWORD64)base);
        expect("unsorted table: the range its entries cover",
               u->MinimumAddress == (DWORD64)base + 0x100 && u->MaximumAddress == (DWORD64)base + 0x280);
        expect("unsorted table: no callback", u->Callback == 0 && u->Context == 0);
        expect("unsorted table: minwine's tree nodes stay zero", tree_nodes_zero(u));
        expect("unsorted table: linked both ways", u->ListEntry.Flink->Blink == &u->ListEntry &&
                                                        u->ListEntry.Blink->Flink == &u->ListEntry);
    }
    DYN_TABLE *c = find_table(head, (void *)cb_id);
    expect("dynamic tables: the callback table is listed", c != 0);
    if (c) {
        expect("callback table: Type RF_CALLBACK", c->Type == 2);
        expect("callback table: the range",
               c->MinimumAddress == (DWORD64)cb_base && c->MaximumAddress == (DWORD64)cb_base + 0x400);
        expect("callback table: Callback and Context",
               c->Callback == table_callback && c->Context == &callback_entry);
        expect("callback table: OutOfProcessCallbackDll", c->OutOfProcessCallbackDll != 0 &&
                                                              c->OutOfProcessCallbackDll[0] == L'x');
        expect("callback table: minwine's tree nodes stay zero", tree_nodes_zero(c));
    }
    DYN_TABLE *g = find_table(head, growable_entries);
    expect("dynamic tables: the growable table is listed", g != 0);
    if (g) {
        expect("growable table: the handle is the listed table", (void *)g == growable);
        expect("growable table: Type RF_SORTED", g->Type == 0);
        expect("growable table: the range given",
               g->MinimumAddress == (DWORD64)g_base && g->MaximumAddress == (DWORD64)g_base + 0x400 &&
                   g->BaseAddress == (DWORD64)g_base);
        expect("growable table: EntryCount", g->EntryCount == 1);
        expect("growable table: minwine's tree nodes stay zero", tree_nodes_zero(g));
        expect("growable table: the last on the list", g->ListEntry.Flink == head && head->Blink == &g->ListEntry);
    }
    DWORD64 found_base = 0;
    expect("growable table: the second entry not yet found",
           RtlLookupFunctionEntry((DWORD64)g_base + 0x150, &found_base, 0) == 0);
    grow(growable, 2);
    expect("growable table: grown", g && g->EntryCount == 2);
    expect("growable table: the second entry found",
           RtlLookupFunctionEntry((DWORD64)g_base + 0x150, &found_base, 0) == &growable_entries[1] &&
               found_base == (DWORD64)g_base);
    // What Windows does here is native run A48's (D1431, docs/m11-evidence/typed/A48).
    grow(growable, 5);
    expect("growable table: past its maximum", g && g->EntryCount == 5);
    expect("growable table: an entry past its maximum found",
           RtlLookupFunctionEntry((DWORD64)g_base + 0x250, &found_base, 0) == &growable_entries[4]);
    DWORD raised = 0;
    __try {
        grow(growable, 1);
    } __except (raised = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    expect("growable table: fewer entries raise", raised == 0xC000000D);
    expect("growable table: never shrunk", g && g->EntryCount == 5);
    expect("unsorted table: an entry found",
           RtlLookupFunctionEntry((DWORD64)base + 0x110, &found_base, 0) == &unsorted_entries[1]);

    expect("RtlDeleteFunctionTable takes a growable table too", RtlDeleteFunctionTable(growable_entries));
    expect("growable table: gone", !find_table(head, growable_entries));
    add_growable(&growable, growable_entries, 1, 4, (ULONG_PTR)g_base, (ULONG_PTR)g_base + 0x400);
    delete_growable(growable);
    expect("growable table: gone again", !find_table(head, growable_entries));
    RtlDeleteFunctionTable((PRUNTIME_FUNCTION)cb_id);
    RtlDeleteFunctionTable(unsorted_entries);
    expect("dynamic tables: none left listed", !find_table(head, unsorted_entries) && !find_table(head, (void *)cb_id) &&
                                                   !find_table(head, growable_entries));
    VirtualFree(g_base, 0, MEM_RELEASE);
    VirtualFree(cb_base, 0, MEM_RELEASE);
    VirtualFree(base, 0, MEM_RELEASE);
}

static volatile LONG idle_started;

/// Runs guest code until the event `p` is set.
static DWORD WINAPI idle(LPVOID p) {
    InterlockedExchange(&idle_started, 1);
    WaitForSingleObject((HANDLE)p, INFINITE);
    return 0;
}

int entry(void) {
    // Continuing a noncontinuable exception.
    DWORD code = 0;
    __try {
        __try {
            RaiseException(0xE0000005, EXCEPTION_NONCONTINUABLE, 0, 0);
        } __except (continue_only(GetExceptionInformation(), 0xE0000005)) {
        }
    } __except (note_chain(GetExceptionInformation())) {
        code = GetExceptionCode();
    }
    expect("noncontinuable: STATUS_NONCONTINUABLE_EXCEPTION", code == STATUS_NONCONTINUABLE_EXCEPTION);
    expect("noncontinuable: itself noncontinuable", outer_flags & EXCEPTION_NONCONTINUABLE);
    expect("noncontinuable: chains the original", chained_code == 0xE0000005);
    expect("noncontinuable: the original's flags", chained_flags & EXCEPTION_NONCONTINUABLE);

    // Continue handlers.
    void *v = AddVectoredExceptionHandler(0, vectored);
    void *c = AddVectoredContinueHandler(0, on_continue);
    RaiseException(0xE0000001, 0, 0, 0);
    expect("continue handler after a vectored handler continues", continue_calls == 1 && continue_code == 0xE0000001);
    __try {
        RaiseException(0xE0000002, 0, 0, 0);
    } __except (continue_only(GetExceptionInformation(), 0xE0000002)) {
    }
    expect("continue handler after a frame filter continues", continue_calls == 2 && continue_code == 0xE0000002);
    __try {
        RaiseException(0xE0000003, 0, 0, 0);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    expect("no continue handler for a handled exception", continue_calls == 2);
    expect("vectored handler saw every exception", vectored_calls == 3);
    RemoveVectoredContinueHandler(c);
    RemoveVectoredExceptionHandler(v);

    // Division faults: Linux reports both kinds as a divide error.
    expect("INT_MIN / -1 in a register: integer overflow", division_fault(0) == EXCEPTION_INT_OVERFLOW);
    expect("INT64_MIN / -1 in memory: integer overflow", division_fault(1) == EXCEPTION_INT_OVERFLOW);
    expect("unsigned quotient too large: integer overflow", division_fault(2) == EXCEPTION_INT_OVERFLOW);
    expect("zero byte divisor: divide by zero", division_fault(3) == EXCEPTION_INT_DIVIDE_BY_ZERO);
    expect("zero divisor in memory: divide by zero", division_fault(4) == EXCEPTION_INT_DIVIDE_BY_ZERO);

    // Where RtlVirtualUnwind found the saved registers.
    saves_nonvolatiles();
    expect("context pointers: Rbx's slot filled", rbx_slot_found);
    expect("context pointers: Rbx's slot holds the unwound Rbx", rbx_slot_matches);
    expect("context pointers: Xmm6's slot filled", xmm6_slot_found);
    expect("context pointers: Xmm6's slot holds the unwound Xmm6", xmm6_slot_matches);

    dynamic_function_tables();

    // Another running thread's context (D1106, m11_k32_suspend); one that has
    // not started is m11_start_context's (D792).
    HANDLE go = CreateEventW(0, TRUE, FALSE, 0);
    HANDLE t = CreateThread(0, 0, idle, go, 0, 0);
    while (!idle_started)
        Sleep(1);
    CONTEXT ctx;
    ctx.ContextFlags = CONTEXT_FULL;
    expect("another thread's context", SuspendThread(t) == 0 && GetThreadContext(t, &ctx) && ctx.Rip && ctx.Rsp);
    expect("setting another thread's context", SetThreadContext(t, &ctx) && ResumeThread(t) == 1);
    SetEvent(go);
    expect("the thread ends", WaitForSingleObject(t, 10000) == WAIT_OBJECT_0);
    CloseHandle(t);
    CloseHandle(go);

    // Debug registers read as zero, and as they were set. A host that refuses
    // hardware breakpoints changes none and says so (D1656).
    ctx.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    ctx.Dr0 = 1;
    expect("debug registers read", GetThreadContext(GetCurrentThread(), &ctx));
    expect("debug registers read as zero", ctx.Dr0 == 0 && ctx.Dr7 == 0);
    ctx.Dr0 = 0x1000;
    ctx.Dr7 = 1;
    SetLastError(0);
    int set = SetThreadContext(GetCurrentThread(), &ctx);
    expect("setting a debug register", set || GetLastError() == ERROR_NOT_SUPPORTED);
    ctx.Dr0 = ctx.Dr7 = 2;
    expect("debug registers read again", GetThreadContext(GetCurrentThread(), &ctx));
    expect("debug registers read as set", set ? ctx.Dr0 == 0x1000 && ctx.Dr7 == 1 : ctx.Dr0 == 0 && ctx.Dr7 == 0);
    ctx.Dr0 = ctx.Dr7 = 0;
    expect("clearing the debug registers", SetThreadContext(GetCurrentThread(), &ctx));

    out(failures ? "m7 selfcheck: failures\n" : "m7 selfcheck: ok\n");
    return failures;
}
