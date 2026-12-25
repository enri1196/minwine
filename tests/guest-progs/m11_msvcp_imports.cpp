// level: kernel32-only
// abi: msvc
// link: ucrtbase_cxx vcruntime140_telemetry
//
// M11 (D1178): the three functions Microsoft's msvcp140.dll imports that
// minwine lacked, called as declared in public: `__strncnt` (`tchar.h`,
// Learn "_strncnt"), `lgammal` (`math.h`, Learn "lgamma, lgammaf, lgammal")
// and vcruntime140's `__AdjustPointer`.
//
//   adjust   the compiler's own conversions to a base class are the expected
//            addresses: a base at offset 0 and one after it, and a virtual
//            base reached through the vbtable, from the complete object and
//            from a further derived one, whose vbtable places it elsewhere
//   strncnt  a terminator before and after `count`, no terminator within
//            it, a `count` of 0, NULL (an access violation, run 51756426351)
//   lgammal  the bits of lgamma, exact zeros, a known value, NaN, a pole
//            with ERANGE; the argument and the result are a `double`
//
// Self-check (D49): `label yes|no` lines, the number of `no` lines as the
// exit code. The `strncnt-null-1` line only prints what NULL with a count of 1
// does, which no Windows run has shown (D1265): the run above ended at the
// count of 0. Each call with NULL has a thread of its own, which an access
// violation ends.
//
// m11_wow64_msvcp_imports.cpp builds it for x86.

#include "msvc_abi.h"

// The floating-point marker MSVC objects reference; no CRT defines it here.
extern "C" int _fltused = 0;

/// Where a base class is in an object (`PMD`, the member displacement of the
/// compiler's CatchableType and RTTI records).
struct PMD {
    int mdisp, pdisp, vdisp;
};

typedef void(__cdecl *invalid_handler)(const wchar_t *, const wchar_t *, const wchar_t *, unsigned, __UINTPTR_TYPE__);

extern "C" {
__declspec(dllimport) void *__cdecl __AdjustPointer(void *, const PMD &);
__declspec(dllimport) __SIZE_TYPE__ __cdecl __strncnt(const char *, __SIZE_TYPE__);
__declspec(dllimport) double __cdecl lgamma(double);
__declspec(dllimport) long double __cdecl lgammal(long double);
__declspec(dllimport) int *__cdecl _errno(void);
__declspec(dllimport) invalid_handler __cdecl _set_invalid_parameter_handler(invalid_handler);
__declspec(dllimport) void *__stdcall AddVectoredExceptionHandler(DWORD, long(__stdcall *)(void **));
__declspec(dllimport) DWORD __stdcall RemoveVectoredExceptionHandler(void *);
__declspec(dllimport) int __stdcall GetExitCodeThread(HANDLE, DWORD *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitThread(DWORD);
}

struct First {
    int a;
};
struct Second {
    int b;
};
struct Both : First, Second {
    int c;
};
struct Shared {
    int s;
};
struct Middle : virtual Shared {
    int m;
};
struct Other : virtual Shared {
    int o;
};
struct Bottom : Middle, Other {
    int d[5];
};

static bool places(void *object, PMD pmd, void *base) {
    return __AdjustPointer(object, pmd) == base;
}

static void adjust() {
    Both both;
    check("adjust: the first base", places(&both, {0, -1, 0}, static_cast<First *>(&both)));
    check("adjust: the second base", places(&both, {sizeof(First), -1, 0}, static_cast<Second *>(&both)));
    check("adjust: back from the second base", places(static_cast<Second *>(&both), {-(int)sizeof(First), -1, 0}, &both));
    // A class without virtual functions starts with its vbtable pointer; the
    // table's second entry is the first virtual base.
    Middle middle;
    Bottom bottom;
    const PMD shared = {0, 0, 4};
    check("adjust: a virtual base", places(&middle, shared, static_cast<Shared *>(&middle)));
    Middle *inner = &bottom;
    check("adjust: placed by the derived class's vbtable", places(inner, shared, static_cast<Shared *>(&bottom)));
    int here = (int)((char *)static_cast<Shared *>(&middle) - (char *)&middle);
    int there = (int)((char *)static_cast<Shared *>(inner) - (char *)inner);
    check("adjust: at another offset there", here != there);
    int other = (int)((char *)static_cast<Other *>(&bottom) - (char *)&bottom);
    check("adjust: through the second vbtable pointer", places(&bottom, {0, other, 4}, static_cast<Shared *>(&bottom)));
    check("adjust: mdisp after the virtual base", places(&middle, {2, 0, 4}, (char *)static_cast<Shared *>(&middle) + 2));
}

static int handled;
static void __cdecl on_invalid(const wchar_t *, const wchar_t *, const wchar_t *, unsigned, __UINTPTR_TYPE__) {
    handled++;
}

static void strncnt() {
    const char open[3] = {'x', 'y', 'z'};
    check("strncnt: the terminator first", __strncnt("abc", 10) == 3);
    check("strncnt: count first", __strncnt("abcdef", 4) == 4);
    check("strncnt: count at the terminator", __strncnt("abc", 3) == 3);
    check("strncnt: an empty string", __strncnt("", 5) == 0);
    check("strncnt: no terminator within count", __strncnt(open, 3) == 3);
    check("strncnt: bytes above 0x7F", __strncnt("\xE9\x80\xFF", 9) == 3);
    check("strncnt: a huge count", __strncnt("ab", ~(__SIZE_TYPE__)0) == 2);
    check("strncnt: a count of 0", __strncnt("abc", 0) == 0);
}

static const DWORD FAULTED = 0xFA017;
static void __stdcall leave() {
    ExitThread(FAULTED);
}

/// An access violation continues in `leave`, which ends its thread. The
/// CONTEXT's stack pointer and instruction pointer are at 0x98 and 0xF8 (x64),
/// 0xC4 and 0xB8 (x86).
static long __stdcall on_fault(void **pointers) {
    const DWORD *record = (const DWORD *)pointers[0];
    char *context = (char *)pointers[1];
    if (record[0] != 0xC0000005)
        return 0;
    __UINTPTR_TYPE__ *sp = (__UINTPTR_TYPE__ *)(context + ABI(0x98, 0xC4));
    *sp = (*sp & ~(__UINTPTR_TYPE__)15) - sizeof(void *);
    *(__UINTPTR_TYPE__ *)(context + ABI(0xF8, 0xB8)) = (__UINTPTR_TYPE__)leave;
    return -1;
}

static long long answer;
static int error;
static DWORD __stdcall ask_null(void *count) {
    *_errno() = 0;
    answer = (long long)__strncnt(0, (__SIZE_TYPE__)count);
    error = *_errno();
    return 0;
}

/// Whether `__strncnt(NULL, count)` ends in an access violation.
static bool null_faults(__SIZE_TYPE__ count) {
    DWORD code = 0;
    answer = -1;
    error = -1;
    handled = 0;
    HANDLE thread = CreateThread(0, 0, ask_null, (void *)count, 0, 0);
    WaitForSingleObject(thread, 0xFFFFFFFF);
    GetExitCodeThread(thread, &code);
    CloseHandle(thread);
    return code == FAULTED;
}

static void strncnt_null() {
    invalid_handler old = _set_invalid_parameter_handler(on_invalid);
    void *vectored = AddVectoredExceptionHandler(1, on_fault);
    check("strncnt-null: a count of 0 is an access violation", null_faults(0));
    bool faults = null_faults(1);
    out(faults ? "strncnt-null-1 faults, handler calls " : "strncnt-null-1 returns, handler calls ");
    dec(handled);
    out(" answer ");
    dec(answer);
    out(" errno ");
    dec(error);
    out("\n");
    RemoveVectoredExceptionHandler(vectored);
    _set_invalid_parameter_handler(old);
}

static unsigned long long bits(double d) {
    unsigned long long u;
    __builtin_memcpy(&u, &d, 8);
    return u;
}

static void gamma() {
    static_assert(sizeof(long double) == 8, "MSVC's long double is a double");
    const double at[] = {0.5, 1.5, 3.0, 10.25, 171.5, 1e10, 1e300, 1e-300, -0.5, -2.5, -100.75};
    bool same = true;
    for (double x : at)
        same = same && bits(lgammal(x)) == bits(lgamma(x));
    check("lgammal: lgamma's value", same);
    check("lgammal: 1 and 2 are exactly 0", bits(lgammal(1.0L)) == 0 && bits(lgammal(2.0L)) == 0);
    double root = lgammal(0.5L) - 0.57236494292470008; // ln(sqrt(pi))
    check("lgammal: 1/2 is ln(sqrt(pi))", root > -1e-15 && root < 1e-15);
    double nan = lgammal(__builtin_nan(""));
    check("lgammal: a NaN", nan != nan);
    *_errno() = 0;
    check("lgammal: a pole is +infinity", bits(lgammal(0.0L)) == 0x7FF0000000000000ull && *_errno() == 34);
    *_errno() = 0;
    check("lgammal: a negative integer too", bits(lgammal(-3.0L)) == 0x7FF0000000000000ull && *_errno() == 34);
}

extern "C" void entry() {
    adjust();
    strncnt();
    gamma();
    strncnt_null();
    out("failures ");
    dec(msvc_failures);
    out("\n");
    ExitProcess((unsigned)msvc_failures);
}
