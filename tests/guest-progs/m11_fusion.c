// level: crt
// link: ole32
//
// M11, D1634: the global assembly cache: fusion.dll as setup programs load it,
// with mscoree.dll's LoadLibraryShim. An assembly is installed, found, used by a
// .NET program that has no other copy of it, and uninstalled. Self-checking
// against Learn ("Fusion (Unmanaged API Reference)", "LoadLibraryShim").
#define COBJMACROS
#include <initguid.h>
#include <windows.h>
#include <stdio.h>
#include <string.h>

#ifndef USER
#define USER "m11_fusion_user.exe"
#endif
#define LIBRARY L"m11_fusion_library"

typedef struct Name Name;
typedef struct Enum Enum;
typedef struct Cache Cache;

typedef struct {
    HRESULT(WINAPI *QueryInterface)(Name *, REFIID, void **);
    ULONG(WINAPI *AddRef)(Name *);
    ULONG(WINAPI *Release)(Name *);
    HRESULT(WINAPI *SetProperty)(Name *, DWORD, void *, DWORD);
    HRESULT(WINAPI *GetProperty)(Name *, DWORD, void *, DWORD *);
    HRESULT(WINAPI *Finalize)(Name *);
    HRESULT(WINAPI *GetDisplayName)(Name *, WCHAR *, DWORD *, DWORD);
    void *reserved;
    HRESULT(WINAPI *GetName)(Name *, DWORD *, WCHAR *);
    HRESULT(WINAPI *GetVersion)(Name *, DWORD *, DWORD *);
    HRESULT(WINAPI *IsEqual)(Name *, Name *, DWORD);
    HRESULT(WINAPI *Clone)(Name *, Name **);
} NameVtbl;
struct Name { const NameVtbl *v; };

typedef struct {
    HRESULT(WINAPI *QueryInterface)(Enum *, REFIID, void **);
    ULONG(WINAPI *AddRef)(Enum *);
    ULONG(WINAPI *Release)(Enum *);
    HRESULT(WINAPI *GetNextAssembly)(Enum *, void *, Name **, DWORD);
    HRESULT(WINAPI *Reset)(Enum *);
    HRESULT(WINAPI *Clone)(Enum *, Enum **);
} EnumVtbl;
struct Enum { const EnumVtbl *v; };

typedef struct {
    ULONG size;
    DWORD flags;
    ULARGE_INTEGER kilobytes;
    WCHAR *path;
    ULONG room;
} Info;

typedef struct {
    HRESULT(WINAPI *QueryInterface)(Cache *, REFIID, void **);
    ULONG(WINAPI *AddRef)(Cache *);
    ULONG(WINAPI *Release)(Cache *);
    HRESULT(WINAPI *UninstallAssembly)(Cache *, DWORD, LPCWSTR, void *, ULONG *);
    HRESULT(WINAPI *QueryAssemblyInfo)(Cache *, DWORD, LPCWSTR, Info *);
    HRESULT(WINAPI *CreateAssemblyCacheItem)(Cache *, DWORD, void *, IUnknown **, LPCWSTR);
    HRESULT(WINAPI *CreateAssemblyScavenger)(Cache *, IUnknown **);
    HRESULT(WINAPI *InstallAssembly)(Cache *, DWORD, LPCWSTR, void *);
} CacheVtbl;
struct Cache { const CacheVtbl *v; };

DEFINE_GUID(IID_Name, 0xcd193bc0, 0xb4bc, 0x11d2, 0x98, 0x33, 0x00, 0xc0, 0x4f, 0xc3, 0x1d, 0x2e);
DEFINE_GUID(IID_Cache, 0xe707dcde, 0xd1cd, 0x11d2, 0xba, 0xb9, 0x00, 0xc0, 0x4f, 0x8e, 0xce, 0xae);

static int failed;

static void check(const char *what, int ok) {
    if (!ok) {
        failed++;
        printf("FAILED %s (error %lx)\n", what, GetLastError());
    }
}

static void same(const char *what, HRESULT got, HRESULT want) {
    if (got != want) {
        failed++;
        printf("FAILED %s: %08lx, not %08lx\n", what, got, want);
    }
}

static HRESULT(WINAPI *make_cache)(Cache **, DWORD);
static HRESULT(WINAPI *make_name)(Name **, LPCWSTR, DWORD, void *);
static HRESULT(WINAPI *make_enum)(Enum **, IUnknown *, Name *, DWORD, void *);
static HRESULT(WINAPI *cache_path)(DWORD, WCHAR *, DWORD *);

static int load(void) {
    HMODULE shim = LoadLibraryA("mscoree.dll"), m = NULL;
    HRESULT(WINAPI *load_shim)(LPCWSTR, LPCWSTR, void *, HMODULE *) =
        (void *)GetProcAddress(shim, "LoadLibraryShim");
    check("LoadLibraryShim", load_shim && load_shim(L"fusion.dll", NULL, NULL, &m) == S_OK && m);
    check("a version", load_shim && load_shim(L"fusion.dll", L"v2.0.50727", NULL, &m) == S_OK && m);
    if (!m) return 0;
    HMODULE none = NULL;
    check("no such DLL", FAILED(load_shim(L"m11-none.dll", NULL, NULL, &none)) && !none);
    make_cache = (void *)GetProcAddress(m, "CreateAssemblyCache");
    make_name = (void *)GetProcAddress(m, "CreateAssemblyNameObject");
    make_enum = (void *)GetProcAddress(m, "CreateAssemblyEnum");
    cache_path = (void *)GetProcAddress(m, "GetCachePath");
    return make_cache && make_name && make_enum && cache_path;
}

static void names(void) {
    static const WCHAR full[] = L"One, Version=1.2.3.4, Culture=neutral, PublicKeyToken=31bf3856ad364e35";
    Name *n = NULL, *m = NULL, *u = NULL;
    WCHAR text[200];
    DWORD len = 200, high = 0, low = 0, bytes;
    unsigned short number = 0;
    check("parse", make_name(&n, full, 1, NULL) == S_OK && n);
    check("interface", n->v->QueryInterface(n, &IID_Name, (void **)&u) == S_OK && u == n);
    n->v->Release(n);
    check("version", n->v->GetVersion(n, &high, &low) == S_OK && high == 0x10002 && low == 0x30004);
    check("display", n->v->GetDisplayName(n, text, &len, 0) == S_OK && !lstrcmpW(text, full) &&
                         len == (DWORD)lstrlenW(full) + 1);
    len = 200;
    check("name alone", n->v->GetName(n, &len, text) == S_OK && !lstrcmpW(text, L"One") && len == 4);
    len = 3;
    check("short", n->v->GetName(n, &len, text) == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER) && len == 4);
    bytes = sizeof number;
    check("build", n->v->GetProperty(n, 6, &number, &bytes) == S_OK && number == 3 && bytes == 2);
    check("clone", n->v->Clone(n, &m) == S_OK && m != n && n->v->IsEqual(n, m, 0x100) == S_OK);
    number = 9;
    check("set", m->v->SetProperty(m, 6, &number, sizeof number) == S_OK && n->v->IsEqual(n, m, 0x100) == S_FALSE);
    check("equal in name", n->v->IsEqual(n, m, 1) == S_OK);
    m->v->Release(m);
    check("released", n->v->Release(n) == 0);
    n = NULL;
    check("not a name", FAILED(make_name(&n, L"One, Version=x", 1, NULL)) && !n);
    printf("names done\n");
}

static int count(void) {
    Name *want = NULL, *got = NULL;
    Enum *e = NULL;
    int n = 0;
    make_name(&want, LIBRARY, 1, NULL);
    check("enumerate", make_enum(&e, NULL, want, 2, NULL) == S_OK && e);
    while (e->v->GetNextAssembly(e, NULL, &got, 0) == S_OK) {
        DWORD high = 0, low = 0;
        check("found", got->v->GetVersion(got, &high, &low) == S_OK && high == 0x10002 && low == 0x30004);
        got->v->Release(got);
        n++;
    }
    check("end", got == NULL);
    e->v->Release(e);
    want->v->Release(want);
    return n;
}

static DWORD run(void) {
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    char line[] = USER;
    DWORD code = 0xffffffff;
    if (!CreateProcessA(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return code;
    WaitForSingleObject(pi.hProcess, INFINITE);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

static void cache(void) {
    WCHAR root[MAX_PATH], windows[MAX_PATH], path[MAX_PATH], self[MAX_PATH];
    DWORD len = MAX_PATH;
    ULONG what = 0;
    Info info = {sizeof info};
    Cache *c = NULL, *u = NULL;
    GetWindowsDirectoryW(windows, MAX_PATH);
    lstrcatW(windows, L"\\assembly");
    check("root", cache_path(8, root, &len) == S_OK && !lstrcmpiW(root, windows) && len == (DWORD)lstrlenW(root) + 1);
    len = 2;
    check("short root", cache_path(8, root, &len) == HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER) && len > 2);
    check("no such cache", cache_path(3, root, &len) == E_INVALIDARG);
    check("cache", make_cache(&c, 0) == S_OK && c && c->v->QueryInterface(c, &IID_Cache, (void **)&u) == S_OK);
    c->v->Release(c);
    check("empty", count() == 0);
    check("not there", c->v->QueryAssemblyInfo(c, 0, LIBRARY, NULL) == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND));
    GetModuleFileNameW(NULL, self, MAX_PATH);
    check("no assembly", c->v->InstallAssembly(c, 0, self, NULL) == (HRESULT)0x80131018);
    check("no file", FAILED(c->v->InstallAssembly(c, 0, L"C:\\m11-none.dll", NULL)));
    GetFullPathNameW(L"m11_dotnet_library.dll", MAX_PATH, path, NULL);
    same("of .NET 4", c->v->InstallAssembly(c, 0, path, NULL), 0x8013101b);

    GetFullPathNameW(LIBRARY L".dll", MAX_PATH, path, NULL);
    same("install", c->v->InstallAssembly(c, 1, path, NULL), S_OK);
    check("again", c->v->InstallAssembly(c, 0, path, NULL) == S_OK);
    check("one", count() == 1);
    info.path = path;
    info.room = MAX_PATH;
    check("query", c->v->QueryAssemblyInfo(c, 0, LIBRARY, &info) == S_OK && info.flags == 1 &&
                       GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES && wcsstr(path, L"\\1.2.3.4__"));
    info.room = 4;
    check("a short path", c->v->QueryAssemblyInfo(c, 0, LIBRARY, &info) ==
                              HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER) && info.room > 4);
    // No other copy of it.
    MoveFileExW(LIBRARY L".dll", LIBRARY L".moved", MOVEFILE_REPLACE_EXISTING);
    DWORD code = run();
    check("a program finds it", code == 42);
    if (code != 42) printf("exit code %lu\n", code);
    check("uninstall", c->v->UninstallAssembly(c, 0, LIBRARY L", Version=1.2.3.4", NULL, &what) == S_OK && what == 1);
    check("gone", count() == 0 && GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES);
    check("uninstalled", c->v->UninstallAssembly(c, 0, LIBRARY, NULL, &what) == S_FALSE && what == 3);
    check("a program does not find it", run() == 7);
    MoveFileW(LIBRARY L".moved", LIBRARY L".dll");
    c->v->Release(c);
    printf("cache done\n");
}

int main(void) {
    // The files of the case are beside the program.
    char self[MAX_PATH];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    *strrchr(self, '\\') = 0;
    SetCurrentDirectoryA(self);
    if (load()) {
        names();
        cache();
    }
    printf(failed ? "%d checks failed\n" : "all checks passed\n", failed);
    return failed != 0;
}
