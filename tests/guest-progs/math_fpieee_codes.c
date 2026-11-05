// level: crt
// cflags: -fno-builtin
//
// M8b Task 21 math review (D184): the _fpieee_flt cases where D184 and the
// oracle agree: a code that is not an IEEE floating-point exception, and an
// IEEE code at an instruction outside D184's subset, return
// EXCEPTION_CONTINUE_SEARCH (0) without calling the handler. Learn is
// silent on both; unverified on Windows. math_fpieee checks the handler path.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef int(__cdecl *Handler)(void *);
typedef int(__cdecl *Flt)(unsigned long, EXCEPTION_POINTERS *, Handler);
static int calls;
static int __cdecl handler(void *record) {
    (void)record;
    calls++;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static unsigned char code[32];

int main(void) {
    HMODULE u = LoadLibraryA("ucrtbase.dll");
    HMODULE r = LoadLibraryA("api-ms-win-crt-runtime-l1-1-0.dll");
    if (!u || !r) return 2;
    Flt flt = (Flt)(void *)GetProcAddress(u, "_fpieee_flt");
    if (!flt) return 3;
    printf("api set _fpieee_flt: %s\n", (void *)GetProcAddress(r, "_fpieee_flt") == (void *)flt ? "same" : "other");
    struct {
        const char *name;
        unsigned char bytes[4];
        unsigned len;
    } forms[] = {
        {"divsd xmm0,xmm1", {0xf2, 0x0f, 0x5e, 0xc1}, 4},
        {"divpd xmm0,xmm1", {0x66, 0x0f, 0x5e, 0xc1}, 4},
        {"divps xmm0,xmm1", {0x0f, 0x5e, 0xc1}, 3},
        {"nop", {0x90}, 1},
    };
    const unsigned long other[] = {0xC0000005, 0xC0000094, 0xC0000095, 0xC0000096, 0xC000001D,
                                   0x80000003, 0x80000004, 0xC00000FD, 0xE06D7363, 0x40010005};
    const unsigned long ieee[] = {0xC000008D, 0xC000008E, 0xC000008F, 0xC0000090,
                                  0xC0000091, 0xC0000093, 0xC00002B4, 0xC00002B5};
    for (unsigned f = 0; f < sizeof forms / sizeof *forms; f++) {
        for (unsigned set = 0; set < 2; set++) {
            const unsigned long *codes = set ? ieee : other;
            unsigned n = set ? sizeof ieee / sizeof *ieee : sizeof other / sizeof *other;
            // The IEEE codes are asked only at instructions D184 does not decode.
            if (set && f == 0) continue;
            for (unsigned i = 0; i < n; i++) {
                EXCEPTION_RECORD record = {0};
                CONTEXT context = {0};
                memset(code, 0xcc, sizeof code);
                memcpy(code, forms[f].bytes, forms[f].len);
                record.ExceptionCode = codes[i];
                record.ExceptionAddress = code;
                context.ContextFlags = CONTEXT_ALL;
                context.Rip = (DWORD64)code;
                context.MxCsr = 0x1d84;
                context.FltSave.MxCsr = 0x1d84;
                EXCEPTION_POINTERS pointers = {&record, &context};
                calls = 0;
                int result = flt(codes[i], &pointers, handler);
                printf("%s %08lx -> %d calls %d rip %s mxcsr %04lx\n", forms[f].name, codes[i], result, calls,
                       context.Rip == (DWORD64)code ? "kept" : "moved", (unsigned long)context.MxCsr);
            }
        }
    }
    return 0;
}
