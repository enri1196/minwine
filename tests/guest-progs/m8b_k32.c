// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M8b (D114): CancelIoEx with nothing pending, and the argument checks of
// AddDllDirectory. Every request completes before the call that issued it
// returns, so CancelIoEx finds nothing to cancel on a file, a directory,
// the NUL device or stdout: FALSE with ERROR_NOT_FOUND. A NULL or closed
// handle is ERROR_INVALID_HANDLE. AddDllDirectory refuses a path that is
// not absolute with ERROR_INVALID_PARAMETER. It prints each result and
// leaves nothing in C:\work.

#include "k32.h"

static OVERLAPPED never_used;

static void cancel(const char *label, HANDLE h, OVERLAPPED *ov) {
    SetLastError(0);
    result(label, CancelIoEx(h, ov));
}

static void add_dir(const char *label, const WCHAR *dir) {
    SetLastError(0);
    result(label, AddDllDirectory(dir) != 0);
}

void entry(void) {
    HANDLE f = CreateFileA("cancel.txt", GENERIC_READ | GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    check("file created", f != INVALID_HANDLE_VALUE);
    DWORD n;
    check("written", WriteFile(f, "data", 4, &n, 0) && n == 4);
    cancel("CancelIoEx file", f, 0);
    cancel("CancelIoEx file, an OVERLAPPED never used", f, &never_used);
    HANDLE dir = CreateFileA(".", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                             OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0);
    check("directory opened", dir != INVALID_HANDLE_VALUE);
    cancel("CancelIoEx directory", dir, 0);
    HANDLE nul = CreateFileA("NUL", GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, 0, OPEN_EXISTING, 0, 0);
    check("NUL opened", nul != INVALID_HANDLE_VALUE);
    cancel("CancelIoEx NUL", nul, 0);
    cancel("CancelIoEx stdout", GetStdHandle(STD_OUTPUT_HANDLE), 0);
    cancel("CancelIoEx NULL", 0, 0);
    check("NUL closed", CloseHandle(nul));
    cancel("CancelIoEx closed handle", nul, 0);
    check("directory closed", CloseHandle(dir));
    check("file closed", CloseHandle(f));
    check("file deleted", DeleteFileA("cancel.txt"));

    add_dir("AddDllDirectory relative", L"dlls\\here");
    add_dir("AddDllDirectory drive-relative", L"C:dlls");
    add_dir("AddDllDirectory empty", L"");
    ExitProcess(0);
}
