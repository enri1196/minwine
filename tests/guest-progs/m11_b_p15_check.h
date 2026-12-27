// What the self-checking programs of oleaut32 (D1320, D1321) share.
#pragma once
#define COBJMACROS
#include <windows.h>
#include <oleauto.h>
#include <olectl.h>
#include <stdio.h>
#include <string.h>

static int failed;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAILED");
    failed += !ok;
    fflush(stdout); // What was right before a fault is evidence too.
}

static void check_hr(const char *what, HRESULT got, HRESULT want) {
    if (got == want) printf("%s: ok\n", what);
    else printf("%s: FAILED, %#lx and not %#lx\n", what, (unsigned long)got, (unsigned long)want);
    failed += got != want;
    fflush(stdout);
}

static int finish(void) {
    printf("%s\n", failed ? "FAILED" : "all right");
    return failed != 0;
}
