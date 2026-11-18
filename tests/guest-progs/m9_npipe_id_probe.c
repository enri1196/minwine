// level: kernel32-only
// link: ntdll advapi32
// cflags: -ffreestanding -fno-builtin -fms-extensions -fasynchronous-unwind-tables -D_WIN32_WINNT=0x0A00
//
// M9 Task 15 follow-up (D347): an observation-only probe of a named pipe's
// client and server identity on native Windows: GetNamedPipeClientProcessId,
// GetNamedPipeClientSessionId, GetNamedPipeServerProcessId and
// GetNamedPipeServerSessionId on either end, before and after a client
// connects and after a disconnect, for a client in this process and in a
// child (a copy of this program run as "child <pipe number> <parent pid>"),
// an inherited client handle, anonymous pipes, files and bad handles, and
// the FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE request under them (its input and
// output lengths and attribute names). No verdict and no golden: every
// line is "observe <name> <value...>" and the program exits 0. Process ids
// print as relations ("self", "child", "parent"), session ids as relations
// to ProcessIdToSessionId's.
//
// Families, each in its own thread (regprobe.h's runner, at most 60 s):
// exports, local, child, inherit, other-handles, fsctl.

#include "m9probe.h"

static HMODULE k32_;
#define KF(name) ((__typeof__(&name))(void *)resolve(k32_, #name))
#define GetNamedPipeClientProcessId(...) KF(GetNamedPipeClientProcessId)(__VA_ARGS__)
#define GetNamedPipeServerProcessId(...) KF(GetNamedPipeServerProcessId)(__VA_ARGS__)
#define GetNamedPipeClientSessionId(...) KF(GetNamedPipeClientSessionId)(__VA_ARGS__)
#define GetNamedPipeServerSessionId(...) KF(GetNamedPipeServerSessionId)(__VA_ARGS__)
#define ProcessIdToSessionId(...) KF(ProcessIdToSessionId)(__VA_ARGS__)

#define FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_ 0x110030
#define FSCTL_PIPE_GET_PIPE_ATTRIBUTE_ 0x11002C
#define FSCTL_PIPE_GET_HANDLE_ATTRIBUTE_ 0x110038

static DWORD self_pid, child_pid, parent_pid, self_session;

static const char *pid_rel(ULONG v) {
    return v == self_pid ? "self" : v == child_pid && child_pid ? "child" : v == parent_pid && parent_pid ? "parent" : v == 0 ? "zero" : v == 0xdeadbeef ? "unchanged" : "other";
}

static const char *session_rel(ULONG v) {
    return v == self_session ? "same" : v == 0xdeadbeef ? "unchanged" : v == 0 ? "zero" : "other";
}

/// All four functions on handle `h`: "<ok> <error> <relation>" each.
static void ids(const char *name, HANDLE h) {
    ULONG v;
    BOOL r;
    head("ids", name);
    v = 0xdeadbeef;
    SetLastError(0);
    r = GetNamedPipeClientProcessId(h, &v);
    out("client-pid=");
    dec(r);
    out(",");
    dec(GetLastError());
    out(",");
    out(pid_rel(v));
    v = 0xdeadbeef;
    SetLastError(0);
    r = GetNamedPipeServerProcessId(h, &v);
    out(" server-pid=");
    dec(r);
    out(",");
    dec(GetLastError());
    out(",");
    out(pid_rel(v));
    v = 0xdeadbeef;
    SetLastError(0);
    r = GetNamedPipeClientSessionId(h, &v);
    out(" client-session=");
    dec(r);
    out(",");
    dec(GetLastError());
    out(",");
    out(session_rel(v));
    v = 0xdeadbeef;
    SetLastError(0);
    r = GetNamedPipeServerSessionId(h, &v);
    out(" server-session=");
    dec(r);
    out(",");
    dec(GetLastError());
    out(",");
    out(session_rel(v));
    out("\n");
}

static WCHAR pipe_name[96];

static void make_name(unsigned n) {
    WCHAR *d = wput(pipe_name, L"\\\\.\\pipe\\mwnpid-");
    d = wnum(d, parent_pid ? parent_pid : self_pid);
    *d++ = '-';
    wnum(d, n);
}

static HANDLE server(DWORD mode, DWORD instances) {
    return CreateNamedPipeW(pipe_name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, mode, instances, 4096, 4096, 0, 0);
}

static HANDLE client(BOOL inherit) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, 0, inherit};
    return CreateFileW(pipe_name, GENERIC_READ | GENERIC_WRITE, 0, &sa, OPEN_EXISTING, 0, 0);
}

static void family_exports(void) {
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    obs("kernel32-has-GetNamedPipeClientProcessId", "", has_export(k32_, "GetNamedPipeClientProcessId"));
    obs("kernelbase-has-GetNamedPipeClientProcessId", "", has_export(kb, "GetNamedPipeClientProcessId"));
    obs("kernelbase-has-GetNamedPipeServerSessionId", "", has_export(kb, "GetNamedPipeServerSessionId"));
    DWORD s = 0xdeadbeef;
    BOOL ok = ProcessIdToSessionId(self_pid, &s);
    obs2("session-of-self", "", ok, s == 0xdeadbeef);
    obs_s("session-of-self-vs-peb", "", session_rel(s));
    obs_s("session-peb-zero", "", self_session == 0 ? "yes" : "no");
}

static void family_local(void) {
    make_name(1);
    HANDLE s = server(PIPE_TYPE_BYTE, 2);
    obs("server-made", "", s != INVALID_HANDLE_VALUE);
    ids("server-listening", s);
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    BOOL cr = ConnectNamedPipe(s, &ov);
    obs2("connect-pending", "", cr, GetLastError());
    ids("server-connecting", s);
    HANDLE c = client(FALSE);
    obs("client-made", "", c != INVALID_HANDLE_VALUE);
    ids("server-connected", s);
    ids("client", c);
    // A second instance, not connected.
    HANDLE s2 = server(PIPE_TYPE_BYTE, 2);
    ids("server2-listening", s2);
    // Duplicated client handle.
    HANDLE dup = 0;
    DuplicateHandle(GetCurrentProcess(), c, GetCurrentProcess(), &dup, 0, FALSE, DUPLICATE_SAME_ACCESS);
    ids("client-duplicate", dup);
    // Client closed: the server end still knows it?
    CloseHandle(dup);
    CloseHandle(c);
    ids("server-client-closed", s);
    DisconnectNamedPipe(s);
    ids("server-disconnected", s);
    // Reconnected by a new client.
    ResetEvent(ov.hEvent);
    ConnectNamedPipe(s, &ov);
    HANDLE c2 = client(FALSE);
    ids("server-reconnected", s);
    ids("client2", c2);
    // Access: a client opened for reading only.
    CloseHandle(c2);
    DisconnectNamedPipe(s);
    ResetEvent(ov.hEvent);
    ConnectNamedPipe(s, &ov);
    HANDLE cr_ = CreateFileW(pipe_name, GENERIC_READ, 0, 0, OPEN_EXISTING, 0, 0);
    ids("client-read-only", cr_);
    HANDLE cq = CreateFileW(pipe_name, FILE_READ_ATTRIBUTES, 0, 0, OPEN_EXISTING, 0, 0);
    obs2("client-attributes-only", "", cq != INVALID_HANDLE_VALUE, GetLastError());
    if (cq != INVALID_HANDLE_VALUE) {
        ids("client-attributes-only", cq);
        CloseHandle(cq);
    }
    CloseHandle(cr_);
    // Message mode.
    make_name(2);
    HANDLE m = server(PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1);
    ids("message-server-listening", m);
    HANDLE mc = client(FALSE);
    ids("message-server-connected", m);
    ids("message-client", mc);
    CloseHandle(mc);
    CloseHandle(m);
    CloseHandle(s2);
    CloseHandle(s);
    CloseHandle(ov.hEvent);
    // NULL output pointers.
    make_name(3);
    HANDLE n = server(PIPE_TYPE_BYTE, 1);
    HANDLE nc = client(FALSE);
    RE("client-pid-null-out", "", GetNamedPipeClientProcessId(n, 0));
    RE("server-pid-null-out", "", GetNamedPipeServerProcessId(nc, 0));
    __try {
        RE("client-session-null-out", "", GetNamedPipeClientSessionId(n, 0));
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        obs_hex("client-session-null-out", "exception", GetExceptionCode());
    }
    CloseHandle(nc);
    CloseHandle(n);
}

static void spawn_child(const char *mode, unsigned n, HANDLE inherit, PROCESS_INFORMATION *pi) {
    WCHAR path[MAX_PATH];
    GetModuleFileNameW(0, path, MAX_PATH);
    WCHAR cmd[MAX_PATH + 96];
    WCHAR *d = cmd;
    *d++ = '"';
    d = wput(d, path);
    *d++ = '"';
    *d++ = ' ';
    while (*mode)
        *d++ = (WCHAR)*mode++;
    *d++ = ' ';
    d = wnum(d, n);
    *d++ = ' ';
    d = wnum(d, self_pid);
    *d++ = ' ';
    d = wnum(d, (unsigned long long)(ULONG_PTR)inherit);
    *d = 0;
    STARTUPINFOW si;
    zero(&si, sizeof si);
    si.cb = sizeof si;
    zero(pi, sizeof *pi);
    BOOL ok = CreateProcessW(path, cmd, 0, 0, inherit != 0, 0, 0, 0, &si, pi);
    obs2("child-created", mode, ok, GetLastError());
    child_pid = ok ? pi->dwProcessId : 0;
}

static void end_child(PROCESS_INFORMATION *pi) {
    if (!pi->hProcess)
        return;
    if (WaitForSingleObject(pi->hProcess, 20000) != WAIT_OBJECT_0)
        TerminateProcess(pi->hProcess, 1);
    DWORD code = 0;
    GetExitCodeProcess(pi->hProcess, &code);
    obs("child-exit", "", code);
    CloseHandle(pi->hProcess);
    CloseHandle(pi->hThread);
}

static void family_child(void) {
    make_name(10);
    HANDLE s = server(PIPE_TYPE_BYTE, 1);
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    ConnectNamedPipe(s, &ov);
    PROCESS_INFORMATION pi;
    spawn_child("child", 10, 0, &pi);
    // The child connects, writes one byte and waits for one back.
    DWORD w = WaitForSingleObject(ov.hEvent, 10000);
    obs("child-connected", "", w);
    char b = 0;
    DWORD got = 0;
    ReadFile(s, &b, 1, &got, &ov);
    GetOverlappedResult(s, &ov, &got, TRUE);
    ids("server-child-client", s);
    WriteFile(s, "k", 1, &got, &ov);
    GetOverlappedResult(s, &ov, &got, TRUE);
    end_child(&pi);
    ids("server-child-exited", s);
    CloseHandle(s);
    CloseHandle(ov.hEvent);
}

static void family_inherit(void) {
    // The client is opened here, inherited by the child and closed here:
    // whose id does the server see?
    make_name(20);
    HANDLE s = server(PIPE_TYPE_BYTE, 1);
    OVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = CreateEventW(0, TRUE, FALSE, 0);
    ConnectNamedPipe(s, &ov);
    HANDLE c = client(TRUE);
    PROCESS_INFORMATION pi;
    spawn_child("inherited", 20, c, &pi);
    CloseHandle(c);
    char b = 0;
    DWORD got = 0;
    ReadFile(s, &b, 1, &got, &ov);
    DWORD w = GetOverlappedResult(s, &ov, &got, TRUE);
    obs("inherited-child-wrote", "", w && got == 1);
    ids("server-inherited-client", s);
    WriteFile(s, "k", 1, &got, &ov);
    GetOverlappedResult(s, &ov, &got, TRUE);
    end_child(&pi);
    CloseHandle(s);
    CloseHandle(ov.hEvent);
    // The server made in a child, the client here.
    make_name(30);
    HANDLE ready = CreateEventW(0, TRUE, FALSE, L"mwnpid-ready");
    spawn_child("server", 30, 0, &pi);
    obs("child-server-ready", "", WaitForSingleObject(ready, 10000));
    HANDLE cc = client(FALSE);
    obs("client-of-child-server", "", cc != INVALID_HANDLE_VALUE);
    ids("client-of-child-server", cc);
    WriteFile(cc, "x", 1, &got, 0);
    ReadFile(cc, &b, 1, &got, 0);
    CloseHandle(cc);
    end_child(&pi);
    CloseHandle(ready);
}

static void family_other_handles(void) {
    HANDLE r = 0, w = 0;
    CreatePipe(&r, &w, 0, 0);
    ids("anonymous-read", r);
    ids("anonymous-write", w);
    CloseHandle(r);
    CloseHandle(w);
    WCHAR path[MAX_PATH];
    GetModuleFileNameW(0, path, MAX_PATH);
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    ids("file", f);
    CloseHandle(f);
    HANDLE e = CreateEventW(0, TRUE, FALSE, 0);
    ids("event", e);
    CloseHandle(e);
    ids("bad-handle", (HANDLE)0x1234);
    ids("null-handle", 0);
    ids("console-out", GetStdHandle(STD_OUTPUT_HANDLE));
    HANDLE c = CreateEventW(0, TRUE, FALSE, 0);
    CloseHandle(c);
    ids("closed-handle", c);
}

static unsigned char fout[64];

static void fsctl(const char *name, HANDLE h, ULONG code, const void *in, ULONG inlen, void *outp, ULONG outlen) {
    IO_STATUS_BLOCK io;
    fill(&io, sizeof io, 0xAA);
    fill(fout, sizeof fout, 0xAA);
    NTSTATUS s = NtFsControlFile(h, 0, 0, 0, &io, code, (PVOID)in, inlen, outp, outlen);
    head("fsctl", name);
    hex((unsigned)s);
    out(" iosb=");
    hex((unsigned)io.Status);
    out(",");
    dec((long long)io.Information == (long long)0xAAAAAAAAAAAAAAAAull ? -1 : (long long)io.Information);
    if (outp == fout) {
        out(" out=");
        put_hexbytes(fout, 8);
    }
    out("\n");
}

static void family_fsctl(void) {
    make_name(40);
    HANDLE s = server(PIPE_TYPE_BYTE, 1);
    HANDLE c = client(FALSE);
    static const char a_cpid[] = "ClientProcessId";
    static const char a_spid[] = "ServerProcessId";
    static const char a_csid[] = "ClientSessionId";
    static const char a_ssid[] = "ServerSessionId";
    ULONG n = sizeof a_cpid; // with the NUL
    fsctl("client-pid-nul", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, n, fout, 4);
    fsctl("client-pid-nonul", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, n - 1, fout, 4);
    fsctl("client-pid-out8", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, n, fout, 8);
    fsctl("client-pid-out3", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, n, fout, 3);
    fsctl("client-pid-out0", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, n, fout, 0);
    fsctl("client-pid-null-out", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, n, 0, 4);
    fsctl("client-pid-short-name", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, 6, fout, 4);
    fsctl("client-pid-on-client", c, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, n, fout, 4);
    fsctl("server-pid", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_spid, n, fout, 4);
    fsctl("server-pid-on-client", c, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_spid, n, fout, 4);
    fsctl("client-session", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_csid, n, fout, 4);
    fsctl("server-session", c, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_ssid, n, fout, 4);
    fsctl("lowercase", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, "clientprocessid", n, fout, 4);
    fsctl("bogus", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, "BogusAttribute", 15, fout, 4);
    fsctl("computer-name", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, "ClientComputerName", 19, fout, 64);
    fsctl("null-in", s, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, 0, 0, fout, 4);
    fsctl("pipe-attribute-client-pid", s, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_cpid, n, fout, 4);
    fsctl("handle-attribute-client-pid", s, FSCTL_PIPE_GET_HANDLE_ATTRIBUTE_, a_cpid, n, fout, 4);
    fsctl("pipe-attribute-server-pid", s, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_spid, n, fout, 4);
    fsctl("pipe-attribute-server-pid-on-client", c, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_spid, n, fout, 4);
    fsctl("pipe-attribute-server-session", s, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_ssid, n, fout, 4);
    fsctl("pipe-attribute-server-session-on-client", c, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_ssid, n, fout, 4);
    fsctl("pipe-attribute-server-pid-nonul", c, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_spid, n - 1, fout, 4);
    fsctl("pipe-attribute-server-pid-out3", c, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_spid, n, fout, 3);
    fsctl("pipe-attribute-server-pid-out8", c, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_spid, n, fout, 8);
    fsctl("pipe-attribute-bogus", c, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, "BogusAttribute", 15, fout, 4);
    fsctl("handle-attribute-server-pid", c, FSCTL_PIPE_GET_HANDLE_ATTRIBUTE_, a_spid, n, fout, 4);
    fsctl("connection-attribute-client-session-on-client", c, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_csid, n, fout, 4);
    // Before a client connects, and on an anonymous pipe.
    make_name(41);
    HANDLE lone = server(PIPE_TYPE_BYTE, 1);
    fsctl("lone-client-pid", lone, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, n, fout, 4);
    fsctl("lone-server-pid", lone, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_spid, n, fout, 4);
    CloseHandle(lone);
    HANDLE r = 0, w = 0;
    CreatePipe(&r, &w, 0, 0);
    fsctl("anonymous-client-pid", r, FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE_, a_cpid, n, fout, 4);
    fsctl("anonymous-server-pid", w, FSCTL_PIPE_GET_PIPE_ATTRIBUTE_, a_spid, n, fout, 4);
    CloseHandle(r);
    CloseHandle(w);
    CloseHandle(c);
    CloseHandle(s);
}

static void child_main(int at, const char *mode) {
    unsigned n = (unsigned)arg_num(at);
    // "child <n> <parent pid> <handle>"
    const WCHAR *cl = GetCommandLineW();
    int k = at;
    while (cl[k] == ' ')
        k++;
    while (cl[k] >= '0' && cl[k] <= '9')
        k++;
    parent_pid = (DWORD)arg_num(k);
    while (cl[k] == ' ')
        k++;
    while (cl[k] >= '0' && cl[k] <= '9')
        k++;
    HANDLE inherited = (HANDLE)(ULONG_PTR)arg_num(k);
    make_name(n);
    if (mode[0] == 'c') {
        HANDLE c = client(FALSE);
        DWORD got = 0;
        char b = 0;
        WriteFile(c, "x", 1, &got, 0);
        ReadFile(c, &b, 1, &got, 0);
        CloseHandle(c);
    } else if (mode[0] == 'i') {
        DWORD got = 0;
        char b = 0;
        WriteFile(inherited, "x", 1, &got, 0);
        ReadFile(inherited, &b, 1, &got, 0);
    } else {
        HANDLE s = CreateNamedPipeW(pipe_name, PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 4096, 4096, 0, 0);
        HANDLE ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, L"mwnpid-ready");
        SetEvent(ready);
        ConnectNamedPipe(s, 0);
        DWORD got = 0;
        char b = 0;
        ReadFile(s, &b, 1, &got, 0);
        WriteFile(s, "k", 1, &got, 0);
        FlushFileBuffers(s);
        CloseHandle(s);
    }
    ExitProcess(7);
}

void entry(void) {
    tr_init();
    k32_ = GetModuleHandleW(L"kernel32.dll");
    self_pid = GetCurrentProcessId();
    // The PEB's session id; ProcessIdToSessionId's is printed in "exports".
    self_session = NtCurrentTeb()->ProcessEnvironmentBlock->SessionId;
    int at;
    if ((at = arg_at("child")))
        child_main(at, "client");
    if ((at = arg_at("inherited")))
        child_main(at, "inherited");
    if ((at = arg_at("server")))
        child_main(at, "server");
    if (fam("exports", family_exports) && fam("local", family_local) && fam("child", family_child) &&
        fam("inherit", family_inherit) && fam("other-handles", family_other_handles) && fam("fsctl", family_fsctl))
        out("observe done\n");
    ExitProcess(0);
}
