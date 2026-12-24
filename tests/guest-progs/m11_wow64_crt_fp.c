// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -Wno-c23-extensions
//
// The floating-point side of the 32-bit C runtimes (D1132):
//
//   control     `_controlfp`, `_control87` and `_controlfp_s` set the x87 and
//               the SSE unit, `_PC_24` the x87 one alone; `__control87_2` and
//               `_statusfp2` tell them apart; `_fpreset`
//   status      `_statusfp` and `_clearfp` see both units' flags
//   entries     the compiler's own calls: `_CI*` on the x87 stack,
//               `_libm_sse2_*_precise` and `__libm_sse2_*` in XMM registers,
//               `_ftol`, which truncates whatever the rounding is
//   msvcrt      the same names there, and what Visual C++ 6's startup code
//               imports
//   convention  a double comes back on the x87 stack, whose depth every call
//               leaves as it was
//
// It is a self-check: each line is `label yes|no`, and the exit code is the
// number of `no` lines.
#include "k32.h"

int _fltused = 0;
static int failures;
static void expect(const char *label, int ok) {
    out(label);
    out(ok ? " yes\n" : " no\n");
    failures += !ok;
}
static HMODULE ucrt, msvcrt;
static void *get(HMODULE m, const char *name) {
    void *p = (void *)GetProcAddress(m, name);
    if (!p) {
        out("missing ");
        out(name);
        out("\n");
        ExitProcess(100);
    }
    return p;
}
static WORD cw(void) {
    WORD v;
    __asm__ volatile("fnstcw %0" : "=m"(v));
    return v;
}
static DWORD mxcsr(void) {
    DWORD v;
    __asm__ volatile("stmxcsr %0" : "=m"(v));
    return v;
}
static int near_to(double a, double b) {
    double d = a > b ? a - b : b - a;
    return d < 1e-14;
}
static double ci1(void *f, double x) {
    double r;
    __asm__ volatile("call *%1" : "=t"(r) : "r"(f), "0"(x) : "eax", "ecx", "edx", "memory", "cc");
    return r;
}
static double ci2(void *f, double x, double y) {
    double r;
    __asm__ volatile("fldl %2\n fldl %3\n call *%1\n fstpl %0"
                     : "=m"(r)
                     : "r"(f), "m"(x), "m"(y)
                     : "eax", "ecx", "edx", "memory", "cc", "st");
    return r;
}
static double sse(void *f, double x, double y) {
    register double a __asm__("xmm0") = x;
    register double b __asm__("xmm1") = y;
    __asm__ volatile("call *%2" : "+x"(a), "+x"(b) : "r"(f) : "eax", "ecx", "edx", "memory", "cc");
    return a;
}
static float ssef(void *f, float x) {
    register float a __asm__("xmm0") = x;
    __asm__ volatile("call *%1" : "+x"(a) : "r"(f) : "eax", "ecx", "edx", "memory", "cc");
    return a;
}
static long long ftol(void *f, double x) {
    long long r;
    __asm__ volatile("fldl %2\n call *%1" : "=A"(r) : "r"(f), "m"(x) : "ecx", "memory", "cc", "st");
    return r;
}
static int empty_stack(void) {
    WORD env[14];
    __asm__ volatile("fnstenv %0\n fldenv %0" : "=m"(env));
    return env[4] == 0xFFFF;
}

static void entries(HMODULE m, const char *prefix) {
    out(prefix);
    out("\n");
    expect("  _CIsin", near_to(ci1(get(m, "_CIsin"), 1.0), 0.8414709848078965));
    expect("  _CIsqrt", ci1(get(m, "_CIsqrt"), 2.25) == 1.5);
    expect("  _CIpow", ci2(get(m, "_CIpow"), 2.0, 10.0) == 1024.0);
    expect("  _CIfmod", ci2(get(m, "_CIfmod"), 7.5, 2.0) == 1.5);
    expect("  _CIatan2", near_to(ci2(get(m, "_CIatan2"), 1.0, -1.0), 2.356194490192345));
    void *f = get(m, "_ftol");
    expect("  _ftol", ftol(f, 2.75) == 2 && ftol(f, -2.75) == -2 && ftol(f, 12345678901.5) == 12345678901ll);
    expect("  the x87 stack is empty", empty_stack());
}

void entry(void) {
    ucrt = LoadLibraryA("ucrtbase.dll");
    msvcrt = LoadLibraryA("msvcrt.dll");
    unsigned(__cdecl * controlfp)(unsigned, unsigned) = get(ucrt, "_controlfp");
    unsigned(__cdecl * control87)(unsigned, unsigned) = get(ucrt, "_control87");
    int(__cdecl * controlfp_s)(unsigned *, unsigned, unsigned) = get(ucrt, "_controlfp_s");
    int(__cdecl * control87_2)(unsigned, unsigned, unsigned *, unsigned *) = get(ucrt, "__control87_2");
    void(__cdecl * statusfp2)(unsigned *, unsigned *) = get(ucrt, "_statusfp2");
    unsigned(__cdecl * statusfp)(void) = get(ucrt, "_statusfp");
    unsigned(__cdecl * clearfp)(void) = get(ucrt, "_clearfp");
    void(__cdecl * fpreset)(void) = get(ucrt, "_fpreset");
    unsigned a, b;

    expect("the default is _CW_DEFAULT", controlfp(0, 0) == 0x9001F && cw() == 0x27F && mxcsr() == 0x1F80);
    expect("_PC_24", controlfp(0x20000, 0x30000) == 0xA001F && cw() == 0x7F && mxcsr() == 0x1F80);
    expect("_PC_64", controlfp(0, 0x30000) == 0x8001F && cw() == 0x37F);
    expect("_RC_CHOP in both", controlfp(0x300, 0x300) == 0x8031F && cw() == 0xF7F && mxcsr() == 0x7F80);
    expect("_controlfp keeps _EM_DENORMAL", controlfp(0, 0x80000) == 0x8031F);
    expect("_control87 changes it", control87(0, 0x80000) == 0x31F && cw() == 0xF7D && mxcsr() == 0x7E80);
    fpreset();
    expect("_fpreset", cw() == 0x27F && mxcsr() == 0x1F80);
    expect("__control87_2, the x87 unit", control87_2(0x100, 0x300, &a, 0) == 1 && a == 0x9011F && mxcsr() == 0x1F80);
    expect("_EM_AMBIGUOUS", controlfp(0, 0) == 0x8009011Fu);
    expect("__control87_2, the SSE unit",
          control87_2(0x200, 0x300, 0, &b) == 1 && b == 0x8021F && cw() == 0x67F && mxcsr() == 0x5F80);
    fpreset();
    expect("_controlfp_s", controlfp_s(&a, 0x20000, 0x30000) == 0 && a == 0xA001F);
    fpreset();

    volatile double zero = 0, one = 1, r;
    __asm__ volatile("fldl %1\n fdivl %2\n fstpl %0" : "=m"(r) : "m"(one), "m"(zero) : "st");
    statusfp2(&a, &b);
    expect("x87 status", a == 8 && b == 0 && statusfp() == 8);
    __asm__ volatile("movsd %0, %%xmm0\n divsd %0, %%xmm0" : : "m"(zero) : "xmm0");
    statusfp2(&a, &b);
    expect("SSE status", a == 8 && b == 0x10 && statusfp() == 0x18);
    expect("_clearfp", clearfp() == 0x18 && statusfp() == 0);

    entries(ucrt, "ucrtbase");
    expect("_libm_sse2_exp_precise", near_to(sse(get(ucrt, "_libm_sse2_exp_precise"), 1.0, 0), 2.718281828459045));
    expect("_libm_sse2_pow_precise", sse(get(ucrt, "_libm_sse2_pow_precise"), 3.0, 4.0) == 81.0);
    expect("__libm_sse2_atan2", near_to(sse(get(ucrt, "__libm_sse2_atan2"), 1.0, 1.0), 0.7853981633974483));
    expect("__libm_sse2_cosf", ssef(get(ucrt, "__libm_sse2_cosf"), 0.0f) == 1.0f);
    double(__cdecl * strtod)(const char *, char **) = get(ucrt, "strtod");
    for (int i = 0; i < 20; i++)
        r = strtod("1.5", 0);
    expect("doubles come back in ST0", r == 1.5 && empty_stack());

    entries(msvcrt, "msvcrt");
    expect("  _controlfp", ((unsigned(__cdecl *)(unsigned, unsigned))get(msvcrt, "_controlfp"))(0, 0) == 0x9001F);
    int *(__cdecl * p_fmode)(void) = get(msvcrt, "__p__fmode");
    int *(__cdecl * p_commode)(void) = get(msvcrt, "__p__commode");
    expect("  __p__fmode", p_fmode() == (int *)get(msvcrt, "_fmode"));
    expect("  __p__commode", p_commode() == (int *)get(msvcrt, "_commode"));
    expect("  _adjust_fdiv", *(int *)get(msvcrt, "_adjust_fdiv") == 0);
    void *(__cdecl * new_)(unsigned) = get(msvcrt, "??2@YAPAXI@Z");
    void(__cdecl * delete_)(void *) = get(msvcrt, "??3@YAXPAX@Z");
    char *p = new_(10);
    p[9] = 1;
    delete_(p);
    static const char *const others[] = {"_EH_prolog", "_XcptFilter", "_purecall", "??1type_info@@UAE@XZ",
                                         "??_7type_info@@6B@", "?terminate@@YAXXZ", "__CxxFrameHandler",
                                         "_CxxThrowException", "_except_handler3", "_setjmp3", "_local_unwind2"};
    for (unsigned i = 0; i < sizeof others / sizeof *others; i++)
        get(msvcrt, others[i]);
    expect("  the names Visual C++ 6 imports", 1);
    ExitProcess(failures);
}
