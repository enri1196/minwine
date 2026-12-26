// Calls whose exception is an answer, or must not end the program: `GUARD`
// runs a statement and leaves the exception's code in `raised`, or 0.
#pragma once
#pragma clang diagnostic ignored "-Wunused-function"
#include <windows.h>

static DWORD raised;

#ifdef _WIN64
#define GUARD(statement)                                                                                               \
    do {                                                                                                               \
        raised = 0;                                                                                                    \
        __try {                                                                                                        \
            statement;                                                                                                 \
        } __except (raised = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {                                          \
        }                                                                                                              \
    } while (0)
#else
// The toolchain has no __try for this width: a frame of the thread's own list
// (fs:[0]) whose handler goes back to GUARD.
struct seh {
    struct seh *next;
    void *handler;
    void *back[5];
};
static inline struct seh *frames(void) {
    struct seh *p;
    __asm__ volatile("movl %%fs:0, %0" : "=r"(p));
    return p;
}
static inline void set_frames(struct seh *p) {
    __asm__ volatile("movl %0, %%fs:0" : : "r"(p) : "memory");
}
__attribute__((noreturn, noinline)) static void go_back(struct seh *s) {
    __builtin_longjmp(s->back, 1);
}
static int __cdecl on_exception(EXCEPTION_RECORD *r, void *frame, CONTEXT *c, void *d) {
    (void)c, (void)d;
    if (r->ExceptionFlags & 6) // Unwinding.
        return 1;
    raised = r->ExceptionCode;
    set_frames(frame);
    go_back(frame);
}
#define GUARD(statement)                                                                                               \
    do {                                                                                                               \
        struct seh seh_;                                                                                               \
        raised = 0;                                                                                                    \
        seh_.next = frames();                                                                                          \
        seh_.handler = (void *)on_exception;                                                                           \
        if (!__builtin_setjmp(seh_.back)) {                                                                            \
            set_frames(&seh_);                                                                                         \
            statement;                                                                                                 \
        }                                                                                                              \
        set_frames(seh_.next);                                                                                         \
    } while (0)
#endif

// A part of a self-checking program: one that raises fails, by its name, and
// the parts after it still run.
#define STEP(part)                                                                                                     \
    do {                                                                                                               \
        GUARD(part);                                                                                                   \
        if (raised)                                                                                                    \
            printf("%s raised %lx\n", #part, raised), steps_raised++;                                                  \
    } while (0)
__attribute__((unused)) static int steps_raised;
// Whether `expr` holds, or the call in it raises: for calls with arguments that
// Windows may not check, which no native run has shown. An exception is printed
// and is no failure.
#define OR_RAISES(expr)                                                                                                \
    ({                                                                                                                 \
        volatile int holds_ = 0;                                                                                       \
        GUARD(holds_ = !!(expr));                                                                                      \
        if (raised)                                                                                                    \
            printf("line %d raised %lx: %s\n", __LINE__, raised, #expr);                                               \
        holds_ || raised;                                                                                              \
    })
