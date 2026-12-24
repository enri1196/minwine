// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx
//
// M8b Task 13 (D165, D167): the first fixture compiled for the Microsoft
// C++ exception ABI. `cargo xtask guest-progs` builds it with clang for
// x86_64-pc-windows-msvc, so every function with a try block or a cleanup
// names vcruntime140's `__CxxFrameHandler3` in its unwind information,
// every throw calls `_CxxThrowException` with a ThrowInfo, and catch
// blocks are funclets (FH3 metadata, magic 0x19930522). The same source
// compiled by Microsoft's cl gives the FH4 form (`/d2FH4`, the handler
// `vcruntime140_1!__CxxFrameHandler4`) and an MSVC-built FH3 form
// (`/d2FH4-`); D167 records those commands, which need a Windows host.
// `tools/cxxeh/inspect.py` decodes and checks the metadata of every form
// independently of the runtime under test.
//
// It is a self-check (D49): each line is `label yes|no`, and the exit code
// is the number of `no` lines. It is expected to pass against Microsoft's
// runtime; that has not been run (no Windows host). It cannot pass here
// before Task 14 implements the handler; Task 14 adds its conformance
// case. It covers, in the main thread and again in a second thread:
// - catch by const reference, by value (the runtime copies the exception
//   object with its copy constructor; the copy is destroyed by the catch
//   block, the exception object after the catch completes);
// - catch of a base class, of a second base (this-adjustment), of a
//   virtual base (vbtable adjustment), of pointers to derived and base,
//   and the const rule for pointers (a `const Plain *` is no `Plain *`);
// - catch (...), an unmatched exception propagating through frames whose
//   destructors run innermost first, nested try blocks in the try body and
//   in a catch block;
// - rethrow of the same object, a new exception thrown from a catch block
//   (the first object is destroyed), an exception thrown and caught inside
//   a catch block before rethrowing the first;
// - the balance of constructions and destructions at the end.
// It asserts nothing about the order of the catch object's copy against
// the destructors of the frames unwound (D165 leaves it open). Termination
// (an unmatched exception, an escaping destructor, a noexcept violation)
// and cross-DLL throws need their own fixtures (D165, Task 14).

#include "msvc_abi.h"

// ------------------------------------------------------------ bookkeeping

static int live;           // Obj objects alive
static int copies;         // Obj copy constructions
static int order[16];      // destructor ids, in order
static int order_n;

struct Obj {
    int v;
    explicit Obj(int x) : v(x) {
        live++;
    }
    Obj(const Obj &o) : v(o.v + 1000) {
        live++;
        copies++;
    }
    ~Obj() {
        live--;
        if (order_n < 16)
            order[order_n++] = v;
    }
};

struct Other {
    int w;
};

// Constant-initialized: no dynamic initializer, which needs the CRT.
struct Plain {
    int v;
};
static const Plain const_plain = {77};

struct Base {
    int b;
};
struct Derived : Base {
    int d;
};

struct Left {
    int l;
};
struct Right {
    int r;
};
struct Both : Left, Right {};

struct VBase {
    int vb;
};
struct V1 : virtual VBase {
    int x;
};
struct V2 : virtual VBase {
    int y;
};
struct Diamond : V1, V2 {
    Diamond() {
        vb = 7;
        x = 1;
        y = 2;
    }
};

static Derived global_derived;
static const Obj *volatile seen_address;

static void reset() {
    order_n = 0;
    copies = 0;
}

// ------------------------------------------------------------ throwers

__declspec(noinline) static void throw_obj(int v) {
    throw Obj(v);
}

__declspec(noinline) static void throw_derived() {
    Derived d;
    d.b = 5;
    d.d = 6;
    throw d;
}

__declspec(noinline) static void throw_both() {
    Both x;
    x.l = 1;
    x.r = 2;
    throw x;
}

__declspec(noinline) static void throw_diamond() {
    throw Diamond();
}

__declspec(noinline) static void throw_derived_pointer() {
    throw &global_derived;
}

__declspec(noinline) static void throw_const_pointer() {
    throw &const_plain;
}

// Two frames with cleanups and no try block: only their unwind maps run.
__declspec(noinline) static void inner_cleanup() {
    Obj a(41);
    throw_obj(42);
}

__declspec(noinline) static void outer_cleanup() {
    Obj b(31);
    inner_cleanup();
}

// ------------------------------------------------------------ cases

static void catch_matching() {
    reset();
    int got = 0;
    try {
        throw_obj(1);
    } catch (const Obj &o) {
        got = o.v;
        check("by-reference no-copy", copies == 0);
    }
    check("by-reference value", got == 1);
    check("by-reference destroyed", live == 0);

    reset();
    got = 0;
    try {
        throw_obj(2);
    } catch (Obj o) {
        got = o.v;
    }
    check("by-value copied", got == 1002 && copies == 1);
    check("by-value both destroyed", live == 0 && order_n == 2);

    got = 0;
    try {
        throw_derived();
    } catch (Other &) {
        got = -1;
    } catch (Base &b) {
        got = b.b;
    }
    check("base class", got == 5);

    got = 0;
    try {
        throw_both();
    } catch (Right &r) {
        got = r.r;
    }
    check("second base adjusted", got == 2);

    got = 0;
    try {
        throw_diamond();
    } catch (VBase &v) {
        got = v.vb;
    }
    check("virtual base adjusted", got == 7);

    bool same = false;
    try {
        throw_derived_pointer();
    } catch (Base *p) {
        same = p == static_cast<Base *>(&global_derived);
    }
    check("pointer to base", same);

    got = 0;
    try {
        throw_const_pointer();
    } catch (Plain *) {
        got = -1;
    } catch (const Plain *p) {
        got = p->v;
    }
    check("const pointer not matched by non-const", got == 77);

    got = 0;
    try {
        throw 42;
    } catch (long) {
        got = -1;
    } catch (...) {
        got = 1;
    }
    check("int not matched by long; catch-all", got == 1);
}

static void cleanup_and_nesting() {
    reset();
    int got = 0;
    try {
        outer_cleanup();
    } catch (Obj &o) {
        got = o.v;
        check("cleanup order 41 then 31", order_n == 2 && order[0] == 41 && order[1] == 31);
    }
    check("cleanup caught", got == 42 && live == 0);

    got = 0;
    try {
        try {
            throw_obj(3);
        } catch (Other &) {
            got = -1;
        }
    } catch (Obj &o) {
        got = o.v;
    }
    check("inner try skipped, outer caught", got == 3 && live == 0);

    got = 0;
    try {
        try {
            throw_obj(4);
        } catch (Obj &o) {
            got = o.v;
        }
        got += 10;
    } catch (...) {
        got = -1;
    }
    check("inner try caught, continued", got == 14 && live == 0);
}

static void rethrow_and_nested() {
    bool same = false;
    int destroyed_before = -1;
    try {
        try {
            throw_obj(5);
        } catch (Obj &a) {
            seen_address = &a;
            throw;
        }
    } catch (Obj &b) {
        same = &b == seen_address;
        destroyed_before = live;
    }
    check("rethrow same object", same && destroyed_before == 1);
    check("rethrow destroyed once", live == 0);

    int got = 0;
    try {
        try {
            throw_obj(6);
        } catch (Obj &) {
            Other o;
            o.w = 60;
            throw o;
        }
    } catch (Other &o) {
        got = o.w;
    }
    check("new exception from catch", got == 60 && live == 0);

    got = 0;
    try {
        try {
            throw_obj(7);
        } catch (Obj &a) {
            seen_address = &a;
            try {
                throw 8;
            } catch (int i) {
                got = i;
            }
            throw;
        }
    } catch (Obj &b) {
        got += b.v * 10;
        same = &b == seen_address;
    }
    check("nested handled, then rethrow first", got == 78 && same && live == 0);
}

static void run_all() {
    catch_matching();
    cleanup_and_nesting();
    rethrow_and_nested();
}

static DWORD __stdcall thread_main(void *) {
    out("thread\n");
    run_all();
    return 0;
}

extern "C" void entry() {
    out("main\n");
    run_all();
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
