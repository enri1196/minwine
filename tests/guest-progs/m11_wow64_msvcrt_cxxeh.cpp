// arch: x86
// level: kernel32-only
// abi: msvc
// link: msvcrt_vc6
//
// cxxeh.cpp in a 32-bit process over msvcrt.dll, the C++ runtime of Visual
// C++ 6 programs (D1132): `__CxxFrameHandler` and `_CxxThrowException` from
// there.
#pragma comment(linker, "/alternatename:___CxxFrameHandler3=___CxxFrameHandler")
#pragma comment(linker, "/alternatename:___std_terminate=_msvc_terminate")
extern "C" __declspec(dllimport) void __cdecl terminate_import(void) __asm__("?terminate@@YAXXZ");
extern "C" void __cdecl msvc_terminate(void) { terminate_import(); }
#include "cxxeh.cpp"
