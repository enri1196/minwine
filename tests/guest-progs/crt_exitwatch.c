// level: kernel32-only
// output: dll
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 08 (D121): the watcher of msvcrt_exitflush.exe. That program
// writes 8 bytes to a buffered msvcrt stream on exitflush.txt, tells this
// DLL how many of them the file must hold once msvcrt has been detached,
// and ends the way its argument names. This DLL's process detach then
// checks the file's size, prints "FAIL ..." or "all checks passed", and
// ends the process with the number of failures, so the case's exit code
// is the verdict whatever the program's own exit path chose.
//
// The order matters: the DLLs are detached in the reverse of their
// initialization order, and this one must be initialized before
// msvcrt.dll, so that it is detached after it. Its name sorts before
// "kernel32.dll" and "msvcrt.dll", so the linker lists it first in the
// program's imports, and it imports kernel32 only. The case
// msvcrt_flush_detach, where the file must hold the bytes, shows the
// order holds.

#include "k32.h"

static int expected = -1;

/// The bytes exitflush.txt must hold at this DLL's detach.
__declspec(dllexport) void exitwatch_expect(int bytes) {
    expected = bytes;
}

BOOL WINAPI DllMain(HINSTANCE instance, DWORD reason, LPVOID reserved) {
    (void)instance;
    if (reason != DLL_PROCESS_DETACH || reserved == 0)
        return TRUE;
    int failures = 0;
    if (expected < 0) {
        out("FAIL the program did not reach its exit\n");
        failures++;
    } else {
        HANDLE h = CreateFileA("exitflush.txt", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                               0, OPEN_EXISTING, 0, 0);
        long long size = -1;
        if (h != INVALID_HANDLE_VALUE) {
            size = GetFileSize(h, 0);
            CloseHandle(h);
        }
        if (size != expected) {
            out("FAIL exitflush.txt holds ");
            dec(size);
            out(" bytes at the detach, expected ");
            dec(expected);
            out("\n");
            failures++;
        }
    }
    out(failures ? "failures\n" : "all checks passed\n");
    TerminateProcess(GetCurrentProcess(), failures);
    return TRUE;
}
