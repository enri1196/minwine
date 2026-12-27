// level: crt
//
// M11 (D1329): msvcrt's environment, argument tables and program data
// (tests/conformance/m11_b_p19_environ). The scenarios are written from
// Microsoft Learn's pages of the functions and variables, not from another
// implementation's tests.
//
//   put.*    _putenv, _wputenv and their _s forms: both tables, the operating
//            system's environment, removal, what is refused
//   get.*    _wgetenv, _wgetenv_s with a short, an exact and no buffer
//   table.*  _environ and _wenviron as arrays, and the functions over them;
//            the table main was given stays as it was
//   args.*   __wgetmainargs against CommandLineToArgvW's idea of the line, and
//            wildcards: the program starts itself once with some
//   again.*  a second __getmainargs and __wgetmainargs asking otherwise, and
//            __initenv and __winitenv: known only from Wine
//   data.*   the variables agree with the functions of the system
//   ver.*    _osver and its kin against GetVersionEx: the documented relation
#define FUNCTIONS \
    X(int *, _errno, (void)) X(char *, getenv, (const char *)) X(wchar_t *, _wgetenv, (const wchar_t *)) \
    X(int, _wgetenv_s, (size_t *, wchar_t *, size_t, const wchar_t *)) \
    X(int, _putenv, (const char *)) X(int, _wputenv, (const wchar_t *)) \
    X(int, _putenv_s, (const char *, const char *)) X(int, _wputenv_s, (const wchar_t *, const wchar_t *)) \
    X(int, _get_environ, (char ***)) X(int, _get_wenviron, (wchar_t ***)) \
    X(int, __getmainargs, (int *, char ***, char ***, int, int *)) \
    X(int, __wgetmainargs, (int *, wchar_t ***, wchar_t ***, int, int *)) \
    X(int, _get_osplatform, (unsigned *)) X(int, _get_osver, (unsigned *)) \
    X(int, _get_winmajor, (unsigned *)) X(int, _get_winminor, (unsigned *)) X(int, _get_winver, (unsigned *))
#include <errno.h>
#include "m11_b_p19.h"

static void *data(const char *name) {
    void *p = (void *)GetProcAddress(GetModuleHandleW(MODULE), name);
    if (!p) printf("missing: %s\n", name), missing++;
    return p;
}

static int has(char **table, const char *entry) {
    for (; table && *table; table++)
        if (!strcmp(*table, entry)) return 1;
    return 0;
}
static int whas(wchar_t **table, const wchar_t *entry) {
    for (; table && *table; table++)
        if (!wcscmp(*table, entry)) return 1;
    return 0;
}

// The operating system's value, "(none)" without one.
static const char *os(const char *name) {
    static char value[256];
    if (!GetEnvironmentVariableA(name, value, sizeof value)) strcpy(value, "(none)");
    return value;
}

static void environment(void) {
    char ***environ_ = data("_environ");
    wchar_t ***wenviron = data("_wenviron");
    check("put.new", p__putenv("P19_ONE=first"), 0);
    text("put.new.getenv", p_getenv("P19_ONE"), "first");
    text("put.new.case", p_getenv("p19_one"), "first"); // names have no case (Learn, "getenv")
    text("put.new.os", os("P19_ONE"), "first");
    check("put.replace", p__putenv("P19_ONE=second"), 0);
    text("put.replace.getenv", p_getenv("P19_ONE"), "second");
    check("put.replace.table", has(*environ_, "P19_ONE=second") && !has(*environ_, "P19_ONE=first"), 1);
    wide("get.wide-of-narrow", p__wgetenv(L"P19_ONE"), L"second");
    check("put.wide", p__wputenv(L"P19_TWO=a=b"), 0); // the first = ends the name
    text("put.wide.getenv", p_getenv("P19_TWO"), "a=b");
    wide("put.wide.wgetenv", p__wgetenv(L"P19_TWO"), L"a=b");
    check("put.wide.tables", has(*environ_, "P19_TWO=a=b") && whas(*wenviron, L"P19_TWO=a=b"), 1);
    check("put.s", p__putenv_s("P19_THREE", "x"), 0);
    check("put.ws", p__wputenv_s(L"P19_FOUR", L"y"), 0);
    text("put.s.os", os("P19_THREE"), "x");
    text("put.ws.os", os("P19_FOUR"), "y");
    check("put.remove", p__putenv("P19_ONE="), 0);
    check("put.remove.getenv", p_getenv("P19_ONE") == 0, 1);
    check("put.remove.wgetenv", p__wgetenv(L"P19_ONE") == 0, 1);
    text("put.remove.os", os("P19_ONE"), "(none)");
    check("put.s.remove", p__putenv_s("P19_THREE", ""), 0);
    check("put.s.remove.getenv", p_getenv("P19_THREE") == 0, 1);
    check("put.ws.remove", p__wputenv_s(L"P19_FOUR", L""), 0);
    check("put.ws.remove.wgetenv", p__wgetenv(L"P19_FOUR") == 0, 1);
    check("put.no-equals", p__putenv("P19_ONE"), -1);
    ERR("put.s.null-name", p__putenv_s(0, "x"), EINVAL, EINVAL);
    ERR("put.s.null-value", p__putenv_s("P19_ONE", 0), EINVAL, EINVAL);
    ERR("put.ws.null-name", p__wputenv_s(0, L"x"), EINVAL, EINVAL);

    size_t need = 99;
    wchar_t out[8] = L"#######";
    check("get.s.exact", p__wgetenv_s(&need, out, 4, L"P19_TWO"), 0);
    check("get.s.exact.need", need, 4);
    wide("get.s.exact.text", out, L"a=b");
    ERR("get.s.short", p__wgetenv_s(&need, out, 3, L"P19_TWO"), ERANGE, 0); // errno stays (run 52106714478)
    check("get.s.short.need", need, 4);
    check("get.s.ask", p__wgetenv_s(&need, 0, 0, L"P19_TWO"), 0);
    check("get.s.ask.need", need, 4);
    check("get.s.none", p__wgetenv_s(&need, out, 8, L"P19_NONE"), 0);
    check("get.s.none.need", need, 0);
    ERR("get.s.null", p__wgetenv_s(0, out, 8, L"P19_TWO"), EINVAL, EINVAL);

    char **table = 0;
    wchar_t **wtable = 0;
    check("table.get_environ", p__get_environ(&table), 0);
    check("table.get_wenviron", p__get_wenviron(&wtable), 0);
    yes("table.same", table == *environ_ && wtable == *wenviron);
    ERR("table.get_environ-null", p__get_environ(0), EINVAL, EINVAL);
    ERR("table.get_wenviron-null", p__get_wenviron(0), EINVAL, EINVAL);
}

static void arguments(wchar_t **expected, int n) {
    int argc = -1, zero = 0;
    wchar_t **argv = 0, **envp = 0;
    check("args.wgetmainargs", p___wgetmainargs(&argc, &argv, &envp, 1, &zero), 0);
    check("args.argc", argc, n);
    for (int i = 1; i < argc && i < n; i++) wide("args.argv", argv[i], expected[i]);
    check("args.end", argv[argc] == 0, 1);
    yes("args.envp", envp && whas(envp, L"P19_MARK=here"));
    yes("args.data", *(int *)data("__argc") == argc && *(wchar_t ***)data("__wargv") == argv);
    yes("again.winitenv", *(wchar_t ***)data("__winitenv") == envp);
    yes("again.initenv", has(*(char ***)data("__initenv"), "P19_MARK=here"));
    // main's table outlives a change (Learn, "_environ, _wenviron").
    p__wputenv(L"P19_MARK=changed");
    yes("args.envp-stays", whas(envp, L"P19_MARK=here"));
    wide("args.changed", p__wgetenv(L"P19_MARK"), L"changed");
    char **nargv = 0, **nenvp = 0;
    int nargc = -1;
    check("args.getmainargs", p___getmainargs(&nargc, &nargv, &nenvp, 1, &zero), 0);
    check("args.getmainargs.argc", nargc, n);
    for (int i = 1; i < nargc && i < n; i++) {
        char want[128];
        WideCharToMultiByte(CP_ACP, 0, expected[i], -1, want, sizeof want, 0, 0);
        text("args.narrow", nargv[i], want);
    }
    yes("again.narrow-environment", nenvp == *(char ***)data("_environ") && has(nenvp, "P19_MARK=changed"));
    char **plain = 0;
    wchar_t **wplain = 0, **wenvp = 0;
    check("again.no-wildcards", p___getmainargs(&nargc, &plain, &nenvp, 0, &zero), 0);
    check("again.no-wildcards.argc", nargc, n - 1); // one name stands for two files
    text("again.no-wildcards.name", plain[2], "P19_FILE_?.TXT");
    yes("again.data", *(int *)data("__argc") == nargc && *(char ***)data("__argv") == plain);
    text("again.first-table", nargv[2], "P19_FILE_A.TXT");
    check("again.wide", p___wgetmainargs(&argc, &wplain, &wenvp, 0, &zero), 0);
    check("again.wide.argc", argc, n - 1);
    wide("again.wide.name", wplain[2], L"P19_FILE_?.TXT");
    yes("again.wide-environment", wenvp == *(wchar_t ***)data("_wenviron") && whas(wenvp, L"P19_MARK=changed"));
    yes("again.winitenv-stays", *(wchar_t ***)data("__winitenv") == envp);
}

static void program(void) {
    wchar_t path[MAX_PATH];
    char npath[MAX_PATH];
    GetModuleFileNameW(0, path, MAX_PATH);
    GetModuleFileNameA(0, npath, MAX_PATH);
    yes("data.wpgmptr", !wcscmp(*(wchar_t **)data("_wpgmptr"), path));
    yes("data.pgmptr", !strcmp(*(char **)data("_pgmptr"), npath));
    yes("data.wcmdln", !wcscmp(*(wchar_t **)data("_wcmdln"), GetCommandLineW()));
    OSVERSIONINFOW v = {sizeof v};
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    GetVersionExW(&v);
    unsigned major = 0, minor = 0, winver = 0, osver = 0, platform = 0;
    check("ver.major", p__get_winmajor(&major), 0);
    check("ver.minor", p__get_winminor(&minor), 0);
    check("ver.winver", p__get_winver(&winver), 0);
    check("ver.osver", p__get_osver(&osver), 0);
    check("ver.osplatform", p__get_osplatform(&platform), 0);
    yes("ver.system", major == v.dwMajorVersion && minor == v.dwMinorVersion && osver == v.dwBuildNumber);
    check("ver.platform", platform, VER_PLATFORM_WIN32_NT);
    yes("ver.relation", winver == major * 256 + minor); // Learn, "_osver, _winmajor, ..."
    yes("ver.data", *(unsigned *)data("_winmajor") == major && *(unsigned *)data("_winminor") == minor &&
                        *(unsigned *)data("_winver") == winver && *(unsigned *)data("_osver") == osver &&
                        *(unsigned *)data("_osplatform") == platform);
    ERR("ver.null", p__get_winver(0), EINVAL, EINVAL);
}

int main(void) {
    load();
    wchar_t path[MAX_PATH], dir[MAX_PATH], line[1024];
    if (GetEnvironmentVariableW(L"P19_MARK", path, MAX_PATH)) {
        // The child: its line has a quoted argument and a wildcard.
        static wchar_t *expected[] = {0, L"two words", L"P19_FILE_A.TXT", L"P19_FILE_B.TXT", L"none*.xyz", L"q\"q"};
        arguments(expected, 6);
        return done();
    }
    environment();
    program();
    GetTempPathW(MAX_PATH, dir);
    wcscat(dir, L"m11_b_p19_environ");
    CreateDirectoryW(dir, 0);
    SetCurrentDirectoryW(dir);
    static const wchar_t *files[] = {L"P19_FILE_B.TXT", L"P19_FILE_A.TXT"};
    for (int i = 0; i < 2; i++)
        CloseHandle(CreateFileW(files[i], GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0));
    GetModuleFileNameW(0, path, MAX_PATH);
    SetEnvironmentVariableW(L"P19_MARK", L"here");
    _snwprintf(line, 1024, L"\"%ls\" \"two words\" P19_FILE_?.TXT none*.xyz q\\\"q", path);
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 99;
    fflush(stdout);
    if (CreateProcessW(path, line, 0, 0, TRUE, 0, 0, 0, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, INFINITE);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hProcess), CloseHandle(pi.hThread);
    }
    check("args.child", code, 0);
    for (int i = 0; i < 2; i++) DeleteFileW(files[i]);
    SetCurrentDirectoryW(L"..");
    RemoveDirectoryW(dir);
    return done();
}
