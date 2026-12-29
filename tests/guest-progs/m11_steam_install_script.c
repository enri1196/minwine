// level: crt
//
// M11, D1610 to D1612: what `minwine run --steam --steam-install-script --cwd
// DIR` gives a program, and that a run without the options has none of it. Run
// by `cargo xtask steam-check --install-script`, not by conformance, which has
// no --steam; it needs no Steam client and nothing of Valve's.
//
// The added export is asked for as Steam's install-script program asks: with
// GetProcAddress of kernel32.
//
//   the current directory           cwd: root|exe-folder|other
//   the name in kernel32            name: found|missing
//   the same name in ntdll, another name of its kind in kernel32, the name
//   in capitals                     elsewhere: missing|found
//   with the function: a folder's path, a path that is not there with a
//   letter outside ASCII, each freed with HeapFree
//                                   folder: dos-path|wrong
//                                   absent: dos-path|wrong
//   NULL, a relative path and one of 5000 bytes
//                                   bad-paths: null|wrong
//   the name again                  again: same|other
//   this program as its own child   child-name: found|missing
//
// It prints no path. Exit code 0 when every line was printed.

#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

typedef WCHAR *(__cdecl *dos_name_fn)(const char *);

static dos_name_fn ask(const char *module, const char *name) {
    return (dos_name_fn)(void *)GetProcAddress(GetModuleHandleA(module), name);
}

static BOOL gives(dos_name_fn f, const char *path, const WCHAR *want) {
    WCHAR *got = f(path);
    BOOL same = got && !wcscmp(got, want);
    return (!got || HeapFree(GetProcessHeap(), 0, got)) && same;
}

static const char *cwd(void) {
    WCHAR now[MAX_PATH], exe[MAX_PATH];
    GetCurrentDirectoryW(MAX_PATH, now);
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    *wcsrchr(exe, L'\\') = 0;
    return !wcscmp(now, L"Z:\\") ? "root" : !_wcsicmp(now, exe) ? "exe-folder" : "other";
}

static int run_child(void) {
    WCHAR exe[MAX_PATH], line[] = L"child child";
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    if (!CreateProcessW(exe, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 1;
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 1;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return (int)code;
}

int main(int argc, char **argv) {
    const char *name = "wine_get_dos_file_name";
    dos_name_fn f = ask("kernel32.dll", name);
    if (argc > 1 && !strcmp(argv[1], "child")) {
        printf("child-name: %s\n", f ? "found" : "missing");
        return 0;
    }
    printf("cwd: %s\n", cwd());
    printf("name: %s\n", f ? "found" : "missing");
    BOOL other = ask("ntdll.dll", name) || ask("kernel32.dll", "wine_get_unix_file_name") ||
                 ask("kernel32.dll", "WINE_GET_DOS_FILE_NAME");
    printf("elsewhere: %s\n", other ? "found" : "missing");
    if (f) {
        printf("folder: %s\n", gives(f, "/usr", L"Z:\\usr") ? "dos-path" : "wrong");
        BOOL absent = gives(f, "/usr/minwine no such/\xc3\xa9.exe", L"Z:\\usr\\minwine no such\\\u00e9.exe");
        printf("absent: %s\n", absent ? "dos-path" : "wrong");
        static char big[5001];
        memset(big, 'a', 5000);
        big[0] = '/';
        printf("bad-paths: %s\n", !f(NULL) && !f("usr") && !f("") && !f(big) ? "null" : "wrong");
        printf("again: %s\n", ask("kernel32.dll", name) == f ? "same" : "other");
    }
    fflush(stdout);
    return run_child();
}
