// level: crt
//
// M10 (D765): what a program built with the Agility SDK gets as its
// Direct3D 12 core. Such a program exports D3D12SDKVersion and D3D12SDKPath
// and ships Microsoft's D3D12Core.dll in that folder; The Witcher 3's DX12
// build ships `D3D12_0\D3D12Core.dll` beside its executable. This program
// exports both (version 618, path ".\D3D12_0\") and uses
// m10_d3d12core_standin.dll, a DLL that exports what Microsoft's core
// exports by name but answers no interface and records what happens to it
// (M10_STANDIN). It copies itself into app\ and runs the copy twice:
//
//   sdkpath   the stand-in as app\D3D12_0\D3D12Core.dll, the SDK path's
//   applocal  the stand-in as app\d3d12core.dll, beside the executable
//
// and each run makes a device with D3D12CreateDevice (no adapter, 11_0).
//
//   check H-sdkpath   a device; the stand-in in the SDK path is never loaded;
//                     the d3d12core.dll in use is System32's
//   check H-applocal  a device; the stand-in beside the executable is
//                     loaded, asked for an interface and freed, then the
//                     d3d12core.dll in use is System32's
//
// These are minwine's Direct3D 12, vkd3d-proton 3.2 (D765): its d3d12.dll
// reads neither export, loads d3d12core.dll by name and, when that module
// lacks vkd3d-proton's interface, frees it and loads System32's by full
// path. Windows' own d3d12.dll honours D3D12SDKPath, so on Windows the
// checks are expected to differ: the native run records what Windows does
// with a core that answers nothing ("observe" lines name the HRESULT and
// the core in use).
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code (the parent's plus each run's).
#define COBJMACROS
#define INITGUID
#include <stdio.h>
#include <string.h>
#include <windows.h>
#include <d3d12.h>

#include "statusname.h"

__declspec(dllexport) const UINT D3D12SDKVersion = 618;
__declspec(dllexport) const char *D3D12SDKPath = ".\\D3D12_0\\";

static int failures;

#define FAIL(...)                                                                                                    \
    do {                                                                                                             \
        printf("FAIL " __VA_ARGS__);                                                                                 \
        printf("\n");                                                                                                \
        failures++;                                                                                                  \
    } while (0)

typedef HRESULT(WINAPI *CreateDevice)(IUnknown *, D3D_FEATURE_LEVEL, REFIID, void **);

// Whether `path`'s directory is the system directory.
static int in_system_directory(const char *path) {
    char sys[MAX_PATH];
    UINT n = GetSystemDirectoryA(sys, MAX_PATH);
    return n && n < MAX_PATH && _strnicmp(path, sys, n) == 0 && path[n] == '\\' && !strchr(path + n + 1, '\\');
}

// One run of the copy: `mode` is "sdkpath" or "applocal".
static int child(const char *mode) {
    const char *what = strcmp(mode, "sdkpath") == 0 ? "H-sdkpath" : "H-applocal";
    char before[256];
    if (GetEnvironmentVariableA("M10_STANDIN", before, sizeof(before)))
        FAIL("%s: M10_STANDIN is set before Direct3D 12 is loaded", what);
    HMODULE d3d12 = LoadLibraryA("d3d12.dll");
    CreateDevice create = d3d12 ? (CreateDevice)(void *)GetProcAddress(d3d12, "D3D12CreateDevice") : NULL;
    if (!create) {
        FAIL("%s: no d3d12.dll with D3D12CreateDevice", what);
        return failures;
    }
    ID3D12Device *dev = NULL;
    HRESULT hr = create(NULL, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&dev);
    printf("observe %s: D3D12CreateDevice %s\n", what, hresult_name(hr));
    char notes[256] = "";
    GetEnvironmentVariableA("M10_STANDIN", notes, sizeof(notes));
    printf("observe %s: the stand-in recorded \"%s\"\n", what, notes);
    char core[MAX_PATH] = "";
    HMODULE mod = GetModuleHandleA("d3d12core.dll");
    if (mod)
        GetModuleFileNameA(mod, core, MAX_PATH);
    int system = mod && in_system_directory(core);
    printf("observe %s: d3d12core.dll in use %s, from the system directory %s\n", what, mod ? "yes" : "no",
           system ? "yes" : "no");
    if (FAILED(hr) || !dev)
        FAIL("%s: no device (%s)", what, hresult_name(hr));
    if (strcmp(mode, "sdkpath") == 0) {
        if (notes[0])
            FAIL("%s: the SDK path's D3D12Core.dll was loaded (\"%s\")", what, notes);
    } else if (strcmp(notes, "attach asked detach") != 0) {
        FAIL("%s: the stand-in recorded \"%s\", not \"attach asked detach\"", what, notes);
    }
    if (!system)
        FAIL("%s: the d3d12core.dll in use is not System32's", what);
    if (!failures)
        printf("check %s: a device on System32's core; %s\n", what,
               strcmp(mode, "sdkpath") == 0 ? "the SDK path's core never loaded"
                                            : "the app-local core loaded, asked and freed first");
    if (dev)
        ID3D12Device_Release(dev);
    return failures;
}

static int copy_to(const char *from, const char *to) {
    if (CopyFileA(from, to, FALSE))
        return 1;
    FAIL("setup: CopyFileA to %s, error %lu", to, GetLastError());
    return 0;
}

// Run app\<exe> with `mode`, its output on this program's; its exit code.
static DWORD run(const char *exe, const char *mode) {
    char cmd[MAX_PATH + 32];
    snprintf(cmd, sizeof(cmd), "\"%s\" %s", exe, mode);
    STARTUPINFOA si;
    memset(&si, 0, sizeof(si));
    si.cb = sizeof(si);
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);
    si.hStdError = GetStdHandle(STD_ERROR_HANDLE);
    PROCESS_INFORMATION pi;
    fflush(stdout);
    if (!CreateProcessA(exe, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        FAIL("setup: CreateProcessA %s, error %lu", mode, GetLastError());
        return 0;
    }
    WaitForSingleObject(pi.hProcess, INFINITE);
    DWORD code = 1;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1)
        return child(argv[1]);

    // This program and the stand-in, which is built beside it.
    char self[MAX_PATH], standin[MAX_PATH];
    DWORD n = GetModuleFileNameA(NULL, self, MAX_PATH);
    char *slash = n && n < MAX_PATH ? strrchr(self, '\\') : NULL;
    if (!slash) {
        FAIL("setup: GetModuleFileNameA");
        return failures;
    }
    snprintf(standin, sizeof(standin), "%.*s\\m10_d3d12core_standin.dll", (int)(slash - self), self);
    if (GetFileAttributesA(standin) == INVALID_FILE_ATTRIBUTES) {
        FAIL("setup: m10_d3d12core_standin.dll is not beside the program");
        return failures;
    }
    CreateDirectoryA("app", NULL);
    CreateDirectoryA("app\\D3D12_0", NULL);
    char exe[MAX_PATH];
    if (!GetFullPathNameA("app\\m10_d3d12_agility.exe", MAX_PATH, exe, NULL))
        FAIL("setup: GetFullPathNameA");
    if (failures || !copy_to(self, exe) || !copy_to(standin, "app\\D3D12_0\\D3D12Core.dll"))
        return failures;
    DWORD code = run(exe, "sdkpath");
    // The SDK path's copy goes, so the next run has only the app-local one.
    DeleteFileA("app\\D3D12_0\\D3D12Core.dll");
    if (!copy_to(standin, "app\\d3d12core.dll"))
        return failures + (int)code;
    code += run(exe, "applocal");
    printf("%d failure(s)\n", failures + (int)code);
    return failures + (int)code;
}
