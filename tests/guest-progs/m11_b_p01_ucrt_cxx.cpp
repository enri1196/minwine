// level: kernel32-only
// abi: msvc
// link: ucrtbase_p01
// cflags: -fasync-exceptions
//
// M11 (D1271): the C++ runtime names ucrtbase exports beside vcruntime140,
// used the way an image built against api-ms-win-crt-private uses them.
//
//   rtti         __RTDynamicCast (down, across, refused), __RTCastToVoid,
//                __RTtypeid
//   typeof       _is_exception_typeof in a filter: the thrown type, its base
//                class, another type; a structured exception ends the process
//                with 0xC0000409, in a child
//   state        __uncaught_exceptions and __processing_throw in a destructor
//                the unwind runs, __current_exception in a catch
//   translator   _set_se_translator: a structured exception becomes the C++
//                exception the function throws; one that returns, and none,
//                leave it to catch (...); each thread has its own
//   purecall     _purecall runs the _set_purecall_handler handler
//
// It is a self-check (D49): each line is `label yes|no`, and the exit code
// is the number of `no` lines. Native run 51923981536
// (docs/m11-evidence/base-api-waves/r1/cases/m11_b_p01_ucrt_cxx-stdout.txt)
// gave `yes` up to `typeof-other` and ended in the structured exception's
// _is_exception_typeof (D1402); the lines after `typeof-structured` are not
// confirmed.

#include "msvc_abi.h"

// The floating-point marker MSVC objects reference; no CRT defines it here.
extern "C" int _fltused = 0;

// What clang looks up for `typeid`.
namespace std {
class type_info;
}

struct Record {
    DWORD code;
    DWORD flags;
};

struct Pointers {
    Record *record;
    void *context;
};

typedef void(__cdecl *Translator)(unsigned, Pointers *);
typedef void(__cdecl *Handler)(void);

extern "C" {
__declspec(dllimport) Record **__current_exception(void);
__declspec(dllimport) void **__current_exception_context(void);
__declspec(dllimport) int *__processing_throw(void);
__declspec(dllimport) int __uncaught_exceptions(void);
__declspec(dllimport) int _is_exception_typeof(const std::type_info &, Pointers *);
__declspec(dllimport) int _purecall(void);
__declspec(dllimport) Handler _set_purecall_handler(Handler);
__declspec(dllimport) Translator _set_se_translator(Translator);
__declspec(dllimport) void __stdcall RaiseException(DWORD, DWORD, DWORD, const void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitThread(DWORD);
__declspec(dllimport) int __stdcall GetExitCodeThread(HANDLE, DWORD *);
__declspec(dllimport) const char *__stdcall GetCommandLineA(void);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(void *, char *, DWORD);
__declspec(dllimport) int __stdcall GetExitCodeProcess(HANDLE, DWORD *);
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *, const char *, void *, void *);
}

struct A {
    virtual int a() { return 1; }
    int x;
};

struct B {
    virtual int b() { return 2; }
    int y;
};

struct C : A, B {
    int b() override { return 3; }
    int z;
};

struct D {
    virtual int d() { return 4; }
};

static C object;
static A *volatile as_a = &object;
static B *volatile as_b = &object;
static B *volatile none = nullptr;

static void rtti() {
    check("rtti-down", dynamic_cast<C *>(as_b) == &object);
    check("rtti-across", dynamic_cast<A *>(as_b) == as_a);
    check("rtti-refused", dynamic_cast<D *>(as_b) == nullptr);
    check("rtti-null", dynamic_cast<C *>(none) == nullptr);
    check("rtti-to-void", dynamic_cast<void *>(as_b) == (void *)&object);
    check("rtti-null-to-void", dynamic_cast<void *>(none) == nullptr);
    B &b = *as_b;
    check("rtti-typeid", &typeid(b) == &typeid(C));
}

struct Base {
    int code;
};

struct Derived : Base {
    int extra;
};

static bool is_derived, is_base, is_int;

static int filter(Pointers *p) {
    is_derived = _is_exception_typeof(typeid(Derived), p);
    is_base = _is_exception_typeof(typeid(Base), p);
    is_int = _is_exception_typeof(typeid(int), p);
    return 1;
}

__declspec(noinline) static void throws(bool cxx) {
    if (cxx) {
        Derived d;
        d.code = 5;
        d.extra = 6;
        throw d;
    }
    RaiseException(0xE0001234, 0, 0, nullptr);
}

__declspec(noinline) static void filtered(bool cxx) {
    __try {
        throws(cxx);
    } __except (filter((Pointers *)__exception_info())) {
    }
}

// The exit code of this program asked for the structured exception alone.
static DWORD structured_child() {
    static char path[1024], line[] = "child structured";
    // STARTUPINFOA, whose first field is its size, and PROCESS_INFORMATION.
    static union {
        DWORD size;
        char bytes[104];
    } startup;
    static struct {
        HANDLE process, thread;
        DWORD ids[2];
    } made;
    startup.size = ABI(104, 68);
    GetModuleFileNameA(nullptr, path, sizeof path);
    if (!CreateProcessA(path, line, nullptr, nullptr, 0, 0, nullptr, nullptr, &startup, &made))
        return 0;
    DWORD exit = 0;
    WaitForSingleObject(made.process, 0xFFFFFFFF);
    GetExitCodeProcess(made.process, &exit);
    CloseHandle(made.thread);
    CloseHandle(made.process);
    return exit;
}

static bool is_child() {
    const char *s = GetCommandLineA();
    while (*s)
        s++;
    return s[-1] == 'd' && s[-2] == 'e' && s[-3] == 'r';
}

static void type_of() {
    filtered(true);
    check("typeof-thrown", is_derived);
    check("typeof-base", is_base);
    check("typeof-other", !is_int);
    check("typeof-structured", structured_child() == 0xC0000409);
}

static int in_destructor, processing;

struct Guard {
    ~Guard() {
        in_destructor = __uncaught_exceptions();
        processing = *__processing_throw();
    }
};

__declspec(noinline) static void unwound() {
    Guard g;
    throws(true);
}

static void state() {
    DWORD code = 0;
    bool context = false;
    int caught = -1;
    try {
        unwound();
    } catch (const Base &b) {
        caught = b.code + __uncaught_exceptions();
        Record *r = *__current_exception();
        code = r ? r->code : 0;
        context = *__current_exception_context() != nullptr;
    }
    check("state-in-destructor", in_destructor == 1 && processing == 1);
    check("state-caught", caught == 5);
    check("state-current-exception", code == 0xE06D7363);
    check("state-current-context", context);
    check("state-after", __uncaught_exceptions() == 0 && *__processing_throw() == 0);
}

static int calls;
static bool pointers_agree;

static void __cdecl translate(unsigned code, Pointers *p) {
    calls++;
    pointers_agree = p->record->code == code && p->context != nullptr;
    throw code;
}

static void __cdecl decline(unsigned, Pointers *) {
    calls++;
}

// 1: caught as the translated type, 2: by catch (...).
__declspec(noinline) static int structured(unsigned *code) {
    try {
        throws(false);
    } catch (unsigned v) {
        *code = v;
        return 1;
    } catch (...) {
        return 2;
    }
    return 0;
}

static DWORD __stdcall other_thread(void *) {
    unsigned code = 0;
    return (DWORD)structured(&code);
}

static DWORD run(DWORD(__stdcall *f)(void *)) {
    DWORD exit = 0;
    HANDLE t = CreateThread(nullptr, 0, f, nullptr, 0, nullptr);
    WaitForSingleObject(t, 0xFFFFFFFF);
    GetExitCodeThread(t, &exit);
    CloseHandle(t);
    return exit;
}

static void translator() {
    unsigned code = 0;
    check("translator-none", structured(&code) == 2);
    check("translator-first", _set_se_translator(translate) == nullptr);
    check("translator-translated", structured(&code) == 1 && code == 0xE0001234);
    check("translator-called-once", calls == 1);
    check("translator-pointers", pointers_agree);
    check("translator-again", structured(&code) == 1 && calls == 2);
    check("translator-cxx-untouched", (state(), calls == 2));
    check("translator-per-thread", run(other_thread) == 2 && calls == 2);
    check("translator-previous", _set_se_translator(decline) == translate);
    check("translator-declined", structured(&code) == 2 && calls == 3);
    check("translator-removed", _set_se_translator(nullptr) == decline && structured(&code) == 2 && calls == 3);
}

static void __cdecl leave(void) {
    ExitThread(7);
}

static DWORD __stdcall pure(void *) {
    _purecall();
    return 1;
}

extern "C" void entry() {
    if (is_child()) {
        filtered(false);
        ExitProcess(0);
    }
    rtti();
    type_of();
    state();
    translator();
    _set_purecall_handler(leave);
    check("purecall-handler", run(pure) == 7);
    ExitProcess(msvc_failures);
}
