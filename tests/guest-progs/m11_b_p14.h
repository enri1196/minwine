// What P14's programs share (D1318): the checks' counting and small COM
// helpers. Every program prints one line for each check and exits with
// their failures.
#ifndef M11_B_P14_H
#define M11_B_P14_H
#define COBJMACROS
#define INITGUID
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>
#include <ole2.h>

#define UNUSED __attribute__((unused))

static int fails;
static const GUID zero_guid UNUSED;

static UNUSED void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fflush(stdout);
    fails += !ok;
}

/// The call answers `want`.
static UNUSED void result(const char *what, HRESULT got, HRESULT want) {
    if (got == want)
        printf("%s: ok\n", what);
    else
        printf("%s: FAIL (%08lx, not %08lx)\n", what, (unsigned long)got, (unsigned long)want);
    fflush(stdout);
    fails += got != want;
}

/// A rule Microsoft does not document: what this system answers, for a
/// native run to compare.
static UNUSED void observe(const char *what, unsigned long value) {
    printf("observe %s: %08lx\n", what, value);
    fflush(stdout);
}

static UNUSED int finish(void) {
    printf("failures: %d\n", fails);
    return fails != 0;
}

/// The references an object has.
static UNUSED ULONG refs(void *object) {
    IUnknown *u = object;
    IUnknown_AddRef(u);
    return IUnknown_Release(u);
}

/// A name in the temporary directory; the file is not there.
static UNUSED const WCHAR *temp_name(const WCHAR *name) {
    static WCHAR path[4][MAX_PATH];
    static int next;
    WCHAR *p = path[next++ & 3];
    GetTempPathW(MAX_PATH - 40, p);
    wcscat(p, name);
    DeleteFileW(p);
    return p;
}
#endif
