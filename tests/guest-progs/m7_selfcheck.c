// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M7: what the pinned Wine (11.20) does differently from Windows, checked
// by the program itself (D49): STATUS_NONCONTINUABLE_EXCEPTION chains the
// exception that was continued, and the vectored continue handlers run
// after a vectored or a frame handler continues an exception (Wine never
// calls them). Also the non-goals, which fail closed (D78): another
// thread's context, and debug registers. It prints "FAIL <check>" for each
// check that does not hold and exits with the number of failures. The
// case has `oracle = no`.

#include "k32.h"

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static DWORD chained_code, chained_flags, outer_flags;

static int continue_only(EXCEPTION_POINTERS *ep, DWORD c) {
    return ep->ExceptionRecord->ExceptionCode == c ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH;
}

static int note_chain(EXCEPTION_POINTERS *ep) {
    EXCEPTION_RECORD *r = ep->ExceptionRecord;
    outer_flags = r->ExceptionFlags;
    if (r->ExceptionRecord) {
        chained_code = r->ExceptionRecord->ExceptionCode;
        chained_flags = r->ExceptionRecord->ExceptionFlags;
    }
    return EXCEPTION_EXECUTE_HANDLER;
}

static int vectored_calls, continue_calls;
static DWORD continue_code;

static LONG CALLBACK vectored(EXCEPTION_POINTERS *ep) {
    vectored_calls++;
    return ep->ExceptionRecord->ExceptionCode == 0xE0000001 ? EXCEPTION_CONTINUE_EXECUTION : EXCEPTION_CONTINUE_SEARCH;
}

static LONG CALLBACK on_continue(EXCEPTION_POINTERS *ep) {
    continue_calls++;
    continue_code = ep->ExceptionRecord->ExceptionCode;
    return EXCEPTION_CONTINUE_SEARCH;
}

static DWORD WINAPI idle(LPVOID p) {
    (void)p;
    return 0;
}

int entry(void) {
    // Continuing a noncontinuable exception.
    DWORD code = 0;
    __try {
        __try {
            RaiseException(0xE0000005, EXCEPTION_NONCONTINUABLE, 0, 0);
        } __except (continue_only(GetExceptionInformation(), 0xE0000005)) {
        }
    } __except (note_chain(GetExceptionInformation())) {
        code = GetExceptionCode();
    }
    expect("noncontinuable: STATUS_NONCONTINUABLE_EXCEPTION", code == STATUS_NONCONTINUABLE_EXCEPTION);
    expect("noncontinuable: itself noncontinuable", outer_flags & EXCEPTION_NONCONTINUABLE);
    expect("noncontinuable: chains the original", chained_code == 0xE0000005);
    expect("noncontinuable: the original's flags", chained_flags & EXCEPTION_NONCONTINUABLE);

    // Continue handlers.
    void *v = AddVectoredExceptionHandler(0, vectored);
    void *c = AddVectoredContinueHandler(0, on_continue);
    RaiseException(0xE0000001, 0, 0, 0);
    expect("continue handler after a vectored handler continues", continue_calls == 1 && continue_code == 0xE0000001);
    __try {
        RaiseException(0xE0000002, 0, 0, 0);
    } __except (continue_only(GetExceptionInformation(), 0xE0000002)) {
    }
    expect("continue handler after a frame filter continues", continue_calls == 2 && continue_code == 0xE0000002);
    __try {
        RaiseException(0xE0000003, 0, 0, 0);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    expect("no continue handler for a handled exception", continue_calls == 2);
    expect("vectored handler saw every exception", vectored_calls == 3);
    RemoveVectoredContinueHandler(c);
    RemoveVectoredExceptionHandler(v);

    // Another thread's context is a non-goal (plan §1, D78).
    HANDLE t = CreateThread(0, 0, idle, 0, CREATE_SUSPENDED, 0);
    CONTEXT ctx;
    ctx.ContextFlags = CONTEXT_FULL;
    SetLastError(0);
    expect("another thread's context fails closed", !GetThreadContext(t, &ctx) && GetLastError() == ERROR_INVALID_FUNCTION);
    expect("setting another thread's context fails closed", !SetThreadContext(t, &ctx) && GetLastError() == ERROR_INVALID_FUNCTION);
    ResumeThread(t);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);

    // Debug registers read as zero; setting one is not supported.
    ctx.ContextFlags = CONTEXT_DEBUG_REGISTERS;
    ctx.Dr0 = 1;
    expect("debug registers read", GetThreadContext(GetCurrentThread(), &ctx));
    expect("debug registers read as zero", ctx.Dr0 == 0 && ctx.Dr7 == 0);
    ctx.Dr0 = 0x1000;
    ctx.Dr7 = 1;
    SetLastError(0);
    expect("setting a debug register fails", !SetThreadContext(GetCurrentThread(), &ctx) && GetLastError() == ERROR_NOT_SUPPORTED);

    out(failures ? "m7 selfcheck: failures\n" : "m7 selfcheck: ok\n");
    return failures;
}
