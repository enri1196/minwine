// arch: x86
// level: kernel32-only
// abi: msvc
// link: ucrtbase_eh vcruntime140_seh
// cflags: -Wno-unused-function
//
// m11_cxxeh_probe2.cpp over ucrtbase.dll's exception functions in a 32-bit process (D1462).
#define OWN_STD_TERMINATE
#include "m11_cxxeh_probe2.cpp"
