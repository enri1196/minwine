// Guards of FAULT_CODE that may stand inside one another (D1441). In 32 bits
// FAULT_CODE has one place to jump to: an inner guard leaves it pointing at
// itself, and the outer one's next exception would run the test again from there.
#pragma once
#include <string.h>

#include "fault_code.h"

#ifdef __i386__
#define NESTED_FAULT_CODE(code, call)                                                            \
    do {                                                                                         \
        void *outer_[5];                                                                         \
        memcpy(outer_, fault_jump_, sizeof outer_);                                              \
        FAULT_CODE(code, call);                                                                  \
        memcpy(fault_jump_, outer_, sizeof outer_);                                              \
    } while (0)
#else
#define NESTED_FAULT_CODE FAULT_CODE
#endif

/// `call` fails as it says; in 32 bits Windows takes the exception of a bad
/// pointer to the program. `check` is the test's own.
#define BAD(what, call)                                                                          \
    do {                                                                                         \
        volatile DWORD code_ = 0;                                                                \
        volatile int r_ = 0;                                                                     \
        NESTED_FAULT_CODE(code_, r_ = (call));                                                   \
        check(what, code_ ? sizeof(void *) == 4 && code_ == EXCEPTION_ACCESS_VIOLATION : r_);    \
    } while (0)

/// What a call answers, or the exception it raises.
#define SEEN(what, call)                                                                         \
    do {                                                                                         \
        volatile DWORD code_ = 0;                                                                \
        volatile unsigned r_ = 0;                                                                \
        NESTED_FAULT_CODE(code_, r_ = (call));                                                   \
        if (code_)                                                                               \
            printf("observe %s: exception %#lx\n", what, code_);                                 \
        else                                                                                     \
            printf("observe %s: %u\n", what, r_);                                                \
    } while (0)

/// One part of a test; an exception ends it alone.
#define PART(run)                                                                                \
    do {                                                                                         \
        volatile DWORD code_ = 0;                                                                \
        FAULT_CODE(code_, run());                                                                \
        if (code_) printf("  exception %#lx\n", code_), check(#run, 0);                          \
    } while (0)
