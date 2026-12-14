// level: crt
//
// M11 (D883): ucrtbase's _putenv_s and _wputenv_s against Learn's
// "_putenv_s, _wputenv_s" and "_environ, _wenviron" pages. _putenv_s is
// found by name in ucrtbase, so a missing export is a FAIL line, not a load
// failure.
//
//   set.*    a new variable, seen by getenv, _wgetenv and the OS block
//   rep.*    replacement, the name matched without case
//   wide.*   _wputenv_s, seen by the narrow table
//   del.*    an empty value removes the variable from all three views
//   bad.*    NULL name or value: EINVAL returned and in errno, the invalid
//            parameter handler called (Learn's error table)
//
// "check" lines are Learn's rules or D211's and D883's choices; "observe"
// lines print what D883 marks inferred (Windows not observed) without
// failing. No native run yet.
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

static int failures;
static int handled;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static void handler(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line, uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
    handled++;
}

static void arm(void) {
    errno = 0;
    handled = 0;
}

typedef errno_t(__cdecl *PutenvS)(const char *, const char *);
typedef errno_t(__cdecl *WputenvS)(const wchar_t *, const wchar_t *);

static PutenvS putenv_s;
static WputenvS wputenv_s;

// The OS block's value of MW_CRTENV equals want (NULL: absent).
static int os_is(const char *want) {
    char buf[64];
    SetLastError(0);
    DWORD n = GetEnvironmentVariableA("MW_CRTENV", buf, sizeof buf);
    if (!want)
        return n == 0 && GetLastError() == ERROR_ENVVAR_NOT_FOUND;
    return n == strlen(want) && strcmp(buf, want) == 0;
}

static int crt_is(const char *want) {
    const char *v = getenv("MW_CRTENV");
    return want ? v && strcmp(v, want) == 0 : v == NULL;
}

static int wcrt_is(const wchar_t *want) {
    const wchar_t *v = _wgetenv(L"MW_CRTENV");
    return want ? v && wcscmp(v, want) == 0 : v == NULL;
}

static void setting(void) {
    char name[] = "MW_CRTENV", value[] = "one";
    check(putenv_s(name, value) == 0, "set.ret");
    check(crt_is("one"), "set.getenv");
    check(wcrt_is(L"one"), "set.wgetenv");
    check(os_is("one"), "set.os");
    check(strcmp(name, "MW_CRTENV") == 0 && strcmp(value, "one") == 0, "set.input-unchanged");

    check(putenv_s("mw_crtenv", "two") == 0 && crt_is("two") && wcrt_is(L"two") && os_is("two"), "rep.case-insensitive");
    check(putenv_s("MW_CRTENV", "a=b") == 0 && crt_is("a=b") && os_is("a=b"), "rep.value-with-equals");

    check(wputenv_s(L"MW_CRTENV", L"three") == 0 && crt_is("three") && wcrt_is(L"three") && os_is("three"),
          "wide.all-views");
}

static void deleting(void) {
    check(putenv_s("MW_CRTENV", "") == 0, "del.ret");
    check(crt_is(NULL), "del.getenv");
    check(wcrt_is(NULL), "del.wgetenv");
    check(os_is(NULL), "del.os");

    check(wputenv_s(L"MW_CRTENV", L"back") == 0 && crt_is("back"), "del.wide-set-again");
    check(wputenv_s(L"MW_CRTENV", L"") == 0 && crt_is(NULL) && wcrt_is(NULL) && os_is(NULL), "del.wide");

    arm();
    errno_t r = putenv_s("MW_CRTENV_ABSENT", "");
    printf("observe del.absent ret=%d errno=%d handler=%d\n", r, errno, handled);
}

static void bad_arguments(void) {
    errno_t r;
    arm();
    r = putenv_s(NULL, "x");
    check(r == EINVAL && errno == EINVAL && handled == 1, "bad.null-name");
    arm();
    r = putenv_s("MW_CRTENV", NULL);
    check(r == EINVAL && errno == EINVAL && handled == 1 && crt_is(NULL), "bad.null-value");
    arm();
    r = wputenv_s(NULL, L"x");
    check(r == EINVAL && errno == EINVAL && handled == 1, "bad.wide-null-name");
    arm();
    r = wputenv_s(L"MW_CRTENV", NULL);
    check(r == EINVAL && errno == EINVAL && handled == 1, "bad.wide-null-value");

    // Learn does not list these; D883 makes them EINVAL (inferred).
    arm();
    r = putenv_s("", "x");
    printf("observe bad.empty-name ret=%d errno=%d handler=%d\n", r, errno, handled);
    arm();
    r = putenv_s("MW=CRTENV", "x");
    printf("observe bad.name-with-equals ret=%d errno=%d handler=%d\n", r, errno, handled);
    printf("observe bad.name-with-equals-os %s\n", GetEnvironmentVariableA("MW", NULL, 0) == 0 ? "absent" : "present");
    arm();
    r = wputenv_s(L"", L"x");
    printf("observe bad.wide-empty-name ret=%d errno=%d handler=%d\n", r, errno, handled);
}

// The CRT tables are copies (Learn, "_environ, _wenviron"): a variable set
// only through SetEnvironmentVariableA is not looked up by getenv (inferred).
static void os_only(void) {
    SetEnvironmentVariableA("MW_CRTENV_OSONLY", "os");
    printf("observe os-only.getenv %s\n", getenv("MW_CRTENV_OSONLY") ? "found" : "absent");
    SetEnvironmentVariableA("MW_CRTENV_OSONLY", NULL);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    _set_invalid_parameter_handler(handler);
    HMODULE ucrt = GetModuleHandleA("ucrtbase.dll");
    putenv_s = (PutenvS)(void *)GetProcAddress(ucrt, "_putenv_s");
    wputenv_s = (WputenvS)(void *)GetProcAddress(ucrt, "_wputenv_s");
    check(putenv_s != NULL, "export._putenv_s");
    check(wputenv_s != NULL, "export._wputenv_s");
    if (putenv_s && wputenv_s) {
        SetEnvironmentVariableA("MW_CRTENV", NULL);
        check(crt_is(NULL) && os_is(NULL), "start.absent");
        setting();
        deleting();
        bad_arguments();
        os_only();
    }
    printf("done failures=%d\n", failures);
    return failures ? 1 : 0;
}
