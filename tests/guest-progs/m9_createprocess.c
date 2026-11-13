// level: kernel32-only
// cflags: -ffreestanding -fno-builtin -fms-extensions -D_WIN32_WINNT=0x0A00
//
// M9 Task 14 (D278): CreateProcessW and the process lifecycle, checked by the
// program itself against Microsoft's CreateProcessW, STARTUPINFO,
// UpdateProcThreadAttribute, GetExitCodeProcess, TerminateProcess,
// OpenProcess and GetProcessTimes documentation. The program starts itself
// as the child; the first word after its quoted path selects the child's
// role. Families:
// - quoting: the child's GetCommandLineW is exactly the string passed
//   (quotes, backslashes, tabs, a trailing space), from an expected value in
//   its environment block;
// - environment: an explicit Unicode block replaces the environment (no
//   PATH), an ANSI block converts, a NULL block inherits a variable the
//   parent set;
// - directory: lpCurrentDirectory is the child's current directory;
// - suspended: no code of a CREATE_SUSPENDED child runs before ResumeThread
//   (its event stays clear), suspend counts, STILL_ACTIVE meanwhile;
// - status: exit codes above 255 through GetExitCodeProcess, both handles
//   signalled, the ids of GetProcessId and GetThreadId;
// - terminate: TerminateProcess's code; closing the handles does not end a
//   child;
// - stdhandles: STARTF_USESTDHANDLES with an inheritable file;
// - handlelist: PROC_THREAD_ATTRIBUTE_HANDLE_LIST passes only the listed
//   handle;
// - appname: lpApplicationName NULL with a quoted path, a name searched in
//   the program's directory with ".exe" appended, an unquoted path with
//   spaces;
// - identity: OpenProcess of itself and of a child, GetProcessTimes;
// - errors: a missing image, a missing name, a file that is not an image, a
//   bad directory, conflicting console flags;
// - tree: a child that creates a grandchild and exits first; the grandchild
//   goes on;
// - loop: 1,000 rounds of a child created, waited for, its code checked and
//   its handles closed, and a failing creation.
// What the documentation leaves open is printed as "observe <name> <value>",
// never a failure. The program prints "m9 createprocess: pass" (or "fail")
// and exits with the number of failures.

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

static void observe(const char *what, long long v) {
    out("observe ");
    out(what);
    out(" ");
    dec(v);
    out("\n");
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
static WCHAR cmd[4096];
static WCHAR scratch[4096];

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

static int append_num(WCHAR *dst, int at, ULONG_PTR v) {
    WCHAR d[24];
    int k = 0;
    do {
        d[k++] = (WCHAR)(L'0' + v % 10);
        v /= 10;
    } while (v);
    dst[at++] = L' ';
    while (k)
        dst[at++] = d[--k];
    dst[at] = 0;
    return at;
}

// "<word> <n1> <n2>" into scratch
static WCHAR *words(const WCHAR *word, ULONG_PTR a, ULONG_PTR b) {
    int at = 0;
    for (int i = 0; word[i]; i++)
        scratch[at++] = word[i];
    scratch[at] = 0;
    at = append_num(scratch, at, a);
    at = append_num(scratch, at, b);
    return scratch;
}

static STARTUPINFOW si;
static PROCESS_INFORMATION pi;

static BOOL start(WCHAR *line, DWORD flags, BOOL inherit, void *env, const WCHAR *dir) {
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    return CreateProcessW(exe, line, 0, 0, inherit, flags, env, dir, &si, &pi);
}

// Wait for the child and return its exit code (or a marker on failure).
static DWORD finish(void) {
    DWORD w = WaitForSingleObject(pi.hProcess, 30000);
    DWORD code = 0xFFFFFFFF;
    if (w != WAIT_OBJECT_0 || !GetExitCodeProcess(pi.hProcess, &code))
        code = 0xEEEEEEEE;
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return code;
}

// ----- child roles -----

static ULONG_PTR parse(const WCHAR **p) {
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

static WCHAR value[4096];

static DWORD var(const WCHAR *name) {
    return GetEnvironmentVariableW(name, value, 4096);
}

static void child(const WCHAR *p) {
    if (word_is(&p, L"status")) {
        ExitProcess((UINT)parse(&p));
    }
    if (word_is(&p, L"quote")) {
        // The expected command line is in M9CP_EXPECT.
        DWORD n = var(L"M9CP_EXPECT");
        ExitProcess(n && wsame(GetCommandLineW(), value) ? 0 : 1);
    }
    if (word_is(&p, L"env-explicit")) {
        UINT r = 0;
        if (!var(L"M9CP_A") || !wsame(value, L"one"))
            r |= 1;
        if (!var(L"M9CP_B") || !wsame(value, L"two=2"))
            r |= 2;
        if (var(L"PATH") || GetLastError() != ERROR_ENVVAR_NOT_FOUND)
            r |= 4;
        ExitProcess(r);
    }
    if (word_is(&p, L"env-inherited")) {
        ExitProcess(var(L"M9CP_INHERITED") && wsame(value, L"yes") ? 0 : 1);
    }
    if (word_is(&p, L"directory")) {
        // M9CP_DIR names the directory, without a trailing backslash.
        static WCHAR cur[MAX_PATH];
        DWORD n = GetCurrentDirectoryW(MAX_PATH, cur);
        if (n && cur[n - 1] == L'\\')
            cur[n - 1] = 0;
        ExitProcess(var(L"M9CP_DIR") && wsame(cur, value) ? 0 : 1);
    }
    if (word_is(&p, L"signal")) {
        HANDLE e = (HANDLE)parse(&p);
        ExitProcess(SetEvent(e) ? 0x1234 : 1);
    }
    if (word_is(&p, L"sleep")) {
        Sleep(INFINITE);
        ExitProcess(1);
    }
    if (word_is(&p, L"wait")) {
        HANDLE go = (HANDLE)parse(&p), done = (HANDLE)parse(&p);
        if (WaitForSingleObject(go, 20000) != WAIT_OBJECT_0)
            ExitProcess(1);
        ExitProcess(SetEvent(done) ? 0 : 2);
    }
    if (word_is(&p, L"stdout")) {
        DWORD n = 0;
        BOOL ok = WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), "child-out", 9, &n, 0);
        ExitProcess(ok && n == 9 ? 0 : 1);
    }
    if (word_is(&p, L"handles")) {
        HANDLE listed = (HANDLE)parse(&p), other = (HANDLE)parse(&p);
        DWORD f = 0;
        UINT r = 0;
        if (!GetHandleInformation(listed, &f) || !(f & HANDLE_FLAG_INHERIT))
            r |= 1;
        if (GetHandleInformation(other, &f))
            r |= 2;
        ExitProcess(r);
    }
    if (word_is(&p, L"middle")) {
        // Start the grandchild and exit before it.
        ULONG_PTR go = parse(&p), done = parse(&p);
        static WCHAR line[4096];
        WCHAR *w = words(L"wait", go, done);
        WCHAR *c = command(w);
        for (int i = 0; (line[i] = c[i]) != 0; i++)
            ;
        BOOL ok = start(line, 0, TRUE, 0, 0);
        if (ok) {
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
        }
        ExitProcess(ok ? 21 : 22);
    }
    ExitProcess(99);
}

// ----- families -----

static void quoting(void) {
    int before = failures;
    static const WCHAR *lines[] = {
        L"quote plain",
        L"quote \"two words\" \"\" tail ",
        L"quote back\\\\slash \\\"quoted\\\" \"a\\\\\" end",
        L"quote \ttab\t\"x y\"  double  spaces",
    };
    for (int i = 0; i < 4; i++) {
        WCHAR *line = command(lines[i]);
        // The environment block: M9CP_EXPECT=<line>.
        static WCHAR env[4200];
        int at = 0;
        const WCHAR *k = L"M9CP_EXPECT=";
        while (*k)
            env[at++] = *k++;
        for (int j = 0; line[j]; j++)
            env[at++] = line[j];
        env[at++] = 0;
        env[at++] = 0;
        BOOL ok = start(line, CREATE_UNICODE_ENVIRONMENT, FALSE, env, 0);
        expect("quoting-create", ok, GetLastError());
        if (ok)
            expect("quoting-exact", finish() == 0, i);
    }
    family("quoting", before);
}

static void environment(void) {
    int before = failures;
    static const WCHAR env[] = L"M9CP_A=one\0M9CP_B=two=2\0";
    BOOL ok = start(command(L"env-explicit"), CREATE_UNICODE_ENVIRONMENT, FALSE, (void *)env, 0);
    expect("env-explicit-create", ok, GetLastError());
    if (ok) {
        DWORD c = finish();
        expect("env-explicit", c == 0, c);
    }
    static const char ansi[] = "M9CP_A=one\0M9CP_B=two=2\0";
    ok = start(command(L"env-explicit"), 0, FALSE, (void *)ansi, 0);
    expect("env-ansi-create", ok, GetLastError());
    if (ok) {
        DWORD c = finish();
        expect("env-ansi", c == 0, c);
    }
    SetEnvironmentVariableW(L"M9CP_INHERITED", L"yes");
    ok = start(command(L"env-inherited"), 0, FALSE, 0, 0);
    expect("env-inherited-create", ok, GetLastError());
    if (ok)
        expect("env-inherited", finish() == 0, 0);
    SetEnvironmentVariableW(L"M9CP_INHERITED", 0);
    family("environment", before);
}

static void directory(void) {
    int before = failures;
    CreateDirectoryW(L"m9cp-dir", 0);
    static WCHAR full[MAX_PATH];
    DWORD n = GetFullPathNameW(L"m9cp-dir", MAX_PATH, full, 0);
    expect("directory-full", n > 0, GetLastError());
    SetEnvironmentVariableW(L"M9CP_DIR", full);
    BOOL ok = start(command(L"directory"), 0, FALSE, 0, full);
    expect("directory-create", ok, GetLastError());
    if (ok)
        expect("directory-child", finish() == 0, 0);
    SetEnvironmentVariableW(L"M9CP_DIR", 0);
    family("directory", before);
}

static SECURITY_ATTRIBUTES inheritable = {sizeof(SECURITY_ATTRIBUTES), 0, TRUE};

static void suspended(void) {
    int before = failures;
    HANDLE e = CreateEventW(&inheritable, TRUE, FALSE, 0);
    BOOL ok = start(command(words(L"signal", (ULONG_PTR)e, 0)), CREATE_SUSPENDED, TRUE, 0, 0);
    expect("suspended-create", ok, GetLastError());
    if (ok) {
        DWORD w = WaitForSingleObject(e, 500);
        expect("suspended-no-code-before-resume", w == WAIT_TIMEOUT, w);
        DWORD code = 0;
        expect("suspended-still-active", GetExitCodeProcess(pi.hProcess, &code) && code == STILL_ACTIVE, code);
        DWORD s = SuspendThread(pi.hThread);
        expect("suspended-suspend-count", s == 1, s);
        DWORD r = ResumeThread(pi.hThread);
        expect("suspended-resume-2", r == 2, r);
        w = WaitForSingleObject(e, 300);
        expect("suspended-still-suspended", w == WAIT_TIMEOUT, w);
        r = ResumeThread(pi.hThread);
        expect("suspended-resume-1", r == 1, r);
        w = WaitForSingleObject(e, 20000);
        expect("suspended-runs-after-resume", w == WAIT_OBJECT_0, w);
        DWORD c = finish();
        expect("suspended-exit", c == 0x1234, c);
    }
    CloseHandle(e);
    family("suspended", before);
}

static void status(void) {
    int before = failures;
    static const DWORD codes[] = {0, 255, 256, 0x12345678, 0xC0DE1234};
    for (int i = 0; i < 5; i++) {
        static WCHAR rest[64];
        int at = 0;
        const WCHAR *w = L"status";
        while (*w)
            rest[at++] = *w++;
        append_num(rest, at, codes[i]);
        BOOL ok = start(command(rest), 0, FALSE, 0, 0);
        expect("status-create", ok, GetLastError());
        if (!ok)
            continue;
        expect("status-process-id", GetProcessId(pi.hProcess) == pi.dwProcessId, GetProcessId(pi.hProcess));
        expect("status-thread-id", GetThreadId(pi.hThread) == pi.dwThreadId, GetThreadId(pi.hThread));
        DWORD tw = WaitForSingleObject(pi.hThread, 30000);
        expect("status-thread-signalled", tw == WAIT_OBJECT_0, tw);
        DWORD c = finish();
        expect("status-full-code", c == codes[i], c);
    }
    family("status", before);
}

static void terminate(void) {
    int before = failures;
    BOOL ok = start(command(L"sleep"), 0, FALSE, 0, 0);
    expect("terminate-create", ok, GetLastError());
    if (ok) {
        DWORD w = WaitForSingleObject(pi.hProcess, 200);
        expect("terminate-running", w == WAIT_TIMEOUT, w);
        expect("terminate-call", TerminateProcess(pi.hProcess, 0xDEAD0001), GetLastError());
        w = WaitForSingleObject(pi.hProcess, 20000);
        expect("terminate-signalled", w == WAIT_OBJECT_0, w);
        DWORD code = 0;
        GetExitCodeProcess(pi.hProcess, &code);
        expect("terminate-code", code == 0xDEAD0001, code);
        BOOL again = TerminateProcess(pi.hProcess, 5);
        observe("terminate-ended-process", again ? 0 : (long long)GetLastError());
        finish();
    }
    // Closing every handle the creator got does not end the child.
    HANDLE go = CreateEventW(&inheritable, TRUE, FALSE, 0);
    HANDLE done = CreateEventW(&inheritable, TRUE, FALSE, 0);
    ok = start(command(words(L"wait", (ULONG_PTR)go, (ULONG_PTR)done)), 0, TRUE, 0, 0);
    expect("close-create", ok, GetLastError());
    if (ok) {
        HANDLE keep = 0;
        DuplicateHandle(GetCurrentProcess(), pi.hProcess, GetCurrentProcess(), &keep, SYNCHRONIZE, FALSE, 0);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        SetEvent(go);
        DWORD w = WaitForSingleObject(done, 20000);
        expect("close-child-goes-on", w == WAIT_OBJECT_0, w);
        WaitForSingleObject(keep, 20000);
        CloseHandle(keep);
    }
    CloseHandle(go);
    CloseHandle(done);
    family("terminate", before);
}

static void stdhandles(void) {
    int before = failures;
    HANDLE f = CreateFileW(L"m9cp-stdout.txt", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                           &inheritable, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    expect("stdhandles-file", f != INVALID_HANDLE_VALUE, GetLastError());
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    si.hStdOutput = f;
    si.hStdError = f;
    BOOL ok = CreateProcessW(exe, command(L"stdout"), 0, 0, TRUE, 0, 0, 0, &si, &pi);
    expect("stdhandles-create", ok, GetLastError());
    if (ok) {
        DWORD c = finish();
        expect("stdhandles-child", c == 0, c);
        char buf[16];
        DWORD n = 0;
        SetFilePointer(f, 0, 0, FILE_BEGIN);
        ReadFile(f, buf, sizeof buf, &n, 0);
        int same = n == 9;
        for (DWORD i = 0; same && i < 9; i++)
            same = buf[i] == "child-out"[i];
        expect("stdhandles-written", same, n);
    }
    CloseHandle(f);
    family("stdhandles", before);
}

static char attr_storage[256];

static void handlelist(void) {
    int before = failures;
    SIZE_T size = 0;
    BOOL got = InitializeProcThreadAttributeList(0, 1, 0, &size);
    expect("handlelist-size-query", !got && GetLastError() == ERROR_INSUFFICIENT_BUFFER && size > 0, size);
    observe("handlelist-size-one", (long long)size);
    LPPROC_THREAD_ATTRIBUTE_LIST list = (LPPROC_THREAD_ATTRIBUTE_LIST)attr_storage;
    expect("handlelist-size-fits", size <= sizeof attr_storage, size);
    expect("handlelist-init", InitializeProcThreadAttributeList(list, 1, 0, &size), GetLastError());
    HANDLE listed = CreateEventW(&inheritable, TRUE, FALSE, 0);
    HANDLE other = CreateEventW(&inheritable, TRUE, FALSE, 0);
    static HANDLE handles[1];
    handles[0] = listed;
    expect("handlelist-update",
           UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles, sizeof handles, 0, 0),
           GetLastError());
    STARTUPINFOEXW six;
    for (unsigned i = 0; i < sizeof six; i++)
        ((char *)&six)[i] = 0;
    six.StartupInfo.cb = sizeof six;
    six.lpAttributeList = list;
    BOOL ok = CreateProcessW(exe, command(words(L"handles", (ULONG_PTR)listed, (ULONG_PTR)other)), 0, 0, TRUE,
                             EXTENDED_STARTUPINFO_PRESENT, 0, 0, &six.StartupInfo, &pi);
    expect("handlelist-create", ok, GetLastError());
    if (ok) {
        DWORD c = finish();
        expect("handlelist-only-listed", c == 0, c);
    }
    DeleteProcThreadAttributeList(list);
    CloseHandle(listed);
    CloseHandle(other);
    family("handlelist", before);
}

static void appname(void) {
    int before = failures;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    // NULL application name, the module quoted at the start of the line.
    BOOL ok = CreateProcessW(0, command(L"status 7"), 0, 0, FALSE, 0, 0, 0, &si, &pi);
    expect("appname-quoted", ok, GetLastError());
    if (ok)
        expect("appname-quoted-runs", finish() == 7, 0);
    // A bare name: searched (the program's directory first), ".exe" added.
    static WCHAR bare[] = L"m9_createprocess status 11";
    ok = CreateProcessW(0, bare, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    expect("appname-searched", ok, GetLastError());
    if (ok)
        expect("appname-searched-runs", finish() == 11, 0);
    // An unquoted relative path with spaces: each prefix ending before a
    // space is tried.
    CreateDirectoryW(L"m9cp space dir", 0);
    expect("appname-copy", CopyFileW(exe, L"m9cp space dir\\m9cp copy.exe", FALSE), GetLastError());
    static WCHAR spaced[] = L"m9cp space dir\\m9cp copy.exe x";
    ok = CreateProcessW(0, spaced, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    expect("appname-spaces", ok, GetLastError());
    // The child splits its own unquoted line at the first space, as this
    // program does, so it finds no role and exits 99: it ran.
    if (ok)
        expect("appname-spaces-runs", finish() == 99, 0);
    family("appname", before);
}

static void identity(void) {
    int before = failures;
    HANDLE self = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, FALSE, GetCurrentProcessId());
    expect("identity-open-self", self != 0, GetLastError());
    if (self) {
        expect("identity-self-id", GetProcessId(self) == GetCurrentProcessId(), GetProcessId(self));
        DWORD w = WaitForSingleObject(self, 0);
        expect("identity-self-running", w == WAIT_TIMEOUT, w);
        CloseHandle(self);
    }
    HANDLE none = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, 0);
    expect("identity-open-0", none == 0 && GetLastError() == ERROR_INVALID_PARAMETER, GetLastError());
    FILETIME c0, e0, k0, u0;
    expect("identity-times-self", GetProcessTimes(GetCurrentProcess(), &c0, &e0, &k0, &u0), GetLastError());
    expect("identity-times-self-created", c0.dwHighDateTime != 0, c0.dwHighDateTime);
    BOOL ok = start(command(L"sleep"), 0, FALSE, 0, 0);
    expect("identity-create", ok, GetLastError());
    if (ok) {
        HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | SYNCHRONIZE, FALSE,
                               pi.dwProcessId);
        expect("identity-open-child", h != 0, GetLastError());
        if (h) {
            expect("identity-child-id", GetProcessId(h) == pi.dwProcessId, GetProcessId(h));
            expect("identity-terminate-by-open-handle", TerminateProcess(h, 77), GetLastError());
            DWORD w = WaitForSingleObject(h, 20000);
            expect("identity-open-handle-signalled", w == WAIT_OBJECT_0, w);
            CloseHandle(h);
        }
        FILETIME c, e, k, u;
        expect("identity-times-child", GetProcessTimes(pi.hProcess, &c, &e, &k, &u), GetLastError());
        ULONGLONG cc = ((ULONGLONG)c.dwHighDateTime << 32) | c.dwLowDateTime;
        ULONGLONG ee = ((ULONGLONG)e.dwHighDateTime << 32) | e.dwLowDateTime;
        expect("identity-times-order", cc != 0 && ee >= cc, (long long)(ee - cc));
        DWORD code = finish();
        expect("identity-code", code == 77, code);
    }
    family("identity", before);
}

static void errors(void) {
    int before = failures;
    for (unsigned i = 0; i < sizeof si; i++)
        ((char *)&si)[i] = 0;
    si.cb = sizeof si;
    BOOL ok = CreateProcessW(L"m9cp-missing.exe", 0, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    expect("errors-missing-image", !ok && GetLastError() == ERROR_FILE_NOT_FOUND, ok ? -1 : (long long)GetLastError());
    static WCHAR missing[] = L"m9cp-no-such-program arg";
    ok = CreateProcessW(0, missing, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    expect("errors-missing-name", !ok && GetLastError() == ERROR_FILE_NOT_FOUND, ok ? -1 : (long long)GetLastError());
    HANDLE f = CreateFileW(L"m9cp-text.exe", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    DWORD n = 0;
    WriteFile(f, "not an image\r\n", 14, &n, 0);
    CloseHandle(f);
    // D281, from the native probe (run 43392278080): an empty file is a bad
    // image (193); a non-empty file with no PE signature is not an image at
    // all (216, ERROR_EXE_MACHINE_TYPE_MISMATCH, whatever its name says).
    HANDLE empty = CreateFileW(L"m9cp-empty.exe", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    CloseHandle(empty);
    ok = CreateProcessW(L"m9cp-empty.exe", 0, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    expect("errors-empty-image", !ok && GetLastError() == ERROR_BAD_EXE_FORMAT, ok ? -1 : (long long)GetLastError());
    ok = CreateProcessW(L"m9cp-text.exe", 0, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    expect("errors-not-an-image", !ok && GetLastError() == 216, ok ? -1 : (long long)GetLastError());
    ok = start(command(L"status 0"), 0, FALSE, 0, L"m9cp-no-such-dir");
    expect("errors-bad-directory", !ok && GetLastError() == ERROR_DIRECTORY, ok ? -1 : (long long)GetLastError());
    if (ok)
        finish();
    ok = start(command(L"status 0"), CREATE_NEW_CONSOLE | DETACHED_PROCESS, FALSE, 0, 0);
    expect("errors-console-flags", !ok && GetLastError() == ERROR_INVALID_PARAMETER,
           ok ? -1 : (long long)GetLastError());
    if (ok)
        finish();
    family("errors", before);
}

static void tree(void) {
    int before = failures;
    HANDLE go = CreateEventW(&inheritable, TRUE, FALSE, 0);
    HANDLE done = CreateEventW(&inheritable, TRUE, FALSE, 0);
    BOOL ok = start(command(words(L"middle", (ULONG_PTR)go, (ULONG_PTR)done)), 0, TRUE, 0, 0);
    expect("tree-create", ok, GetLastError());
    if (ok) {
        DWORD c = finish();
        expect("tree-middle-exited-first", c == 21, c);
        SetEvent(go);
        DWORD w = WaitForSingleObject(done, 20000);
        expect("tree-grandchild-goes-on", w == WAIT_OBJECT_0, w);
        // Let the grandchild end before this program does.
        Sleep(500);
    }
    CloseHandle(go);
    CloseHandle(done);
    family("tree", before);
}

static void loop(void) {
    int before = failures;
    int bad = 0;
    for (DWORD i = 0; i < 1000 && bad < 5; i++) {
        static WCHAR rest[64];
        int at = 0;
        const WCHAR *w = L"status";
        while (*w)
            rest[at++] = *w++;
        DWORD want = 0x10000 + i;
        append_num(rest, at, want);
        BOOL ok = start(command(rest), 0, FALSE, 0, 0);
        if (!ok) {
            fail("loop-create", i);
            bad++;
            continue;
        }
        DWORD c = finish();
        if (c != want) {
            fail("loop-code", i);
            bad++;
        }
        for (unsigned k = 0; k < sizeof si; k++)
            ((char *)&si)[k] = 0;
        si.cb = sizeof si;
        if (CreateProcessW(L"m9cp-missing.exe", 0, 0, 0, FALSE, 0, 0, 0, &si, &pi) ||
            GetLastError() != ERROR_FILE_NOT_FOUND) {
            fail("loop-failing-create", i);
            bad++;
        }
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
    quoting();
    environment();
    directory();
    suspended();
    status();
    terminate();
    stdhandles();
    handlelist();
    appname();
    identity();
    errors();
    tree();
    loop();
    out(failures ? "m9 createprocess: fail\n" : "m9 createprocess: pass\n");
    ExitProcess(failures);
}
