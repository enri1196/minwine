// level: kernel32-only
//
// M0 hello world (plan §3.2): no CRT, imports only kernel32.
// Prototypes are declared here instead of including <windows.h> so the
// program is freestanding and its import list is exactly what you see.

typedef void *HANDLE;
typedef unsigned long DWORD;
typedef int BOOL;

#define STD_OUTPUT_HANDLE ((DWORD)-11)

__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD nStdHandle);
__declspec(dllimport) BOOL __stdcall WriteFile(HANDLE hFile, const void *lpBuffer, DWORD nNumberOfBytesToWrite,
                                               DWORD *lpNumberOfBytesWritten, void *lpOverlapped);
__declspec(dllimport) __attribute__((noreturn)) void __stdcall ExitProcess(unsigned uExitCode);

void entry(void) {
    static const char msg[] = "hello from minwine\n";
    DWORD written = 0;
    BOOL ok = WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), msg, sizeof msg - 1, &written, 0);
    ExitProcess(ok && written == sizeof msg - 1 ? 0 : 1);
}
