// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 14 (D103, D164, D166): where the MSVC runtime DLLs come from.
// The program copies a marker DLL (vcrt_marker.c) into its application
// directory as vcruntime140.dll and ucrtbase.dll, then checks, as Windows
// 10 does it ("Dynamic-link library search order", "API sets", Microsoft
// Learn; D103):
// - an `api-ms-win-crt-*` API set resolves to System32's ucrtbase.dll, not
//   the application's;
// - vcruntime140.dll follows the normal search order: the application's
//   copy wins (as Python's bundled Microsoft runtime does);
// - without that copy, LoadLibrary maps System32's, which is ours: it
//   exports `_CxxThrowException`, and vcruntime140_1.dll loads from System32
//   with `__CxxFrameHandler4`.
// Checked by the program itself (D49): `FAIL <check>` for each check that
// does not hold, and the exit code is the number of failures.

#include "k32.h"

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static char lower(char c) {
    return c >= 'A' && c <= 'Z' ? (char)(c - 'A' + 'a') : c;
}

/// Does the module's path end with `tail` (case-insensitive)?
static int ends_with(HMODULE h, const char *tail) {
    char path[520];
    DWORD n = GetModuleFileNameA(h, path, sizeof path);
    DWORD t = 0;
    while (tail[t])
        t++;
    if (n == 0 || n < t)
        return 0;
    for (DWORD i = 0; i < t; i++)
        if (lower(path[n - t + i]) != lower(tail[i]))
            return 0;
    return 1;
}

static char app[520];
static DWORD app_n;

/// `app` + `name`, NUL-terminated, in `buf`.
static const char *in_app(char *buf, const char *name) {
    DWORD i = 0;
    for (; i < app_n; i++)
        buf[i] = app[i];
    for (DWORD j = 0; name[j]; j++)
        buf[i++] = name[j];
    buf[i] = 0;
    return buf;
}

void entry(void) {
    app_n = GetModuleFileNameA(0, app, sizeof app);
    while (app_n && app[app_n - 1] != '\\')
        app_n--;
    expect("the application directory", app_n != 0);
    char marker[600], vcrt[600], ucrt[600];
    in_app(marker, "vcrt_marker.dll");
    expect("copy the marker as vcruntime140.dll", CopyFileA(marker, in_app(vcrt, "vcruntime140.dll"), FALSE));
    expect("copy the marker as ucrtbase.dll", CopyFileA(marker, in_app(ucrt, "ucrtbase.dll"), FALSE));

    HMODULE set = LoadLibraryA("api-ms-win-crt-runtime-l1-1-0.dll");
    expect("the UCRT API set loads", set != 0);
    expect("  System32's ucrtbase.dll, not the application's",
           set && ends_with(set, "\\system32\\ucrtbase.dll") && !GetProcAddress(set, "minwine_marker"));

    HMODULE v = LoadLibraryA("vcruntime140.dll");
    expect("vcruntime140.dll loads", v != 0);
    expect("  the application's copy first", v && GetProcAddress(v, "minwine_marker") != 0);
    expect("  from the application directory", v && !ends_with(v, "\\system32\\vcruntime140.dll"));
    expect("FreeLibrary of the application's copy", v && FreeLibrary(v));
    expect("delete the application's copy", DeleteFileA(vcrt));

    v = LoadLibraryA("vcruntime140.dll");
    expect("without it, vcruntime140.dll loads", v != 0);
    expect("  System32's", v && ends_with(v, "\\system32\\vcruntime140.dll") && !GetProcAddress(v, "minwine_marker"));
    expect("  which is ours", v && GetProcAddress(v, "_CxxThrowException") != 0);
    HMODULE v1 = LoadLibraryA("vcruntime140_1.dll");
    expect("vcruntime140_1.dll from System32",
           v1 && ends_with(v1, "\\system32\\vcruntime140_1.dll") && GetProcAddress(v1, "__CxxFrameHandler4") != 0);
    if (v1)
        FreeLibrary(v1);
    if (v)
        FreeLibrary(v);
    if (set)
        FreeLibrary(set);
    expect("delete the ucrtbase.dll copy", DeleteFileA(ucrt));
    out(failures ? "failures\n" : "all checks passed\n");
    ExitProcess((UINT)failures);
}
