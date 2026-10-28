// level: kernel32-only
// cflags: -ffreestanding -fno-builtin
//
// M8b (D114): what the pinned Wine (11.20) does not do as Windows does,
// checked by the program itself (D49).
// - FindFirstStreamW and FindNextStreamW: Wine has no FileStreamInformation
//   and fails every call with ERROR_HANDLE_EOF. On Windows a file's first
//   stream is its unnamed data stream "::$DATA", with the file's size (an
//   empty file has it too); then FindNextStreamW fails with
//   ERROR_HANDLE_EOF. A directory with no named stream has no stream at all
//   (ERROR_HANDLE_EOF from FindFirstStreamW); a missing file or directory
//   is ERROR_FILE_NOT_FOUND or ERROR_PATH_NOT_FOUND; an unknown info level
//   and nonzero (reserved) flags are ERROR_INVALID_PARAMETER.
// - CancelIoEx of a handle to something that is not a file: Windows
//   refuses the object type (ERROR_INVALID_HANDLE); Wine answers
//   ERROR_NOT_FOUND.
// It prints "FAIL <check>" for each check that does not hold and exits with
// the number of failures. It leaves nothing in C:\work.

#include "k32.h"

static int failures;

static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

static int wsame(const WCHAR *a, const char *b) {
    while (*a && *a == (WCHAR)(unsigned char)*b)
        a++, b++;
    return *a == (WCHAR)(unsigned char)*b;
}

/// FindFirstStreamW fails with `error`.
static void first_fails(const char *what, const WCHAR *name, int level, DWORD flags, DWORD error) {
    WIN32_FIND_STREAM_DATA d;
    SetLastError(0);
    HANDLE h = FindFirstStreamW(name, (STREAM_INFO_LEVELS)level, &d, flags);
    expect(what, h == INVALID_HANDLE_VALUE && GetLastError() == error);
}

static void make(const char *name, const char *data, DWORD n) {
    HANDLE f = CreateFileA(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD written;
    expect("file created", f != INVALID_HANDLE_VALUE);
    expect("file written", n == 0 || (WriteFile(f, data, n, &written, 0) && written == n));
    expect("file closed", CloseHandle(f));
}

static void streams(void) {
    WIN32_FIND_STREAM_DATA d;
    make("streams.txt", "hello", 5);
    HANDLE h = FindFirstStreamW(L"streams.txt", FindStreamInfoStandard, &d, 0);
    expect("FindFirstStreamW of a file", h != INVALID_HANDLE_VALUE);
    if (h != INVALID_HANDLE_VALUE) {
        expect("the unnamed data stream first", wsame(d.cStreamName, "::$DATA"));
        expect("its size is the file's", d.StreamSize.QuadPart == 5);
        SetLastError(0);
        expect("no second stream", !FindNextStreamW(h, &d) && GetLastError() == ERROR_HANDLE_EOF);
        SetLastError(0);
        expect("still at the end", !FindNextStreamW(h, &d) && GetLastError() == ERROR_HANDLE_EOF);
        expect("FindClose of a stream handle", FindClose(h));
    }

    make("empty.txt", 0, 0);
    h = FindFirstStreamW(L"empty.txt", FindStreamInfoStandard, &d, 0);
    expect("FindFirstStreamW of an empty file", h != INVALID_HANDLE_VALUE);
    if (h != INVALID_HANDLE_VALUE) {
        expect("an empty file has the unnamed stream", wsame(d.cStreamName, "::$DATA"));
        expect("of size 0", d.StreamSize.QuadPart == 0);
        expect("FindClose", FindClose(h));
    }

    expect("sub created", CreateDirectoryA("sub", 0));
    first_fails("a directory has no stream", L"sub", 0, 0, ERROR_HANDLE_EOF);
    first_fails("missing file", L"no-such-file.txt", 0, 0, ERROR_FILE_NOT_FOUND);
    first_fails("missing directory", L"no-such-dir\\file.txt", 0, 0, ERROR_PATH_NOT_FOUND);
    first_fails("unknown info level", L"streams.txt", 1, 0, ERROR_INVALID_PARAMETER);
    first_fails("reserved flags", L"streams.txt", 0, 1, ERROR_INVALID_PARAMETER);
    SetLastError(0);
    expect("FindNextStreamW of INVALID_HANDLE_VALUE",
           !FindNextStreamW(INVALID_HANDLE_VALUE, &d) && GetLastError() == ERROR_INVALID_HANDLE);

    expect("sub removed", RemoveDirectoryA("sub"));
    expect("streams.txt deleted", DeleteFileA("streams.txt"));
    expect("empty.txt deleted", DeleteFileA("empty.txt"));
}

static void cancel_wrong_object(void) {
    HANDLE ev = CreateEventA(0, FALSE, FALSE, 0);
    expect("event created", ev != 0);
    SetLastError(0);
    expect("CancelIoEx of an event", !CancelIoEx(ev, 0) && GetLastError() == ERROR_INVALID_HANDLE);
    SetLastError(0);
    expect("CancelIoEx of the current process",
           !CancelIoEx(GetCurrentProcess(), 0) && GetLastError() == ERROR_INVALID_HANDLE);
    expect("event closed", CloseHandle(ev));
}

void entry(void) {
    streams();
    cancel_wrong_object();
    out(failures ? "failures\n" : "all checks passed\n");
    ExitProcess(failures);
}
