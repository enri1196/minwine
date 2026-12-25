// arch: x86
// level: crt
// link: dbghelp
//
// Observation only, no pass or fail: what Windows answers where D1190 to D1193
// infer. Run it as a 32-bit program on 64-bit Windows. Every section runs in a
// child of its own, since some end it; each line is written at once. It prints
// distances and comparisons, no addresses. m11_wow64_context_probe64.c is the
// 64-bit side and needs this program beside it.
//
//   start        the registers of a thread created suspended (D1191)
//   parts        flags words, parts, alignment (D1190)
//   running      EFLAGS and segments of a thread in 32-bit code
//   call         a thread in a system call: what a get says, and which set
//                registers arrive, with the same EIP and with another (D1192)
//   direct       NtGetContextThread with a CONTEXT that is not there or not aligned
//   xstate       lengths, CONTEXT_EX, masks and places (D1192)
//   icb          the instrumentation callback's forms (D1192)
//   icb-regs     the registers it is entered with, and what the TEB has of the
//                interrupted code (D1253); its child never goes on from there
//   icb-go-ecx, icb-go-teb  a callback that goes on at ECX, or where the TEB
//                fields that public write-ups name say
//   dump         a minidump's system and thread streams (D1193)
//   wait         a waiter's context changed, and the wake-ups after it (D1218)
//   wait-ended   the same, the thread ended before it goes on
//   flag-...     AC, NT and ID over a call and in a get (D1219)
//   odd          flags words and selectors no program needs (D1190)
//
// Native run 51756426351 answered start to xstate and dump (D1250 to D1254).
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
#include <dbghelp.h>
#include "m11_context_wait.h"

#define EXT(c, at) (*(DWORD *)&(c)->ExtendedRegisters[at])
#define SELF ((HANDLE)-1)
#define U(x) ((unsigned long)(x))

static void *nt(const char *name) {
    void *f = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), name);
    if (!f)
        printf("%s is missing\n", name);
    return f;
}

static void *k(const char *name) {
    void *f = (void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), name);
    if (!f)
        printf("%s is missing\n", name);
    return f;
}

typedef LONG(NTAPI *context_t)(HANDLE, CONTEXT *);

static DWORD WINAPI spin(void *arg) {
    volatile LONG *go = arg;
    __asm__ volatile("movl $0x11223344, %%esi\n"
                     "movl $1, 4(%0)\n"
                     "1: cmpl $0, (%0)\n"
                     "je 1b\n"
                     :
                     : "b"(go)
                     : "esi", "memory", "cc");
    return 0;
}

static NT_TIB *tib_of(HANDLE t) {
    struct {
        LONG status;
        NT_TIB *teb;
        DWORD rest[5];
    } b = {0};
    LONG(NTAPI * q)(HANDLE, ULONG, void *, ULONG, ULONG *) = nt("NtQueryInformationThread");
    q(t, 0, &b, sizeof b, NULL);
    return b.teb;
}

static void print_flags(const char *what, CONTEXT *c) {
    printf("%s: flags %#lx eflags %#lx cs %#lx ss %#lx ds %#lx es %#lx fs %#lx gs %#lx\n", what, c->ContextFlags, c->EFlags,
           c->SegCs & 0xFFFF, c->SegSs & 0xFFFF, c->SegDs & 0xFFFF, c->SegEs & 0xFFFF, c->SegFs & 0xFFFF, c->SegGs & 0xFFFF);
}

static void start(void) {
    static volatile LONG go[2];
    HANDLE t = CreateThread(NULL, 0, spin, (void *)go, CREATE_SUSPENDED, NULL);
    CONTEXT c = {.ContextFlags = CONTEXT_ALL};
    printf("get %d error %lu\n", GetThreadContext(t, &c), GetLastError());
    NT_TIB *tib = tib_of(t);
    DWORD base = (DWORD)tib->StackBase;
    printf("base-esp %lu ebp %#lx ecx %#lx edx %#lx esi %#lx edi %#lx\n", base - c.Esp, c.Ebp, c.Ecx, c.Edx, c.Esi, c.Edi);
    printf("eip is RtlUserThreadStart %d, eax the routine %d, ebx the argument %d\n",
           c.Eip == (DWORD)nt("RtlUserThreadStart"), c.Eax == (DWORD)spin, c.Ebx == (DWORD)go);
    print_flags("start", &c);
    printf("x87 cw %#lx sw %#lx tag %#lx data-selector %#lx, fxsave cw %#lx mxcsr %#lx mask %#lx\n", c.FloatSave.ControlWord,
           c.FloatSave.StatusWord, c.FloatSave.TagWord, c.FloatSave.DataSelector, EXT(&c, 0) & 0xFFFF, EXT(&c, 24), EXT(&c, 28));
    printf("dr %#lx %#lx %#lx\n", c.Dr0, c.Dr6, c.Dr7);
    // What lies on its stack already, as offsets from ESP.
    for (DWORD *p = (DWORD *)c.Esp; p < (DWORD *)base; p++)
        if (*p)
            printf("stack esp+%lu is not 0\n", (DWORD)p - c.Esp);
    go[0] = 1;
    ResumeThread(t);
    WaitForSingleObject(t, 5000);
}

static void parts(void) {
    static volatile LONG go[2];
    HANDLE t = CreateThread(NULL, 0, spin, (void *)go, 0, NULL);
    while (!go[1])
        Sleep(1);
    SuspendThread(t);
    static const DWORD flags[] = {0,       1,       2,       CONTEXT_i386, CONTEXT_CONTROL, CONTEXT_INTEGER, CONTEXT_FLOATING_POINT,
                                  CONTEXT_EXTENDED_REGISTERS, CONTEXT_DEBUG_REGISTERS, 0x100003, 0x110003, 0x10040, 0x10080, 0x40010003, 0x80010003};
    for (unsigned i = 0; i < sizeof flags / sizeof *flags; i++) {
        CONTEXT c;
        memset(&c, 0xEE, sizeof c);
        c.ContextFlags = flags[i];
        SetLastError(0);
        int ok = GetThreadContext(t, &c);
        printf("get %#lx: %d error %lu flags after %#lx, eip %d ebp %d eax %d fs %d cw %d ext %d dr7 %d\n", flags[i], ok,
               GetLastError(), c.ContextFlags, c.Eip != 0xEEEEEEEE, c.Ebp != 0xEEEEEEEE, c.Eax != 0xEEEEEEEE,
               c.SegFs != 0xEEEEEEEE, c.FloatSave.ControlWord != 0xEEEEEEEE, EXT(&c, 24) != 0xEEEEEEEE, c.Dr7 != 0xEEEEEEEE);
    }
    // Which of the two forms of the x87 and SSE state wins.
    static const DWORD both[] = {CONTEXT_FLOATING_POINT | CONTEXT_EXTENDED_REGISTERS, CONTEXT_FLOATING_POINT, CONTEXT_EXTENDED_REGISTERS};
    for (int i = 0; i < 3; i++) {
        CONTEXT c = {.ContextFlags = both[0]}, d = {.ContextFlags = both[0]};
        GetThreadContext(t, &c);
        c.FloatSave.ControlWord = (c.FloatSave.ControlWord & ~0xFFFF) | 0x37F;
        *(WORD *)c.ExtendedRegisters = 0x77F;
        EXT(&c, 24) = i & 1 ? 0x1F80 : 0x9F80;
        c.ContextFlags = both[i];
        int ok = SetThreadContext(t, &c);
        GetThreadContext(t, &d);
        printf("set %#lx: %d, cw %#lx (FloatSave 0x37f, ExtendedRegisters 0x77f), fxsave cw %#lx mxcsr %#lx\n", both[i], ok,
               d.FloatSave.ControlWord & 0xFFFF, EXT(&d, 0) & 0xFFFF, EXT(&d, 24));
    }
    CONTEXT c = {.ContextFlags = CONTEXT_CONTROL}, d = {.ContextFlags = CONTEXT_CONTROL};
    GetThreadContext(t, &c);
    DWORD was = c.EFlags;
    c.EFlags = 0xFFFFFFFF & ~0x100; // everything but TF
    SetLastError(0);
    int ok = SetThreadContext(t, &c);
    GetThreadContext(t, &d);
    printf("set eflags 0xfffffeff: %d error %lu, reads %#lx\n", ok, GetLastError(), d.EFlags);
    c.EFlags = was;
    c.SegCs = 0x33;
    c.SegSs = 0;
    ok = SetThreadContext(t, &c);
    GetThreadContext(t, &d);
    printf("set cs 0x33 ss 0: %d error %lu, reads %#lx %#lx\n", ok, GetLastError(), d.SegCs, d.SegSs);
    c = (CONTEXT){.ContextFlags = CONTEXT_DEBUG_REGISTERS, .Dr0 = (DWORD)&was, .Dr7 = 0x10001};
    ok = SetThreadContext(t, &c);
    d = (CONTEXT){.ContextFlags = CONTEXT_DEBUG_REGISTERS};
    GetThreadContext(t, &d);
    printf("set dr0 dr7 0x10001: %d error %lu, dr0 kept %d dr6 %#lx dr7 %#lx\n", ok, GetLastError(), d.Dr0 == (DWORD)&was, d.Dr6, d.Dr7);
    c.Dr0 = 0xFFFF0000;
    SetLastError(0);
    ok = SetThreadContext(t, &c);
    printf("set dr0 in kernel addresses: %d error %lu\n", ok, GetLastError());
    TerminateThread(t, 0);
}

static void running(void) {
    static volatile LONG go[2];
    HANDLE t = CreateThread(NULL, 0, spin, (void *)go, 0, NULL);
    while (!go[1])
        Sleep(1);
    CONTEXT c = {.ContextFlags = CONTEXT_ALL};
    printf("not suspended: %d error %lu, esi %d\n", GetThreadContext(t, &c), GetLastError(), c.Esi == 0x11223344);
    SuspendThread(t);
    c = (CONTEXT){.ContextFlags = CONTEXT_ALL};
    GetThreadContext(t, &c);
    print_flags("suspended", &c);
    printf("esi %d ebx %d x87 tag %#lx cw %#lx\n", c.Esi == 0x11223344, c.Ebx == (DWORD)go, c.FloatSave.TagWord, c.FloatSave.ControlWord);
    TerminateThread(t, 0);
}

// One call of NtWaitForSingleObject with marked registers; what comes back.
struct {
    DWORD eax, ecx, edx, ebx, esi, edi, ebp, esp, eflags; // to 32
    DWORD mxcsr;                                          // 36
    BYTE xmm0[16], xmm7[16];                              // 40, 56
    WORD cw, pad;                                         // 72
    volatile LONG landed;                                 // 76
} got;
// Named by the assembly below.
DWORD wait_at, marks[4] = {0x0A0A0A0A, 0x0B0B0B0B, 0x0C0C0C0C, 0x0D0D0D0D};
LARGE_INTEGER timeout = {.QuadPart = -3000000};
HANDLE event;

#define STORE                                                                                                          \
    "movl %eax, _got\n movl %ecx, _got+4\n movl %edx, _got+8\n movl %ebx, _got+12\n movl %esi, _got+16\n"              \
    "movl %edi, _got+20\n movl %ebp, _got+24\n movl %esp, _got+28\n pushfl\n popl _got+32\n stmxcsr _got+36\n"         \
    "movups %xmm0, _got+40\n movups %xmm7, _got+56\n fnstcw _got+72\n"

void marked_wait(void);
void landing(void);
__asm__(".text\n"
        ".globl _marked_wait\n"
        "_marked_wait:\n"
        "    pushl %ebx\n pushl %esi\n pushl %edi\n pushl %ebp\n"
        "    movups _marks, %xmm0\n movups _marks, %xmm7\n"
        "    movl $0x22222222, %ebx\n movl $0x33333333, %esi\n movl $0x44444444, %edi\n movl $0x55555555, %ebp\n"
        "    pushl $_timeout\n pushl $0\n pushl _event\n"
        "    call *_wait_at\n"
        ".globl _after_wait\n"
        "_after_wait:\n" STORE "    popl %ebp\n popl %edi\n popl %esi\n popl %ebx\n"
        "    ret\n"
        ".globl _landing\n"
        "_landing:\n" STORE "    lock incl _got+76\n"
        "    pushl $9\n"
        "    call _ExitThread@4\n");

static DWORD WINAPI in_call(void *arg) {
    (void)arg;
    marked_wait();
    return 0;
}

static void show_got(const char *what) {
    printf("%s: eax %#lx ecx %#lx edx %#lx ebx %#lx esi %#lx edi %#lx ebp %#lx mxcsr %#lx cw %#x xmm0 %#lx xmm7 %#lx landed %ld\n",
           what, got.eax, got.ecx == 0xC1C1C1C1 ? got.ecx : got.ecx != 0, got.edx == 0xD1D1D1D1 ? got.edx : got.edx != 0, got.ebx, got.esi,
           got.edi, got.ebp, got.mxcsr, got.cw, *(DWORD *)got.xmm0, *(DWORD *)got.xmm7, got.landed);
}

static void call(void) {
    wait_at = (DWORD)nt("NtWaitForSingleObject");
    event = CreateEventA(NULL, TRUE, FALSE, NULL);
    for (int i = 0; i < 6; i++) {
        static const char *const names[] = {"untouched",      "read and written back",  "other registers, same eip",
                                            "eax only",       "another eip",            "another eip, signalled"};
        memset((void *)&got, 0, sizeof got);
        ResetEvent(event);
        HANDLE t = CreateThread(NULL, 0, in_call, NULL, 0, NULL);
        Sleep(100);
        CONTEXT c = {.ContextFlags = (CONTEXT_ALL & ~CONTEXT_DEBUG_REGISTERS) | CONTEXT_i386};
        if (i) {
            SuspendThread(t);
            int ok = GetThreadContext(t, &c);
            if (i == 1) {
                HMODULE m = NULL;
                GetModuleHandleExA(6, (char *)c.Eip, &m);
                print_flags("in the call", &c);
                printf("get %d: eip in ntdll %d, eip-stub %ld, eax %#lx ecx!=0 %d edx!=0 %d ebx %#lx esi %#lx edi %#lx ebp %#lx\n", ok,
                       m == GetModuleHandleA("ntdll.dll"), (LONG)(c.Eip - wait_at), c.Eax, c.Ecx != 0, c.Edx != 0, c.Ebx, c.Esi, c.Edi, c.Ebp);
                printf("cw %#lx mxcsr %#lx xmm0 %#lx xmm7 %#lx\n", c.FloatSave.ControlWord & 0xFFFF, EXT(&c, 24), EXT(&c, 160), EXT(&c, 160 + 7 * 16));
                CONTEXT r = {.ContextFlags = 0x40000000 | CONTEXT_FULL};
                printf("exception request: %d flags after %#lx\n", GetThreadContext(t, &r), r.ContextFlags);
            }
            if (i == 3) {
                c.ContextFlags = CONTEXT_INTEGER;
                c.Eax = 0x1234;
            }
            if (i == 2 || i >= 4) {
                c.Eax = 0xA1A1A1A1;
                c.Ecx = 0xC1C1C1C1;
                c.Edx = 0xD1D1D1D1;
                c.Ebx = 0xB1B1B1B1;
                c.Esi = 0x51515151;
                c.Edi = 0xD2D2D2D2;
                EXT(&c, 24) = 0x9F80;
                EXT(&c, 160) = EXT(&c, 160 + 7 * 16) = 0x99999999;
                c.FloatSave.ControlWord = 0x37F;
                *(WORD *)c.ExtendedRegisters = 0x37F;
            }
            if (i >= 4) {
                c.Eip = (DWORD)landing;
                c.Esp -= 256;
            }
            ok = SetThreadContext(t, &c);
            CONTEXT r = {.ContextFlags = CONTEXT_FULL};
            GetThreadContext(t, &r);
            printf("set %d, reads eax %#lx ebx %#lx eip kept %d\n", ok, r.Eax, r.Ebx, r.Eip == c.Eip);
            if (i == 5)
                SetEvent(event);
            DWORD from = GetTickCount();
            ResumeThread(t);
            WaitForSingleObject(t, 5000);
            // Does a set context cut the wait (300 ms from the start) short?
            printf("ended %s\n", GetTickCount() - from < 100 ? "at once" : "after the wait");
        }
        DWORD code = 0;
        WaitForSingleObject(t, 5000);
        GetExitCodeThread(t, &code);
        show_got(names[i]);
        printf("exit code %lu\n", code);
    }
}

static void direct(void) {
    static volatile LONG go[2];
    HANDLE t = CreateThread(NULL, 0, spin, (void *)go, CREATE_SUSPENDED, NULL);
    context_t get = nt("NtGetContextThread"), set = nt("NtSetContextThread");
    static BYTE raw[sizeof(CONTEXT) + 16];
    for (int at = 0; at < 4; at++) {
        CONTEXT *c = (CONTEXT *)(((DWORD)raw + 7 & ~7u) + at);
        DWORD flags = CONTEXT_FULL;
        memcpy(&c->ContextFlags, &flags, 4);
        LONG g = get(t, c);
        printf("aligned+%d: get %#lx", at, g);
        printf(" set %#lx\n", set(t, c));
    }
    printf("null: get %#lx", get(t, NULL));
    printf(" set %#lx\n", set(t, NULL));
    // Readable up to a page's end only: with and without the extended part.
    BYTE *page = VirtualAlloc(NULL, 0x2000, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(page, 0x1000, MEM_COMMIT, PAGE_READWRITE);
    CONTEXT *cut = (CONTEXT *)(page + 0x1000 - offsetof(CONTEXT, ExtendedRegisters));
    cut->ContextFlags = CONTEXT_FULL;
    printf("without ExtendedRegisters, not asked: get %#lx", get(t, cut));
    printf(" set %#lx\n", set(t, cut));
    cut->ContextFlags = CONTEXT_FULL | CONTEXT_EXTENDED_REGISTERS;
    printf("without ExtendedRegisters, asked: get %#lx", get(t, cut));
    printf(" set %#lx\n", set(t, cut));
    CONTEXT c = {.ContextFlags = CONTEXT_FULL};
    printf("current thread: get %#lx eip in ntdll %d\n", get((HANDLE)-2, &c), (c.Eip ^ (DWORD)get) < 0x100000);
    SetLastError(0);
    printf("Wow64GetThreadContext %d error %lu\n", Wow64GetThreadContext(t, (WOW64_CONTEXT *)&c), GetLastError());
    TerminateThread(t, 0);
    WaitForSingleObject(t, 5000);
    printf("ended: get %#lx set %#lx\n", get(t, &c), set(t, &c));
}

typedef struct {
    LONG Offset;
    DWORD Length;
} CHUNK;

static void xstate(void) {
    BOOL(WINAPI * init2)(void *, DWORD, CONTEXT **, DWORD *, ULONG64) = k("InitializeContext2");
    DWORD64(WINAPI * enabled)(void) = k("GetEnabledXStateFeatures");
    static BYTE raw[0x4000];
    static const DWORD flags[] = {CONTEXT_CONTROL, CONTEXT_FULL, CONTEXT_ALL, CONTEXT_ALL | 0x10040, 0x100001, 0};
    printf("enabled %#llx\n", enabled ? enabled() : 0);
    for (unsigned i = 0; i < sizeof flags / sizeof *flags; i++) {
        CONTEXT *c = NULL;
        DWORD len = 0;
        SetLastError(0);
        int ok = InitializeContext(NULL, flags[i], &c, &len);
        printf("length %#lx: %d error %lu length %#lx\n", flags[i], ok, GetLastError(), len);
        for (int at = 0; at < (i ? 1 : 4); at++) {
            len = sizeof raw - 64;
            SetLastError(0);
            BYTE *from = (BYTE *)((DWORD)raw + 63 & ~63u) + at;
            ok = InitializeContext(from, flags[i], &c, &len);
            if (!ok) {
                printf("  +%d: error %lu\n", at, GetLastError());
                continue;
            }
            CHUNK *ex = (CHUNK *)(c + 1);
            printf("  +%d: context at %ld length %#lx flags %#lx, all %ld %#lx legacy %ld %#lx xstate %ld %#lx\n", at,
                   (LONG)((BYTE *)c - from), len, c->ContextFlags, ex[0].Offset, ex[0].Length, ex[1].Offset, ex[1].Length, ex[2].Offset,
                   ex[2].Length);
            DWORD64 mask = 99;
            SetLastError(0);
            ok = GetXStateFeaturesMask(c, &mask);
            printf("  mask %d %#llx error %lu\n", ok, mask, GetLastError());
            for (DWORD f = 0; f < 4; f++) {
                DWORD size = 0;
                BYTE *p = LocateXStateFeature(c, f, &size);
                printf("  feature %lu: at %ld size %#lx\n", f, p ? (LONG)(p - (BYTE *)c) : -1, size);
            }
            ok = SetXStateFeaturesMask(c, 7);
            mask = 99;
            GetXStateFeaturesMask(c, &mask);
            printf("  set mask 7: %d, flags %#lx mask %#llx\n", ok, c->ContextFlags, mask);
        }
    }
    if (init2) {
        CONTEXT *c = NULL;
        for (ULONG64 m = 0; m < 8; m += m < 4 ? 1 : 3) {
            DWORD len = 0;
            init2(NULL, CONTEXT_ALL | 0x10040, &c, &len, m);
            printf("InitializeContext2 compaction %llu: length %#lx error %lu\n", m, len, GetLastError());
        }
    }
    printf("RtlInitializeContext exported %d\n", GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlInitializeContext") != NULL);
}

// ------------------------------------------------------------ instrumentation callback

typedef LONG(NTAPI *set_t)(HANDLE, ULONG, void *, ULONG);

// Clearing only: nothing is entered. The first 4 bytes are the address,
// whatever the length (run 51756426351), so they are 0 throughout.
static void icb_forms(void) {
    set_t set = nt("NtSetInformationProcess");
    static const ULONG lengths[] = {0, 1, 2, 3, 4, 5, 7, 8, 12, 16, 24, 32, 64};
    BYTE zero[64] __attribute__((aligned(8))) = {0};
    for (unsigned i = 0; i < sizeof lengths / sizeof *lengths; i++)
        printf("clear, length %lu: %#lx\n", lengths[i], set(SELF, 40, zero, lengths[i]));
    printf("clear, misaligned: %#lx\n", set(SELF, 40, zero + 1, 4));
    printf("no information: length 4 %#lx", set(SELF, 40, NULL, 4));
    printf(", length 12 %#lx", set(SELF, 40, NULL, 12));
    printf(", length 16 %#lx\n", set(SELF, 40, NULL, 16));
}

// What the child of icb-regs leaves in the section it shares with its parent.
struct icb_shared {
    DWORD regs[9];  // 0: eax ecx edx ebx esi edi ebp esp cs
    DWORD teb[8];   // 36: fs:[0x1A4] to fs:[0x1C0]
    DWORD stack[4]; // 68: what lies at esp
    volatile LONG entered; // 84
    // Before the call.
    DWORD esp, callback, set, close, nt, nt_end;
};
_Static_assert(offsetof(struct icb_shared, entered) == 84, "the assembly's offsets");
struct icb_shared *icb_out, icb_here;
volatile LONG icb_runs;

// Stores all it is entered with and stays where it is: with nothing known of
// the way on, any other end is a crash.
void icb_stays(void);
// Count, and go on at ECX, or at fs:[0x1B0] with fs:[0x1B4] as ESP.
void icb_ecx(void);
void icb_teb(void);
__asm__(".text\n"
        ".globl _icb_stays, _icb_ecx, _icb_teb\n"
        "_icb_stays:\n"
        "    movl %eax, _icb_here\n movl %ecx, _icb_here+4\n movl %edx, _icb_here+8\n movl %ebx, _icb_here+12\n"
        "    movl %esi, _icb_here+16\n movl %edi, _icb_here+20\n movl %ebp, _icb_here+24\n movl %esp, _icb_here+28\n"
        "    movw %cs, _icb_here+32\n"
        "    xorl %ecx, %ecx\n"
        "1:  movl %fs:0x1A4(,%ecx,4), %eax\n movl %eax, _icb_here+36(,%ecx,4)\n incl %ecx\n cmpl $8, %ecx\n jne 1b\n"
        "    xorl %ecx, %ecx\n"
        "2:  movl (%esp,%ecx,4), %eax\n movl %eax, _icb_here+68(,%ecx,4)\n incl %ecx\n cmpl $4, %ecx\n jne 2b\n"
        "    movl _icb_out, %edx\n"
        "    xorl %ecx, %ecx\n"
        "3:  movl _icb_here(,%ecx,4), %eax\n movl %eax, (%edx,%ecx,4)\n incl %ecx\n cmpl $21, %ecx\n jne 3b\n"
        "    movl $1, 84(%edx)\n"
        "4:  pause\n jmp 4b\n"
        "_icb_ecx:\n"
        "    lock incl _icb_runs\n jmp *%ecx\n"
        "_icb_teb:\n"
        "    lock incl _icb_runs\n movl %fs:0x1B4, %esp\n jmp *%fs:0x1B0\n");

// The child: `handle` is the section's.
static void icb_enter(HANDLE handle) {
    set_t set = nt("NtSetInformationProcess");
    LONG(NTAPI * close)(HANDLE) = nt("NtClose");
    void *at = icb_stays;
    icb_out = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, 0);
    BYTE *n = (BYTE *)GetModuleHandleA("ntdll.dll");
    icb_out->nt = (DWORD)n;
    icb_out->nt_end = (DWORD)n + ((IMAGE_NT_HEADERS *)(n + ((IMAGE_DOS_HEADER *)n)->e_lfanew))->OptionalHeader.SizeOfImage;
    icb_out->callback = (DWORD)at;
    icb_out->set = (DWORD)set;
    icb_out->close = (DWORD)close;
    __asm__ volatile("movl %%esp, %0" : "=r"(icb_out->esp));
    LONG s = set(SELF, 40, &at, 4);
    // Only if the return from that call did not enter it.
    LONG c = close((HANDLE)0x7FF0);
    printf("not entered: set %#lx, NtClose %#lx\n", s, c);
}

static void describe(const char *what, DWORD v, const struct icb_shared *s) {
    if (v == s->callback)
        printf("  %s: the callback\n", what);
    else if (v - s->set < 32)
        printf("  %s: NtSetInformationProcess+%lu\n", what, v - s->set);
    else if (v - s->close < 32)
        printf("  %s: NtClose+%lu\n", what, v - s->close);
    else if (v >= s->nt && v < s->nt_end)
        printf("  %s: in ntdll\n", what);
    else if (v - (s->esp - 512) < 1024)
        printf("  %s: esp before the call %+ld\n", what, (LONG)(v - s->esp));
    else if (v < 0x10000 || v >= 0xC0000000)
        printf("  %s: %#lx\n", what, v);
    else
        printf("  %s: something else\n", what);
}

static void icb_regs(void) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE h = CreateFileMappingA(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, 4096, NULL);
    struct icb_shared *s = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0);
    char args[64];
    snprintf(args, sizeof args, "icb-enter %lu", (DWORD)h);
    HANDLE p = cw_child(args);
    if (!p)
        return;
    for (int i = 0; i < 100 && !s->entered && WaitForSingleObject(p, 100) == WAIT_TIMEOUT; i++)
        ;
    DWORD code = 0;
    GetExitCodeProcess(p, &code);
    TerminateProcess(p, 0);
    WaitForSingleObject(p, 5000);
    if (!s->entered) {
        printf("not entered, the child's code %#lx\n", code);
        return;
    }
    static const char *const names[] = {"eax", "ecx", "edx", "ebx", "esi", "edi", "ebp", "esp"};
    for (int i = 0; i < 8; i++)
        describe(names[i], s->regs[i], s);
    printf("  cs %#lx\n", s->regs[8] & 0xFFFF);
    for (int i = 0; i < 8; i++) {
        char name[24];
        snprintf(name, sizeof name, "fs:[%#x]", 0x1A4 + 4 * i);
        describe(name, s->teb[i], s);
    }
    for (int i = 0; i < 4; i++) {
        char name[24];
        snprintf(name, sizeof name, "[esp+%d]", 4 * i);
        describe(name, s->stack[i], s);
    }
}

static void icb_go(void (*callback)(void)) {
    set_t set = nt("NtSetInformationProcess");
    LONG(NTAPI * close)(HANDLE) = nt("NtClose");
    void *at = callback, *none = NULL;
    LONG s = set(SELF, 40, &at, 4), from = icb_runs, wrong = 0;
    for (int i = 0; i < 10; i++)
        wrong += close((HANDLE)0x7FF0) != (LONG)0xC0000008;
    LONG runs = icb_runs - from, c = set(SELF, 40, &none, 4);
    printf("set %#lx, ran %ld times over 10 calls, %ld wrong statuses, cleared %#lx\n", s, runs, wrong, c);
}
static void icb_go_ecx(void) { icb_go(icb_ecx); }
static void icb_go_teb(void) { icb_go(icb_teb); }

static void dump(void) {
    char path[MAX_PATH];
    GetTempPathA(sizeof path, path);
    strcat(path, "m11_wow64_context_probe.dmp");
    static volatile LONG go[2];
    CreateThread(NULL, 0, spin, (void *)go, 0, NULL);
    while (!go[1])
        Sleep(1);
    CONTEXT c = {.ContextFlags = CONTEXT_FULL};
    RtlCaptureContext(&c);
    EXCEPTION_RECORD r = {.ExceptionCode = 0xE0000001, .ExceptionAddress = (void *)dump, .NumberParameters = 1, .ExceptionInformation = {0x80000001}};
    EXCEPTION_POINTERS p = {&r, &c};
    MINIDUMP_EXCEPTION_INFORMATION e = {GetCurrentThreadId(), &p, FALSE};
    HANDLE f = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    printf("written %d\n", MiniDumpWriteDump(GetCurrentProcess(), GetCurrentProcessId(), f, MiniDumpNormal, &e, NULL, NULL));
    DWORD size = GetFileSize(f, NULL);
    BYTE *m = MapViewOfFile(CreateFileMappingA(f, NULL, PAGE_READONLY, 0, 0, NULL), FILE_MAP_READ, 0, 0, 0);
    printf("sizeof MINIDUMP_EXCEPTION_INFORMATION %u\n", (unsigned)sizeof e);
    MINIDUMP_HEADER *h = (MINIDUMP_HEADER *)m;
    MINIDUMP_DIRECTORY *d = (MINIDUMP_DIRECTORY *)(m + h->StreamDirectoryRva);
    for (DWORD i = 0; i < h->NumberOfStreams && size; i++) {
        void *s = m + d[i].Location.Rva;
        printf("stream %lu size %#lx\n", U(d[i].StreamType), d[i].StreamType == ThreadListStream || d[i].StreamType == ExceptionStream
                                                                   || d[i].StreamType == SystemInfoStream || d[i].StreamType == MiscInfoStream
                                                               ? U(d[i].Location.DataSize)
                                                               : 0);
        if (d[i].StreamType == SystemInfoStream) {
            MINIDUMP_SYSTEM_INFO *y = s;
            printf("  architecture %u level %u\n", y->ProcessorArchitecture, y->ProcessorLevel);
        } else if (d[i].StreamType == ThreadListStream) {
            MINIDUMP_THREAD_LIST *l = s;
            for (DWORD j = 0; j < l->NumberOfThreads; j++) {
                CONTEXT *x = (CONTEXT *)(m + l->Threads[j].ThreadContext.Rva);
                printf("  thread %s: context %#lx bytes, flags %#lx, suspended %lu, teb is the 32-bit one %d\n",
                       l->Threads[j].ThreadId == GetCurrentThreadId() ? "the writer" : "another", U(l->Threads[j].ThreadContext.DataSize),
                       x->ContextFlags, U(l->Threads[j].SuspendCount), l->Threads[j].ThreadId != GetCurrentThreadId() || l->Threads[j].Teb == (DWORD)NtCurrentTeb());
            }
        } else if (d[i].StreamType == ExceptionStream) {
            MINIDUMP_EXCEPTION_STREAM *x = s;
            printf("  exception %#lx, address zero-extended %d, information[0] %#llx, context %#lx bytes\n", U(x->ExceptionRecord.ExceptionCode),
                   x->ExceptionRecord.ExceptionAddress == (DWORD)dump, x->ExceptionRecord.ExceptionInformation[0], U(x->ThreadContext.DataSize));
        }
    }
    CloseHandle(f);
    ExitProcess(0);
}

static const struct cw_section sections[] = {
    {"start", start},     {"parts", parts},   {"running", running},       {"call", call},
    {"direct", direct},   {"xstate", xstate}, {"icb", icb_forms},         {"icb-regs", icb_regs},
    {"icb-go-ecx", icb_go_ecx}, {"icb-go-teb", icb_go_teb}, {"dump", dump}, CW_SECTIONS};

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "idle")) {
        // For the 64-bit probe: one thread in 32-bit code, one in a call.
        static volatile LONG go[2];
        CreateThread(NULL, 0, spin, (void *)go, 0, NULL);
        Sleep(20000);
        return 0;
    }
    if (argc > 2 && !strcmp(argv[1], "icb-enter")) {
        icb_enter((HANDLE)strtoul(argv[2], NULL, 10));
        return 0;
    }
    cw_run(sections, sizeof sections / sizeof *sections, argc > 1 ? argv[1] : NULL);
    return 0;
}
