// arch: x86
// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 WoW64 (D1155, D1170, D1171): a 32-bit program loads the 32-bit
// Direct3D DLLs, DXVK's (`cargo xtask dxvk-stage`) and minwine's
// d3dcompiler_47.dll, and finds the function a game asks each for. No
// device is made, so it needs no Vulkan driver and no display.
//
//   check <dll>   it loads and exports the function
//   check d3d12   there is no 32-bit d3d12.dll: LoadLibrary fails with
//                 ERROR_MOD_NOT_FOUND, as for any DLL that is not there, and
//                 a game takes its Direct3D 11 path
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code.
#include "nocrt32.h"

#include "k32.h"

static const struct {
    const char *dll, *function;
} WANTED[] = {
    {"d3d8.dll", "Direct3DCreate8"},
    {"d3d9.dll", "Direct3DCreate9Ex"},
    {"d3d10core.dll", "D3D10CoreCreateDevice"},
    {"d3d11.dll", "D3D11CreateDeviceAndSwapChain"},
    {"dxgi.dll", "CreateDXGIFactory2"},
    {"d3dcompiler_47.dll", "D3DReflect"},
};

void entry(void) {
    int failures = 0;
    for (unsigned i = 0; i < sizeof WANTED / sizeof *WANTED; i++) {
        HMODULE m = LoadLibraryA(WANTED[i].dll);
        DWORD e = GetLastError();
        int found = m && GetProcAddress(m, WANTED[i].function);
        out(found ? "check " : "FAIL ");
        out(WANTED[i].dll);
        if (!m) {
            out(": not loaded, error ");
            dec(e);
        } else {
            out(found ? ": loaded, with " : ": loaded, without ");
            out(WANTED[i].function);
        }
        out("\n");
        failures += !found;
    }
    HMODULE m = LoadLibraryA("d3d12.dll");
    DWORD e = GetLastError();
    int absent = !m && e == ERROR_MOD_NOT_FOUND;
    out(absent ? "check d3d12: not there, ERROR_MOD_NOT_FOUND\n" : "FAIL d3d12: a 32-bit d3d12.dll, or another error\n");
    failures += !absent;
    ExitProcess(failures);
}
