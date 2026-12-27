// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx vcruntime140_count
// cflags: -Wno-unused-function
//
// What the C++ runtime does in the cases that no documentation settles
// (D1460). It only observes: each line is `name=value`. The cases that may end
// the process run in a child, `m11_cxxeh_probe.exe <case>`, whose exit code is
// the value; 77 means that it came to its end.
//
//   rethrow.*    how often an exception object is destroyed when an inner
//                handler of the same object ends, before and after the outer
//   uncaught.*   __uncaught_exceptions() in a destructor that a structured
//                exception runs, in one that a C++ exception runs, and after a
//                structured exception left such a destructor
//   child.copy   a structured exception out of the copy constructor of a
//                `catch (T t)`
//   child.object one out of the exception object's destructor, at the end of
//                the handler
// and in both the current exception and the count after it.

#include "msvc_abi.h"

extern "C" {
__declspec(dllimport) int __uncaught_exceptions(void);
__declspec(dllimport) void **__current_exception(void);
__declspec(dllimport) void __stdcall RaiseException(DWORD, DWORD, DWORD, const __UINTPTR_TYPE__ *);
__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD);
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *,
                                                   const char *, void *, void *);
__declspec(dllimport) int __stdcall GetExitCodeProcess(HANDLE, DWORD *);
__declspec(dllimport) DWORD __stdcall SetErrorMode(DWORD);
unsigned long __cdecl _exception_code(void);
}

#define RAISED 0xE0001461u

static void value(const char *name, long long v) {
    out(name);
    out("=");
    dec(v);
    out("\n");
}

static void hex(const char *name, DWORD v) {
    out(name);
    out("=0x");
    for (int i = 28; i >= 0; i -= 4)
        out_n(&"0123456789ABCDEF"[(v >> i) & 15], 1);
    out("\n");
}

static int destroyed;
static bool raise_in_copy, raise_in_destructor;

struct Obj {
    int v;
    explicit Obj(int x) : v(x) {}
    Obj(const Obj &o) : v(o.v) {
        if (raise_in_copy)
            RaiseException(RAISED, 0, 0, 0);
    }
    // The runtime, not the compiler, is asked what may leave it.
    ~Obj() noexcept(false) {
        destroyed++;
        if (raise_in_destructor)
            RaiseException(RAISED, 0, 0, 0);
    }
};

struct Other {
    int w;
};

static int uncaught;

struct Counts {
    ~Counts() {
        uncaught = __uncaught_exceptions();
    }
};

struct Raises {
    ~Raises() {
        RaiseException(RAISED, 0, 0, 0);
    }
};

__declspec(noinline) static void rethrow() {
    int inner = -1, twice = -1;
    destroyed = 0;
    try {
        throw Obj(1);
    } catch (Obj &) {
        try {
            throw;
        } catch (...) {
        }
        inner = destroyed;
        try {
            throw;
        } catch (...) {
        }
        twice = destroyed;
    }
    value("rethrow.destroyed-after-inner", inner);
    value("rethrow.destroyed-after-second-inner", twice);
    value("rethrow.destroyed-after-outer", destroyed);
}

__declspec(noinline) static void raise_past_counts() {
    Counts c;
    RaiseException(RAISED, 0, 0, 0);
}

__declspec(noinline) static void throw_past_counts() {
    Counts c;
    throw Other{2};
}

__declspec(noinline) static void raise_in_unwind() {
    try {
        Raises r;
        throw Other{3};
    } catch (Other &) {
        out("uncaught.handler-ran\n");
    }
}

__declspec(noinline) static bool raised(void (*f)()) {
    __try {
        f();
    } __except (_exception_code() == RAISED) {
        return true;
    }
    return false;
}

static void counts() {
    uncaught = -1;
    raised(raise_past_counts);
    value("uncaught.in-destructor-structured", uncaught);
    uncaught = -1;
    try {
        throw_past_counts();
    } catch (Other &) {
    }
    value("uncaught.in-destructor-thrown", uncaught);
    value("uncaught.raised-out-of-destructor", raised(raise_in_unwind));
    value("uncaught.after-it", __uncaught_exceptions());
}

__declspec(noinline) static void by_value() {
    try {
        throw Obj(4);
    } catch (Obj o) {
        out("child.copy.handler-ran\n");
    }
}

__declspec(noinline) static void by_reference() {
    try {
        throw Obj(5);
    } catch (Obj &) {
        raise_in_destructor = true;
    }
}

static void after(const char *name, const char *current, const char *count, bool came) {
    raise_in_copy = raise_in_destructor = false;
    value(name, came);
    value(current, *__current_exception() != 0);
    value(count, __uncaught_exceptions());
}

static void child(char which) {
    raise_in_copy = which == 'c';
    if (which == 'c')
        after("child.copy.except-ran", "child.copy.current", "child.copy.uncaught", raised(by_value));
    if (which == 'o')
        after("child.object.except-ran", "child.object.current", "child.object.uncaught", raised(by_reference));
    ExitProcess(77);
}

static void run(const char *name, char which) {
    static char exe[1024];
    char line[] = "m11_cxxeh_probe ?";
    line[sizeof line - 2] = which;
    // STARTUPINFOA and PROCESS_INFORMATION.
    static unsigned long long startup[16];
    struct {
        HANDLE process, thread;
        DWORD ids[2];
    } info;
    DWORD code = 0;
    GetModuleFileNameA(0, exe, sizeof exe);
    *(volatile DWORD *)startup = ABI(104, 68);
    if (!CreateProcessA(exe, line, 0, 0, 0, 0, 0, 0, startup, &info)) {
        out("child not started\n");
        return;
    }
    WaitForSingleObject(info.process, 0xFFFFFFFF);
    GetExitCodeProcess(info.process, &code);
    CloseHandle(info.process);
    CloseHandle(info.thread);
    hex(name, code);
}

extern "C" void entry() {
    const char *line = GetCommandLineA();
    int n = 0;
    while (line[n])
        n++;
    // SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX: no dialog.
    SetErrorMode(3);
    if (n > 2 && line[n - 2] == ' ' && (line[n - 1] == 'c' || line[n - 1] == 'o'))
        child(line[n - 1]);
    rethrow();
    counts();
    run("child.copy", 'c');
    run("child.object", 'o');
    out("done\n");
    ExitProcess(0);
}
