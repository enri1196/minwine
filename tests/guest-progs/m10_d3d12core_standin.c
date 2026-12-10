// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M10 (D765): a stand-in for Microsoft's D3D12Core.dll, the Agility SDK core
// a program ships (The Witcher 3's DX12 build: `D3D12_0\D3D12Core.dll`).
// m10_d3d12_agility copies it there and beside a copy of itself as
// d3d12core.dll. It exports what Microsoft's core exports by those names,
// `D3D12SDKVersion` and `D3D12GetInterface`, but no interface: every CLSID
// is E_NOINTERFACE, vkd3d-proton's `CLSID_VKD3DCore` included. It records
// what happens to it in the process's M10_STANDIN environment variable:
// "attach", "asked" (each D3D12GetInterface) and "detach", separated by
// spaces, so the program sees whether d3d12.dll loaded it, asked it and
// freed it.

#include <windows.h>

__declspec(dllexport) const UINT D3D12SDKVersion = 618;

static void note(const char *word) {
    char buf[256];
    DWORD n = GetEnvironmentVariableA("M10_STANDIN", buf, sizeof(buf));
    if (n >= sizeof(buf))
        n = 0;
    DWORD i = n;
    if (i && i < sizeof(buf) - 1)
        buf[i++] = ' ';
    for (const char *p = word; *p && i < sizeof(buf) - 1; p++)
        buf[i++] = *p;
    buf[i] = 0;
    SetEnvironmentVariableA("M10_STANDIN", buf);
}

__declspec(dllexport) HRESULT WINAPI D3D12GetInterface(REFCLSID clsid, REFIID iid, void **out) {
    (void)clsid;
    (void)iid;
    note("asked");
    if (out)
        *out = NULL;
    return E_NOINTERFACE;
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH)
        note("attach");
    else if (reason == DLL_PROCESS_DETACH)
        note("detach");
    return TRUE;
}
