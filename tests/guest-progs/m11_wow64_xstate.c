// arch: x86
// level: crt
//
// M11 WoW64 (D1192): the extended-context functions with the x86 CONTEXT, and
// the process instrumentation callback, entered as 32-bit code on return from
// a system call. Self-checking (oracle = no): "FAIL" and the exit code. The
// checks are what native run 51756426351 showed (D1253); "observe" lines ask
// the next one. With the argument "callback", which that run did not have, the
// callback is entered too, the way minwine enters it: Windows does not go on at
// ECX, and m11_wow64_context_probe asks where.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

// SDK names and ntdll exports the headers lack for x86.
typedef struct {
    LONG Offset;
    DWORD Length;
} CHUNK;
typedef struct {
    CHUNK All, Legacy, XState, KernelCet;
} CTX_EX;

typedef BOOL(WINAPI *Initialize2)(void *, DWORD, CONTEXT **, DWORD *, ULONG64);
typedef BOOL(WINAPI *Optional)(DWORD64);
typedef void *(WINAPI *Locate)(CONTEXT *, DWORD, DWORD *);
typedef BOOL(WINAPI *GetMask)(CONTEXT *, DWORD64 *);
typedef BOOL(WINAPI *SetMask)(CONTEXT *, DWORD64);
typedef BOOL(WINAPI *Copy)(CONTEXT *, DWORD, CONTEXT *);
typedef DWORD64(WINAPI *Enabled)(void);
typedef LONG(WINAPI *SetProcess)(HANDLE, ULONG, void *, ULONG);
typedef LONG(WINAPI *Close)(HANDLE);

static void *k(const char *name) {
    void *f = (void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), name);
    if (!f) {
        printf("%s is missing\n", name);
        ExitProcess(99);
    }
    return f;
}

static void *nt(const char *name) {
    void *f = (void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), name);
    if (!f) {
        printf("%s is missing\n", name);
        ExitProcess(99);
    }
    return f;
}

// ESP before and after a call: a stdcall function pops what its caller pushed.
#define ESP()                                                                                                          \
    ({                                                                                                                 \
        DWORD e_;                                                                                                      \
        __asm__ volatile("mov %%esp, %0" : "=r"(e_));                                                                  \
        e_;                                                                                                            \
    })

static void observe(const char *what, DWORD64 v) {
    printf("observe %s: %#llx\n", what, v);
    fflush(stdout);
}

static void contexts(void) {
    Initialize2 init2 = k("InitializeContext2");
    BOOL(WINAPI * init)(void *, DWORD, CONTEXT **, DWORD *) = k("InitializeContext");
    Locate locate = k("LocateXStateFeature");
    GetMask get_mask = k("GetXStateFeaturesMask");
    SetMask set_mask = k("SetXStateFeaturesMask");
    Copy copy = k("CopyContext");
    Enabled enabled = k("GetEnabledXStateFeatures"), of_thread = k("GetThreadEnabledXStateFeatures");
    Optional optional = k("EnableProcessOptionalXStateFeatures");
    static BYTE raw[0x1000];
    CONTEXT *c = 0;
    DWORD len = 0;

    SetLastError(0);
    check("length asked", !init(0, CONTEXT_ALL, &c, &len) && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
    check("length holds a CONTEXT and its CONTEXT_EX", len == sizeof(CONTEXT) + sizeof(CTX_EX) + 3);
    DWORD small = len - 1;
    check("too small", !init(raw, CONTEXT_ALL, &c, &small) && small == len);
    check("initialized", init(raw + 1, CONTEXT_ALL, &c, &len));
    check("aligned, inside", ((DWORD)c & 3) == 0 && (BYTE *)c > raw && (BYTE *)c <= raw + 4);
    check("flags", c->ContextFlags == CONTEXT_ALL);
    CTX_EX *ex = (CTX_EX *)(c + 1);
    check("CONTEXT_EX follows", ex->Legacy.Offset == -(LONG)sizeof(CONTEXT) && ex->Legacy.Length == sizeof(CONTEXT)
                                    && ex->All.Offset == -(LONG)sizeof(CONTEXT) && ex->All.Length == sizeof(CONTEXT) + sizeof(CTX_EX)
                                    && ex->XState.Offset == 33 && ex->XState.Length == 0);
    DWORD size = 0;
    CONTEXT *(WINAPI * legacy)(CTX_EX *, DWORD *) = nt("RtlLocateLegacyContext");
    check("legacy context located", legacy(ex, &size) == c && size == sizeof(CONTEXT));
    c = 0;
    len = sizeof raw;
    check("initialized with a mask", init2(raw, CONTEXT_CONTROL, &c, &len, 3) && c && c->ContextFlags == CONTEXT_CONTROL);
    ex = (CTX_EX *)(c + 1);
    check("without ExtendedRegisters the legacy part is shorter", ex->Legacy.Length == 0xCC && ex->All.Length == sizeof(CONTEXT) + sizeof(CTX_EX));
    len = sizeof raw;
    SetLastError(0);
    observe("an x64 context", init(raw, 0x100001, &c, &len));
    observe("its error", GetLastError());
    if (!(enabled() & 4)) {
        SetLastError(0);
        check("no AVX state without AVX (rule)", !init(raw, CONTEXT_ALL | 0x10040, &c, &len) && GetLastError() == ERROR_NOT_SUPPORTED);
    }

    static CONTEXT a, b;
    memset(&a, 0x11, sizeof a);
    memset(&b, 0x22, sizeof b);
    a.ContextFlags = CONTEXT_FULL;
    b.ContextFlags = CONTEXT_CONTROL;
    check("copied", copy(&b, CONTEXT_INTEGER | CONTEXT_FLOATING_POINT, &a));
    check("integer only", b.Eax == 0x11111111 && b.Edi == 0x11111111 && b.Eip == 0x22222222 && b.Ebp == 0x22222222
                              && b.FloatSave.ControlWord == 0x22222222);
    check("flags gain it", b.ContextFlags == (CONTEXT_CONTROL | CONTEXT_INTEGER));
    a.ContextFlags = CONTEXT_ALL;
    check("extended registers copied", copy(&b, CONTEXT_EXTENDED_REGISTERS, &a));
    static const int at[] = {0, 24, 28, 159, 160, 287, 288, 415, 416, 511};
    for (int i = 0; i < 10; i++)
        printf("observe byte %d of ExtendedRegisters: %#x\n", at[i], b.ExtendedRegisters[at[i]]);
    observe("Dr0 beside them", b.Dr0);
    check("no copy without CONTEXT_i386", !copy(&b, 2, &a));

    check("legacy features enabled", (enabled() & 3) == 3 && of_thread() == enabled());
    SetLastError(0);
    observe("optional features 3", optional(3));
    observe("its error", GetLastError());
    SetLastError(0);
    observe("optional feature 18", optional(1ull << 18));
    observe("its error", GetLastError());
    DWORD64 mask = 99;
    a.ContextFlags = CONTEXT_ALL;
    check("mask of a full context", get_mask(&a, &mask) && mask == 3);
    a.ContextFlags = CONTEXT_CONTROL;
    check("mask of a partial one", get_mask(&a, &mask) && mask == 0);
    check("mask set", set_mask(&a, 3) && a.ContextFlags == (CONTEXT_CONTROL | CONTEXT_EXTENDED_REGISTERS));
    check("AVX not set", !set_mask(&a, 7));
    a.ContextFlags = 0;
    check("no mask without CONTEXT_i386", !get_mask(&a, &mask) && !set_mask(&a, 3) && !locate(&a, 0, &size));
    a.ContextFlags = CONTEXT_ALL;
    check("x87 located", locate(&a, 0, &size) == a.ExtendedRegisters && size == 0xA0);
    check("SSE located", locate(&a, 1, &size) == a.ExtendedRegisters + 0xA0 && size == 128);
    check("AVX not located", locate(&a, 2, &size) == 0);

    // Each function of ntdll pops its own arguments.
    void *(WINAPI * feature2)(CTX_EX *, ULONG, void *, ULONG *) = nt("RtlLocateExtendedFeature2");
    void *(WINAPI * feature)(CTX_EX *, ULONG, ULONG *) = nt("RtlLocateExtendedFeature");
    ULONG64(WINAPI * ex_mask)(CTX_EX *) = nt("RtlGetExtendedFeaturesMask");
    void(WINAPI * set_ex_mask)(CTX_EX *, ULONG64) = nt("RtlSetExtendedFeaturesMask");
    ULONG64(WINAPI * ex_enabled)(ULONG64) = nt("RtlGetEnabledExtendedFeatures");
    len = sizeof raw;
    init(raw, CONTEXT_ALL, &c, &len);
    ex = (CTX_EX *)(c + 1);
    // Run 51756426351 ended here, with NULL for the configuration, which is
    // KUSER_SHARED_DATA's, and for the lengths.
    void *config = (void *)0x7FFE03D8;
    ULONG n = 0;
    volatile DWORD before = ESP();
    DWORD64 v = ex_enabled(~0ull);
    check("RtlGetEnabledExtendedFeatures", (v & 3) == 3 && ESP() == before);
    v = ex_mask(ex);
    check("RtlGetExtendedFeaturesMask pops its argument", ESP() == before);
    observe("the mask", v);
    set_ex_mask(ex, 0);
    check("RtlSetExtendedFeaturesMask pops its arguments", ESP() == before);
    v = feature(ex, 2, &n) != 0;
    check("RtlLocateExtendedFeature pops its arguments", ESP() == before);
    observe("feature 2 is there", v);
    v = feature2(ex, 2, config, &n) != 0;
    check("RtlLocateExtendedFeature2 pops its arguments", ESP() == before);
    observe("feature 2 is there by the configuration", v);
}

// ------------------------------------------------------------ a thread's SSE state

static volatile LONG ready, stop;
static BYTE pattern[16] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};

static DWORD WINAPI spins_with_xmm5(void *p) {
    (void)p;
    __asm__ volatile("movups _pattern, %%xmm5\n"
                     "movl $1, _ready\n"
                     "1: pause\n"
                     "cmpl $0, _stop\n"
                     "je 1b\n"
                     :
                     :
                     : "xmm5", "memory", "cc");
    return 0;
}

static void of_a_thread(void) {
    Locate locate = k("LocateXStateFeature");
    HANDLE t = CreateThread(0, 0, spins_with_xmm5, 0, 0, 0);
    while (!ready)
        Sleep(0);
    static BYTE raw[0x400];
    CONTEXT *c = 0;
    DWORD len = sizeof raw, size = 0;
    check("context initialized", InitializeContext(raw, CONTEXT_ALL, &c, &len));
    SuspendThread(t);
    check("thread's context read", GetThreadContext(t, c));
    ResumeThread(t);
    BYTE *sse = locate(c, 1, &size);
    check("its XMM5 found by its feature", sse && !memcmp(sse + 5 * 16, pattern, 16));
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}

// ------------------------------------------------------------ instrumentation callback

volatile LONG icb_runs;
volatile DWORD icb_ecx, icb_cs, icb_eax;
void icb(void);
__asm__(".text\n"
        ".globl _icb\n"
        "_icb:\n"
        "    lock incl _icb_runs\n"
        "    mov %ecx, _icb_ecx\n"
        "    mov %eax, _icb_eax\n"
        "    mov %cs, %edx\n"
        "    mov %edx, _icb_cs\n"
        "    jmp *%ecx\n");

static Close nt_close;
static volatile LONG calls;

static DWORD WINAPI closes(void *p) {
    (void)p;
    LONG bad = 0;
    while (!stop) {
        bad += nt_close((HANDLE)0x7FF0) != (LONG)0xC0000008;
        InterlockedIncrement(&calls);
    }
    return bad;
}

#define CLASS 40
#define SELF ((HANDLE)-1)

static LONG ten(void) {
    LONG n = icb_runs;
    for (int i = 0; i < 10; i++)
        nt_close((HANDLE)0x7FF0);
    return icb_runs - n;
}

// What the class takes, nothing entered: the first 4 bytes are the address.
static void callback_forms(void) {
    SetProcess set = nt("NtSetInformationProcess");
    DWORD zero[6] = {0};
    int all = 1;
    for (ULONG n = 4; n <= sizeof zero; n += 4)
        all = all && set(SELF, CLASS, zero, n) == 0;
    check("cleared with 4 to 24 bytes", all);
    check("no bytes at all", set(SELF, CLASS, zero, 0) == (LONG)0xC0000004);
}

static void callback(void) {
    SetProcess set = nt("NtSetInformationProcess");
    nt_close = nt("NtClose");
    void *at = icb, *none = 0;
    check("callback set by its address", set(SELF, CLASS, &at, 4) == 0);
    LONG runs = ten();
    // What the last of them saw: printing makes calls of its own.
    DWORD cs = icb_cs, eax = icb_eax, ecx = icb_ecx;
    check("runs at each return", runs == 10);
    check("as 32-bit code", (WORD)cs == 0x23);
    check("EAX is the status", eax == 0xC0000008);
    HMODULE m = 0;
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       (const char *)ecx, &m);
    check("ECX is in ntdll", m == GetModuleHandleA("ntdll.dll"));

    // Threads stopped and read wherever they are, the callback included.
    stop = 0;
    HANDLE t[3];
    for (int i = 0; i < 3; i++)
        t[i] = CreateThread(0, 0, closes, 0, 0, 0);
    int odd = 0;
    for (int i = 0; i < 3000; i++) {
        CONTEXT c = {.ContextFlags = CONTEXT_FULL};
        HANDLE h = t[i % 3];
        odd += SuspendThread(h) != 0;
        odd += !GetThreadContext(h, &c) || !SetThreadContext(h, &c);
        odd += ResumeThread(h) != 1;
    }
    stop = 1;
    DWORD bad = 0;
    for (int i = 0; i < 3; i++) {
        DWORD code = 1;
        WaitForSingleObject(t[i], INFINITE);
        GetExitCodeThread(t[i], &code);
        bad += code;
        CloseHandle(t[i]);
    }
    if (odd || bad)
        printf("observe odd %d, bad %lu\n", odd, bad);
    check("stopped threads keep their statuses", odd == 0 && bad == 0 && calls > 0);

    check("cleared", set(SELF, CLASS, &none, 4) == 0 && ten() == 0);
    void *longer[3] = {at, 0, (void *)1};
    check("the first 4 of 12 bytes", set(SELF, CLASS, longer, sizeof longer) == 0 && ten() == 10);
    longer[0] = 0;
    check("cleared by them", set(SELF, CLASS, longer, sizeof longer) == 0 && ten() == 0);
    check("no information (rule)", set(SELF, CLASS, 0, 4) == (LONG)0xC0000005);
}

int main(int argc, char **argv) {
    contexts();
    of_a_thread();
    callback_forms();
    if (argc > 1 && !strcmp(argv[1], "callback"))
        callback();
    printf("%s\n", fails ? "failed" : "all ok");
    return fails;
}
