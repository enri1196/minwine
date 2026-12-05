// level: crt
// Step 7 (D688 rules 7 and 13; case crt_text_read, self-checking):
// text-mode _read of ucrtbase and of msvcrt, which translate the bytes
// read 4096 at a time. Each file is written in binary with WriteFile, then
// read whole with one _read of 16384 bytes in _O_TEXT mode:
// - 4095 'a', CR LF, "x", CR LF, "z": the CR LF straddles the window;
// - 4095 'a', CR, "y": a lone CR at the window's end stays;
// - 3000 CR LF: 3000 LF, compacted over two windows;
// - 5000 'a', Ctrl+Z, "tail": 5000 bytes, then the end of the file.
// The answers are the documented translation (_read: each CR LF pair
// becomes one LF and only the LF is counted; Ctrl+Z ends a file's data).
// Prints "crt_text_read: ok" and exits 0, or names the first difference.
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef int (__cdecl *Open)(const char *, int, ...);
typedef int (__cdecl *Read)(int, void *, unsigned);
typedef int (__cdecl *Close)(int);

#define O_RDONLY_ 0
#define O_TEXT_ 0x4000
#define SIZE 16384

static char file[SIZE], got[SIZE], want[SIZE];
static const char NAME[] = "crt_text_read.tmp";

static int write_file(const char *data, DWORD n) {
    HANDLE h = CreateFileA(NAME, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    DWORD done = 0;
    if (h == INVALID_HANDLE_VALUE) return 0;
    BOOL ok = WriteFile(h, data, n, &done, 0) && done == n;
    CloseHandle(h);
    return ok;
}

static int check(const char *crt, const char *what, Open o, Read r, Close c, int n, int wn) {
    if (!write_file(file, (DWORD)n)) {
        printf("crt_text_read %s %s: cannot write the file\n", crt, what);
        return 1;
    }
    int fd = o(NAME, O_RDONLY_ | O_TEXT_);
    if (fd < 0) {
        printf("crt_text_read %s %s: _open failed\n", crt, what);
        return 1;
    }
    memset(got, 0x55, SIZE);
    int k = r(fd, got, SIZE);
    int again = r(fd, got + SIZE - 16, 16);
    c(fd);
    if (k != wn || memcmp(got, want, (size_t)wn) != 0) {
        int at = 0;
        while (at < wn && at < k && got[at] == want[at]) at++;
        printf("crt_text_read %s %s: %d bytes (want %d), first difference at %d\n", crt, what, k, wn, at);
        return 1;
    }
    if (again != 0) {
        printf("crt_text_read %s %s: the next _read gave %d, not 0\n", crt, what, again);
        return 1;
    }
    return 0;
}

static int run(const char *crt, Open o, Read r, Close c) {
    int n, wn;
    // A CR LF across the window's end.
    memset(file, 'a', 4095);
    memset(want, 'a', 4095);
    n = wn = 4095;
    memcpy(file + n, "\r\nx\r\nz", 6);
    n += 6;
    memcpy(want + wn, "\nx\nz", 4);
    wn += 4;
    if (check(crt, "split-crlf", o, r, c, n, wn)) return 1;
    // A lone CR at the window's end.
    n = wn = 4095;
    memcpy(file + n, "\ry", 2);
    n += 2;
    memcpy(want + wn, "\ry", 2);
    wn += 2;
    if (check(crt, "lone-cr", o, r, c, n, wn)) return 1;
    // Many CR LFs, compacted across windows.
    for (int i = 0; i < 3000; i++) {
        file[2 * i] = '\r';
        file[2 * i + 1] = '\n';
        want[i] = '\n';
    }
    if (check(crt, "many-crlf", o, r, c, 6000, 3000)) return 1;
    // Ctrl+Z after the first window ends the data.
    memset(file, 'a', 5000);
    memset(want, 'a', 5000);
    memcpy(file + 5000, "\x1atail", 5);
    if (check(crt, "ctrl-z", o, r, c, 5005, 5000)) return 1;
    return 0;
}

int main(void) {
    static const char *const dlls[] = {"ucrtbase.dll", "msvcrt.dll"};
    for (unsigned i = 0; i < 2; i++) {
        HMODULE m = LoadLibraryA(dlls[i]);
        if (!m) return 2;
        Open o = (Open)(void *)GetProcAddress(m, "_open");
        Read r = (Read)(void *)GetProcAddress(m, "_read");
        Close c = (Close)(void *)GetProcAddress(m, "_close");
        if (!o || !r || !c) {
            printf("crt_text_read %s: missing export\n", dlls[i]);
            return 1;
        }
        if (run(dlls[i], o, r, c)) {
            DeleteFileA(NAME);
            return 1;
        }
    }
    DeleteFileA(NAME);
    puts("crt_text_read: ok");
    return 0;
}
