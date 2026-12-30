// level: crt
// cflags: -fms-extensions
//
// M11 (D987): ntdll's wcsncat, mbstowcs and wcstoul, which the PS PC SDK's
// preloader.dll imports from ntdll, by the contracts Microsoft Learn gives
// them (no native run, but for a NULL text: E2, D1436). Each line names a value, what minwine gave and
// what the contract says; the exit code counts the differences.
//
//   cat.*   wcsncat: at most count units, a NUL always written, dest back
//   mbs.*   mbstowcs: ASCII text, the size with a NULL destination, a NUL
//           only after fewer than count units, NULL text raises
//   ul.*    wcstoul: bases, prefixes, signs, the end pointer, overflow
//
// Observation only: values and comparisons, never an address.
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef wchar_t *(__cdecl *WcsncatFn)(wchar_t *, const wchar_t *, size_t);
typedef size_t(__cdecl *MbstowcsFn)(wchar_t *, const char *, size_t);
typedef unsigned long(__cdecl *WcstoulFn)(const wchar_t *, wchar_t **, int);

static WcsncatFn Cat;
static MbstowcsFn Mbs;
static WcstoulFn Ul;
static int failures;

static void check(const char *name, unsigned long long got, unsigned long long want) {
    if (got == want) {
        printf("%s: 0x%llX ok\n", name, got);
    } else {
        printf("%s: 0x%llX FAIL (want 0x%llX)\n", name, got, want);
        failures++;
    }
}

// The first n units of w as ASCII ('?' for others, '#' for the fill).
static void narrow(char *out, const wchar_t *w, int n) {
    for (int i = 0; i < n; i++)
        out[i] = w[i] == 0 ? '0' : w[i] < 128 ? (char)w[i] : '?';
    out[n] = 0;
}

static void check_units(const char *name, const wchar_t *w, int n, const char *want) {
    char got[64];
    narrow(got, w, n);
    if (strcmp(got, want) == 0) {
        printf("%s: %s ok\n", name, got);
    } else {
        printf("%s: %s FAIL (want %s)\n", name, got, want);
        failures++;
    }
}

static void fill(wchar_t *b, int n) {
    for (int i = 0; i < n; i++)
        b[i] = L'#';
}

static void wcsncat_cases(void) {
    wchar_t b[16];
    fill(b, 16);
    wcscpy(b, L"ab");
    check("cat.returns_dest", Cat(b, L"cdef", 2) == b, 1);
    check_units("cat.count_cut", b, 6, "abcd0#");
    fill(b, 16);
    wcscpy(b, L"ab");
    Cat(b, L"cd", 10);
    check_units("cat.src_shorter", b, 6, "abcd0#");
    fill(b, 16);
    wcscpy(b, L"ab");
    Cat(b, L"cd", 0);
    check_units("cat.count_zero", b, 4, "ab0#");
    fill(b, 16);
    b[0] = 0;
    Cat(b, L"xyz", 3);
    check_units("cat.empty_dest", b, 5, "xyz0#");
}

static void mbstowcs_cases(void) {
    wchar_t b[16];
    fill(b, 16);
    check("mbs.fits", Mbs(b, "hello", 16), 5);
    check_units("mbs.fits.text", b, 7, "hello0#");
    fill(b, 16);
    check("mbs.exact", Mbs(b, "hello", 5), 5);
    check_units("mbs.exact.text", b, 6, "hello#");
    fill(b, 16);
    check("mbs.cut", Mbs(b, "hello", 3), 3);
    check_units("mbs.cut.text", b, 4, "hel#");
    check("mbs.size", Mbs(NULL, "hello", 0), 5);
    check("mbs.size_count_ignored", Mbs(NULL, "hello", 2), 5);
    fill(b, 16);
    check("mbs.empty", Mbs(b, "", 4), 0);
    check_units("mbs.empty.text", b, 2, "0#");
    unsigned long raised = 0;
    __try {
        Mbs(b, NULL, 4);
    } __except (raised = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    check("mbs.null_text", raised, EXCEPTION_ACCESS_VIOLATION);
}

static void ul_case(const char *tag, const wchar_t *s, int base, unsigned long want, int want_end) {
    wchar_t *end = (wchar_t *)1;
    char k[64];
    unsigned long v = Ul(s, &end, base);
    snprintf(k, sizeof k, "ul.%s", tag);
    check(k, v, want);
    snprintf(k, sizeof k, "ul.%s.end", tag);
    check(k, (unsigned long long)(end - s), (unsigned long long)want_end);
}

static void wcstoul_cases(void) {
    ul_case("dec", L"  123x", 10, 123, 5);
    ul_case("hex_prefix", L"0x1F", 0, 31, 4);
    ul_case("hex_base16_prefix", L"0X1f", 16, 31, 4);
    ul_case("octal", L"017", 0, 15, 3);
    ul_case("base36", L"zz", 36, 1295, 2);
    ul_case("plus", L"+42", 10, 42, 3);
    ul_case("minus", L"-1", 10, 0xFFFFFFFFul, 2);
    ul_case("overflow", L"4294967296", 10, 0xFFFFFFFFul, 10);
    ul_case("max", L"4294967295", 10, 0xFFFFFFFFul, 10);
    ul_case("no_digits", L"  xyz", 10, 0, 0);
    ul_case("zero_x_alone", L"0xg", 16, 0, 0); // As strtol in run r1 (D1400)
    ul_case("bad_base", L"12", 1, 0, 0);
    ul_case("bad_base_high", L"12", 37, 0, 0);
    check("ul.null_end", Ul(L"77", NULL, 8), 63);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    HMODULE n = GetModuleHandleW(L"ntdll.dll");
    Cat = (WcsncatFn)GetProcAddress(n, "wcsncat");
    Mbs = (MbstowcsFn)GetProcAddress(n, "mbstowcs");
    Ul = (WcstoulFn)GetProcAddress(n, "wcstoul");
    check("exports", Cat && Mbs && Ul, 1);
    if (!(Cat && Mbs && Ul))
        return 100;
    wcsncat_cases();
    mbstowcs_cases();
    wcstoul_cases();
    printf("failures: %d\n", failures);
    return failures;
}
