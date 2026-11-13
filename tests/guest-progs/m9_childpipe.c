// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Tasks 14 and 15 (Appendix E, D278, D282): a child receives its exact
// command line, its environment and inherited pipe handles; parent and child
// exchange bytes and end of file through anonymous pipes; the child reports a
// full 32-bit exit status, and is reaped. Self-checking against Microsoft's
// CreatePipe, CreateProcessW, STARTUPINFO, UpdateProcThreadAttribute,
// ReadFile ("If the anonymous pipe write handle has been closed ... ReadFile
// ... returns FALSE and GetLastError returns ERROR_BROKEN_PIPE") and
// GetExitCodeProcess documentation, and the native observations of D282.
// The program starts itself as the child; the first word after its quoted
// path selects the child's role. Families:
// - exchange: STARTF_USESTDHANDLES with two pipes and a third pipe passed by
//   PROC_THREAD_ATTRIBUTE_HANDLE_LIST; the child checks its exact command
//   line and environment, reads 10,000 bytes from stdin to end of file,
//   answers on stdout and on the third pipe, exits with 0x12345678; the
//   parent sees end of file only after the child exited and its own copy of
//   each write end is closed;
// - custody: a child that inherits a write end and exits at once leaves no
//   other holder: once the parent closes its own copy, the pipe is broken
//   (PeekNamedPipe fails ERROR_BROKEN_PIPE) instead of waiting forever;
// - duplicate: a write end duplicated in the parent keeps the pipe open
//   after the original closes, until the duplicate closes too;
// - loop: 1,000 rounds of a child echoing 16 bytes through two pipes and
//   exiting with 256 + its round's number.
// The program prints "m9 childpipe: pass" (or "fail") and exits with the
// number of failures.

#include "k32.h"

static int failures;

static void fail(const char *what, long long detail) {
    out("FAIL ");
    out(what);
    out(" ");
    dec(detail);
    out("\n");
    failures++;
}

static void expect(const char *what, int ok, long long detail) {
    if (!ok)
        fail(what, detail);
}

static void family(const char *name, int before) {
    out(name);
    out(failures == before ? ": ok\n" : ": fail\n");
}

static int wsame(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static WCHAR exe[MAX_PATH];
static WCHAR cmd[2048];
static WCHAR env[4096];
static unsigned char buf[16384];

// The exact command line of the exchange child: quotes, an embedded quote,
// tabs, a trailing backslash, a trailing space.
static const WCHAR *ARGS = L"exchange \"two words\" \\\"quoted\\\" tab\there back\\ \"end\\\\\" ";

// cmd = "<exe>" <rest>
static WCHAR *command(const WCHAR *rest) {
    int at = 0;
    cmd[at++] = L'"';
    for (int i = 0; exe[i]; i++)
        cmd[at++] = exe[i];
    cmd[at++] = L'"';
    cmd[at++] = L' ';
    for (int i = 0; rest[i]; i++)
        cmd[at++] = rest[i];
    cmd[at] = 0;
    return cmd;
}

static int put(WCHAR *dst, int at, const WCHAR *s) {
    while (*s)
        dst[at++] = *s++;
    return at;
}

static int put_hex(WCHAR *dst, int at, ULONG_PTR v) {
    for (int i = 15; i >= 0; i--)
        dst[at++] = L"0123456789abcdef"[(v >> (4 * i)) & 15];
    return at;
}

static ULONG_PTR parse_hex(const WCHAR *p) {
    ULONG_PTR v = 0;
    for (; *p; p++)
        v = v * 16 + (ULONG_PTR)(*p <= L'9' ? *p - L'0' : *p - L'a' + 10);
    return v;
}

static ULONG_PTR parse_dec(const WCHAR **p) {
    while (**p == L' ')
        (*p)++;
    ULONG_PTR v = 0;
    while (**p >= L'0' && **p <= L'9')
        v = v * 10 + (ULONG_PTR)(*(*p)++ - L'0');
    return v;
}

static int word_is(const WCHAR **p, const WCHAR *w) {
    const WCHAR *s = *p;
    while (*w && *s == *w)
        s++, w++;
    if (*w || (*s && *s != L' '))
        return 0;
    *p = s;
    return 1;
}

static unsigned char pattern(DWORD i) {
    return (unsigned char)((i * 7 + 3) & 0xFF);
}

static BOOL write_all(HANDLE h, const void *p, DWORD n) {
    DWORD done = 0, k = 0;
    while (done < n) {
        if (!WriteFile(h, (const char *)p + done, n - done, &k, 0))
            return FALSE;
        done += k;
    }
    return TRUE;
}

// Read until the pipe breaks: the byte count, or -1 on another error.
static long long read_to_eof(HANDLE h, unsigned char *dst, DWORD room, DWORD *last_error) {
    DWORD total = 0, k = 0;
    for (;;) {
        if (!ReadFile(h, dst + total, room - total > 4096 ? 4096 : room - total, &k, 0)) {
            *last_error = GetLastError();
            return *last_error == ERROR_BROKEN_PIPE ? (long long)total : -1;
        }
        total += k;
        if (total == room) {
            *last_error = 0;
            return total;
        }
    }
}

static WCHAR value[2048];

// ----- the child's roles -----

static void child(const WCHAR *p) {
    HANDLE in = GetStdHandle(STD_INPUT_HANDLE), outh = GetStdHandle(STD_OUTPUT_HANDLE);
    if (word_is(&p, L"exchange")) {
        UINT r = 0x12345678;
        // The exact command line and the environment.
        if (!GetEnvironmentVariableW(L"M9CHILDPIPE_CMD", value, 2048) || !wsame(GetCommandLineW(), value))
            r = 0xBAD00001;
        if (!GetEnvironmentVariableW(L"M9CHILDPIPE_ENV", value, 2048) || !wsame(value, L"caf\x00e9 = \x4e2d"))
            r = 0xBAD00002;
        if (GetEnvironmentVariableW(L"PATH", value, 2048) || GetLastError() != ERROR_ENVVAR_NOT_FOUND)
            r = 0xBAD00003;
        // The standard handles are the pipes.
        if (GetFileType(in) != FILE_TYPE_PIPE || GetFileType(outh) != FILE_TYPE_PIPE)
            r = 0xBAD00004;
        DWORD flags = 0;
        if (!GetNamedPipeInfo(in, &flags, 0, 0, 0) || flags != PIPE_SERVER_END)
            r = 0xBAD00005;
        if (!GetHandleInformation(in, &flags) || !(flags & HANDLE_FLAG_INHERIT))
            r = 0xBAD00006;
        // The third pipe's write end, named by value in the environment.
        HANDLE side = 0;
        if (GetEnvironmentVariableW(L"M9CHILDPIPE_SIDE", value, 2048))
            side = (HANDLE)parse_hex(value);
        // 10,000 bytes, then the end of file.
        DWORD e = 0;
        long long n = read_to_eof(in, buf, sizeof buf, &e);
        if (n != 10000 || e != ERROR_BROKEN_PIPE)
            r = 0xBAD00007;
        for (long long i = 0; i < n && r == 0x12345678; i++)
            if (buf[i] != pattern((DWORD)i))
                r = 0xBAD00008;
        // A read at the end of file again, and a zero-length one.
        DWORD k = 0;
        if (ReadFile(in, buf, 1, &k, 0) || GetLastError() != ERROR_BROKEN_PIPE)
            r = 0xBAD00009;
        static const char reply[] = "child read 10000 bytes";
        if (!write_all(outh, reply, sizeof reply - 1))
            r = 0xBAD0000A;
        if (!side || !write_all(side, "side", 4))
            r = 0xBAD0000B;
        ExitProcess(r);
    }
    if (word_is(&p, L"exit")) {
        ExitProcess((UINT)parse_dec(&p));
    }
    if (word_is(&p, L"echo")) {
        UINT round = (UINT)parse_dec(&p);
        DWORD e = 0;
        long long n = read_to_eof(in, buf, 64, &e);
        if (n > 0)
            write_all(outh, buf, (DWORD)n);
        ExitProcess(n == 16 ? 256 + round : 0xBAD000EE);
    }
    ExitProcess(0xBAD000FF);
}

// ----- the parent's families -----

static STARTUPINFOEXW six;
static PROCESS_INFORMATION pi;
static char attrs[256];

static DWORD finish(void) {
    DWORD w = WaitForSingleObject(pi.hProcess, 60000);
    DWORD code = 0xFFFFFFFF;
    if (w != WAIT_OBJECT_0 || !GetExitCodeProcess(pi.hProcess, &code))
        code = 0xEEEEEEEE;
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

// A pipe whose `child_end` (0 read, 1 write) is inheritable and whose other
// end is not.
static BOOL pipe_for_child(HANDLE *r, HANDLE *w, int child_end, DWORD size) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, TRUE};
    if (!CreatePipe(r, w, &sa, size))
        return FALSE;
    return SetHandleInformation(child_end ? *r : *w, HANDLE_FLAG_INHERIT, 0);
}

static void exchange(void) {
    int before = failures;
    HANDLE in_r, in_w, out_r, out_w, side_r, side_w;
    expect("exchange-pipes", pipe_for_child(&in_r, &in_w, 0, 0), GetLastError());
    expect("exchange-pipes", pipe_for_child(&out_r, &out_w, 1, 0), GetLastError());
    expect("exchange-pipes", pipe_for_child(&side_r, &side_w, 1, 0), GetLastError());
    DWORD flags = 0;
    expect("exchange-inherit-flag", GetHandleInformation(in_r, &flags) && (flags & HANDLE_FLAG_INHERIT), flags);
    expect("exchange-no-inherit-flag", GetHandleInformation(in_w, &flags) && !(flags & HANDLE_FLAG_INHERIT), flags);

    // The environment block: the expected command line, a Unicode value,
    // the side handle's value, no PATH.
    command(ARGS);
    int at = 0;
    at = put(env, at, L"M9CHILDPIPE_CMD=");
    at = put(env, at, cmd);
    env[at++] = 0;
    at = put(env, at, L"M9CHILDPIPE_ENV=caf\x00e9 = \x4e2d");
    env[at++] = 0;
    at = put(env, at, L"M9CHILDPIPE_SIDE=");
    at = put_hex(env, at, (ULONG_PTR)side_w);
    env[at++] = 0;
    env[at++] = 0;

    // The three child ends, listed (the handle list may name a handle twice
    // through the standard handles; it names each once here).
    HANDLE list[3] = {in_r, out_w, side_w};
    SIZE_T size = sizeof attrs;
    BOOL ok = InitializeProcThreadAttributeList((LPPROC_THREAD_ATTRIBUTE_LIST)attrs, 1, 0, &size);
    expect("exchange-attribute-list", ok, GetLastError());
    ok = UpdateProcThreadAttribute((LPPROC_THREAD_ATTRIBUTE_LIST)attrs, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, list,
                                   sizeof list, 0, 0);
    expect("exchange-handle-list", ok, GetLastError());
    for (unsigned i = 0; i < sizeof six; i++)
        ((char *)&six)[i] = 0;
    six.StartupInfo.cb = sizeof six;
    six.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    six.StartupInfo.hStdInput = in_r;
    six.StartupInfo.hStdOutput = out_w;
    six.StartupInfo.hStdError = out_w;
    six.lpAttributeList = (LPPROC_THREAD_ATTRIBUTE_LIST)attrs;
    ok = CreateProcessW(exe, cmd, 0, 0, TRUE, CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT, env, 0,
                        &six.StartupInfo, &pi);
    expect("exchange-create", ok, GetLastError());
    DeleteProcThreadAttributeList((LPPROC_THREAD_ATTRIBUTE_LIST)attrs);
    if (!ok)
        return;
    // The parent closes its copies of the child's ends.
    CloseHandle(in_r);
    CloseHandle(out_w);
    CloseHandle(side_w);
    // 10,000 bytes, more than the 4,096-byte quota: the writes complete as
    // the child reads.
    for (DWORD i = 0; i < 10000; i++)
        buf[i] = pattern(i);
    expect("exchange-write", write_all(in_w, buf, 10000), GetLastError());
    CloseHandle(in_w);
    // The reply, then the end of file: it arrives only now that the child
    // has exited and nothing else holds the write end.
    static unsigned char reply[256];
    DWORD e = 0;
    long long n = read_to_eof(out_r, reply, sizeof reply, &e);
    static const char want[] = "child read 10000 bytes";
    int same = n == (long long)sizeof want - 1;
    for (int i = 0; same && i < n; i++)
        same = reply[i] == (unsigned char)want[i];
    expect("exchange-reply", same, n);
    expect("exchange-reply-eof", e == ERROR_BROKEN_PIPE, e);
    n = read_to_eof(side_r, reply, sizeof reply, &e);
    expect("exchange-side", n == 4 && reply[0] == 's' && reply[3] == 'e', n);
    expect("exchange-side-eof", e == ERROR_BROKEN_PIPE, e);
    DWORD code = finish();
    expect("exchange-status", code == 0x12345678, code);
    CloseHandle(out_r);
    CloseHandle(side_r);
    family("exchange", before);
}

static BOOL start(const WCHAR *rest, HANDLE in, HANDLE outh) {
    for (unsigned i = 0; i < sizeof six; i++)
        ((char *)&six)[i] = 0;
    six.StartupInfo.cb = sizeof(STARTUPINFOW);
    six.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    six.StartupInfo.hStdInput = in;
    six.StartupInfo.hStdOutput = outh;
    six.StartupInfo.hStdError = outh;
    return CreateProcessW(exe, command(rest), 0, 0, TRUE, 0, 0, 0, &six.StartupInfo, &pi);
}

static void custody(void) {
    int before = failures;
    HANDLE r, w;
    expect("custody-pipe", pipe_for_child(&r, &w, 1, 0), GetLastError());
    BOOL ok = start(L"exit 300", 0, w);
    expect("custody-create", ok, GetLastError());
    if (!ok)
        return;
    DWORD code = finish();
    expect("custody-status", code == 300, code);
    // The parent's copy still holds the pipe open: empty, not broken.
    DWORD avail = 0xAAAA;
    ok = PeekNamedPipe(r, 0, 0, 0, &avail, 0);
    expect("custody-open", ok && avail == 0, ok ? (long long)avail : (long long)GetLastError());
    // Once the parent closes it, nothing else holds a write end.
    CloseHandle(w);
    ok = PeekNamedPipe(r, 0, 0, 0, &avail, 0);
    expect("custody-broken", !ok && GetLastError() == ERROR_BROKEN_PIPE, ok ? -1 : (long long)GetLastError());
    DWORD k = 0;
    ok = ReadFile(r, buf, 1, &k, 0);
    expect("custody-read", !ok && GetLastError() == ERROR_BROKEN_PIPE, ok ? -1 : (long long)GetLastError());
    CloseHandle(r);
    family("custody", before);
}

static void duplicate(void) {
    int before = failures;
    HANDLE r, w, w2 = 0;
    expect("duplicate-pipe", CreatePipe(&r, &w, 0, 0), GetLastError());
    expect("duplicate-dup",
           DuplicateHandle(GetCurrentProcess(), w, GetCurrentProcess(), &w2, 0, FALSE, DUPLICATE_SAME_ACCESS),
           GetLastError());
    CloseHandle(w);
    DWORD avail = 0xAAAA;
    expect("duplicate-open", PeekNamedPipe(r, 0, 0, 0, &avail, 0) && avail == 0, GetLastError());
    expect("duplicate-write", write_all(w2, "abc", 3), GetLastError());
    CloseHandle(w2);
    DWORD e = 0;
    long long n = read_to_eof(r, buf, 64, &e);
    expect("duplicate-read", n == 3 && e == ERROR_BROKEN_PIPE, n);
    CloseHandle(r);
    family("duplicate", before);
}

static void loop(void) {
    int before = failures;
    for (DWORD round = 0; round < 1000 && failures - before < 5; round++) {
        HANDLE in_r, in_w, out_r, out_w;
        if (!pipe_for_child(&in_r, &in_w, 0, 0) || !pipe_for_child(&out_r, &out_w, 1, 0)) {
            fail("loop-pipes", round);
            break;
        }
        static WCHAR rest[64];
        int at = put(rest, 0, L"echo ");
        WCHAR d[12];
        int k = 0;
        DWORD v = round;
        do {
            d[k++] = (WCHAR)(L'0' + v % 10);
            v /= 10;
        } while (v);
        while (k)
            rest[at++] = d[--k];
        rest[at] = 0;
        BOOL ok = start(rest, in_r, out_w);
        CloseHandle(in_r);
        CloseHandle(out_w);
        if (!ok) {
            fail("loop-create", GetLastError());
            CloseHandle(in_w);
            CloseHandle(out_r);
            break;
        }
        for (DWORD i = 0; i < 16; i++)
            buf[i] = (unsigned char)(round + i);
        BOOL wrote = write_all(in_w, buf, 16);
        CloseHandle(in_w);
        static unsigned char back[64];
        DWORD e = 0;
        long long n = read_to_eof(out_r, back, sizeof back, &e);
        CloseHandle(out_r);
        int same = wrote && n == 16 && e == ERROR_BROKEN_PIPE;
        for (int i = 0; same && i < 16; i++)
            same = back[i] == (unsigned char)(round + i);
        if (!same)
            fail("loop-echo", round);
        DWORD code = finish();
        if (code != 256 + round)
            fail("loop-status", code);
    }
    family("loop", before);
}

void entry(void) {
    GetModuleFileNameW(0, exe, MAX_PATH);
    const WCHAR *p = GetCommandLineW();
    if (*p == L'"') {
        p++;
        while (*p && *p != L'"')
            p++;
        if (*p)
            p++;
    } else {
        while (*p && *p != L' ')
            p++;
    }
    while (*p == L' ')
        p++;
    if (*p)
        child(p);
    exchange();
    custody();
    duplicate();
    loop();
    out(failures ? "m9 childpipe: fail\n" : "m9 childpipe: pass\n");
    ExitProcess(failures);
}
