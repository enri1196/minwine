// arch: x86
// level: crt
// link: user32 gdi32 advapi32 version setupapi
// rc: m10_dxvk_imports.rc
//
// M11 WoW64: the functions DXVK imports, `m10_dxvk_imports` built for x86
// (D1171): D3DKMT's structures at their 32-bit layouts.
#include "m10_dxvk_imports.c"
