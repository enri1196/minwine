// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M7: dynamic function tables, as a JIT uses them. Generated code (written
// read-write, then made read-execute: never both) faults inside a function
// with a stack frame; the exception unwinds through it to an __except in
// the caller only because its unwind information is registered, with
// RtlAddFunctionTable or with a RtlInstallFunctionTableCallback callback.
// Also RtlLookupFunctionEntry on generated code, the deletes, and
// RtlCaptureStackBackTrace.

#include "k32.h"

// sub rsp, 0x28; mov eax, [0]; add rsp, 0x28; ret
static const unsigned char code[] = {0x48, 0x83, 0xEC, 0x28, 0x8B, 0x04, 0x25, 0x00, 0x00,
                                     0x00, 0x00, 0x48, 0x83, 0xC4, 0x28, 0xC3};
// UNWIND_INFO: version 1, a 4-byte prologue, one code: at 4, UWOP_ALLOC_SMALL
// of 0x28 bytes.
static const unsigned char unwind[] = {0x01, 0x04, 0x01, 0x00, 0x04, 0x42, 0x00, 0x00};
#define UNWIND_AT 0x40

/// A page of generated code: the function at 0, its unwind information at
/// UNWIND_AT; read-execute.
static char *generate(void) {
    char *p = VirtualAlloc(0, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    for (unsigned i = 0; i < sizeof code; i++)
        p[i] = code[i];
    for (unsigned i = 0; i < sizeof unwind; i++)
        p[UNWIND_AT + i] = unwind[i];
    DWORD old;
    VirtualProtect(p, 4096, PAGE_EXECUTE_READ, &old);
    return p;
}

static RUNTIME_FUNCTION table = {0, sizeof code, UNWIND_AT};
static RUNTIME_FUNCTION from_callback = {0, sizeof code, UNWIND_AT};
static int callback_calls;

static PRUNTIME_FUNCTION CALLBACK lookup(DWORD64 pc, PVOID context) {
    (void)pc;
    callback_calls++;
    return context;
}

__attribute__((noinline)) static int run(char *fn) {
    __try {
        ((void (*)(void))fn)();
        return 0;
    } __except (GetExceptionCode() == EXCEPTION_ACCESS_VIOLATION ? EXCEPTION_EXECUTE_HANDLER
                                                                 : EXCEPTION_CONTINUE_SEARCH) {
        return 1;
    }
}

__attribute__((noinline)) static USHORT backtrace(PVOID *frames, ULONG *hash) {
    return RtlCaptureStackBackTrace(0, 8, frames, hash);
}

int entry(void) {
    char *a = generate();
    result("RtlAddFunctionTable", RtlAddFunctionTable(&table, 1, (DWORD64)a));
    DWORD64 base = 0;
    check("lookup finds it", RtlLookupFunctionEntry((DWORD64)a + 4, &base, 0) == &table && base == (DWORD64)a);
    check("fault in generated code caught", run(a));
    result("RtlDeleteFunctionTable", RtlDeleteFunctionTable(&table));
    check("lookup after delete", RtlLookupFunctionEntry((DWORD64)a + 4, &base, 0) == 0);
    result("RtlDeleteFunctionTable again", RtlDeleteFunctionTable(&table));

    char *b = generate();
    result("RtlInstallFunctionTableCallback",
           RtlInstallFunctionTableCallback((DWORD64)b | 3, (DWORD64)b, 4096, lookup, &from_callback, 0));
    check("callback lookup finds it", RtlLookupFunctionEntry((DWORD64)b + 4, &base, 0) == &from_callback && base == (DWORD64)b);
    check("callback called", callback_calls > 0);
    check("fault in generated code caught", run(b));
    result("RtlInstallFunctionTableCallback with a bad identifier",
           RtlInstallFunctionTableCallback((DWORD64)b, (DWORD64)b, 4096, lookup, &from_callback, 0));
    result("RtlDeleteFunctionTable of the callback",
           RtlDeleteFunctionTable((PRUNTIME_FUNCTION)((DWORD64)b | 3)));

    PVOID frames[8];
    ULONG hash = 0;
    USHORT n = backtrace(frames, &hash);
    check("backtrace has frames", n >= 2);
    check("backtrace starts in the caller", (char *)frames[0] >= (char *)entry && (char *)frames[0] < (char *)entry + 0x1000);
    PVOID again[8];
    ULONG hash2 = 0;
    USHORT n2 = backtrace(again, &hash2);
    check("another call site, another hash", n2 == n && hash2 != hash);
    return 0;
}
