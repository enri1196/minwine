// level: crt
// link: advapi32
//
// M11, D1626: how a setup program finds the .NET Framework: the documented
// registry values, the folders, and the flat functions of mscoree.dll.
// Self-checking against Learn ("How to: Determine which .NET Framework versions
// are installed"); no managed code runs.
#include <windows.h>
#include <stdio.h>
#include <string.h>

static int failed;

static void check(const char *what, int ok) {
    if (!ok) {
        failed++;
        printf("FAILED %s (error %lx)\n", what, GetLastError());
    }
}

#define NDP "SOFTWARE\\Microsoft\\NET Framework Setup\\NDP\\"

static DWORD number(REGSAM view, const char *key, const char *name) {
    HKEY k;
    DWORD v = 0xffffffff, size = sizeof v, type;
    if (RegOpenKeyExA(HKEY_LOCAL_MACHINE, key, 0, KEY_READ | view, &k)) return v;
    if (RegQueryValueExA(k, name, NULL, &type, (BYTE *)&v, &size) || type != REG_DWORD) v = 0xffffffff;
    RegCloseKey(k);
    return v;
}

static int text(REGSAM view, const char *key, const char *name, char *to) {
    HKEY k;
    DWORD size = MAX_PATH, type;
    LSTATUS r = RegOpenKeyExA(HKEY_LOCAL_MACHINE, key, 0, KEY_READ | view, &k);
    if (r) return 0;
    r = RegQueryValueExA(k, name, NULL, &type, (BYTE *)to, &size);
    RegCloseKey(k);
    return !r && type == REG_SZ;
}

static void registry(REGSAM view, const char *which) {
    static const char *const folders[] = {"v2.0.50727", "v3.0", "v3.5", "v4.0.30319"};
    char v[MAX_PATH], path[MAX_PATH * 2];
    check(which, 1);
    check("2.0", number(view, NDP "v2.0.50727", "Install") == 1 && number(view, NDP "v2.0.50727", "SP") == 2);
    check("3.0", number(view, NDP "v3.0", "Install") == 1 && number(view, NDP "v3.0\\Setup", "InstallSuccess") == 1);
    check("3.5", number(view, NDP "v3.5", "Install") == 1 && number(view, NDP "v3.5", "SP") == 1 &&
                     text(view, NDP "v3.5", "Version", v) && strcmp(v, "3.5.30729.01") > 0);
    check("4 full", number(view, NDP "v4\\Full", "Install") == 1 && number(view, NDP "v4\\Full", "Release") >= 528040 &&
                        text(view, NDP "v4\\Full", "Version", v) && !strncmp(v, "4.8", 3));
    check("4 client", number(view, NDP "v4\\Client", "Install") == 1);
    check("no 1.1", number(view, NDP "v1.1.4322", "Install") == 0xffffffff);
    check("root", text(view, "SOFTWARE\\Microsoft\\.NETFramework", "InstallRoot", v));
    for (int i = 0; i < 4; i++) {
        snprintf(path, sizeof path, "%s%s", v, folders[i]);
        check(folders[i], GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES);
    }
    printf("%s done\n", which);
}

typedef HRESULT(WINAPI *Asked)(LPWSTR, DWORD, DWORD *);
typedef HRESULT(WINAPI *FileVersion)(LPCWSTR, LPWSTR, DWORD, DWORD *);
typedef HRESULT(WINAPI *Requested)(LPCWSTR, LPCWSTR, LPCWSTR, DWORD, DWORD, LPWSTR, DWORD, DWORD *, LPWSTR, DWORD,
                                   DWORD *);

static void functions(void) {
    HMODULE m = LoadLibraryA("mscoree.dll");
    Asked version = (Asked)(void *)GetProcAddress(m, "GetCORVersion");
    Asked folder = (Asked)(void *)GetProcAddress(m, "GetCORSystemDirectory");
    FileVersion of_file = (FileVersion)(void *)GetProcAddress(m, "GetFileVersion");
    Requested requested = (Requested)(void *)GetProcAddress(m, "GetRequestedRuntimeInfo");
    WCHAR v[MAX_PATH], d[MAX_PATH], self[MAX_PATH];
    DWORD n = 0, dn = 0;
    check("exports", version && folder && of_file && requested);
    if (!version || !folder || !of_file || !requested) return;
    check("version", version(v, MAX_PATH, &n) == S_OK && !lstrcmpW(v, L"v2.0.50727") && n == 11);
    check("short", version(v, 4, &n) == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER) && n == 11);
    check("folder", folder(d, MAX_PATH, &n) == S_OK && n == (DWORD)lstrlenW(d) + 1 && d[n - 2] == '\\' &&
                        GetFileAttributesW(d) != INVALID_FILE_ATTRIBUTES);
    check("requested", requested(NULL, L"v4.0.30319", NULL, 0, 0, d, MAX_PATH, &dn, v, MAX_PATH, &n) == S_OK &&
                           !lstrcmpW(v, L"v4.0.30319"));
    check("not installed", FAILED(requested(NULL, L"v1.1.4322", NULL, 0, 0, d, MAX_PATH, &dn, v, MAX_PATH, &n)));
    check("upgraded", requested(NULL, L"v1.1.4322", NULL, 0, 1, d, MAX_PATH, &dn, v, MAX_PATH, &n) == S_OK);
    GetModuleFileNameW(NULL, self, MAX_PATH);
    check("not managed", FAILED(of_file(self, v, MAX_PATH, &n)));
    printf("functions done\n");
}

int main(void) {
    registry(KEY_WOW64_64KEY, "64-bit view");
    registry(KEY_WOW64_32KEY, "32-bit view");
    functions();
    printf(failed ? "%d checks failed\n" : "all checks passed\n", failed);
    return failed != 0;
}
