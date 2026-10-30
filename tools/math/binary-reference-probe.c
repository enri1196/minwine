// D134 standalone reference diagnostics. No Minwine linkage or implementation.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fenv.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 5) return 2; // precision, mode, hex x, hex y
    int single = atoi(argv[1]) == 32, mode = atoi(argv[2]);
    int modes[] = {FE_TONEAREST, FE_DOWNWARD, FE_UPWARD, FE_TOWARDZERO};
    if (mode < 0 || mode > 3) return 2;
    void *library = dlopen("libm.so.6", RTLD_NOW | RTLD_LOCAL);
    if (!library) return 3;
    void *symbol = dlsym(library, single ? "hypotf" : "hypot");
    Dl_info info;
    if (!symbol || !dladdr(symbol, &info) || !strstr(info.dli_fname, "/libm.so")) return 4;
    uint64_t x = strtoull(argv[3], NULL, 16), y = strtoull(argv[4], NULL, 16), result;
    if (fesetround(modes[mode]) || feclearexcept(FE_ALL_EXCEPT)) return 5;
    errno = 7103;
    if (single) {
        union { uint32_t bits; float value; } a = {.bits=(uint32_t)x}, b = {.bits=(uint32_t)y}, r;
        r.value = ((float(*)(float,float))symbol)(a.value, b.value); result = r.bits;
    } else {
        union { uint64_t bits; double value; } a = {.bits=x}, b = {.bits=y}, r;
        r.value = ((double(*)(double,double))symbol)(a.value, b.value); result = r.bits;
    }
    int error = errno; unsigned control;
    __asm__ volatile("stmxcsr %0" : "=m"(control));
    printf("%016" PRIx64 " %x %d %s\n", result, control & 0x3f, error, info.dli_fname);
    return dlclose(library) != 0;
}
