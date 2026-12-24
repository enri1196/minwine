// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx cxxeh_lib
//
// M8b Task 14 (D165, D168): C++ exceptions across a DLL boundary, both
// images built for the Microsoft C++ ABI with clang (FH3), the DLL being
// cxxeh_lib.cpp. Checked by the program itself (D49): each line is
// `label yes|no`, and the exit code is the number of `no` lines.
// - The DLL throws; the program catches by base reference and by base
//   value (the ThrowInfo is the DLL's, relative to its image base), and
//   the DLL's exception object is destroyed once, by the DLL's destructor.
// - The program's exception unwinds through a DLL frame, whose destructor
//   runs, and is caught in the program.
// - The DLL catches the program's exception by its own declaration of the
//   type (another TypeDescriptor with the same name).
// - A rethrow in the program of the DLL's exception, caught again.
// - vcruntime140's thread state and helpers, called directly:
//   `__current_exception()` points at the record of the exception a catch
//   block handles (code 0xE06D7363, the caught object) and at NULL outside
//   one; `__std_exception_copy` shares a message it does not own and copies
//   one it owns, and `__std_exception_destroy` frees an owned message and
//   leaves `{NULL, false}` (`vcruntime_exception.h`'s declarations, D165).
// The same, in a second thread.

#include "msvc_abi.h"

struct LibBase {
    int code;
};

struct Shared {
    int v;
};

struct ExceptionData {
    const char *what;
    bool do_free;
};

typedef struct {
    DWORD code, flags;
    void *record, *address;
    DWORD count;
    __UINTPTR_TYPE__ info[15];
} Record;

extern "C" {
__declspec(dllimport) Record **__current_exception(void);
__declspec(dllimport) void __std_exception_copy(const ExceptionData *, ExceptionData *);
__declspec(dllimport) void __std_exception_destroy(ExceptionData *);
__declspec(dllimport) int lib_destroyed(void);
__declspec(dllimport) void lib_throw(int code);
__declspec(dllimport) void lib_call_through(void (*cb)(void), int *cleaned);
__declspec(dllimport) int lib_catch(void (*cb)(void));
}

__declspec(noinline) static void throw_shared(void) {
    throw Shared{11};
}

static void run_all(void) {
    int before = lib_destroyed();
    int got = 0;
    try {
        lib_throw(7);
    } catch (const LibBase &b) {
        got = b.code;
        check("DLL object alive in the catch", lib_destroyed() == before);
    }
    check("DLL throw caught by base reference", got == 7);
    check("DLL object destroyed once", lib_destroyed() == before + 1);

    got = 0;
    try {
        lib_throw(8);
    } catch (LibBase b) {
        got = b.code;
    }
    check("DLL throw caught by base value", got == 8 && lib_destroyed() == before + 2);

    got = 0;
    int cleaned = 0;
    try {
        lib_call_through(throw_shared, &cleaned);
    } catch (Shared &s) {
        got = s.v;
    }
    check("program throw through a DLL frame", got == 11);
    check("  the DLL frame's destructor ran once", cleaned == 1);

    check("DLL catches the program's type by name", lib_catch(throw_shared) == 11);

    got = 0;
    try {
        try {
            lib_throw(9);
        } catch (LibBase &) {
            throw;
        }
    } catch (LibBase &b) {
        got = b.code;
    }
    check("rethrow of a DLL object", got == 9 && lib_destroyed() == before + 3);

    check("no current exception outside a catch", *__current_exception() == 0);
    bool current = false;
    try {
        lib_throw(10);
    } catch (const LibBase &b) {
        Record *r = *__current_exception();
        current = r && r->code == 0xE06D7363u && r->count == CXX_PARAMETERS && (const void *)r->info[1] == (const void *)&b;
    }
    check("__current_exception is the caught exception", current);
    check("  and NULL after the catch", *__current_exception() == 0);

    static const char text[] = "message";
    ExceptionData shared = {text, false}, copy = {0, true};
    __std_exception_copy(&shared, &copy);
    check("__std_exception_copy shares a borrowed message", copy.what == text && !copy.do_free);
    ExceptionData owned = {0, false};
    ExceptionData owner = {text, true};
    __std_exception_copy(&owner, &owned);
    bool equal = owned.what && owned.what != text;
    for (int i = 0; equal && i < (int)sizeof text; i++)
        equal = owned.what[i] == text[i];
    check("__std_exception_copy copies an owned message", equal && owned.do_free);
    __std_exception_destroy(&owned);
    check("__std_exception_destroy leaves {NULL, false}", owned.what == 0 && !owned.do_free);
    __std_exception_destroy(&copy);
    check("  for a borrowed message too", copy.what == 0 && !copy.do_free);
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
