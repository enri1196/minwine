// FAULT_CODE(code, call): run `call` and store the code of the exception it
// raises in `code`, which stays as it was when it raises none. On x86-64
// this is `__try`. clang's MinGW x86 target has no `__try`, so there a
// vectored handler sends the thread to a `__builtin_longjmp` (D1147).
#pragma once
#include <windows.h>

#ifdef __i386__
static void *fault_jump_[5];
static DWORD fault_code_, fault_thread_;

static void fault_back_(void) {
    __builtin_longjmp(fault_jump_, 1);
}

static LONG CALLBACK fault_handler_(EXCEPTION_POINTERS *p) {
    if (GetCurrentThreadId() != fault_thread_)
        return EXCEPTION_CONTINUE_SEARCH;
    fault_code_ = p->ExceptionRecord->ExceptionCode;
    p->ContextRecord->Eip = (DWORD)(ULONG_PTR)fault_back_;
    return EXCEPTION_CONTINUE_EXECUTION;
}

#define FAULT_CODE(code, call)                                       \
    do {                                                             \
        fault_thread_ = GetCurrentThreadId();                        \
        void *h_ = AddVectoredExceptionHandler(1, fault_handler_);   \
        if (__builtin_setjmp(fault_jump_) == 0)                      \
            call;                                                    \
        else                                                         \
            code = fault_code_;                                      \
        RemoveVectoredExceptionHandler(h_);                          \
    } while (0)
#else
#define FAULT_CODE(code, call)                                       \
    do {                                                             \
        __try {                                                      \
            call;                                                    \
        } __except (EXCEPTION_EXECUTE_HANDLER) {                     \
            code = GetExceptionCode();                               \
        }                                                            \
    } while (0)
#endif
