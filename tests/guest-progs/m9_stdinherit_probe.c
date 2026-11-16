// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// The standard handles a child receives from CreateProcessW: an
// observation-only probe, no verdict. The program starts itself; the first
// word after its quoted path selects the role.
//
// - (none): the parent. Each case makes two anonymous pipes (one write end
//   inheritable, one not), arranges its standard handles, creates a
//   "report" child, waits, then prints what each pipe received and the
//   child's report.
// - "report <case> <in> <out> <err>": the child. For each standard handle it
//   writes to m9si-<case>.txt, in the current directory, whether
//   GetStdHandle's value is NULL, the value the creator expected (the
//   decimal arguments), INVALID_HANDLE_VALUE or another value; GetFileType
//   and its error; the inherit flag; and for output and error the result of
//   writing "C:<case>:out" or "C:<case>:err" to it.
// - "middle <case> <inherit>": a process started with STARTF_USESTDHANDLES
//   (output and error a pipe) that writes "M:<case>" to its output, then
//   creates a report child with no STARTF_USESTDHANDLES and bInheritHandles
//   <inherit>, expecting its own standard handles.
//
// Cases:
// - use-inh: STARTF_USESTDHANDLES, output and error the inheritable end,
//   bInheritHandles TRUE (the documented case);
// - plain, plain-noinherit: no STARTF_USESTDHANDLES, the parent's own
//   standard handles, bInheritHandles TRUE or FALSE;
// - set-inh, set-inh-noinherit, set-noinh: SetStdHandle of output and error
//   to the inheritable or the non-inheritable end before the creation;
// - use-noinh, use-null, use-inh-noinherit: STARTF_USESTDHANDLES with the
//   non-inheritable end, with NULL handles, with the inheritable end and
//   bInheritHandles FALSE;
// - middle, middle-noinherit: the case the probe is for, a grandchild of a
//   process whose standard handles came from STARTF_USESTDHANDLES;
// - set-inh-detached, set-inh-nowindow, set-inh-newconsole,
//   use-inh-detached: the console creation flags.
//
// Every line is "observe <case>-<what> ..."; the parent ends with
// "m9 stdinherit-probe: done" and exits 0.

#include "k32.h"

static HANDLE so; // the parent's own output, saved before any SetStdHandle
static char buf[1024];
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

// cmd = "<exe>" <role> <case>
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

static void report_path(WCHAR *dst, const WCHAR *name) {
    int i = wcat(dst, 0, L"m9si-");
    i = wcat(dst, i, name);
    wcat(dst, i, L".txt");
}

static const DWORD which[3] = {STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE};
static const char *const stream[3] = {"in", "out", "err"};

static void zero(void *p, unsigned n) {
    for (unsigned i = 0; i < n; i++)
        ((volatile char *)p)[i] = 0;
}

// ----- the child -----

static void report(void) {
    WCHAR name[64];
    word(name, 64);
    ULONG_PTR expected[3];
    for (int i = 0; i < 3; i++)
        expected[i] = num();
    WCHAR path[96];
    report_path(path, name);
    HANDLE f = CreateFileW(path, GENERIC_WRITE, FILE_SHARE_READ, 0, CREATE_ALWAYS, 0, 0);
    if (f == INVALID_HANDLE_VALUE)
        ExitProcess(2);
    for (int i = 0; i < 3; i++) {
        HANDLE h = GetStdHandle(which[i]);
        put("observe ");
        putw(name);
        put("-child-");
        put(stream[i]);
        put(" ");
        put(h == 0                            ? "null"
            : (ULONG_PTR)h == expected[i]     ? "expected"
            : h == INVALID_HANDLE_VALUE       ? "invalid"
                                              : "other");
        SetLastError(0);
        DWORD t = GetFileType(h);
        DWORD e = GetLastError();
        put(" type=");
        putu(t);
        put(" err=");
        putu(t == FILE_TYPE_UNKNOWN ? e : 0);
        DWORD fl = 0;
        put(" inherit=");
        if (GetHandleInformation(h, &fl)) {
            putu(fl & HANDLE_FLAG_INHERIT);
        } else {
            put("error-");
            putu(GetLastError());
        }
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
            BOOL ok = WriteFile(h, m, k, &n, 0);
            put(" write=");
            if (ok) {
                putu(n);
            } else {
                put("error-");
                putu(GetLastError());
            }
        }
        put("\n");
        flush(f);
    }
    CloseHandle(f);
    ExitProcess(0);
}

static STARTUPINFOW si;
static PROCESS_INFORMATION pi;

// Create a report child for `name` expecting `in`, `out`, `err`; its exit
// code, or 0xC0DE0000 + the creation error.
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
        return 0xC0DE0000 + GetLastError();
    DWORD code = 0xEEEEEEEE;
    if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0 || !GetExitCodeProcess(pi.hProcess, &code))
        code = 0xEEEEEEEE;
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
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

enum mode { PLAIN, SET_INH, SET_NOINH, USE_INH, USE_NOINH, USE_NULL, MIDDLE };

static void observe_line(const WCHAR *name, const char *what) {
    put("observe ");
    putw(name);
    put("-");
    put(what);
    put(" ");
}

static void drain(const WCHAR *name, const char *what, HANDLE r) {
    observe_line(name, what);
    put("[");
    char tmp[256];
    DWORD n = 0;
    while (ReadFile(r, tmp, sizeof tmp, &n, 0) && n) {
        for (DWORD i = 0; i < n; i++) {
            char c[2] = {tmp[i] == '\n' ? '|' : tmp[i], 0};
            if (tmp[i] != '\r')
                put(c);
        }
    }
    put("]\n");
    flush(so);
}

static void run(const WCHAR *name, enum mode mode, BOOL inherit, DWORD flags) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    HANDLE r_inh, w_inh, r_no, w_no;
    if (!CreatePipe(&r_inh, &w_inh, &sa, 0) || !CreatePipe(&r_no, &w_no, 0, 0)) {
        observe_line(name, "pipes");
        put("error-");
        putu(GetLastError());
        put("\n");
        flush(so);
        return;
    }
    SetHandleInformation(r_inh, HANDLE_FLAG_INHERIT, 0);
    HANDLE saved[3];
    for (int i = 0; i < 3; i++)
        saved[i] = GetStdHandle(which[i]);
    DWORD code;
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
    case PLAIN:
        code = child(name, saved[0], saved[1], saved[2], inherit, flags, 0);
        break;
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
        if (!CreateProcessW(exe, cmd, 0, 0, TRUE, flags, 0, 0, &si, &pi)) {
            code = 0xC0DE0000 + GetLastError();
            break;
        }
        code = 0xEEEEEEEE;
        if (WaitForSingleObject(pi.hProcess, 60000) != WAIT_OBJECT_0 || !GetExitCodeProcess(pi.hProcess, &code))
            code = 0xEEEEEEEE;
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        break;
    }
    }
    observe_line(name, "exit");
    putu(code);
    put("\n");
    flush(so);
    CloseHandle(w_inh);
    CloseHandle(w_no);
    drain(name, "pipe-inh", r_inh);
    drain(name, "pipe-noinh", r_no);
    CloseHandle(r_inh);
    CloseHandle(r_no);
    WCHAR path[96];
    report_path(path, name);
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (f == INVALID_HANDLE_VALUE) {
        observe_line(name, "report");
        put("missing\n");
        flush(so);
        return;
    }
    char tmp[1024];
    DWORD n = 0;
    if (ReadFile(f, tmp, sizeof tmp, &n, 0))
        WriteFile(so, tmp, n, &n, 0);
    CloseHandle(f);
    DeleteFileW(path);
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
    run(L"use-inh", USE_INH, TRUE, 0);
    run(L"plain", PLAIN, TRUE, 0);
    run(L"plain-noinherit", PLAIN, FALSE, 0);
    run(L"set-inh", SET_INH, TRUE, 0);
    run(L"set-inh-noinherit", SET_INH, FALSE, 0);
    run(L"set-noinh", SET_NOINH, TRUE, 0);
    run(L"use-noinh", USE_NOINH, TRUE, 0);
    run(L"use-null", USE_NULL, TRUE, 0);
    run(L"use-inh-noinherit", USE_INH, FALSE, 0);
    run(L"middle", MIDDLE, TRUE, 0);
    run(L"middle-noinherit", MIDDLE, FALSE, 0);
    run(L"set-inh-detached", SET_INH, TRUE, DETACHED_PROCESS);
    run(L"set-inh-nowindow", SET_INH, TRUE, CREATE_NO_WINDOW);
    run(L"set-inh-newconsole", SET_INH, TRUE, CREATE_NEW_CONSOLE);
    run(L"use-inh-detached", USE_INH, TRUE, DETACHED_PROCESS);
    out("m9 stdinherit-probe: done\n");
    ExitProcess(0);
}
