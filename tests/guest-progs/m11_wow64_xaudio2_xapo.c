// arch: x86
// level: crt
// link: ole32
// cflags: -D_WIN32_WINNT=0x0A00
//
// m11_xaudio2_xapo.c in a 32-bit process (D1603): the program's effects are
// stdcall there, and FAudio's functions cdecl.
#include "m11_xaudio2_xapo.c"
