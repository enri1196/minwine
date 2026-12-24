// arch: x86
// level: crt
//
// M11 WoW64 (D1192): the extended-context functions with the x86 CONTEXT, and
// the process instrumentation callback, entered as 32-bit code on return from
// a system call. Self-checking (oracle = no): "FAIL" and the exit code. Lines
// marked "(rule)" are minwine's rules, which no Windows run has shown.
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
    CHUNK All, Legacy, XState;
} CTX_EX;
typedef struct {
    ULONG Version, Reserved;
    void *Callback;
} ICB;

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

static void contexts(void) {
    Initialize2 init2 = k("InitializeContext2");
    BOOL(WINAPI * init)(void *, DWORD, CONTEXT **, DWORD *) = k("InitializeContext");
    Locate locate = k("LocateXStateFeature");
    GetMask get_mask = k("GetXStateFeaturesMask");
    SetMask set_mask = k("SetXStateFeaturesMask");
    Copy copy = k("CopyContext");
    Enabled enabled = k("GetEnabledXStateFeatures"), of_thread = k("GetThreadEnabledXStateFeatures");
    Optional optional = k("EnableProcessOptionalXStateFeatures");
    static BYTE raw[0x400];
    CONTEXT *c = 0;
    DWORD len = 0;

    SetLastError(0);
    check("length asked", !init(0, CONTEXT_ALL, &c, &len) && GetLastError() == ERROR_INSUFFICIENT_BUFFER);
    check("length holds a CONTEXT and its CONTEXT_EX", len >= sizeof(CONTEXT) + sizeof(CTX_EX) && len <= 0x300);
    DWORD small = len - 1;
    check("too small", !init(raw, CONTEXT_ALL, &c, &small) && small == len);
    check("initialized", init(raw + 1, CONTEXT_ALL, &c, &len));
    check("aligned, inside", ((DWORD)c & 3) == 0 && (BYTE *)c > raw && (BYTE *)c <= raw + 4);
    check("flags", c->ContextFlags == CONTEXT_ALL);
    CTX_EX *ex = (CTX_EX *)(c + 1);
    check("CONTEXT_EX follows (rule)", ex->Legacy.Offset == -(LONG)sizeof(CONTEXT) && ex->Legacy.Length == sizeof(CONTEXT)
                                           && ex->XState.Length == 0);
    DWORD size = 0;
    CONTEXT *(WINAPI * legacy)(CTX_EX *, DWORD *) = nt("RtlLocateLegacyContext");
    check("legacy context located", legacy(ex, &size) == c && size == sizeof(CONTEXT));
    c = 0;
    len = sizeof raw;
    check("initialized with a mask", init2(raw, CONTEXT_CONTROL, &c, &len, 3) && c && c->ContextFlags == CONTEXT_CONTROL);
    SetLastError(0);
    check("no x64 context (rule)", !init(raw, 0x100001, &c, &len) && GetLastError() == ERROR_INVALID_PARAMETER);
    SetLastError(0);
    check("no AVX state (rule)", !init(raw, CONTEXT_ALL | 0x10040, &c, &len) && GetLastError() == ERROR_NOT_SUPPORTED);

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
    check("extended registers copied", copy(&b, CONTEXT_EXTENDED_REGISTERS, &a) && b.ExtendedRegisters[0] == 0x11
                                           && b.ExtendedRegisters[511] == 0x11 && b.Dr0 == 0x22222222);
    check("no copy without CONTEXT_i386", !copy(&b, 2, &a));

    check("legacy features enabled", (enabled() & 3) == 3 && of_thread() == enabled());
    check("optional features", optional(3) && !optional(1ull << 18));
    DWORD64 mask = 99;
    a.ContextFlags = CONTEXT_ALL;
    check("mask of a full context (rule)", get_mask(&a, &mask) && mask == 3);
    a.ContextFlags = CONTEXT_CONTROL;
    check("mask of a partial one (rule)", get_mask(&a, &mask) && mask == 0);
    check("mask set (rule)", set_mask(&a, 3) && a.ContextFlags == (CONTEXT_CONTROL | CONTEXT_EXTENDED_REGISTERS));
    check("AVX not set (rule)", !set_mask(&a, 7));
    a.ContextFlags = 0;
    check("no mask without CONTEXT_i386", !get_mask(&a, &mask) && !set_mask(&a, 3) && !locate(&a, 0, &size));
    a.ContextFlags = CONTEXT_ALL;
    check("x87 located (rule)", locate(&a, 0, &size) == a.ExtendedRegisters && size == 0xA0);
    check("SSE located (rule)", locate(&a, 1, &size) == a.ExtendedRegisters + 0xA0 && size == 128);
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
    volatile DWORD before = ESP();
    int none = feature2(ex, 2, 0, 0) == 0 && feature(ex, 2, 0) == 0 && ex_mask(ex) == 0 && ex_enabled(~0ull) == 3;
    set_ex_mask(ex, 0);
    check("no extended feature, stack kept", none && ESP() == before);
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
    ICB i = {1, 0, at};
    check("set by the structure (rule)", set(SELF, CLASS, &i, sizeof i) == 0 && ten() == 10);
    i.Callback = 0;
    i.Version = 0;
    check("cleared by it (rule)", set(SELF, CLASS, &i, sizeof i) == 0 && ten() == 0);
    i.Version = 2;
    check("another version refused (rule)", set(SELF, CLASS, &i, sizeof i) == (LONG)0xC000000D);
    BYTE x64[16] = {0};
    check("x64 lengths refused (rule)", set(SELF, CLASS, x64, 8) == (LONG)0xC0000004
                                            && set(SELF, CLASS, x64, 16) == (LONG)0xC0000004);
    LONG s = set(SELF, CLASS, 0, 4);
    if (s != (LONG)0xC0000005)
        printf("observe no information 0x%08lX\n", s);
    check("no information", s == (LONG)0xC0000005);
}

int main(void) {
    contexts();
    of_a_thread();
    callback();
    printf("%s\n", fails ? "failed" : "all ok");
    return fails;
}
