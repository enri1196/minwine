// level: crt
// cflags: -fno-builtin
// M11, D903: ucrtbase's __initialize_lconv_for_unsigned_char, which the CRT
// startup of an MSVC /J build (char unsigned) calls; Clair Obscur's
// SandFall-Win64-Shipping.exe imports it from
// api-ms-win-crt-locale-l1-1-0.dll. It returns 0 and turns the "C"
// locale's eight lconv char fields from CHAR_MAX (127) to UCHAR_MAX (255):
// at once in a pointer localeconv already returned, after
// setlocale(LC_ALL, "C"), on another thread and in the OS CRT state's
// _o_localeconv. A non-"C" LC_MONETARY keeps its own values. Self-checking
// (D49): the values print, and FAIL names a check that does not hold.
#include <locale.h>
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int failures;
static void expect(const char *s, int ok) {
    printf("%s %s\n", s, ok ? "yes" : "FAIL");
    failures += !ok;
}

static void show(const char *label, const struct lconv *lc) {
    printf("%s int_frac_digits=%u frac_digits=%u p_cs_precedes=%u p_sep_by_space=%u n_cs_precedes=%u "
           "n_sep_by_space=%u p_sign_posn=%u n_sign_posn=%u\n",
           label, (unsigned char)lc->int_frac_digits, (unsigned char)lc->frac_digits,
           (unsigned char)lc->p_cs_precedes, (unsigned char)lc->p_sep_by_space, (unsigned char)lc->n_cs_precedes,
           (unsigned char)lc->n_sep_by_space, (unsigned char)lc->p_sign_posn, (unsigned char)lc->n_sign_posn);
}

static int all(const struct lconv *lc, unsigned v) {
    const char f[8] = {lc->int_frac_digits, lc->frac_digits, lc->p_cs_precedes, lc->p_sep_by_space,
                       lc->n_cs_precedes, lc->n_sep_by_space, lc->p_sign_posn, lc->n_sign_posn};
    for (int i = 0; i < 8; i++)
        if ((unsigned char)f[i] != v) return 0;
    return 1;
}

static int us(const struct lconv *lc) {
    return lc->int_frac_digits == 2 && lc->frac_digits == 2 && lc->p_cs_precedes == 1 && lc->p_sep_by_space == 0 &&
           lc->n_cs_precedes == 1 && lc->n_sep_by_space == 0 && lc->p_sign_posn == 3 && lc->n_sign_posn == 0;
}

static DWORD WINAPI worker(void *unused) {
    (void)unused;
    struct lconv *lc = localeconv();
    show("thread", lc);
    return all(lc, 255) ? 0 : 1;
}

int main(void) {
    HMODULE ucrt = GetModuleHandleA("ucrtbase.dll");
    int (*init)(void) = (int (*)(void))GetProcAddress(ucrt, "__initialize_lconv_for_unsigned_char");
    struct lconv *(*os_localeconv)(void) = (struct lconv * (*)(void)) GetProcAddress(ucrt, "_o_localeconv");
    expect("export found", init != NULL);
    expect("os twin found", os_localeconv != NULL);
    if (!init) return 1;

    struct lconv *lc = localeconv();
    show("before", lc);
    expect("before 127", all(lc, 127));
    if (os_localeconv) {
        show("os-before", os_localeconv());
        expect("os before 127", all(os_localeconv(), 127));
    }

    expect("returns 0", init() == 0);
    show("old-pointer", lc);
    expect("old pointer 255", all(lc, 255));
    lc = localeconv();
    show("after", lc);
    expect("after 255", all(lc, 255));
    if (os_localeconv) {
        show("os-after", os_localeconv());
        expect("os after 255", all(os_localeconv(), 255));
    }

    HANDLE t = CreateThread(NULL, 0, worker, NULL, 0, NULL);
    DWORD code = 99;
    if (t) {
        WaitForSingleObject(t, 5000);
        GetExitCodeThread(t, &code);
        CloseHandle(t);
    }
    expect("thread 255", code == 0);

    expect("set C", setlocale(LC_ALL, "C") != NULL);
    lc = localeconv();
    show("set-C", lc);
    expect("set C 255", all(lc, 255));

    expect("set 1252", setlocale(LC_ALL, ".1252") != NULL);
    lc = localeconv();
    show("set-1252", lc);
    expect("1252 own values", us(lc));

    expect("back to C", setlocale(LC_ALL, "C") != NULL);
    lc = localeconv();
    show("back-C", lc);
    expect("back C 255", all(lc, 255));

    expect("again returns 0", init() == 0);
    expect("again 255", all(localeconv(), 255));

    printf("failures %d\n", failures);
    return failures != 0;
}
