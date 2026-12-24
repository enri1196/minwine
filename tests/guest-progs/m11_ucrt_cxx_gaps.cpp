// level: kernel32-only
// abi: msvc
// link: ucrtbase_cxx vcruntime140_telemetry
//
// M11 (D913): the ucrtbase and vcruntime140 functions Clair Obscur's DLLs
// import that minwine lacked. The game's dbghelp.dll imports the C++
// exception functions and the name undecorator from ucrtbase (through
// api-ms-win-crt-private-l1-1-0); this program's frames name ucrtbase's
// `__CxxFrameHandler3` and its throws call ucrtbase's `_CxxThrowException`
// (ucrtbase_cxx.def), the way such an image's do.
//
//   eh          a typed catch, a base-class catch, a rethrow, a destructor
//               run by the unwind, `__uncaught_exception` inside and outside
//               that destructor; again in a second thread
//   undname     `__unDName` and `__unDNameEx`: a member function, a
//               constructor, a global function, a static datum, a vftable,
//               `UNDNAME_NAME_ONLY` and `UNDNAME_NO_MS_KEYWORDS`, a given
//               buffer (truncated to `buflen - 1`), NULL for a name outside
//               the grammar and for an unsupported flag
//   math        nexttoward, nexttowardf (C17 7.12.11.4)
//   stdio       tmpfile: a w+b stream that reads back what was written
//   vcruntime   __telemetry_main_invoke_trigger and _return_trigger return
//
// It is a self-check (D49): each line is `label yes|no`, and the exit code
// is the number of `no` lines. The undecorated texts are Microsoft's
// documented forms, not observed on Windows (D913: inferred), so the case
// is `oracle = no`.

#include "msvc_abi.h"

// The floating-point marker MSVC objects reference; no CRT defines it here.
extern "C" int _fltused = 0;

typedef __SIZE_TYPE__ size_t;
struct FILE;

extern "C" {
__declspec(dllimport) bool __uncaught_exception(void);
__declspec(dllimport) char *__unDName(char *, const char *, int, void *(*)(size_t), void (*)(void *), unsigned short);
__declspec(dllimport) char *__unDNameEx(char *, const char *, int, void *(*)(size_t), void (*)(void *),
                                        char *(*)(long), unsigned long);
__declspec(dllimport) double nexttoward(double, long double);
__declspec(dllimport) float nexttowardf(float, long double);
__declspec(dllimport) FILE *tmpfile(void);
__declspec(dllimport) size_t fwrite(const void *, size_t, size_t, FILE *);
__declspec(dllimport) size_t fread(void *, size_t, size_t, FILE *);
__declspec(dllimport) void rewind(FILE *);
__declspec(dllimport) int fclose(FILE *);
__declspec(dllimport) void *malloc(size_t);
__declspec(dllimport) void free(void *);
__declspec(dllimport) void __telemetry_main_invoke_trigger(void *);
__declspec(dllimport) void __telemetry_main_return_trigger(void *);
}

static bool same(const char *a, const char *b) {
    if (!a || !b)
        return a == b;
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

struct Base {
    int code;
};

struct Derived : Base {
    int extra;
};

static int destroyed;
static bool uncaught_in_dtor;

struct Guard {
    ~Guard() {
        uncaught_in_dtor = __uncaught_exception();
        destroyed++;
    }
};

__declspec(noinline) static void throw_derived(int code) {
    Guard g;
    Derived d;
    d.code = code;
    d.extra = 1;
    throw d;
}

__declspec(noinline) static int rethrown(int code) {
    try {
        try {
            throw code;
        } catch (...) {
            throw;
        }
    } catch (int v) {
        return v;
    }
    return -1;
}

static void eh(const char *prefix) {
    char label[64];
    auto name = [&](const char *what) {
        int n = 0;
        for (const char *p = prefix; *p; p++)
            label[n++] = *p;
        for (const char *p = what; *p; p++)
            label[n++] = *p;
        label[n] = 0;
        return label;
    };
    int got = 0;
    try {
        throw 7;
    } catch (int v) {
        got = v;
    }
    check(name("eh-typed-catch"), got == 7);
    destroyed = 0;
    uncaught_in_dtor = false;
    int base = 0;
    try {
        throw_derived(42);
    } catch (const Base &b) {
        base = b.code;
    }
    check(name("eh-base-catch"), base == 42);
    check(name("eh-unwind-ran-destructor"), destroyed == 1);
    check(name("eh-uncaught-in-unwinding-destructor"), uncaught_in_dtor);
    check(name("eh-uncaught-outside"), !__uncaught_exception());
    check(name("eh-rethrow"), rethrown(9) == 9);
    {
        Guard g;
    }
    check(name("eh-uncaught-in-plain-destructor"), !uncaught_in_dtor);
}

static DWORD __stdcall thread(void *) {
    eh("thread-");
    return 0;
}

static void *get(size_t n) {
    return malloc(n);
}

static void put(void *p) {
    free(p);
}

static void undname() {
    struct {
        const char *in;
        unsigned short flags;
        const char *out;
    } cases[] = {
        {"?f@C@@QEAAXXZ", 0, "public: void __cdecl C::f(void) __ptr64"},
        {"?what@exception@std@@UEBAPEBDXZ", 0,
         "public: virtual char const * __ptr64 __cdecl std::exception::what(void)const __ptr64"},
        {"??0C@@QEAA@XZ", 0, "public: __cdecl C::C(void) __ptr64"},
        {"?g@@YAHH@Z", 0, "int __cdecl g(int)"},
        {"?x@C@@2HA", 0, "public: static int C::x"},
        {"??_7C@@6B@", 0, "const C::`vftable'"},
        {"?what@exception@std@@UEBAPEBDXZ", 0x1000, "std::exception::what"},
        {"?f@C@@QEAAXXZ", 0x0002, "public: void C::f(void)"},
    };
    bool all = true;
    for (auto &c : cases) {
        char *s = __unDName(0, c.in, 0, get, put, c.flags);
        if (!same(s, c.out)) {
            all = false;
            out("  got: ");
            out(s ? s : "(null)");
            out("\n");
        }
        if (s)
            free(s);
    }
    check("undname-allocated-texts", all);
    char buf[5] = {'x', 'x', 'x', 'x', 'x'};
    char *s = __unDName(buf, "?g@@YAHH@Z", 5, get, put, 0);
    check("undname-given-buffer-returned", s == buf);
    check("undname-given-buffer-truncated", same(buf, "int "));
    char *e = __unDNameEx(0, "?g@@YAHH@Z", 0, get, put, 0, 0x1000);
    check("undnameex-name-only", same(e, "g"));
    if (e)
        free(e);
    check("undname-outside-grammar-null", __unDName(0, "?junk", 0, get, put, 0) == 0);
    check("undname-unsupported-flag-null", __unDName(0, "?g@@YAHH@Z", 0, get, put, 0x4000) == 0);
}

static unsigned long long bits(double d) {
    unsigned long long u;
    __builtin_memcpy(&u, &d, 8);
    return u;
}

static unsigned bitsf(float f) {
    unsigned u;
    __builtin_memcpy(&u, &f, 4);
    return u;
}

static void math() {
    check("nexttoward-up", bits(nexttoward(1.0, 2.0)) == 0x3FF0000000000001ull);
    check("nexttoward-down", bits(nexttoward(1.0, 0.0)) == 0x3FEFFFFFFFFFFFFFull);
    check("nexttoward-equal", bits(nexttoward(1.0, 1.0)) == 0x3FF0000000000000ull);
    // y is a double between 1.0f and the next float: the step is upward.
    check("nexttowardf-up-by-double", bitsf(nexttowardf(1.0f, 1.0000000001)) == 0x3F800001u);
    check("nexttowardf-down", bitsf(nexttowardf(1.0f, 0.5)) == 0x3F7FFFFFu);
    check("nexttowardf-equal", bitsf(nexttowardf(1.0f, 1.0)) == 0x3F800000u);
    check("nexttowardf-zero-to-negative", bitsf(nexttowardf(0.0f, -1.0)) == 0x80000001u);
    check("nexttowardf-signed-zero-equal", bitsf(nexttowardf(0.0f, -0.0)) == 0x80000000u);
}

static void stdio() {
    FILE *f = tmpfile();
    check("tmpfile-stream", f != 0);
    if (!f)
        return;
    check("tmpfile-write", fwrite("abc", 1, 3, f) == 3);
    rewind(f);
    char b[4] = {0, 0, 0, 0};
    check("tmpfile-read-back", fread(b, 1, 3, f) == 3 && same(b, "abc"));
    check("tmpfile-close", fclose(f) == 0);
}

extern "C" void entry() {
    eh("");
    HANDLE t = CreateThread(0, 0, thread, 0, 0, 0);
    WaitForSingleObject(t, 0xFFFFFFFF);
    CloseHandle(t);
    undname();
    math();
    stdio();
    __telemetry_main_invoke_trigger(0);
    __telemetry_main_return_trigger(0);
    check("telemetry-triggers-return", true);
    ExitProcess(msvc_failures);
}
