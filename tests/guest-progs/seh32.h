// A guarded call for `arch: x86` programs: clang has no __try for i386
// mingw. A registration of the function's own at fs:[0]:
//
//   struct frame32 f;
//   if (GUARD32(f)) { ...the guarded code... } else { ...f.code is the exception's... }
//   unguard32(&f);

#pragma once
#include <windows.h>

struct frame32 {
    void *next;
    EXCEPTION_DISPOSITION (*handler)(EXCEPTION_RECORD *, void *, CONTEXT *, void *);
    void *back[5];
    volatile DWORD code;
};

static EXCEPTION_DISPOSITION caught32(EXCEPTION_RECORD *e, void *frame, CONTEXT *c, void *d) {
    struct frame32 *f = frame;
    (void)c;
    (void)d;
    if (!(e->ExceptionFlags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND))) {
        f->code = e->ExceptionCode;
        RtlUnwind(frame, NULL, e, NULL);
        // It leaves no register of ours as it was, and this frame the first.
        f = (void *)__readfsdword(0);
        __builtin_longjmp(f->back, 1);
    }
    return ExceptionContinueSearch;
}

static void guard32(struct frame32 *f) {
    f->next = (void *)__readfsdword(0);
    f->handler = caught32;
    f->code = 0;
    __writefsdword(0, (DWORD)f);
}

static void unguard32(struct frame32 *f) { __writefsdword(0, (DWORD)f->next); }

#define GUARD32(f) (guard32(&f), __builtin_setjmp(f.back) == 0)
