// level: kernel32-only
// link: ws2_32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D914): ws2_32's WSARecv, WSASend and WSAGetOverlappedResult on a
// loopback TCP pair, the calls msquic makes for Clair Obscur.
//
// - Non-overlapped: WSASend gathering three WSABUFs, WSARecv scattering
//   into two, MSG_PEEK, lpFlags written 0, a zero-count array (WSAEINVAL).
// - Non-blocking (FIONBIO): WSARecv with nothing queued, WSAEWOULDBLOCK.
// - Overlapped with an event: WSA_IO_PENDING, WSAGetOverlappedResult
//   WSA_IO_INCOMPLETE without fWait, the peer's send completes it, the
//   event signals, the bytes and Internal/InternalHigh.
// - An immediate overlapped completion: 0, the count, the event set.
// - A completion routine run as an APC in an alertable SleepEx.
// - An overlapped WSASend.
// - closesocket ending a pending WSARecv: WSA_OPERATION_ABORTED (995).
// - MSG_PARTIAL on a WSASend of a stream: it is sent as without the flag. D914
//   had inferred WSAEOPNOTSUPP; native run B10 (docs/m11-evidence/typed/B10,
//   "flags 0x8000, stream: WSASend: ok") shows what Windows does (D1441).
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Values D914 marks
// inferred print as "observe <name> <value>" lines instead.

#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
#include <ws2tcpip.h>
#include "k32.h"

static int failures;

static void expect(const char *name, long long got, long long want) {
    if (got != want) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        dec(got);
        out(" want ");
        dec(want);
        out("\n");
    }
}

static void expect_true(const char *name, int ok) {
    if (!ok) {
        failures++;
        out("FAIL ");
        out(name);
        out("\n");
    }
}

static void expect_fail(const char *name, long long got, long long want, int error) {
    int e = WSAGetLastError();
    expect(name, got, want);
    if (e != error) {
        failures++;
        out("FAIL ");
        out(name);
        out(" error got ");
        dec(e);
        out(" want ");
        dec(error);
        out("\n");
    }
}

static void observe_call(const char *name, long long got) {
    int e = WSAGetLastError();
    out("observe ");
    out(name);
    out(" ");
    dec(got);
    out(" err=");
    dec(e);
    out("\n");
}

static void zero(void *p, int n) {
    volatile char *c = (volatile char *)p;
    for (int i = 0; i < n; i++)
        c[i] = 0;
}

static int bytes_eq(const void *a, const void *b, int n) {
    const unsigned char *x = a, *y = b;
    for (int i = 0; i < n; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

static void pair(SOCKET *client, SOCKET *server) {
    SOCKET l = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    struct sockaddr_in a;
    zero(&a, sizeof a);
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    expect("bind", bind(l, (struct sockaddr *)&a, sizeof a), 0);
    expect("listen", listen(l, 5), 0);
    int len = sizeof a;
    expect("getsockname", getsockname(l, (struct sockaddr *)&a, &len), 0);
    SOCKET c = socket(AF_INET, SOCK_STREAM, 0);
    expect("connect", connect(c, (struct sockaddr *)&a, sizeof a), 0);
    SOCKET s = accept(l, 0, 0);
    expect_true("accept", s != INVALID_SOCKET);
    closesocket(l);
    *client = c;
    *server = s;
}

static void blocking(void) {
    SOCKET c, s;
    pair(&c, &s);
    WSABUF out3[3] = {{3, "abc"}, {0, 0}, {4, "defg"}};
    DWORD n = 99;
    expect("gather send", WSASend(c, out3, 3, &n, 0, 0, 0), 0);
    expect("gather sent", n, 7);
    char a[2], b[8];
    WSABUF in2[2] = {{2, a}, {8, b}};
    DWORD flags = MSG_PEEK;
    n = 0;
    // A peek sees the bytes and leaves them. TCP may deliver them in parts;
    // loopback delivers this send whole.
    expect("peek", WSARecv(s, in2, 2, &n, &flags, 0, 0), 0);
    expect("peek count", n, 7);
    expect("peek flags", flags, 0);
    flags = 0;
    n = 0;
    expect("scatter", WSARecv(s, in2, 2, &n, &flags, 0, 0), 0);
    expect("scatter count", n, 7);
    expect_true("scatter first", bytes_eq(a, "ab", 2));
    expect_true("scatter second", bytes_eq(b, "cdefg", 5));
    expect_fail("zero count", WSARecv(s, in2, 0, &n, &flags, 0, 0), SOCKET_ERROR, WSAEINVAL);
    expect("partial send", WSASend(c, out3, 1, &n, MSG_PARTIAL, 0, 0), 0);
    expect("partial sent", n, 3);
    expect("partial read", WSARecv(s, in2, 2, &n, &flags, 0, 0), 0);
    expect("partial read count", n, 3);
    u_long on = 1;
    expect("FIONBIO", ioctlsocket(s, FIONBIO, &on), 0);
    flags = 0;
    expect_fail("would block", WSARecv(s, in2, 2, &n, &flags, 0, 0), SOCKET_ERROR, WSAEWOULDBLOCK);
    closesocket(c);
    closesocket(s);
}

static void with_event(void) {
    SOCKET c, s;
    pair(&c, &s);
    WSAOVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = WSACreateEvent();
    char buf[16];
    WSABUF in = {sizeof buf, buf};
    DWORD n = 0, flags = 0;
    expect_fail("pending", WSARecv(s, &in, 1, &n, &flags, &ov, 0), SOCKET_ERROR, WSA_IO_PENDING);
    expect("pending internal", ov.Internal, 0x103);
    expect("pending event", WaitForSingleObject(ov.hEvent, 0), WAIT_TIMEOUT);
    DWORD cb = 77, f = 77;
    expect_fail("incomplete", WSAGetOverlappedResult(s, &ov, &cb, FALSE, &f), FALSE, WSA_IO_INCOMPLETE);
    WSABUF o = {5, "hello"};
    expect("peer send", WSASend(c, &o, 1, &n, 0, 0, 0), 0);
    expect("completed event", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    expect("result", WSAGetOverlappedResult(s, &ov, &cb, TRUE, &f), TRUE);
    expect("result bytes", cb, 5);
    expect("result flags", f, 0);
    expect("result internal", ov.Internal, 0);
    expect("result internal high", ov.InternalHigh, 5);
    expect_true("result data", bytes_eq(buf, "hello", 5));

    // Data already there: it completes in the call.
    expect("peer send 2", WSASend(c, &o, 1, &n, 0, 0, 0), 0);
    Sleep(50);
    n = 0;
    expect("immediate", WSARecv(s, &in, 1, &n, &flags, &ov, 0), 0);
    expect("immediate count", n, 5);
    expect("immediate event", WaitForSingleObject(ov.hEvent, 0), WAIT_OBJECT_0);
    expect("immediate result", WSAGetOverlappedResult(s, &ov, &cb, FALSE, &f), TRUE);
    expect("immediate result bytes", cb, 5);

    // An overlapped send.
    WSAResetEvent(ov.hEvent);
    WSABUF w = {3, "xyz"};
    DWORD sent = 0;
    int r = WSASend(c, &w, 1, &sent, 0, &ov, 0);
    expect_true("overlapped send", r == 0 || WSAGetLastError() == WSA_IO_PENDING);
    expect("overlapped send event", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    expect("overlapped send result", WSAGetOverlappedResult(c, &ov, &cb, TRUE, &f), TRUE);
    expect("overlapped send bytes", cb, 3);
    char back[3];
    WSABUF bb = {3, back};
    flags = 0;
    expect("overlapped send read", WSARecv(s, &bb, 1, &n, &flags, 0, 0), 0);
    expect_true("overlapped send data", n == 3 && bytes_eq(back, "xyz", 3));
    WSACloseEvent(ov.hEvent);
    closesocket(c);
    closesocket(s);
}

static int routine_calls;
static DWORD routine_error, routine_bytes, routine_flags;
static LPWSAOVERLAPPED routine_ov;
static DWORD routine_thread;

static void CALLBACK routine(DWORD error, DWORD bytes, LPWSAOVERLAPPED ov, DWORD flags) {
    routine_calls++;
    routine_error = error;
    routine_bytes = bytes;
    routine_ov = ov;
    routine_flags = flags;
    routine_thread = GetCurrentThreadId();
}

static SOCKET peer;

static DWORD WINAPI late_send(LPVOID unused) {
    (void)unused;
    Sleep(100);
    WSABUF o = {4, "late"};
    DWORD n;
    WSASend(peer, &o, 1, &n, 0, 0, 0);
    return 0;
}

static void with_routine(void) {
    SOCKET c, s;
    pair(&c, &s);
    WSAOVERLAPPED ov;
    zero(&ov, sizeof ov);
    char buf[8];
    WSABUF in = {sizeof buf, buf};
    DWORD n = 0, flags = 0;
    peer = c;
    HANDLE t = CreateThread(0, 0, late_send, 0, 0, 0);
    expect_fail("routine pending", WSARecv(s, &in, 1, &n, &flags, &ov, routine), SOCKET_ERROR, WSA_IO_PENDING);
    expect("routine not yet", routine_calls, 0);
    DWORD start = GetTickCount();
    while (routine_calls == 0 && GetTickCount() - start < 5000)
        SleepEx(5000, TRUE);
    expect("routine calls", routine_calls, 1);
    expect("routine error", routine_error, 0);
    expect("routine bytes", routine_bytes, 4);
    expect("routine flags", routine_flags, 0);
    expect_true("routine overlapped", routine_ov == &ov);
    expect_true("routine thread", routine_thread == GetCurrentThreadId());
    expect_true("routine data", bytes_eq(buf, "late", 4));
    WaitForSingleObject(t, 5000);
    CloseHandle(t);
    closesocket(c);
    closesocket(s);
}

static void aborted(void) {
    SOCKET c, s;
    pair(&c, &s);
    WSAOVERLAPPED ov;
    zero(&ov, sizeof ov);
    ov.hEvent = WSACreateEvent();
    char buf[8];
    WSABUF in = {sizeof buf, buf};
    DWORD n = 0, flags = 0;
    expect_fail("abort pending", WSARecv(s, &in, 1, &n, &flags, &ov, 0), SOCKET_ERROR, WSA_IO_PENDING);
    Sleep(50);
    expect("abort close", closesocket(s), 0);
    expect("abort event", WaitForSingleObject(ov.hEvent, 5000), WAIT_OBJECT_0);
    // The socket is gone: WSAGetOverlappedResult on it is not asked here.
    observe_call("abort-internal", (long long)ov.Internal);
    WSACloseEvent(ov.hEvent);
    closesocket(c);
}

void entry(void) {
    WSADATA d;
    expect("WSAStartup", WSAStartup(MAKEWORD(2, 2), &d), 0);
    blocking();
    with_event();
    with_routine();
    aborted();
    expect("WSACleanup", WSACleanup(), 0);
    out(failures ? "m11_wsa_overlapped failed\n" : "m11_wsa_overlapped ok\n");
    ExitProcess(failures);
}
