// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 42 slice 2 (D674 item 7, D675 item 8, D676 item 7): the C
// runtime's data in STARTUPINFO.cbReserved2 and lpReserved2 reaches a child
// created by CreateProcessW or CreateProcessA, which finds it with
// GetStartupInfoW and GetStartupInfoA; a UCRT child installs the descriptor
// table it holds (a u32 count, the flag bytes, the unaligned 8-byte
// handles; native run r2's fdinherit lines,
// docs/m9-evidence/task42-crtproc-r2-windows). Self-checking against
// Microsoft's STARTUPINFO, GetStartupInfoW, _get_osfhandle, _setmode,
// _write and _read documentation and run r2: no golden. The program starts
// itself as the child; the word after its quoted path selects the role.
// Families:
// - self: a process minwine started directly has cbReserved2 0 and
//   lpReserved2 NULL;
// - none: a child created without runtime data sees 0 and NULL;
// - raw: 37 bytes (an empty table, then bytes that are no table's) reach a
//   child through CreateProcessW and through CreateProcessA unchanged,
//   through both GetStartupInfoW and GetStartupInfoA;
// - fds: a hand-built 64-entry table (580 bytes, as UCRT builds it) passes
//   a file opened for append in text mode (0xA1), a pipe's write end in
//   binary (0x09) and another pipe's read end in text mode (0x89); entries
//   that are closed (flag 0, handle -1), open without a handle (-1) or
//   carry a handle without FOPEN stay closed; 0 to 2 are left to the
//   standard handles. The child checks each descriptor's handle and mode,
//   appends "a\nb" to the file (CR LF, at its end), writes "pipe" and reads
//   "x\r\ny" as "x\ny" then end of file; the parent then sees "starta\r\nb"
//   in the file and "pipe" on its pipe.
// No handle values print. The program prints "m9 runtimedata: pass" (or
// "fail") and exits with the number of failures.

#include <windows.h>

#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;

static void check(const char *what, int ok) {
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static void family(const char *name, int before) {
    printf("%s: %s\n", name, failures == before ? "ok" : "fail");
}

static void __cdecl ignore_invalid(const wchar_t *e, const wchar_t *f, const wchar_t *file, unsigned line,
                                   uintptr_t r) {
    (void)e, (void)f, (void)file, (void)line, (void)r;
}

static WCHAR self[MAX_PATH];

// ------------------------------------------------------------ the data

#define RAW_LEN 37

// An empty table (count 0), then bytes that are no table's.
static void raw_fill(unsigned char *b) {
    for (int i = 0; i < RAW_LEN; i++)
        b[i] = i < 4 ? 0 : (unsigned char)(i * 7 + 3);
}

#define COUNT 64
#define TABLE_LEN (4 + 9 * COUNT)

// The fds family's table: 3 the file (append, text), 5 the write end
// (binary), 8 the read end (text); 6 open without a handle, 7 a handle
// without FOPEN; the rest closed.
static void table_fill(unsigned char *b, HANDLE file, HANDLE pw, HANDLE pr) {
    unsigned count = COUNT;
    memcpy(b, &count, 4);
    for (int i = 0; i < COUNT; i++) {
        unsigned char flag = 0;
        HANDLE h = INVALID_HANDLE_VALUE;
        switch (i) {
        case 3: flag = 0xA1, h = file; break;
        case 5: flag = 0x09, h = pw; break;
        case 6: flag = 0x81; break;
        case 7: flag = 0x00, h = file; break;
        case 8: flag = 0x89, h = pr; break;
        }
        b[4 + i] = flag;
        memcpy(b + 4 + COUNT + 8 * i, &h, 8);
    }
}

// ------------------------------------------------------------ the parent

// Start this program with `args` and wait: its exit code, or ~0.
static DWORD run(const WCHAR *args, unsigned char *data, WORD len, BOOL inherit) {
    WCHAR cmd[2 * MAX_PATH];
    _snwprintf(cmd, 2 * MAX_PATH, L"\"%ls\" %ls", self, args);
    STARTUPINFOW si;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    si.cbReserved2 = len;
    si.lpReserved2 = data;
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(NULL, cmd, NULL, NULL, inherit, 0, NULL, NULL, &si, &pi)) {
        printf("FAIL CreateProcessW %lu\n", GetLastError());
        failures++;
        return ~0u;
    }
    DWORD code = ~0u;
    WaitForSingleObject(pi.hProcess, INFINITE);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

static DWORD run_a(const char *args, unsigned char *data, WORD len) {
    char path[MAX_PATH], cmd[2 * MAX_PATH];
    GetModuleFileNameA(NULL, path, MAX_PATH);
    _snprintf(cmd, 2 * MAX_PATH, "\"%s\" %s", path, args);
    STARTUPINFOA si;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    si.cbReserved2 = len;
    si.lpReserved2 = data;
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(NULL, cmd, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        printf("FAIL CreateProcessA %lu\n", GetLastError());
        failures++;
        return ~0u;
    }
    DWORD code = ~0u;
    WaitForSingleObject(pi.hProcess, INFINITE);
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

static void fam_self(void) {
    int before = failures;
    STARTUPINFOW si;
    memset(&si, 0xCC, sizeof si);
    GetStartupInfoW(&si);
    check("self cbReserved2 0", si.cbReserved2 == 0);
    check("self lpReserved2 NULL", si.lpReserved2 == NULL);
    STARTUPINFOA sa;
    memset(&sa, 0xCC, sizeof sa);
    GetStartupInfoA(&sa);
    check("self A cbReserved2 0", sa.cbReserved2 == 0);
    check("self A lpReserved2 NULL", sa.lpReserved2 == NULL);
    family("self", before);
}

static void fam_none(void) {
    int before = failures;
    DWORD code = run(L"none", NULL, 0, FALSE);
    check("none child", code == 0);
    family("none", before);
}

static void fam_raw(void) {
    int before = failures;
    unsigned char raw[RAW_LEN];
    raw_fill(raw);
    check("raw child (CreateProcessW)", run(L"raw", raw, RAW_LEN, FALSE) == 0);
    check("raw child (CreateProcessA)", run_a("raw", raw, RAW_LEN) == 0);
    family("raw", before);
}

static void fam_fds(void) {
    int before = failures;
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE file = CreateFileW(L"m9rtd.tmp", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa,
                              CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
    HANDLE r1, w1, r2, w2;
    BOOL p1 = CreatePipe(&r1, &w1, &sa, 0), p2 = CreatePipe(&r2, &w2, &sa, 0);
    check("fds setup", file != INVALID_HANDLE_VALUE && p1 && p2);
    if (file == INVALID_HANDLE_VALUE || !p1 || !p2) {
        family("fds", before);
        return;
    }
    // The parent's ends stay here.
    SetHandleInformation(r1, HANDLE_FLAG_INHERIT, 0);
    SetHandleInformation(w2, HANDLE_FLAG_INHERIT, 0);
    DWORD n = 0;
    WriteFile(file, "start", 5, &n, NULL);
    SetFilePointer(file, 0, NULL, FILE_BEGIN);
    WriteFile(w2, "x\r\ny", 4, &n, NULL);
    CloseHandle(w2);
    unsigned char table[TABLE_LEN];
    table_fill(table, file, w1, r2);
    WCHAR args[128];
    _snwprintf(args, 128, L"fds %llx %llx %llx", (unsigned long long)(uintptr_t)file,
               (unsigned long long)(uintptr_t)w1, (unsigned long long)(uintptr_t)r2);
    check("fds child", run(args, table, TABLE_LEN, TRUE) == 0);
    CloseHandle(w1);
    CloseHandle(r2);
    char buf[32] = {0};
    DWORD got = 0;
    BOOL ok = ReadFile(r1, buf, sizeof buf, &got, NULL);
    check("fds pipe bytes", ok && got == 4 && memcmp(buf, "pipe", 4) == 0);
    ok = ReadFile(r1, buf, sizeof buf, &got, NULL);
    check("fds pipe end", !ok && GetLastError() == ERROR_BROKEN_PIPE);
    CloseHandle(r1);
    SetFilePointer(file, 0, NULL, FILE_BEGIN);
    memset(buf, 0, sizeof buf);
    ok = ReadFile(file, buf, sizeof buf, &got, NULL);
    check("fds file appended in text mode", ok && got == 9 && memcmp(buf, "starta\r\nb", 9) == 0);
    CloseHandle(file);
    DeleteFileW(L"m9rtd.tmp");
    family("fds", before);
}

// ------------------------------------------------------------ the children

// cbReserved2 and lpReserved2 as both forms report them.
static void startup(WORD *cb, unsigned char **lp, WORD *cb_a, unsigned char **lp_a) {
    STARTUPINFOW si;
    memset(&si, 0xCC, sizeof si);
    GetStartupInfoW(&si);
    *cb = si.cbReserved2;
    *lp = si.lpReserved2;
    STARTUPINFOA sa;
    memset(&sa, 0xCC, sizeof sa);
    GetStartupInfoA(&sa);
    *cb_a = sa.cbReserved2;
    *lp_a = sa.lpReserved2;
}

// Descriptors 0 to 2 are the standard handles, when there are some.
static void std_fds(void) {
    for (int fd = 0; fd < 3; fd++) {
        HANDLE h = GetStdHandle(STD_INPUT_HANDLE - fd);
        if (h != NULL && h != INVALID_HANDLE_VALUE)
            check("std descriptor", (HANDLE)_get_osfhandle(fd) == h);
    }
}

static int child_none(void) {
    WORD cb, cb_a;
    unsigned char *lp, *lp_a;
    startup(&cb, &lp, &cb_a, &lp_a);
    check("none cbReserved2", cb == 0 && cb_a == 0);
    check("none lpReserved2", lp == NULL && lp_a == NULL);
    std_fds();
    return failures;
}

static int child_raw(void) {
    WORD cb, cb_a;
    unsigned char *lp, *lp_a;
    startup(&cb, &lp, &cb_a, &lp_a);
    unsigned char want[RAW_LEN];
    raw_fill(want);
    check("raw cbReserved2", cb == RAW_LEN && cb_a == RAW_LEN);
    check("raw lpReserved2", lp != NULL && lp_a == lp);
    check("raw bytes", lp != NULL && memcmp(lp, want, RAW_LEN) == 0);
    // An empty table: nothing past the standard handles.
    errno = 0;
    check("raw descriptor 3 closed", _get_osfhandle(3) == -1 && errno == EBADF);
    std_fds();
    return failures;
}

static int child_fds(char **argv) {
    HANDLE file = (HANDLE)(uintptr_t)strtoull(argv[2], NULL, 16);
    HANDLE pw = (HANDLE)(uintptr_t)strtoull(argv[3], NULL, 16);
    HANDLE pr = (HANDLE)(uintptr_t)strtoull(argv[4], NULL, 16);
    WORD cb, cb_a;
    unsigned char *lp, *lp_a;
    startup(&cb, &lp, &cb_a, &lp_a);
    unsigned char want[TABLE_LEN];
    table_fill(want, file, pw, pr);
    check("fds cbReserved2", cb == TABLE_LEN && cb_a == TABLE_LEN);
    check("fds bytes", lp != NULL && memcmp(lp, want, TABLE_LEN) == 0);
    // The passed descriptors, at their indices with their handles.
    check("fds 3 handle", (HANDLE)_get_osfhandle(3) == file);
    check("fds 5 handle", (HANDLE)_get_osfhandle(5) == pw);
    check("fds 8 handle", (HANDLE)_get_osfhandle(8) == pr);
    check("fds 3 not a tty", _isatty(3) == 0);
    // The rest stay closed.
    int closed[] = {4, 6, 7, 9, 63, 64};
    for (int i = 0; i < 6; i++) {
        errno = 0;
        check("fds closed descriptor", _get_osfhandle(closed[i]) == -1 && errno == EBADF);
    }
    std_fds();
    // Their modes: 3 append and text, 5 binary, 8 text.
    check("fds 3 write", _write(3, "a\nb", 3) == 3);
    check("fds 5 write", _write(5, "pipe", 4) == 4);
    char buf[16] = {0};
    check("fds 8 read", _read(8, buf, sizeof buf) == 3 && memcmp(buf, "x\ny", 3) == 0);
    check("fds 8 end", _read(8, buf, sizeof buf) == 0);
    check("fds 3 was text", _setmode(3, _O_BINARY) == _O_TEXT);
    check("fds 5 was binary", _setmode(5, _O_TEXT) == _O_BINARY);
    check("fds 8 was text", _setmode(8, _O_TEXT) == _O_TEXT);
    return failures;
}

int main(int argc, char **argv) {
    _set_invalid_parameter_handler(ignore_invalid);
    GetModuleFileNameW(NULL, self, MAX_PATH);
    if (argc >= 2 && strcmp(argv[1], "none") == 0)
        return child_none();
    if (argc >= 2 && strcmp(argv[1], "raw") == 0)
        return child_raw();
    if (argc >= 5 && strcmp(argv[1], "fds") == 0)
        return child_fds(argv);
    fam_self();
    fam_none();
    fam_raw();
    fam_fds();
    printf("m9 runtimedata: %s\n", failures ? "fail" : "pass");
    return failures;
}
