// level: kernel32-only
// link: absent_dll
// cflags: -ffreestanding -fno-builtin
//
// M11 (D1215): imports a function statically from an absent DLL of System32
// (D735). Run by m11_absent_replaced.exe: with the argument `call` it calls
// the function and exits with what it returns, without one it only starts.

#include "k32.h"

__declspec(dllimport) int absent_value(void);

void entry(void) {
    const char *c = GetCommandLineA();
    while (*c)
        c++;
    ExitProcess(c[-1] == 'l' ? (UINT)absent_value() : 1);
}
