// level: kernel32-only
// link: c++ c++abi unwind
// cflags: -static -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M7: C++ exceptions, through libunwind's SEH personality over our ntdll
// (RaiseException, RtlUnwindEx, RtlLookupFunctionEntry, RtlVirtualUnwind).
// libc++, libc++abi and libunwind are linked statically, over the
// cxxrt.h shim (D82). Throw and catch by type and by base class,
// catch (...), rethrow, destructors of every frame unwound, nested
// try blocks, an exception thrown from a callback that kernelbase and
// ntdll call (InitOnceExecuteOnce: our Rust frames, D81), and all of it
// in a second thread too.

#include "k32.h"
#include "cxxrt.h"

#include <exception>

K32_TLS_DIRECTORY(0);

struct Base {
    int v;
};
struct Derived : Base {};

struct Error : std::exception {
    const char *what() const noexcept override {
        return "Error";
    }
};

struct Guard {
    const char *name;
    explicit Guard(const char *n) : name(n) {}
    ~Guard() {
        out("    ~");
        out(name);
        out("\n");
    }
};

__attribute__((noinline)) static void throw_int(int v) {
    Guard g("throw_int");
    throw v;
}

__attribute__((noinline)) static void deeper(int n) {
    Guard g(n == 0 ? "deeper 0" : n == 1 ? "deeper 1" : "deeper 2");
    if (n == 0)
        throw Derived{{n + 40}};
    deeper(n - 1);
}

__attribute__((noinline)) static void throw_error() {
    throw Error();
}

static BOOL CALLBACK throwing_init(PINIT_ONCE once, PVOID param, PVOID *ctx) {
    (void)once, (void)param, (void)ctx;
    Guard g("init callback");
    throw 77;
}

static void run(const char *who) {
    out(who);
    out(":\n");

    try {
        throw_int(5);
    } catch (int v) {
        out("  caught int ");
        dec(v);
        out("\n");
    }

    try {
        deeper(2);
    } catch (Base &b) {
        out("  caught Base& ");
        dec(b.v);
        out("\n");
    }

    try {
        throw_error();
    } catch (std::exception &e) {
        out("  caught std::exception& ");
        out(e.what());
        out("\n");
    }

    try {
        try {
            throw_int(6);
        } catch (int v) {
            out("  inner caught ");
            dec(v);
            out(", rethrowing\n");
            throw;
        }
    } catch (int v) {
        out("  outer caught ");
        dec(v);
        out("\n");
    }

    try {
        try {
            throw_int(8);
        } catch (Base &) {
            out("unreachable\n");
        }
    } catch (...) {
        out("  caught ... after a non-matching handler\n");
    }

    try {
        try {
            throw_int(9);
        } catch (int) {
            out("  throwing a new exception from a handler\n");
            throw Derived{{10}};
        }
    } catch (Derived &d) {
        out("  caught Derived& ");
        dec(d.v);
        out("\n");
    }

    INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    try {
        InitOnceExecuteOnce(&once, throwing_init, 0, 0);
        out("unreachable\n");
    } catch (int v) {
        out("  caught from InitOnceExecuteOnce ");
        dec(v);
        out("\n");
    }

    check("  no exception in flight", std::uncaught_exceptions() == 0);
}

static DWORD WINAPI worker(LPVOID p) {
    (void)p;
    run("second thread");
    return 0;
}

extern "C" int entry() {
    run("main thread");
    HANDLE t = CreateThread(0, 0, worker, 0, 0, 0);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    return 0;
}
