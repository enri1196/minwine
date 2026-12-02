// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 40 close-out (D663): an observation-only probe of whether the
// three Task 40 ledger names that stay `missing` are exported by the
// running Windows: ntdll's RtlConsoleMultiByteToUnicodeN and kernel32's
// GetConsoleInputWaitHandle and OpenConsoleW (with kernelbase's copies of
// the last two). It only asks GetProcAddress and calls nothing it finds.
// Every line is "observe export <dll> <name> yes|no"; the program exits 0.

#include "k32.h"

static void check(const WCHAR *dllw, const char *dll, const char *name) {
    HMODULE m = GetModuleHandleW(dllw);
    if (!m)
        m = LoadLibraryW(dllw);
    out("observe export ");
    out(dll);
    out(" ");
    out(name);
    out(m && GetProcAddress(m, name) ? " yes\n" : " no\n");
}

void entry(void) {
    check(L"ntdll.dll", "ntdll.dll", "RtlConsoleMultiByteToUnicodeN");
    check(L"kernel32.dll", "kernel32.dll", "GetConsoleInputWaitHandle");
    check(L"kernel32.dll", "kernel32.dll", "OpenConsoleW");
    check(L"kernelbase.dll", "kernelbase.dll", "GetConsoleInputWaitHandle");
    check(L"kernelbase.dll", "kernelbase.dll", "OpenConsoleW");
    // A name every Windows exports, as a control.
    check(L"ntdll.dll", "ntdll.dll", "RtlOemToUnicodeN");
    ExitProcess(0);
}
