// level: crt
// cflags: -fms-extensions -fno-builtin
//
// M8b Task 21 math review (D184): _fpieee_flt's x64 subset, checked by the
// program itself (oracle = no, D49): Wine 11.21 never calls the handler,
// while Learn says _fpieee_flt invokes it for IEEE exceptions. Synthetic
// EXCEPTION_POINTERS cover the record (fpieee.h layout), the operand forms
// and EXCEPTION_CONTINUE_EXECUTION's write-back; a real unmasked SSE divide
// by zero goes through __except(_fpieee_flt(...)). Precision, Status, the
// MXCSR clearing and the unsupported forms are unverified on Windows.
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

typedef int(__cdecl *Handler)(unsigned char *);
typedef int(__cdecl *Flt)(unsigned long, EXCEPTION_POINTERS *, Handler);
static Flt flt;
static int failures, calls, answer;
static unsigned char seen[112];
static unsigned char result_bytes[8];
static unsigned result_width;

static void expect(const char *what, uint64_t got, uint64_t want) {
    if (got != want) {
        printf("FAIL %s: got %llx want %llx\n", what, (unsigned long long)got, (unsigned long long)want);
        failures++;
    }
}
static uint32_t word(const unsigned char *r, unsigned at) {
    uint32_t w;
    memcpy(&w, r + at, 4);
    return w;
}
static uint64_t quad(const unsigned char *r, unsigned at) {
    uint64_t w;
    memcpy(&w, r + at, 8);
    return w;
}
static int __cdecl handler(unsigned char *record) {
    calls++;
    memcpy(seen, record, sizeof seen);
    if (((uintptr_t)record & 15) != 0) failures++, printf("FAIL record alignment\n");
    if (answer == -1) memcpy(record + 80, result_bytes, result_width);
    return answer;
}

static unsigned char code[64];
static CONTEXT context;
static EXCEPTION_RECORD exception;
static uint64_t xmm_lo(int r) { return quad((unsigned char *)&context.FltSave.XmmRegisters[r], 0); }
static uint64_t xmm_hi(int r) { return quad((unsigned char *)&context.FltSave.XmmRegisters[r], 8); }
static void set_xmm(int r, uint64_t lo) { memcpy(&context.FltSave.XmmRegisters[r], &lo, 8); }
static void set_xmm32(int r, uint32_t lo) { memcpy(&context.FltSave.XmmRegisters[r], &lo, 4); }

// Prepare a context at `bytes` with MXCSR `mx`; xmm registers hold a
// recognizable pattern, then 6.0 and 0.0 in xmm0 and xmm1.
static void setup(const unsigned char *bytes, unsigned len, unsigned long status, unsigned mx) {
    memset(&context, 0, sizeof context);
    memset(&exception, 0, sizeof exception);
    memset(code, 0xcc, sizeof code);
    memcpy(code, bytes, len);
    exception.ExceptionCode = status;
    exception.ExceptionAddress = code;
    context.ContextFlags = CONTEXT_ALL;
    context.Rip = (DWORD64)code;
    context.MxCsr = mx;
    context.FltSave.MxCsr = mx;
    for (int r = 0; r < 16; r++) {
        uint64_t v = 0x1111111111111111ull * (uint64_t)(r + 1);
        memcpy(&context.FltSave.XmmRegisters[r], &v, 8);
        memcpy((char *)&context.FltSave.XmmRegisters[r] + 8, &v, 8);
    }
}
static int call(unsigned long status, int reply) {
    EXCEPTION_POINTERS pointers = {&exception, &context};
    answer = reply;
    calls = 0;
    memset(seen, 0xee, sizeof seen);
    return flt(status, &pointers, handler);
}

static double hardware_divide(double a, double b) {
    __asm__ volatile("divsd %1, %0" : "+x"(a) : "x"(b));
    return a;
}

int main(void) {
    HMODULE u = LoadLibraryA("ucrtbase.dll");
    HMODULE r = LoadLibraryA("api-ms-win-crt-runtime-l1-1-0.dll");
    if (!u || !r) return 2;
    flt = (Flt)(void *)GetProcAddress(u, "_fpieee_flt");
    if (!flt || (void *)GetProcAddress(r, "_fpieee_flt") != (void *)flt) return 3;
    const uint64_t six = 0x4018000000000000ull, zero = 0, big = 0x405ee00000000000ull; // 123.5

    // divsd xmm0, xmm1 under a divide-by-zero fault.
    static const unsigned char divsd[] = {0xf2, 0x0f, 0x5e, 0xc1};
    for (int reply = 0; reply <= 1; reply++) {
        setup(divsd, 4, 0xC000008E, 0x1d84);
        set_xmm(0, six);
        set_xmm(1, zero);
        expect("divsd return", (uint64_t)call(0xC000008E, reply), (uint64_t)reply);
        expect("divsd calls", calls, 1);
        expect("divsd rip kept", context.Rip, (DWORD64)code);
        expect("divsd xmm0 kept", xmm_lo(0), six);
    }
    expect("record word0", word(seen, 0), 0 | (1 << 2) | (80 << 5));
    expect("record cause", word(seen, 4), 8);
    expect("record enable", word(seen, 8), 8);
    expect("record status", word(seen, 12), 8);
    expect("record operand1", quad(seen, 16), six);
    expect("record operand1 flags", word(seen, 32), 1 | (1 << 1));
    expect("record operand2", quad(seen, 48), zero);
    expect("record operand2 flags", word(seen, 64), 1 | (1 << 1));
    expect("record result flags", word(seen, 96), 1 << 1);
    setup(divsd, 4, 0xC000008E, 0x1d84 | 0x20);
    set_xmm(0, six);
    set_xmm(1, zero);
    memcpy(result_bytes, &big, 8);
    result_width = 8;
    expect("continue return", (uint64_t)(int64_t)call(0xC000008E, -1), (uint64_t)(int64_t)-1);
    expect("continue xmm0", xmm_lo(0), big);
    expect("continue xmm0 high lane", xmm_hi(0), 0x1111111111111111ull);
    expect("continue rip", context.Rip, (DWORD64)code + 4);
    expect("continue mxcsr", context.MxCsr, 0x1d80 | 0x20);
    expect("continue fltsave mxcsr", context.FltSave.MxCsr, 0x1d80 | 0x20);

    // divss xmm2, xmm3 with round-toward-zero: binary32 operands, Precision 24.
    static const unsigned char divss[] = {0xf3, 0x0f, 0x5e, 0xd3};
    setup(divss, 4, 0xC000008E, 0x7d84);
    set_xmm32(2, 0x40c00000u);
    set_xmm32(3, 0);
    uint32_t nine = 0x41180000u;
    memcpy(result_bytes, &nine, 4);
    result_width = 4;
    call(0xC000008E, -1);
    expect("divss word0", word(seen, 0), 3 | (2 << 2) | (50 << 5));
    expect("divss operand1", word(seen, 16), 0x40c00000u);
    expect("divss operand1 flags", word(seen, 32), 1);
    expect("divss result flags", word(seen, 96), 0);
    expect("divss xmm2", xmm_lo(2), 0x3333333300000000ull | nine);
    expect("divss rip", context.Rip, (DWORD64)code + 4);

    // REX: divsd xmm8, xmm9.
    static const unsigned char rex[] = {0xf2, 0x45, 0x0f, 0x5e, 0xc1};
    setup(rex, 5, 0xC000008E, 0x1d84);
    set_xmm(8, six);
    set_xmm(9, zero);
    memcpy(result_bytes, &big, 8);
    result_width = 8;
    call(0xC000008E, -1);
    expect("rex operand1", quad(seen, 16), six);
    expect("rex xmm8", xmm_lo(8), big);
    expect("rex rip", context.Rip, (DWORD64)code + 5);

    // Memory forms: mulsd xmm4, [rax+8] and addsd xmm5, [rip+disp32].
    static double data[4] = {1.0, 3.0, 5.0, 7.0};
    static const unsigned char mem[] = {0xf2, 0x0f, 0x59, 0x60, 0x08};
    setup(mem, 5, 0xC0000091, 0x1b88);
    context.Rax = (DWORD64)data;
    set_xmm(4, six);
    call(0xC0000091, 0);
    expect("memory operation", (word(seen, 0) >> 5) & 0xfff, 78);
    expect("memory cause", word(seen, 4), 4);
    expect("memory operand2", quad(seen, 48), 0x4008000000000000ull);
    unsigned char riprel[16] = {0xf2, 0x0f, 0x58, 0x2d};
    int32_t disp = (int32_t)((intptr_t)&data[2] - ((intptr_t)code + 8));
    memcpy(riprel + 4, &disp, 4);
    setup(riprel, 8, 0xC000008F, 0x0fa0);
    call(0xC000008F, -1);
    expect("rip-relative operand2", quad(seen, 48), 0x4014000000000000ull);
    expect("rip-relative cause", word(seen, 4), 1);
    expect("rip-relative rip", context.Rip, (DWORD64)code + 8);

    // sqrtsd xmm0, xmm1 (invalid): Operand1 is the source, Operand2 not valid.
    static const unsigned char sqrtsd[] = {0xf2, 0x0f, 0x51, 0xc1};
    setup(sqrtsd, 4, 0xC0000090, 0x1f01);
    set_xmm(1, 0xbff0000000000000ull);
    call(0xC0000090, 0);
    expect("sqrt operation", (word(seen, 0) >> 5) & 0xfff, 82);
    expect("sqrt operand1", quad(seen, 16), 0xbff0000000000000ull);
    expect("sqrt operand2 flags", word(seen, 64), 1 << 1);
    expect("sqrt cause", word(seen, 4), 16);

    // cvtsd2ss xmm0, xmm1 (overflow): binary64 source, binary32 result.
    static const unsigned char cvt[] = {0xf2, 0x0f, 0x5a, 0xc1};
    setup(cvt, 4, 0xC0000091, 0x1b88);
    set_xmm(1, 0x7fefffffffffffffull);
    call(0xC0000091, 0);
    expect("cvt operation", (word(seen, 0) >> 5) & 0xfff, 98);
    expect("cvt operand1 flags", word(seen, 32), 1 | (1 << 1));
    expect("cvt result flags", word(seen, 96), 0);

    // MULTIPLE_TRAPS: Cause from the pending unmasked flags.
    setup(divsd, 4, 0xC00002B5, 0x1984 | 0x8);
    call(0xC00002B5, 0);
    expect("multiple cause", word(seen, 4), 8 | 4);
    expect("multiple calls", calls, 1);

    // Not handled: other codes, unsupported instructions, null pointers.
    const unsigned long others[] = {0xC0000005, 0xC0000094, 0xC000001D, 0x80000003, 0xE06D7363};
    for (unsigned i = 0; i < 5; i++) {
        setup(divsd, 4, others[i], 0x1d84);
        expect("other code return", (uint64_t)call(others[i], -1), 0);
        expect("other code calls", calls, 0);
    }
    static const unsigned char divpd[] = {0x66, 0x0f, 0x5e, 0xc1}, nop[] = {0x90};
    setup(divpd, 4, 0xC000008E, 0x1d84);
    expect("packed return", (uint64_t)call(0xC000008E, -1), 0);
    expect("packed calls", calls, 0);
    setup(nop, 1, 0xC000008E, 0x1d84);
    expect("nop return", (uint64_t)call(0xC000008E, -1), 0);
    expect("null info", (uint64_t)flt(0xC000008E, NULL, handler), 0);

    // A real unmasked divide by zero, filtered by _fpieee_flt.
    unsigned saved;
    __asm__ volatile("stmxcsr %0" : "=m"(saved));
    unsigned unmasked = saved & ~0x200u;
    double value = 0;
    int reached = 0;
    memcpy(result_bytes, &big, 8);
    result_width = 8;
    answer = -1;
    calls = 0;
    __try {
        __asm__ volatile("ldmxcsr %0" : : "m"(unmasked));
        value = hardware_divide(6.0, 0.0);
        reached = 1;
    } __except (flt(GetExceptionCode(), GetExceptionInformation(), handler)) {
        reached = 2;
    }
    __asm__ volatile("ldmxcsr %0" : : "m"(saved));
    expect("hardware continued", reached, 1);
    expect("hardware calls", calls, 1);
    uint64_t got;
    memcpy(&got, &value, 8);
    expect("hardware value", got, big);
    expect("hardware cause", word(seen, 4), 8);
    expect("hardware operand1", quad(seen, 16), six);

    if (failures) {
        printf("math_fpieee: %d failures\n", failures);
        return 1;
    }
    printf("math_fpieee: ok\n");
    return 0;
}
