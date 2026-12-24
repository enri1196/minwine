// arch: x86
// level: kernel32-only
// abi: msvc
// link: vcruntime140_seh
//
// Structured exception handling as the x86 compilers do it (D1132): each
// function with a `__try` has a registration on the FS:[0] chain with a scope
// table, which `_except_handler3` reads (m11_wow64_seh4.c is the same program
// with stack cookies, whose encoded table `_except_handler4_common` reads).
//
//   filter      EXCEPTION_EXECUTE_HANDLER, CONTINUE_SEARCH and
//               CONTINUE_EXECUTION, with the exception's record and context
//   finally     `__finally` blocks inside out, on an exception, a normal end
//               (`AbnormalTermination` tells them apart) and a `return` out
//               of the `__try`
//   nested      an inner filter that passes, a second exception out of a
//               `__finally` block and out of an `__except` block
//   frames      an exception through functions of their own `__finally`
//   longjmp     out of `__try` blocks, whose `__finally` blocks run
//
// It is a self-check: each line is `label yes|no`, and the exit code is the
// number of `no` lines.

typedef unsigned long DWORD;
typedef void *HANDLE;

typedef struct {
    DWORD code, flags;
    void *record, *address;
    DWORD count;
    DWORD info[15];
} Record;
typedef struct {
    DWORD flags, debug[6];
    unsigned char fp[112];
    DWORD gs, fs, es, ds, edi, esi, ebx, edx, ecx, eax, ebp, eip, cs, eflags, esp, ss;
} Context;
typedef struct {
    Record *record;
    Context *context;
} Pointers;

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) void __stdcall RaiseException(DWORD, DWORD, DWORD, const DWORD *);
typedef int jmp_buf[16];
__declspec(dllimport) int __cdecl _setjmp3(jmp_buf, int, ...) __attribute__((returns_twice));
__declspec(dllimport) __declspec(noreturn) void __cdecl longjmp(jmp_buf, int);

unsigned long __cdecl _exception_code(void);
void *__cdecl _exception_info(void);
int __cdecl _abnormal_termination(void);

#ifdef SEH4
// What MSVC links statically into a /GS program.
DWORD __security_cookie = 0xBB40E64E;
__attribute__((naked)) void __fastcall __security_check_cookie(DWORD cookie) {
    __asm__("cmpl ___security_cookie, %ecx\n jne 1f\n ret\n1: ud2");
}
__declspec(dllimport) int __cdecl _except_handler4_common(DWORD *, void(__fastcall *)(DWORD), Record *, void *, void *,
                                                          void *);
int __cdecl _except_handler4(Record *r, void *frame, void *context, void *dispatcher) {
    return _except_handler4_common(&__security_cookie, __security_check_cookie, r, frame, context, dispatcher);
}
#endif

static int failures;
static void out(const char *s) {
    DWORD n = 0, w;
    while (s[n])
        n++;
    WriteFile(GetStdHandle((DWORD)-11), s, n, &w, 0);
}
static void check(const char *label, int ok) {
    out(label);
    out(ok ? " yes\n" : " no\n");
    failures += !ok;
}

static int trace[16], traced;
static void step(int v) {
    if (traced < 16)
        trace[traced++] = v;
}
static int steps(const char *want) {
    int n = 0, ok = 1;
    for (; want[n]; n++)
        ok &= n < traced && trace[n] == want[n] - '0';
    ok &= n == traced;
    traced = 0;
    return ok;
}

__declspec(noinline) static void raise_it(DWORD code) {
    DWORD info[2] = {code, 7};
    RaiseException(code, 0, 2, info);
}

static int filter_execute(Pointers *p) {
    step(1);
    check("  the record in the filter",
          p->record->code == 0xE0001234 && p->record->count == 2 && p->record->info[1] == 7);
    return 1;
}

__declspec(noinline) static void execute(void) {
    volatile int kept = 5;
    __try {
        kept = 6;
        raise_it(0xE0001234);
        step(9);
    } __except (filter_execute((Pointers *)_exception_info())) {
        step(2);
        check("  the code in the handler", _exception_code() == 0xE0001234);
    }
    check("execute handler", steps("12") && kept == 6);
}

static int skip_ud2(Pointers *p) {
    if (p->record->code != 0xC000001D)
        return 0;
    p->context->eip += 2;
    p->context->eax = 77;
    step(1);
    return -1;
}

// In functions of their own: the compiler gives a `__try` level only to calls.
__declspec(noinline) static int undefined_instruction(void) {
    int eax = 0;
    __asm__ volatile("ud2" : "=a"(eax) : : "memory");
    return eax;
}
__declspec(noinline) static void bad_store(void) {
    *(volatile int *)16 = 1;
}

__declspec(noinline) static void resume(void) {
    int eax = 0;
    __try {
        eax = undefined_instruction();
        step(2);
    } __except (skip_ud2((Pointers *)_exception_info())) {
        step(9);
    }
    check("continue execution", steps("12") && eax == 77);
}

__declspec(noinline) static int returns(void) {
    __try {
        __try {
            step(1);
            return 3;
        } __finally {
            step(2);
        }
    } __finally {
        step(3);
    }
    return 4;
}

__declspec(noinline) static void finally(void) {
    __try {
        step(1);
    } __finally {
        step(_abnormal_termination() ? 9 : 2);
    }
    check("finally, normal end", steps("12"));
    __try {
        __try {
            __try {
                raise_it(0xE0000001);
            } __finally {
                step(_abnormal_termination() ? 2 : 9);
            }
        } __finally {
            step(3);
        }
    } __except (step(1), 1) {
        step(4);
    }
    check("finally, inside out", steps("1234"));
    check("finally, return", returns() == 3 && steps("123"));
}

__declspec(noinline) static void nested(void) {
    __try {
        __try {
            raise_it(0xE0000002);
        } __except (step(1), 0) {
            step(9);
        }
    } __except (step(2), _exception_code() == 0xE0000002) {
        step(3);
    }
    check("inner filter passes", steps("123"));
    __try {
        __try {
            raise_it(0xE0000003);
        } __except (1) {
            step(1);
            raise_it(0xE0000004);
        }
    } __except (_exception_code() == 0xE0000004) {
        step(2);
    }
    check("exception from a handler", steps("12"));
    __try {
        __try {
            raise_it(0xE0000005);
        } __finally {
            step(2);
            raise_it(0xE0000006);
        }
    } __except (step(_exception_code() == 0xE0000005 ? 1 : 3), 1) {
        step(_exception_code() == 0xE0000006 ? 4 : 9);
    }
    check("exception from a finally", steps("1234"));
}

__declspec(noinline) static void through(int depth) {
    __try {
        if (depth == 0)
            bad_store();
        through(depth - 1);
    } __finally {
        step(depth + 2);
    }
}

__declspec(noinline) static void frames(void) {
    __try {
        through(3);
    } __except (step(1), _exception_code() == 0xC0000005) {
        step(6);
    }
    check("through frames", steps("123456"));
}

static jmp_buf jump;
__declspec(noinline) static void jumps(void) {
    __try {
        __try {
            longjmp(jump, 5);
        } __finally {
            step(1);
        }
    } __finally {
        step(2);
    }
}
__declspec(noinline) static void longjmps(void) {
    int v = _setjmp3(jump, 0);
    if (v == 0) {
        jumps();
        step(9);
    }
    step(3);
    check("longjmp runs finally", v == 5 && steps("123"));
}

void entry(void) {
    void *head, *after;
    __asm__("movl %%fs:0, %0" : "=r"(head));
    execute();
    resume();
    finally();
    nested();
    frames();
    longjmps();
    __asm__("movl %%fs:0, %0" : "=r"(after));
    check("the chain is as it was", head == after);
    ExitProcess(failures);
}
