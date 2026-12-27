// arch: x86
// level: kernel32-only
// abi: msvc
// link: msvcrt_eh vcruntime140_seh
// cflags: -Wno-unused-function
//
// m11_cxxeh_probe2.cpp over msvcrt.dll's exception functions in a 32-bit process (D1462).
#define OWN_STD_TERMINATE
#define OF_MSVCRT
#define RUNTIME "msvcrt.dll"
#define SET_TERMINATE "?set_terminate@@YAP6AXXZP6AXXZ@Z"
#include "m11_cxxeh_probe2.cpp"
