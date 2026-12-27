// level: kernel32-only
// abi: msvc
// link: msvcrt_p19_cxx
// cflags: -fasync-exceptions
//
// M11 (D1329): C++ exceptions, casts and the terminate family of msvcrt.dll
// (tests/conformance/m11_b_p19_cxx). The scenarios are written from Microsoft
// Learn ("set_terminate (CRT)", "set_unexpected (CRT)", "_get_terminate",
// "_get_unexpected", "_set_se_translator", "Exceptions and stack unwinding in
// C++", "Run-Time Type Information", "setjmp") and the C++ standard's rules,
// not from another implementation's tests.
//
// The program's frames name a handler of its own that jumps to one of
// msvcrt's three, so that the same functions run over each of them.
//
//   handler-*  for __CxxFrameHandler, __CxxFrameHandler2, __CxxFrameHandler3:
//              which catch takes an object, in what order the frames between
//              are destroyed, a new exception out of a handler, and that every
//              copy of an exception object is destroyed once
//   cast-*     __RTDynamicCast, __RTCastToVoid, __RTtypeid
//   ends-*     terminate, unexpected and a throw; with nothing to throw, each
//              in a thread its handler ends
//   seh-*      _set_se_translator
//   jump-*     setjmp and longjmp by name
//
// It is a self-check (D49): each line is `label yes|no`, and the exit code is
// the number of `no` lines.

#include "msvc_abi.h"

// The floating-point marker MSVC objects reference; no CRT defines it here.
extern "C" int _fltused = 0;

// What clang looks up for `typeid`.
namespace std {
class type_info;
}

struct _EXCEPTION_POINTERS;
typedef void(__cdecl *ending)();
typedef void(__cdecl *translator)(unsigned, _EXCEPTION_POINTERS *);
__declspec(dllimport) ending __cdecl set_terminate(ending);
__declspec(dllimport) ending __cdecl set_unexpected(ending);
__declspec(dllimport) void __cdecl terminate();
__declspec(dllimport) void __cdecl unexpected();
__declspec(dllimport) translator __cdecl _set_se_translator(translator);
extern "C" {
__declspec(dllimport) ending _get_terminate();
__declspec(dllimport) ending _get_unexpected();
__declspec(dllimport) bool __uncaught_exception();
__declspec(dllimport) HANDLE __stdcall GetModuleHandleW(const wchar_t *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
__declspec(dllimport) void __stdcall RaiseException(DWORD, DWORD, DWORD, const void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitThread(DWORD);
typedef long(__stdcall *filter)(void ***);
__declspec(dllimport) filter __stdcall SetUnhandledExceptionFilter(filter);
__declspec(dllimport) int __stdcall GetExitCodeThread(HANDLE, DWORD *);
void *msvcrt_handler;
}

// The personality of every frame here: msvcrt's handler of the moment, with
// the registers and the stack as they came.
#ifdef __i386__
__asm__(".text\n.globl ___CxxFrameHandler3\n___CxxFrameHandler3:\n  jmpl *_msvcrt_handler\n");
#else
__asm__(".text\n.globl __CxxFrameHandler3\n__CxxFrameHandler3:\n  jmpq *msvcrt_handler(%rip)\n");
#endif

static void *function(const char *name) { return GetProcAddress(GetModuleHandleW(L"msvcrt.dll"), name); }

static const char *prefix;
static void line(const char *name, bool ok) {
    out(prefix);
    check(name, ok);
}

// ------------------------------------------------------------------ handlers

static char steps[32];
static int at;
static bool flying;

// Writes its letter when it is destroyed.
struct Step {
    char letter;
    ~Step() {
        flying = __uncaught_exception();
        steps[at++] = letter;
        steps[at] = 0;
    }
};

static bool stepped(const char *want) {
    int i = 0;
    while (want[i] && steps[i] == want[i])
        i++;
    bool same = steps[i] == want[i];
    at = 0;
    steps[0] = 0;
    return same;
}

struct Place {
    int line;
};
struct Reason {
    int why;
};
struct Report : Place, Reason {
    Report(int l, int w) {
        line = l;
        why = w;
    }
};

static int alive;
struct Counted {
    int value;
    Counted(int v) : value(v) { alive++; }
    Counted(const Counted &o) : value(o.value) { alive++; }
    ~Counted() { alive--; }
};

__declspec(noinline) static void report(int depth) {
    Step s{(char)('a' + depth)};
    if (depth == 3)
        throw Report(17, 23);
    report(depth + 1);
}

// The catch that takes it is the second of the outer block: the inner one has
// no clause for a Report.
__declspec(noinline) static int second_base() {
    try {
        Step s{'x'};
        try {
            report(0);
        } catch (int) {
            return -1;
        } catch (Place *) {
            return -2;
        }
    } catch (Counted &) {
        return -3;
    } catch (Reason &r) {
        return r.why;
    } catch (...) {
        return -4;
    }
    return 0;
}

__declspec(noinline) static int by_pointer() {
    Report r(1, 41);
    try {
        throw &r;
    } catch (Report &) {
        return -1;
    } catch (Reason *p) {
        return p->why;
    }
}

// A handler changes the object and passes it on; the next sees the change.
__declspec(noinline) static int passed_on() {
    try {
        try {
            throw Counted(5);
        } catch (Counted &c) {
            c.value *= 3;
            throw;
        }
    } catch (Counted c) {
        return c.value * 10 + alive;
    }
}

// A handler throws something else: the first object ends with its handler.
__declspec(noinline) static int replaced() {
    try {
        try {
            throw Counted(1);
        } catch (Counted &) {
            Step s{'h'};
            throw 9;
        }
    } catch (int v) {
        return v * 10 + alive;
    }
}

// An exception caught inside a handler leaves the outer one current.
__declspec(noinline) static int within() {
    try {
        try {
            throw Counted(2);
        } catch (...) {
            try {
                throw Counted(3);
            } catch (Counted &) {
            }
            throw;
        }
    } catch (Counted &c) {
        return c.value;
    }
}

static void handlers(const char *name, const char *label) {
    prefix = label;
    msvcrt_handler = function(name);
    line("exported", msvcrt_handler != nullptr);
    if (!msvcrt_handler)
        return;
    line("second-base", second_base() == 23);
    line("order", stepped("dcbax"));
    line("flying", flying && !__uncaught_exception());
    line("pointer", by_pointer() == 41);
    // The object, and the copy the clause takes.
    line("passed-on", passed_on() == 152);
    line("replaced", replaced() == 90);
    line("replaced-step", stepped("h"));
    line("within", within() == 2);
    line("all-destroyed", alive == 0);
}

// --------------------------------------------------------------------- casts

struct Shape {
    virtual int sides() { return 0; }
    int color;
};
struct Named {
    virtual const char *name() { return ""; }
    int length;
};
struct Square : Shape, Named {
    int sides() override { return 4; }
    int edge;
};
struct Tile : Square {
    int row;
};

static Square square;
static Tile tile;

static void casts() {
    Named *volatile n = &square;
    Named *volatile t = &tile;
    Shape *volatile s = &tile;
    Named *volatile null = nullptr;
    prefix = "cast-";
    line("down", dynamic_cast<Square *>(n) == &square);
    line("too-far-down", dynamic_cast<Tile *>(n) == nullptr);
    line("to-the-end", dynamic_cast<Tile *>(t) == &tile);
    line("across", dynamic_cast<Shape *>(t) == s);
    line("null", dynamic_cast<Square *>(null) == nullptr);
    line("whole-object", dynamic_cast<void *>(t) == (void *)&tile);
    line("reference", &dynamic_cast<Square &>(*t) == &tile);
    Named &named = *n;
    Shape &shape = *s;
    line("type-of-object", &typeid(named) == &typeid(Square) && &typeid(shape) == &typeid(Tile));
}

// -------------------------------------------------------------------- endings

static DWORD run(DWORD(__stdcall *f)(void *)) {
    DWORD code = 0;
    HANDLE t = CreateThread(nullptr, 0, f, nullptr, 0, nullptr);
    WaitForSingleObject(t, 0xFFFFFFFF);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    return code;
}

static int visited;
static void __cdecl leave() { ExitThread(70 + visited); }
static void __cdecl visit() { visited++; }

static DWORD __stdcall by_call(void *) {
    if (_get_terminate() != nullptr)
        return 1;
    set_terminate(leave);
    terminate();
    return 2;
}

static long __stdcall unhandled(void ***exception) {
    if (**(DWORD **)exception == 0xE06D7363) ExitThread(72);
    return 0;
}

// Nothing is being handled: no function of the thread's catches it, and it ends
// the program unhandled, not through terminate (native run 52106714478, which
// ended here: what follows in this program is not confirmed).
static DWORD __stdcall by_empty_throw(void *) {
    set_terminate(leave);
    SetUnhandledExceptionFilter(unhandled);
    try {
        throw;
    } catch (Counted &) {
    }
    return 4;
}

static DWORD __stdcall by_unexpected(void *) {
    set_terminate(leave);
    set_unexpected(visit);
    unexpected();
    return 3;
}

static DWORD __stdcall by_unexpected_alone(void *) {
    set_unexpected(leave);
    unexpected();
    return 4;
}

static void endings() {
    prefix = "ends-";
    line("terminate", run(by_call) == 70);
    line("empty-throw", run(by_empty_throw) == 72);
    line("unexpected-returns", run(by_unexpected) == 71 && visited == 1);
    line("unexpected", run(by_unexpected_alone) == 71);
    line("no-handler", _get_terminate() == nullptr && _get_unexpected() == nullptr);
    line("previous", set_terminate(leave) == nullptr && set_terminate(visit) == leave && _get_terminate() == visit);
    line("previous-unexpected", set_unexpected(visit) == nullptr && _get_unexpected() == visit);
    line("other-slot", set_unexpected(nullptr) == visit && set_terminate(nullptr) == visit);
}

// ---------------------------------------------------------------- translation

struct Fault {
    unsigned code;
};
static void __cdecl to_fault(unsigned code, _EXCEPTION_POINTERS *) { throw Fault{code}; }

__declspec(noinline) static void raise(DWORD code) {
    Step s{'r'};
    RaiseException(code, 0, 0, nullptr);
}

__declspec(noinline) static unsigned caught(DWORD code) {
    try {
        raise(code);
    } catch (Fault &f) {
        return f.code;
    } catch (...) {
        return 1;
    }
    return 0;
}

static DWORD __stdcall caught_there(void *) { return caught(0xE0000042); }

static void translation() {
    prefix = "seh-";
    line("untranslated", caught(0xE0000042) == 1);
    line("untranslated-step", stepped("r"));
    line("first", _set_se_translator(to_fault) == nullptr);
    line("translated", caught(0xE0000042) == 0xE0000042);
    line("translated-step", stepped("r"));
    line("own-exceptions", passed_on() == 152);
    line("other-thread", run(caught_there) == 1);
    line("previous", _set_se_translator(nullptr) == to_fault);
    line("removed", caught(0xE0000042) == 1);
}

// ----------------------------------------------------------------------- jumps

typedef int(__cdecl *set_jump)(void *, void *);
typedef void(__cdecl *long_jump)(void *, int);
alignas(16) static char buffer[512];

// The compiler does not know that the call below returns twice, so what is used
// after it is volatile, and the function is not optimised.
__declspec(noinline) __attribute__((optnone)) static int jumped(const char *name, int value) {
    set_jump set = (set_jump)function(name);
    long_jump jump = (long_jump)function("longjmp");
    volatile int before = value + 1;
    if (!set || !jump)
        return -1;
    int r = set(buffer, nullptr);
    if (r == 0)
        jump(buffer, value);
    return r * 100 + before;
}

static void jumps() {
    prefix = "jump-";
    line("setjmp", jumped("setjmp", 5) == 506);
    line("setjmp-zero", jumped("setjmp", 0) == 101);
#ifndef __i386__
    line("setjmpex", jumped("_setjmpex", 6) == 607);
    line("local-unwind", function("_local_unwind") != nullptr);
#endif
}

extern "C" void entry() {
    handlers("__CxxFrameHandler", "handler-1-");
    handlers("__CxxFrameHandler2", "handler-2-");
    handlers("__CxxFrameHandler3", "handler-3-");
    casts();
    endings();
    translation();
    jumps();
    ExitProcess(msvc_failures);
}
