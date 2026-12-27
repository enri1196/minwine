// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx ucrtbase_signal
//
// M8b Task 14 (D165, D168): how a C++ exception ends the process when
// nothing may or can catch it. Built for the Microsoft C++ ABI with clang
// (FH3). The argument picks one case. Checked by the program itself (D49):
// each line is `label yes|no`, and the process exits with the number of
// `no` lines, from the point that observes the end:
// - unhandled: nothing catches a throw. The thread's unhandled-exception
//   filter (SetUnhandledExceptionFilter) sees the record D165 describes
//   (code 0xE06D7363, noncontinuable, 4 parameters: the magic, the object,
//   the ThrowInfo, the image base) before any destructor of the frames in
//   between has run: nothing is unwound in the search phase.
// - rethrow: a `throw;` with no current exception is one that no C++ frame
//   catches (native runs C3 and C4, docs/m11-evidence/typed, D1462): the filter
//   sees the magic with no object and no ThrowInfo. A program with the C
//   runtime's startup has a filter there that calls terminate().
// - noexcept, dtor, copy: terminate() is called (Learn
//   "terminate", "noexcept (C++)", [except.terminate]): an exception
//   leaving a noexcept function, a destructor during unwinding, and the catch
//   object's copy constructor (there abort() itself, native run C4, D1462).
//   terminate() calls abort(), which raises SIGABRT (Learn "abort"); the
//   SIGABRT handler checks the point reached. Nothing after the throw may
//   run.
// The order of terminate against the unwinding of the frames in between
// is not asserted (D165 leaves it open).

#include "msvc_abi.h"

typedef struct {
    DWORD code, flags;
    void *record, *address;
    DWORD count;
    __UINTPTR_TYPE__ info[15];
} Record;

typedef struct {
    Record *record;
    void *context;
} Pointers;

extern "C" {
__declspec(dllimport) void *__stdcall SetUnhandledExceptionFilter(long(__stdcall *)(Pointers *));
__declspec(dllimport) HANDLE __stdcall GetModuleHandleA(const char *);
__declspec(dllimport) const char *__stdcall GetCommandLineA(void);
void (*signal(int, void (*)(int)))(int);
}

static int live;
static int stage;
static const void *thrown_at;

struct Obj {
    int v;
    explicit Obj(int x) : v(x) {
        live++;
        thrown_at = this;
    }
    Obj(const Obj &o) : v(o.v) {
        live++;
    }
    ~Obj() {
        live--;
    }
};

struct BadCopy {
    BadCopy() {}
    BadCopy(const BadCopy &) {
        throw 5;
    }
};

struct BadDtor {
    ~BadDtor() noexcept(false) {
        throw 6;
    }
};

static void finish(void) {
    out("failures ");
    dec(msvc_failures);
    out("\n");
    ExitProcess((unsigned)msvc_failures);
}

static long __stdcall filter(Pointers *p) {
    Record *r = p->record;
    check("unhandled filter called", stage == 1);
    check("  code 0xE06D7363", r->code == 0xE06D7363u);
    check("  noncontinuable", (r->flags & 1) != 0);
    check("  every parameter", r->count == CXX_PARAMETERS);
    check("  magic 0x19930520", r->info[0] == 0x19930520u);
    check("  the thrown object", (const void *)r->info[1] == thrown_at);
    check("  a ThrowInfo", r->info[2] != 0);
#ifndef __i386__
    check("  this image's base", (HANDLE)r->info[3] == GetModuleHandleA(0));
#endif
    check("  no destructor ran (the local and the thrown object live)", live == 2);
    finish();
    return 0;
}

static long __stdcall nothing_filter(Pointers *p) {
    Record *r = p->record;
    check("unhandled filter called", stage == 1);
    check("  code 0xE06D7363", r->code == 0xE06D7363u);
    check("  no object and no ThrowInfo", r->info[1] == 0 && r->info[2] == 0);
    finish();
    return 0;
}

static void on_abort(int) {
    check("terminate() reached abort()", stage == 1);
    finish();
}

__declspec(noinline) static void throw_obj(int v) {
    throw Obj(v);
}

__declspec(noinline) static void unhandled(void) {
    Obj local(1);
    throw_obj(2);
}

__declspec(noinline) static void leaves_noexcept(void) noexcept {
    throw_obj(3);
}

__declspec(noinline) static void unwinds_bad_dtor(void) {
    BadDtor d;
    throw_obj(4);
}

__declspec(noinline) static void bad_copy(void) {
    try {
        throw BadCopy();
    } catch (BadCopy b) {
        // Named: an unnamed parameter has no catch object (dispCatchObj 0),
        // so nothing would be copied.
        (void)b;
        check("catch block entered after a failed copy", false);
    }
}

__declspec(noinline) static void rethrow_nothing(void) {
    try {
        throw;
    } catch (...) {
        check("catch (...) of a rethrow with no exception", false);
    }
}

static bool is(const char *a, const char *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

extern "C" void entry() {
    const char *cmd = GetCommandLineA();
    const char *arg = cmd;
    for (const char *p = cmd; *p; p++)
        if (*p == ' ')
            arg = p + 1;
    signal(22, on_abort);  // SIGABRT
    stage = 1;
    if (is(arg, "unhandled")) {
        SetUnhandledExceptionFilter(filter);
        unhandled();
    } else if (is(arg, "noexcept")) {
        // A handler outside: clang's noexcept is a cleanup that calls
        // __std_terminate, which runs only when something unwinds; MSVC's
        // is EHFlags 4, which terminates in the search (D165). The call
        // goes through a pointer of a type that may throw: a direct call of
        // a noexcept function cannot throw, so clang drops the try block.
        void (*volatile call)(void) = leaves_noexcept;
        try {
            call();
        } catch (...) {
            check("catch after leaving a noexcept function", false);
        }
    } else if (is(arg, "dtor")) {
        try {
            unwinds_bad_dtor();
        } catch (...) {
            check("catch after a destructor threw", false);
        }
    } else if (is(arg, "copy")) {
        bad_copy();
    } else if (is(arg, "rethrow")) {
        SetUnhandledExceptionFilter(nothing_filter);
        rethrow_nothing();
    } else {
        check("a known case", false);
    }
    stage = 2;
    check("the process ended at the throw", false);
    finish();
}
