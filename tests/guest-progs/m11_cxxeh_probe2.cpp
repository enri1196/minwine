// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx vcruntime140_count
// cflags: -Wno-unused-function
//
// What m11_cxxeh_probe left open (D1462). It only observes: each line is
// `name=value`. m11_cxxeh_probe2_async.cpp is the same built without the
// flag of /EHs, m11_wow64_cxxeh_probe2.cpp the same in 32 bits. The cases that
// may end the process run in a child, `<program> <case>`; 77 means that it came
// to its end, 78 that terminate() was called, 79 that abort() was.
//
//   code.*     a structured exception with this code passes, on its way to an
//              __except, a function with an object, one with a try block around
//              it too, and one whose catch block it leaves: how many destructors
//              ran, and __uncaught_exceptions() in the last of them (99: none)
//   thrown.*   the same for a C++ exception
//   object.*   in the destructor of the exception object: whether there is a
//              current exception, and __uncaught_exceptions(), when the catch
//              block ends and when a C++ exception leaves it
//   child.*    terminate() or not: a structured and a C++ exception out of the
//              copy constructor of a `catch (T t)`, out of a destructor during a
//              C++ unwind, out of the exception object's destructor, out of a
//              noexcept function; a `throw;` of nothing
//
// m11_ucrt_eh_probe.cpp and m11_msvcrt_eh_probe.cpp are the same over the
// exception functions of ucrtbase.dll and of msvcrt.dll, which has no
// `__current_exception` and says only whether an exception is uncaught.

#include "msvc_abi.h"

#ifndef RUNTIME
#define RUNTIME "ucrtbase.dll"
#define SET_TERMINATE "set_terminate"
#endif

extern "C" {
#ifdef OF_MSVCRT
__declspec(dllimport) bool __uncaught_exception(void);
static int __uncaught_exceptions(void) { return __uncaught_exception(); }
static void **__current_exception(void) {
    static void *none;
    return &none;
}
#else
__declspec(dllimport) int __uncaught_exceptions(void);
__declspec(dllimport) void **__current_exception(void);
#endif
#ifdef OWN_STD_TERMINATE
// vcruntime140's alone.
void __std_terminate(void) { ExitProcess(76); }
int _fltused = 0;
#endif
__declspec(dllimport) void __stdcall RaiseException(DWORD, DWORD, DWORD, const __UINTPTR_TYPE__ *);
__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *,
                                                   const char *, void *, void *);
__declspec(dllimport) int __stdcall GetExitCodeProcess(HANDLE, DWORD *);
__declspec(dllimport) DWORD __stdcall SetErrorMode(DWORD);
unsigned long __cdecl _exception_code(void);
}

#define RAISED 0xE0001461u

static void value(const char *name, const char *part, long long v) {
    out(name);
    out(".");
    out(part);
    out("=");
    dec(v);
    out("\n");
}

static int ran, uncaught;

struct Local {
    ~Local() {
        ran++;
        uncaught = __uncaught_exceptions();
    }
};

struct Small {
    int v;
};

static DWORD code;

__declspec(noinline) static void go() {
    if (code)
        RaiseException(code, 0, 0, 0);
    else
        throw Small{1};
}

__declspec(noinline) static void past_object() {
    Local l;
    go();
}

__declspec(noinline) static void past_try() {
    Local outside;
    try {
        Local inside;
        go();
    } catch (int) {
        out("wrong handler\n");
    }
}

/// `catch (...)` takes a structured exception without /EHs.
__declspec(noinline) static void past_any() {
    Local outside;
    try {
        Local inside;
        go();
    } catch (...) {
        value("any", "caught", 1);
        value("any", "current", *__current_exception() != 0);
        value("any", "uncaught", __uncaught_exceptions());
    }
}

__declspec(noinline) static void past_catch() {
    try {
        throw 5;
    } catch (int) {
        Local l;
        go();
    }
}

__declspec(noinline) static void run_past(void (*f)()) {
    __try {
        f();
    } __except (1) {
    }
}

static void pass(const char *name, void (*f)(), const char *destructors, const char *count, const char *after) {
    ran = 0;
    uncaught = 99;
    run_past(f);
    value(name, destructors, ran);
    value(name, count, uncaught);
    value(name, after, __uncaught_exceptions());
}

static void all(const char *name, DWORD c) {
    code = c;
    pass(name, past_object, "object.destructors", "object.uncaught", "object.after");
    pass(name, past_try, "try.destructors", "try.uncaught", "try.after");
    pass(name, past_catch, "catch.destructors", "catch.uncaught", "catch.after");
    value(name, "catch.current-after", *__current_exception() != 0);
}

// ------------------------------------------------------------ the exception object

static int in_current, in_uncaught;
static char mode;

__declspec(noinline) static void out_of_copy() {
    Local l;
    if (mode == 'c')
        RaiseException(RAISED, 0, 0, 0);
    if (mode == 't')
        throw Small{2};
}

struct Obj {
    int v;
    explicit Obj(int x) : v(x) {}
    Obj(const Obj &o) : v(o.v) { out_of_copy(); }
    ~Obj() noexcept(false) {
        in_current = *__current_exception() != 0;
        in_uncaught = __uncaught_exceptions();
        if (mode == 'o')
            throw Small{3};
    }
};

__declspec(noinline) static void ends() {
    try {
        throw Obj(1);
    } catch (Obj &) {
    }
}

__declspec(noinline) static void left() {
    try {
        try {
            throw Obj(2);
        } catch (Obj &) {
            throw Small{4};
        }
    } catch (Small &) {
        value("object.left", "current", in_current);
        value("object.left", "uncaught", in_uncaught);
        value("object.left", "current-in-handler", *__current_exception() != 0);
    }
}

__declspec(noinline) static void nested() {
    try {
        throw Small{5};
    } catch (Small &) {
        ends();
        value("object.nested", "current", in_current);
        value("object.nested", "uncaught", in_uncaught);
    }
}

/// Left by a structured exception.
__declspec(noinline) static void dropped() {
    try {
        throw Obj(3);
    } catch (Obj &) {
        RaiseException(RAISED, 0, 0, 0);
    }
}

// ------------------------------------------------------------ terminate

static void __cdecl on_abort(int) {
    out("abort() called\n");
    value("abort", "destructors", ran);
    value("abort", "current", *__current_exception() != 0);
    value("abort", "uncaught", __uncaught_exceptions());
    ExitProcess(79);
}

static void __cdecl on_terminate() {
    out("terminate() called\n");
    // EXCEPTION_RECORD: the code, then the parameters, the thrown object second.
    if (const char *record = (const char *)*__current_exception()) {
        value("terminate", "current-is-cxx", *(const DWORD *)record == 0xE06D7363u);
        if (*(const DWORD *)record == 0xE06D7363u)
            value("terminate", "current-object", **(const int *const *)(record + ABI(0x28, 0x18)));
    }
    value("terminate", "current", *__current_exception() != 0);
    value("terminate", "uncaught", __uncaught_exceptions());
    value("terminate", "destructors", ran);
    ExitProcess(78);
}

struct Leaves {
    ~Leaves() noexcept(false) {
        throw Small{6};
    }
};

__declspec(noinline) static void by_value() {
    try {
        try {
            throw Obj(4);
        } catch (Obj o) {
            out("handler ran\n");
        }
    } catch (Small &) {
        out("the second exception was caught\n");
    }
}

__declspec(noinline) static void out_of_unwind() {
    try {
        Leaves l;
        throw Small{7};
    } catch (Small &s) {
        value("caught", "number", s.v);
    }
}

__declspec(noinline) static void out_of_object() {
    try {
        ends();
    } catch (Small &) {
        out("the second exception was caught\n");
        value("caught", "current", *__current_exception() != 0);
        value("caught", "uncaught", __uncaught_exceptions());
    }
}

__declspec(noinline) static void out_of_noexcept() noexcept { go(); }

__declspec(noinline) static void nothing_to_throw() {
    Local l;
    throw;
}

__declspec(noinline) static void nothing_to_catch() {
    try {
        throw;
    } catch (...) {
        out("catch (...) took it\n");
    }
}

static int filter() {
    out("a filter further out was asked\n");
    return 1;
}

__declspec(noinline) static void child(char which) {
    void (*set_terminate)(void (*)()) =
        (void (*)(void (*)()))GetProcAddress(LoadLibraryA(RUNTIME), SET_TERMINATE);
    // 'C' is 'c' without a handler of ours.
    if (which == 'C')
        which = 'c';
    else
        set_terminate(on_terminate);
    if (which == 'l') {
        // STATUS_LONGJUMP, longjmp's. Out of a catch block it ended the process
        // in the 64-bit run C1.
        all("code.80000026", 0x80000026u);
        ExitProcess(77);
    }
    void(__cdecl * (__cdecl * signal)(int, void(__cdecl *)(int)))(int) =
        (void(__cdecl * (__cdecl *)(int, void(__cdecl *)(int)))(int))GetProcAddress(LoadLibraryA(RUNTIME),
                                                                                    "signal");
    // SIGABRT, which abort() raises.
    signal(22, on_abort);
    mode = which;
    ran = 0;
    __try {
        if (which == 'd')
            out_of_unwind();
        else if (which == 'o')
            out_of_object();
        else if (which == 'n')
            out_of_noexcept();
        else if (which == 'r')
            nothing_to_throw();
        else if (which == 'R')
            nothing_to_catch();
        else
            by_value();
    } __except (filter()) {
        out("the filter's handler ran\n");
    }
    ExitProcess(77);
}

static void run(const char *name, char which) {
    static char exe[1024];
    char line[] = "probe ?";
    line[sizeof line - 2] = which;
    // STARTUPINFOA and PROCESS_INFORMATION.
    static unsigned long long startup[16];
    struct {
        HANDLE process, thread;
        DWORD ids[2];
    } info;
    DWORD exit = 0;
    GetModuleFileNameA(0, exe, sizeof exe);
    *(volatile DWORD *)startup = ABI(104, 68);
    out("-- ");
    out(name);
    out("\n");
    if (!CreateProcessA(exe, line, 0, 0, 0, 0, 0, 0, startup, &info)) {
        out("child not started\n");
        return;
    }
    WaitForSingleObject(info.process, 0xFFFFFFFF);
    GetExitCodeProcess(info.process, &exit);
    CloseHandle(info.process);
    CloseHandle(info.thread);
    out("exit 0x");
    for (int i = 28; i >= 0; i -= 4)
        out_n(&"0123456789ABCDEF"[(exit >> i) & 15], 1);
    out("\n");
}

extern "C" void entry() {
    const char *line = GetCommandLineA();
    int n = 0;
    while (line[n])
        n++;
    // SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX: no dialog.
    SetErrorMode(3);
    if (n > 2 && line[n - 2] == ' ')
        child(line[n - 1]);
    all("thrown", 0);
    all("code.e0001461", RAISED);
    all("code.c0000005", 0xC0000005u);
    // STATUS_UNWIND, which RtlUnwind unwinds with when it is given no record.
    all("code.c0000027", 0xC0000027u);
    // The number of a C++ exception, and nothing of what one says.
    all("code.e06d7363", 0xE06D7363u);
    code = RAISED;
    pass("any", past_any, "destructors", "uncaught-in-destructor", "after");
    ends();
    value("object.ends", "current", in_current);
    value("object.ends", "uncaught", in_uncaught);
    left();
    nested();
    in_current = in_uncaught = 99;
    run_past(dropped);
    value("object.dropped", "current", in_current);
    value("object.dropped", "uncaught", in_uncaught);
    run("child.longjump", 'l');
    run("child.structured-from-copy", 'c');
    run("child.structured-from-copy-default", 'C');
    run("child.thrown-from-copy", 't');
    run("child.thrown-in-unwind", 'd');
    run("child.thrown-from-object", 'o');
    run("child.thrown-from-noexcept", 'n');
    run("child.nothing-to-throw", 'r');
    run("child.nothing-to-throw-in-try", 'R');
    out("done\n");
    ExitProcess(0);
}
