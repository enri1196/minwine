// arch: x86
// level: kernel32-only
// abi: msvc
// link: vcruntime140_cxx vcruntime140_count vcruntime140_seh
// cflags: -Wno-unused-function -fasync-exceptions
//
// m11_cxxeh_probe2.cpp in a 32-bit process, built as /EHa does.
#include "m11_cxxeh_probe2.cpp"
