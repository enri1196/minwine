// arch: x86
// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx msvcp140_cxx ucrtbase_stdio
//
// msvcp140_abi.cpp in a 32-bit process (D1176): the i686 msvcp140.dll through the
// x86 names, the __thiscall members and the x86 layouts clang gives the same
// declarations.
#include "msvcp140_abi.cpp"
