// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// The standard handles a child receives from CreateProcessW (D328), checked
// by the program itself against what Windows Server 2025 answered in probe
// run 43875426758 (docs/m9-evidence/task14-stdinherit-probe-r1-windows).
// The program starts itself; the first word after its quoted path selects
// the role:
// - (none): the parent. Its own standard handles are inheritable. Each case
//   makes two anonymous pipes (one write end inheritable, one not), arranges
//   the standard handles, creates a "report" child, waits, and checks the
//   child's exit code (a summary of what it saw) and what each pipe got.
// - "report <case> <in> <out> <err>": the child. For each standard handle,
//   one byte of its exit code: bits 0-1 GetStdHandle's value against the
//   decimal argument (0 NULL, 1 equal, 2 another), bit 2 GetFileType knows
//   it, bit 3 GetFileType failed with ERROR_INVALID_HANDLE, bit 4 its inherit
//   flag, bit 5 writing "C:<case>:out" or "C:<case>:err" to it worked.
// - "middle <case> <inherit>": a process given a pipe by
//   STARTF_USESTDHANDLES that writes "M:<case>" to its output, then creates
//   a report child with no STARTF_USESTDHANDLES and bInheritHandles
//   <inherit>; it exits with the child's code.
// The rules (each case's table below): with STARTF_USESTDHANDLES the values
// as they are, or NULL without bInheritHandles; otherwise the creator's
// current standard handles, as they are with bInheritHandles (a handle that
// is not inheritable names nothing in the child), duplicated at values of
// the child's own without it, NULL for DETACHED_PROCESS. The console flags
// (a new console) are Task 40's and not checked. Prints "<case>: ok" per
// case and "m9 stdinherit: pass" (or "fail"); exits with the failures.

#include "k32.h"

static HANDLE so;
static int failures;
static char buf[512];
static int at;

static void put(const char *s) {
    while (*s && at < (int)sizeof buf - 1)
        buf[at++] = *s++;
}

static void putw(const WCHAR *s) {
    while (*s && at < (int)sizeof buf - 1)
        buf[at++] = (char)*s++;
}

static void putu(unsigned long long v) {
    char d[24];
    int k = 0;
    do {
        d[k++] = (char)('0' + v % 10);
        v /= 10;
    } while (v);
    while (k && at < (int)sizeof buf - 1)
        buf[at++] = d[--k];
}

static void flush(HANDLE h) {
    DWORD n;
    WriteFile(h, buf, at, &n, 0);
    at = 0;
}

static WCHAR exe[MAX_PATH];
static WCHAR cmd[1024];
static const WCHAR *rest;

static void skip_spaces(void) {
    while (*rest == L' ')
        rest++;
}

static void word(WCHAR *dst, int max) {
    skip_spaces();
    int i = 0;
    while (*rest && *rest != L' ' && i < max - 1)
        dst[i++] = *rest++;
    dst[i] = 0;
}

static ULONG_PTR num(void) {
    skip_spaces();
    ULONG_PTR v = 0;
    while (*rest >= L'0' && *rest <= L'9')
        v = v * 10 + (ULONG_PTR)(*rest++ - L'0');
    return v;
}

static int wcat(WCHAR *dst, int i, const WCHAR *s) {
    while (*s)
        dst[i++] = *s++;
    dst[i] = 0;
    return i;
}

static int wnum(WCHAR *dst, int i, ULONG_PTR v) {
    WCHAR d[24];
    int k = 0;
    do {
        d[k++] = (WCHAR)(L'0' + v % 10);
        v /= 10;
    } while (v);
    dst[i++] = L' ';
    while (k)
        dst[i++] = d[--k];
    dst[i] = 0;
    return i;
}

static int command(const WCHAR *role, const WCHAR *name) {
    int i = 0;
    cmd[i++] = L'"';
    i = wcat(cmd, i, exe);
    cmd[i++] = L'"';
    cmd[i++] = L' ';
    i = wcat(cmd, i, role);
    cmd[i++] = L' ';
    return wcat(cmd, i, name);
}

static const DWORD which[3] = {STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE};
static const char *const stream[3] = {"in", "out", "err"};

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((volatile char *)p)[i] = 0;
}

// ----- the child -----

enum { REL_NULL = 0, REL_SAME = 1, REL_OTHER = 2, KNOWN = 4, BAD_HANDLE = 8, INHERIT = 16, WRITTEN = 32 };

static void report(void) {
    WCHAR name[64];
    word(name, 64);
    ULONG_PTR expected[3];
    for (int i = 0; i < 3; i++)
        expected[i] = num();
    DWORD code = 0;
    for (int i = 0; i < 3; i++) {
        HANDLE h = GetStdHandle(which[i]);
        DWORD bits = h == 0 ? REL_NULL : (ULONG_PTR)h == expected[i] ? REL_SAME : REL_OTHER;
        SetLastError(0);
        DWORD t = GetFileType(h);
        if (t != FILE_TYPE_UNKNOWN)
            bits |= KNOWN;
        else if (GetLastError() == ERROR_INVALID_HANDLE)
            bits |= BAD_HANDLE;
        DWORD fl = 0;
        if (GetHandleInformation(h, &fl) && (fl & HANDLE_FLAG_INHERIT))
            bits |= INHERIT;
        if (i > 0) {
            char m[96];
            int k = 0;
            m[k++] = 'C';
            m[k++] = ':';
            for (int j = 0; name[j]; j++)
                m[k++] = (char)name[j];
            m[k++] = ':';
            for (const char *s = stream[i]; *s; s++)
                m[k++] = *s;
            m[k++] = '\n';
            DWORD n = 0;
            if (WriteFile(h, m, k, &n, 0) && n == (DWORD)k)
                bits |= WRITTEN;
        }
        code |= bits << (8 * i);
    }
    ExitProcess(code);
}

static STARTUPINFOW si;
static PROCESS_INFORMATION pi;

#define CREATE_FAILED 0xC0DE0000u
#define NO_EXIT 0xEEEEEEEEu

static DWORD wait_child(void) {
    DWORD code = NO_EXIT;
    if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0 || !GetExitCodeProcess(pi.hProcess, &code))
        code = NO_EXIT;
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

static DWORD child(const WCHAR *name, HANDLE in, HANDLE out, HANDLE err, BOOL inherit, DWORD flags, int use) {
    int i = command(L"report", name);
    i = wnum(cmd, i, (ULONG_PTR)in);
    i = wnum(cmd, i, (ULONG_PTR)out);
    wnum(cmd, i, (ULONG_PTR)err);
    zero(&si, sizeof si);
    si.cb = sizeof si;
    if (use) {
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = in;
        si.hStdOutput = out;
        si.hStdError = err;
    }
    if (!CreateProcessW(exe, cmd, 0, 0, inherit, flags, 0, 0, &si, &pi))
        return CREATE_FAILED + GetLastError();
    return wait_child();
}

// ----- the middle process -----

static void middle(void) {
    WCHAR name[64];
    word(name, 64);
    BOOL inherit = (BOOL)num();
    HANDLE h[3];
    for (int i = 0; i < 3; i++)
        h[i] = GetStdHandle(which[i]);
    put("M:");
    putw(name);
    put("\n");
    flush(h[1]);
    ExitProcess(child(name, h[0], h[1], h[2], inherit, 0, 0));
}

// ----- the parent -----

// What a case expects of one standard handle.
enum want {
    NUL,    // NULL
    SAME,   // the value given, a working inheritable handle
    COPY,   // a working inheritable handle at any value (a duplicate)
    DANGLE, // the value given, naming nothing in the child
};

enum mode { SET_INH, SET_NOINH, USE_INH, USE_NOINH, USE_NULL, MIDDLE };

static void fail(const WCHAR *name, const char *what, unsigned long long detail) {
    put("FAIL ");
    putw(name);
    put(" ");
    put(what);
    put(" ");
    putu(detail);
    put("\n");
    flush(so);
    failures++;
}

static int meets(int i, DWORD bits, enum want w) {
    DWORD rel = bits & 3;
    int known = (bits & KNOWN) != 0, bad = (bits & BAD_HANDLE) != 0, inh = (bits & INHERIT) != 0;
    int written = i == 0 || (bits & WRITTEN) != 0, unwritten = i == 0 || !(bits & WRITTEN);
    switch (w) {
    case NUL:
        return rel == REL_NULL && bad && !inh && unwritten;
    case SAME:
        return rel == REL_SAME && known && inh && written;
    case COPY:
        return rel != REL_NULL && known && inh && written;
    case DANGLE:
        return rel == REL_SAME && bad && !inh && unwritten;
    }
    return 0;
}

static int read_all(HANDLE r, char *dst, int max) {
    int n = 0;
    DWORD got = 0;
    while (n < max && ReadFile(r, dst + n, max - n, &got, 0) && got)
        n += (int)got;
    return n;
}

// "M:<case>\n" if `middle`, then the child's two markers if `markers`.
static int expected_pipe(char *dst, const WCHAR *name, int middle, int markers) {
    int n = 0;
    if (middle) {
        dst[n++] = 'M';
        dst[n++] = ':';
        for (int j = 0; name[j]; j++)
            dst[n++] = (char)name[j];
        dst[n++] = '\n';
    }
    for (int s = 1; markers && s < 3; s++) {
        dst[n++] = 'C';
        dst[n++] = ':';
        for (int j = 0; name[j]; j++)
            dst[n++] = (char)name[j];
        dst[n++] = ':';
        for (const char *c = stream[s]; *c; c++)
            dst[n++] = *c;
        dst[n++] = '\n';
    }
    return n;
}

static void run(const WCHAR *name, enum mode mode, BOOL inherit, DWORD flags, enum want in, enum want out,
                enum want err, int markers) {
    int before = failures;
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE r_inh, w_inh, r_no, w_no;
    if (!CreatePipe(&r_inh, &w_inh, &sa, 0) || !CreatePipe(&r_no, &w_no, 0, 0)) {
        fail(name, "pipes", GetLastError());
        return;
    }
    SetHandleInformation(r_inh, HANDLE_FLAG_INHERIT, 0);
    HANDLE saved[3];
    for (int i = 0; i < 3; i++)
        saved[i] = GetStdHandle(which[i]);
    DWORD code = 0;
    switch (mode) {
    case SET_INH:
    case SET_NOINH: {
        HANDLE w = mode == SET_INH ? w_inh : w_no;
        SetStdHandle(STD_OUTPUT_HANDLE, w);
        SetStdHandle(STD_ERROR_HANDLE, w);
        code = child(name, saved[0], w, w, inherit, flags, 0);
        SetStdHandle(STD_OUTPUT_HANDLE, saved[1]);
        SetStdHandle(STD_ERROR_HANDLE, saved[2]);
        break;
    }
    case USE_INH:
        code = child(name, 0, w_inh, w_inh, inherit, flags, 1);
        break;
    case USE_NOINH:
        code = child(name, 0, w_no, w_no, inherit, flags, 1);
        break;
    case USE_NULL:
        code = child(name, 0, 0, 0, inherit, flags, 1);
        break;
    case MIDDLE: {
        int i = command(L"middle", name);
        wnum(cmd, i, (ULONG_PTR)inherit);
        zero(&si, sizeof si);
        si.cb = sizeof si;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdOutput = w_inh;
        si.hStdError = w_inh;
        code = CreateProcessW(exe, cmd, 0, 0, TRUE, flags, 0, 0, &si, &pi) ? wait_child()
                                                                           : CREATE_FAILED + GetLastError();
        break;
    }
    }
    CloseHandle(w_inh);
    CloseHandle(w_no);
    if (code == NO_EXIT || (code & 0xFFFF0000u) == CREATE_FAILED) {
        fail(name, "child", code);
    } else {
        const enum want want[3] = {in, out, err};
        for (int i = 0; i < 3; i++) {
            DWORD bits = (code >> (8 * i)) & 0xFF;
            if (!meets(i, bits, want[i])) {
                put("FAIL ");
                putw(name);
                put(" std");
                put(stream[i]);
                put(" bits ");
                putu(bits);
                put(" want ");
                putu(want[i]);
                put("\n");
                flush(so);
                failures++;
            }
        }
    }
    char got[256], exp[256];
    int n = read_all(r_inh, got, sizeof got);
    int m = expected_pipe(exp, name, mode == MIDDLE, markers);
    int same = n == m;
    for (int i = 0; same && i < n; i++)
        same = got[i] == exp[i];
    if (!same)
        fail(name, "inheritable-pipe-bytes", n);
    n = read_all(r_no, got, sizeof got);
    if (n != 0)
        fail(name, "other-pipe-bytes", n);
    CloseHandle(r_inh);
    CloseHandle(r_no);
    putw(name);
    put(failures == before ? ": ok\n" : ": fail\n");
    flush(so);
}

void entry(void) {
    GetModuleFileNameW(0, exe, MAX_PATH);
    const WCHAR *line = GetCommandLineW();
    if (*line == L'"') {
        line++;
        while (*line && *line != L'"')
            line++;
        if (*line)
            line++;
    } else {
        while (*line && *line != L' ')
            line++;
    }
    rest = line;
    WCHAR role[16];
    word(role, 16);
    if (role[0] == L'r')
        report();
    if (role[0] == L'm')
        middle();
    so = GetStdHandle(STD_OUTPUT_HANDLE);
    // The program's own standard handles are inheritable.
    int before = failures;
    for (int i = 0; i < 3; i++) {
        DWORD fl = 0;
        if (!GetHandleInformation(GetStdHandle(which[i]), &fl) || !(fl & HANDLE_FLAG_INHERIT))
            fail(L"own", stream[i], fl);
    }
    put(failures == before ? "own: ok\n" : "own: fail\n");
    flush(so);
    run(L"use-inh", USE_INH, TRUE, 0, NUL, SAME, SAME, 1);
    run(L"set-inh", SET_INH, TRUE, 0, SAME, SAME, SAME, 1);
    run(L"set-inh-noinherit", SET_INH, FALSE, 0, COPY, COPY, COPY, 1);
    run(L"set-noinh", SET_NOINH, TRUE, 0, SAME, DANGLE, DANGLE, 0);
    run(L"use-noinh", USE_NOINH, TRUE, 0, NUL, DANGLE, DANGLE, 0);
    run(L"use-null", USE_NULL, TRUE, 0, NUL, NUL, NUL, 0);
    run(L"use-inh-noinherit", USE_INH, FALSE, 0, NUL, NUL, NUL, 0);
    run(L"middle", MIDDLE, TRUE, 0, NUL, SAME, SAME, 1);
    run(L"middle-noinherit", MIDDLE, FALSE, 0, NUL, COPY, COPY, 1);
    run(L"set-inh-detached", SET_INH, TRUE, DETACHED_PROCESS, NUL, NUL, NUL, 0);
    run(L"use-inh-detached", USE_INH, TRUE, DETACHED_PROCESS, NUL, SAME, SAME, 1);
    out(failures ? "m9 stdinherit: fail\n" : "m9 stdinherit: pass\n");
    ExitProcess((UINT)failures);
}
