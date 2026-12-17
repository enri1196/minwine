// level: kernel32-only
// arch: x86
//
// M11 WoW64 slice 1 (D1107, D1112): the smallest 32-bit program. It imports
// only kernel32, writes one line to standard output through WriteFile, and
// leaves with ExitProcess(42), so the run shows both the 32-bit I/O path and
// the exit code reaching the host. Like hello.c, it declares its own
// prototypes so its import list is exactly what is here.

typedef void *HANDLE;
typedef unsigned long DWORD;
typedef int BOOL;

#define STD_OUTPUT_HANDLE ((DWORD)-11)

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD nStdHandle);
__declspec(dllimport) BOOL __stdcall WriteFile(HANDLE hFile, const void *lpBuffer, DWORD nNumberOfBytesToWrite,
                                               DWORD *lpNumberOfBytesWritten, void *lpOverlapped);
__declspec(dllimport) __attribute__((noreturn)) void __stdcall ExitProcess(unsigned uExitCode);

void entry(void) {
    static const char msg[] = "hello from 32-bit code\n";
    DWORD written = 0;
    BOOL ok = WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), msg, sizeof msg - 1, &written, 0);
    ExitProcess(ok && written == sizeof msg - 1 ? 42 : 1);
}
