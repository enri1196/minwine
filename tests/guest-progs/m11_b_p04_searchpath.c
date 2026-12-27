// level: crt
// link: ntdll
//
// M11, D1277: the search paths ntdll makes as text (RtlGetSearchPath,
// RtlGetExePath, LdrGetDllPath), a search along one (RtlDosSearchPath_U), and
// the directories of LdrAddDllDirectory. The application's and the Windows
// directory are printed as APP and WIN; a trailing \ of a directory is not
// (Wine has one after System32 for LOAD_LIBRARY_SEARCH_SYSTEM32). Flags that
// name no directory are left out: 2 and 10, and 400 without an added
// directory, have a path on Windows that is no text (run 51923981536, D1400).

#include "m11_b_p04.h"

NT(ULONG) RtlGetSearchPath(WCHAR **);
NT(ULONG) RtlGetExePath(const WCHAR *, WCHAR **);
NT(void) RtlReleasePath(WCHAR *);
NT(ULONG) RtlSetSearchPathMode(ULONG);
NT(ULONG) LdrGetDllPath(const WCHAR *, ULONG, WCHAR **, WCHAR **);
NT(ULONG) RtlDosSearchPath_U(const WCHAR *, const WCHAR *, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NT(ULONG) LdrAddDllDirectory(const Unicode *, void **);
NT(ULONG) LdrRemoveDllDirectory(void *);
NT(ULONG) LdrSetDefaultDllDirectories(ULONG);

static WCHAR app[MAX_PATH], windows[MAX_PATH], place[MAX_PATH];

static void show(const char *what, ULONG status, WCHAR *path) {
    printf("%s: %lx", what, status);
    if (status) {
        printf("\n");
        return;
    }
    printf(" ");
    for (WCHAR *p = path, *end; *p; p = *end ? end + 1 : end) {
        end = wcschr(p, ';');
        end = end ? end : p + wcslen(p);
        size_t n = (size_t)(end - p), a = wcslen(app), w = wcslen(windows);
        const char *is = "";
        if (n >= a && !_wcsnicmp(p, app, a))
            is = "APP", p += a, n -= a;
        else if (n >= w && !_wcsnicmp(p, windows, w))
            is = "WIN", p += w, n -= w;
        if (n && p[n - 1] == '\\')
            n--;
        printf("%s", is);
        for (size_t i = 0; i < n; i++)
            printf("%c", *is && p[i] >= 'A' && p[i] <= 'Z' ? p[i] + 32 : p[i]);
        printf("%s", *end ? ";" : "");
    }
    printf("\n");
    RtlReleasePath(path);
}

static void dll_paths(const char *when, BOOL added) {
    static const ULONG flags[] = {0, 8, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x900, 0x1100};
    printf("-- %s\n", when);
    for (size_t i = 0; i < COUNT(flags); i++) {
        if (flags[i] == 0x400 && !added)
            continue;
        WCHAR *path = NULL, *rest = (WCHAR *)1;
        char what[32];
        ULONG s = LdrGetDllPath(L"C:\\dir\\x.dll", flags[i], &path, &rest);
        sprintf(what, "%lx%s", flags[i], rest ? " (a second path)" : "");
        show(what, s, path);
    }
}

static void find(const WCHAR *path, const WCHAR *name, const WCHAR *extension, ULONG size) {
    WCHAR buffer[200], *part = NULL;
    buffer[0] = 0;
    ULONG n = RtlDosSearchPath_U(path, name, extension, size, buffer, &part);
    ULONG base = 2 * (ULONG)wcslen(windows);
    printf("%ls + %ls in %lu bytes: ", name, extension ? extension : L"-", size - base);
    if (!n)
        printf("none\n");
    else if (n >= size)
        printf("needs %lu\n", n - base);
    else
        printf("%lu, part %ls\n", n - base, part ? part : L"-");
}

int main(void) {
    GetModuleFileNameW(NULL, app, MAX_PATH);
    *wcsrchr(app, '\\') = 0;
    GetWindowsDirectoryW(windows, MAX_PATH);
    SetEnvironmentVariableA("PATH", "C:\\one;;C:\\two");
    SetEnvironmentVariableA("NoDefaultCurrentDirectoryInExePath", NULL);

    WCHAR *path = NULL;
    ULONG s = RtlGetSearchPath(&path);
    show("search", s, path);
    s = RtlGetExePath(L"x.exe", &path);
    show("exe", s, path);
    SetEnvironmentVariableA("NoDefaultCurrentDirectoryInExePath", "1");
    s = RtlGetExePath(L"x.exe", &path);
    show("exe, no current", s, path);
    s = RtlGetExePath(L"a\\x.exe", &path);
    show("exe, a directory", s, path);
    SetEnvironmentVariableA("PATH", "C:\\one");

    dll_paths("as it starts", FALSE);
    s = LdrGetDllPath(L"x.dll", 0x100, &path, &(WCHAR *){0});
    show("a bare name, 100", s, path);
    s = LdrGetDllPath(L"x.dll", 8, &path, &(WCHAR *){0});
    show("a bare name, 8", s, path);
    s = LdrGetDllPath(L"sub/x.dll", 8, &path, &(WCHAR *){0});
    show("a name without \\, 8", s, path);
    void *cookie = NULL;
    lstrcpyW(place, windows);
    lstrcatW(place, L"\\system32");
    Unicode dir = us(place), relative = us(L"relative");
    printf("add: %lx\n", LdrAddDllDirectory(&dir, &cookie));
    printf("add a relative one: %lx\n", LdrAddDllDirectory(&relative, &cookie));
    dll_paths("with a directory added", TRUE);
    SetDllDirectoryA("C:\\dlls");
    dll_paths("and a DLL directory", TRUE);
    printf("remove: %lx\n", LdrRemoveDllDirectory(cookie));
    SetDllDirectoryA(NULL);
    dll_paths("without one again", FALSE);
    printf("default 0: %lx\n", LdrSetDefaultDllDirectories(0));
    printf("default 100: %lx\n", LdrSetDefaultDllDirectories(0x100));
    printf("default a00: %lx\n", LdrSetDefaultDllDirectories(0xA00));
    dll_paths("with default directories", FALSE);

    static const ULONG modes[] = {0, 2, 0x8000, 0x10000, 1};
    for (size_t i = 0; i < COUNT(modes); i++)
        printf("mode %lx: %lx\n", modes[i], RtlSetSearchPathMode(modes[i]));
    s = RtlGetSearchPath(&path);
    show("search, safe", s, path);
    printf("mode 8001: %lx\n", RtlSetSearchPathMode(0x8001));
    printf("mode 8001 again: %lx\n", RtlSetSearchPathMode(0x8001));
    printf("mode 1: %lx\n", RtlSetSearchPathMode(1));
    printf("mode 10000: %lx\n", RtlSetSearchPathMode(0x10000));

    WCHAR list[2 * MAX_PATH], one[MAX_PATH];
    wsprintfW(list, L"C:\\nosuch;%s", place);
    ULONG base = 2 * (ULONG)wcslen(windows);
    find(list, L"kernel32.dll", NULL, base + 100);
    find(list, L"kernel32", L".dll", base + 100);
    find(list, L"kernel32", NULL, base + 100);
    find(list, L"kernel32.", L"dll", base + 100);
    find(list, L"none.dll", NULL, base + 100);
    find(list, L"kernel32.dll", NULL, base);
    find(list, L"kernel32.dll", NULL, base + 44);
    find(list, L"kernel32.dll", NULL, base + 46);
    find(windows, L"system32\\kernel32.dll", NULL, base + 100);
    wsprintfW(one, L"%s\\kernel32", place);
    _wcslwr(one);
    find(L"C:\\nosuch", one, L".dll", base + 100);
    wsprintfW(one, L"%s\\kernel32.dll", place);
    printf("a full name: %d\n", RtlDosSearchPath_U(L"C:\\nosuch", one, NULL, sizeof list, list, NULL) ==
                                    2 * (ULONG)wcslen(one));
    return 0;
}
