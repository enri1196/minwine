// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M11, D1021: a stand-in for AMD's FSR 4 provider, amdxcffx64.dll, which
// minwine never ships (D1022). m11_amdxc64_fsr.exe copies it into System32
// under that name. Like AMD's DLL it exports UpdateFfxApiProvider(void
// *data, UINT size); it fills nothing of the FidelityFX loader's record
// and only marks what it was given, so the test sees that amdxc64.dll's
// IAmdExtFfxApi passed the call, its arguments and its result through.

#include "k32.h"

BOOL WINAPI DllMain(HINSTANCE instance, DWORD r, LPVOID reserved) {
    (void)instance;
    (void)r;
    (void)reserved;
    return TRUE;
}

// The record's first word is the loader's structVersion (1); the stand-in
// answers a distinctive HRESULT and writes the size it was given and a
// marker after it.
__declspec(dllexport) HRESULT UpdateFfxApiProvider(void *data, UINT size) {
    if (!data || size < 16)
        return E_INVALIDARG;
    UINT *words = (UINT *)data;
    if (words[0] != 1)
        return E_INVALIDARG;
    words[1] = size;
    words[2] = 0x46535234; // "FSR4"
    return 0x00F5A401;
}
