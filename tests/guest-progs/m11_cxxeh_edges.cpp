// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx vcruntime140_count
//
// The exception object's lifetime and the thread's state after an unusual
// way out of a catch block or of a destructor (D1460). Built for the
// Microsoft C++ ABI as cxxeh.cpp. Checked by the program itself (D49): each
// line is `label yes|no`, and the exit code is the number of `no` lines.
//
// The exception object lives until the last active handler for it exits
// ([except.throw]/4 of the C++ standard). `try { throw; } catch (...) {}`
// inside a catch block makes a second handler active for the same object:
// - the inner handler ends, or is left by another exception, and the object
//   is still there for the outer one, which destroys it, once;
// - so too when the inner handler is in a called function, when it is left by
//   a return, and with two of them inside one another;
// - an object that the inner handler rethrows again passes through both.
// A destructor that runs on the way to a C++ handler may raise a structured
// exception, which an `__except` further out takes. Then:
// - `__uncaught_exceptions()` is what it was, not one more for good;
// - no exception is current, and later exceptions work.
// In the main thread and in a second one.

#include "msvc_abi.h"

extern "C" {
__declspec(dllimport) int __uncaught_exceptions(void);
__declspec(dllimport) void **__current_exception(void);
__declspec(dllimport) void __stdcall RaiseException(DWORD, DWORD, DWORD, const __UINTPTR_TYPE__ *);
unsigned long __cdecl _exception_code(void);
}

/// An object that knows whether it is alive.
static int made, destroyed, destroyed_twice;

struct Obj {
    unsigned alive;
    int v;
    explicit Obj(int x) : alive(0xA11CEu), v(x) {
        made++;
    }
    Obj(const Obj &o) : alive(0xA11CEu), v(o.v) {
        made++;
    }
    ~Obj() {
        if (alive != 0xA11CEu)
            destroyed_twice++;
        alive = 0xDEADu;
        destroyed++;
    }
};

struct Other {
    int w;
};

static void reset() {
    made = destroyed = destroyed_twice = 0;
}

static bool alive(const Obj &o) {
    return destroyed == 0 && *(const volatile unsigned *)&o.alive == 0xA11CEu;
}

static bool once() {
    return made == 1 && destroyed == 1 && destroyed_twice == 0;
}

__declspec(noinline) static void throw_obj(int v) {
    throw Obj(v);
}

/// The number the current exception's object has, by rethrowing it.
__declspec(noinline) static int peek() {
    try {
        throw;
    } catch (const Obj &o) {
        return o.v;
    } catch (...) {
        return -1;
    }
}

__declspec(noinline) static void rethrow_as_other() {
    try {
        throw;
    } catch (...) {
        throw Other{5};
    }
}

static void nested_rethrow() {
    reset();
    bool ok = false;
    try {
        throw_obj(1);
    } catch (Obj &o) {
        try {
            throw;
        } catch (...) {
        }
        ok = alive(o);
    }
    check("object alive after an inner handler of it ends", ok);
    check("  and destroyed once", once());

    reset();
    ok = false;
    try {
        throw_obj(2);
    } catch (Obj &o) {
        int seen = peek();
        ok = seen == 2 && peek() == 2 && alive(o);
    }
    check("object alive after a called function handled it, twice", ok);
    check("  and destroyed once", once());

    reset();
    ok = false;
    int depth = 0;
    try {
        throw_obj(3);
    } catch (Obj &a) {
        try {
            throw;
        } catch (Obj &b) {
            try {
                throw;
            } catch (Obj &c) {
                depth = &a == &b && &b == &c ? 3 : 1;
            }
            ok = alive(b);
        }
        ok = ok && alive(a);
    }
    check("object alive through three handlers", ok && depth == 3);
    check("  and destroyed once", once());

    reset();
    ok = false;
    try {
        throw_obj(4);
    } catch (Obj &o) {
        try {
            rethrow_as_other();
        } catch (Other &x) {
            ok = x.w == 5 && alive(o);
        }
        ok = ok && alive(o);
    }
    check("object alive after a new exception left the inner handler", ok);
    check("  and destroyed once", once());

    reset();
    int got = 0;
    try {
        try {
            throw_obj(5);
        } catch (Obj &) {
            rethrow_as_other();
        }
    } catch (Other &x) {
        got = x.w;
    }
    check("a new exception left both handlers", got == 5);
    check("  and the object was destroyed once", once());

    reset();
    got = 0;
    try {
        try {
            throw_obj(6);
        } catch (Obj &) {
            try {
                throw;
            } catch (Obj &) {
                throw;
            }
        }
    } catch (Obj &o) {
        got = alive(o) ? o.v : -1;
    }
    check("object rethrown out of both handlers", got == 6);
    check("  and destroyed once", once());
}

// ------------------------------------------------------------ structured exceptions

#define RAISED 0xE0001460u

struct Raises {
    ~Raises() {
        RaiseException(RAISED, 0, 0, 0);
    }
};

static int uncaught;

struct Counts {
    ~Counts() {
        uncaught = __uncaught_exceptions();
    }
};

__declspec(noinline) static void raise_while_unwinding() {
    Raises r;
    Counts c;
    throw Other{7};
}

__declspec(noinline) static void raise_and_miss() {
    try {
        raise_while_unwinding();
    } catch (Other &) {
        check("the C++ handler ran after the destructor raised", false);
    }
}

/// Run `f`; whether RAISED came out of it. A C++ exception is not taken.
__declspec(noinline) static bool raised(void (*f)()) {
    __try {
        f();
    } __except (_exception_code() == RAISED) {
        return true;
    }
    return false;
}

__declspec(noinline) static void rethrow_and_raise() {
    try {
        throw_obj(8);
    } catch (Obj &) {
        try {
            throw;
        } catch (...) {
            RaiseException(RAISED, 0, 0, 0);
        }
    }
}

static void structured() {
    uncaught = -1;
    check("a destructor's structured exception passes the C++ handler", raised(raise_and_miss));
    check("  one exception uncaught before it", uncaught == 1);
    check("  none after it", __uncaught_exceptions() == 0);
    check("  and none is current", *__current_exception() == 0);

    uncaught = -1;
    int got = 0;
    try {
        Counts c;
        throw_obj(9);
    } catch (Obj &o) {
        got = o.v;
    }
    check("a later exception counts one", got == 9 && uncaught == 1 && __uncaught_exceptions() == 0);

    reset();
    check("a structured exception left two handlers of one object", raised(rethrow_and_raise));
    check("  and the object was destroyed once", once());
    check("  and none is current", *__current_exception() == 0);
}

static DWORD __stdcall thread_main(void *) {
    out("thread\n");
    nested_rethrow();
    structured();
    return 0;
}

extern "C" void entry() {
    out("main\n");
    nested_rethrow();
    structured();
    HANDLE h = CreateThread(0, 0, thread_main, 0, 0, 0);
    check("thread created", h != 0);
    if (h) {
        WaitForSingleObject(h, 0xFFFFFFFF);
        CloseHandle(h);
    }
    out("failures ");
    dec(msvc_failures);
    out("\n");
    ExitProcess((unsigned)msvc_failures);
}
