// level: kernel32-only
// link: ws2_32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M9 Task 46 (D749): ws2_32 over host sockets, on loopback only.
//
// - WSAStartup: WSANOTINITIALISED before it and after the last WSACleanup,
//   version negotiation and WSADATA, a NULL WSADATA.
// - Byte order, inet_addr/inet_ntoa, inet_pton/inet_ntop round trips.
// - TCP echo with a server thread; UDP sendto/recvfrom, a connected UDP
//   socket and a truncated datagram (WSAEMSGSIZE).
// - Non-blocking connect: WSAEWOULDBLOCK, then writefds; a refused one:
//   exceptfds and SO_ERROR WSAECONNREFUSED; a blocking refused connect.
// - select: the timeout, {0, 0}, the empty-sets WSAEINVAL, a non-socket.
// - WSAPoll: flags, a skipped negative fd, POLLNVAL, an invalid flag.
// - WSAEventSelect: FD_ACCEPT, FD_WRITE, FD_READ re-enabled by recv,
//   FD_CLOSE, FD_CONNECT with WSAECONNREFUSED; FIONBIO 0 refused while
//   selected; the event calls and WSAWaitForMultipleEvents.
// - A blocking recv released by closesocket from another thread.
// - getaddrinfo/freeaddrinfo, GetAddrInfoW, getnameinfo/GetNameInfoW,
//   gethostbyname("localhost"), gethostname, gethostbyaddr.
// - Options: SO_RCVBUF, SO_REUSEADDR, TCP_NODELAY, IPV6_V6ONLY's default
//   (TRUE), SO_LINGER/SO_DONTLINGER, SO_TYPE, the errors; FIONBIO and
//   FIONREAD; WSAIoctl's interface list; WSADuplicateSocketW in-process.
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. Values D749 marks
// inferred, and values that depend on the host, are printed as
// "observe <name> <value>" lines instead, for the native run
// (.github/workflows/m9-winsock-windows.yml) to compare. IPv6 checks run
// only where the host has IPv6.
//
// Corrected to what Windows answered in the native run B8 (52152413497,
// docs/m11-evidence/typed/B8, D1441): a negative time limit of select, WSAPoll's
// count and an entry without a socket, the protocol of getaddrinfo's entries, a
// short buffer of getnameinfo. What Windows has and minwine has not, raw sockets,
// AF_UNIX, an SO_ERROR that stays and an FD_READ for data after data, is observed.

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

static void observe(const char *name, long long v) {
    out("observe ");
    out(name);
    out(" ");
    dec(v);
    out("\n");
}

static void observe_str(const char *name, const char *s) {
    out("observe ");
    out(name);
    out(" \"");
    out(s ? s : "(null)");
    out("\"\n");
}

static void zero(void *p, int n) {
    volatile char *c = (volatile char *)p;
    for (int i = 0; i < n; i++)
        c[i] = 0;
}

static int text_eq(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static int wtext_eq(const WCHAR *a, const WCHAR *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static int bytes_eq(const void *a, const void *b, int n) {
    const unsigned char *x = a, *y = b;
    for (int i = 0; i < n; i++)
        if (x[i] != y[i])
            return 0;
    return 1;
}

/// A call that must fail: its result and the error it set.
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

/// A call whose answer D749 marks inferred or a recorded limit: its
/// result and the error, for the native run to compare.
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

static void loopback(struct sockaddr_in *a, unsigned short port) {
    zero(a, sizeof *a);
    a->sin_family = AF_INET;
    a->sin_port = htons(port);
    a->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
}

/// A TCP socket listening on 127.0.0.1 and its port.
static SOCKET listener(unsigned short *port) {
    SOCKET l = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    struct sockaddr_in a;
    loopback(&a, 0);
    expect("listener bind", bind(l, (struct sockaddr *)&a, sizeof a), 0);
    expect("listener listen", listen(l, 5), 0);
    int len = sizeof a;
    expect("listener getsockname", getsockname(l, (struct sockaddr *)&a, &len), 0);
    expect("listener getsockname len", len, sizeof a);
    *port = ntohs(a.sin_port);
    return l;
}

/// A port nobody listens on: bound, read, closed.
static unsigned short free_port(void) {
    unsigned short port;
    SOCKET l = listener(&port);
    closesocket(l);
    return port;
}

/// A connected TCP pair over loopback: `*client` and `*server`.
static void pair(SOCKET *client, SOCKET *server) {
    unsigned short port;
    SOCKET l = listener(&port);
    SOCKET c = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in a;
    loopback(&a, port);
    expect("pair connect", connect(c, (struct sockaddr *)&a, sizeof a), 0);
    struct sockaddr_in peer;
    int len = sizeof peer;
    SOCKET s = accept(l, (struct sockaddr *)&peer, &len);
    expect_true("pair accept", s != INVALID_SOCKET);
    expect("pair accept len", len, sizeof peer);
    expect("pair accept family", peer.sin_family, AF_INET);
    expect("pair accept addr", peer.sin_addr.s_addr, htonl(INADDR_LOOPBACK));
    closesocket(l);
    *client = c;
    *server = s;
}

static void startup(void) {
    expect_fail("socket before WSAStartup", socket(AF_INET, SOCK_STREAM, 0) == INVALID_SOCKET, 1,
                WSANOTINITIALISED);
    expect_fail("WSACleanup before WSAStartup", WSACleanup(), SOCKET_ERROR, WSANOTINITIALISED);
    WSADATA d;
    expect("WSAStartup NULL", WSAStartup(MAKEWORD(2, 2), 0), WSAEFAULT);
    zero(&d, sizeof d);
    expect("WSAStartup 0.0", WSAStartup(MAKEWORD(0, 0), &d), WSAVERNOTSUPPORTED);
    expect("WSAStartup 0.0 high", d.wHighVersion, MAKEWORD(2, 2));
    observe("wsadata-0.0-version", d.wVersion);
    expect("WSAStartup 1.1", WSAStartup(MAKEWORD(1, 1), &d), 0);
    expect("WSAStartup 1.1 version", d.wVersion, MAKEWORD(1, 1));
    expect("WSAStartup 3.0", WSAStartup(MAKEWORD(3, 0), &d), 0);
    expect("WSAStartup 3.0 version", d.wVersion, MAKEWORD(2, 2));
    zero(&d, sizeof d);
    expect("WSAStartup 2.2", WSAStartup(MAKEWORD(2, 2), &d), 0);
    expect("WSAStartup 2.2 version", d.wVersion, MAKEWORD(2, 2));
    expect("WSAStartup 2.2 high", d.wHighVersion, MAKEWORD(2, 2));
    expect("WSADATA iMaxSockets", d.iMaxSockets, 0);
    expect("WSADATA iMaxUdpDg", d.iMaxUdpDg, 0);
    expect_true("WSADATA lpVendorInfo", d.lpVendorInfo == 0);
    observe_str("wsadata-description", d.szDescription);
    observe_str("wsadata-status", d.szSystemStatus);
    expect("WSADATA size", sizeof d, sizeof(void *) == 8 ? 408 : 400);
    // Three started: two WSACleanup calls leave one.
    expect("WSACleanup 1", WSACleanup(), 0);
    expect("WSACleanup 2", WSACleanup(), 0);
    WSASetLastError(1234);
    expect("WSAGetLastError", WSAGetLastError(), 1234);
    expect("GetLastError is WSAGetLastError", GetLastError(), 1234);
}

static void text(void) {
    expect("htonl", htonl(0x01020304), 0x04030201);
    expect("ntohl", ntohl(0x04030201), 0x01020304);
    expect("htons", htons(0x0102), 0x0201);
    expect("ntohs", ntohs(0x0201), 0x0102);
    expect("inet_addr dotted", inet_addr("127.0.0.1"), htonl(0x7F000001));
    expect("inet_addr three parts", inet_addr("10.1.258"), htonl(0x0A010102));
    expect("inet_addr hex", inet_addr("0x7f.1"), htonl(0x7F000001));
    expect("inet_addr bad", inet_addr("1.2.3.4.5"), INADDR_NONE);
    expect("inet_addr empty", inet_addr(""), INADDR_NONE);
    expect("inet_addr text", inet_addr("localhost"), INADDR_NONE);
    struct in_addr in;
    in.s_addr = htonl(0xC0A80102);
    expect_true("inet_ntoa", text_eq(inet_ntoa(in), "192.168.1.2"));
    unsigned char v4[4], v6[16];
    expect("inet_pton v4", inet_pton(AF_INET, "10.20.30.40", v4), 1);
    expect_true("inet_pton v4 bytes", v4[0] == 10 && v4[1] == 20 && v4[2] == 30 && v4[3] == 40);
    expect("inet_pton v4 bad", inet_pton(AF_INET, "10.20.30", v4), 0);
    expect("inet_pton v6", inet_pton(AF_INET6, "fe80::1:2", v6), 1);
    expect_true("inet_pton v6 bytes", v6[0] == 0xfe && v6[1] == 0x80 && v6[13] == 1 && v6[15] == 2);
    expect_fail("inet_pton family", inet_pton(AF_UNIX, "x", v6), -1, WSAEAFNOSUPPORT);
    char buf[64];
    expect_true("inet_ntop v6", inet_ntop(AF_INET6, v6, buf, sizeof buf) == buf && text_eq(buf, "fe80::1:2"));
    expect("inet_pton mapped", inet_pton(AF_INET6, "::ffff:1.2.3.4", v6), 1);
    expect_true("inet_ntop mapped", inet_ntop(AF_INET6, v6, buf, sizeof buf) && text_eq(buf, "::ffff:1.2.3.4"));
    expect("inet_pton loopback", inet_pton(AF_INET6, "::1", v6), 1);
    expect_true("inet_ntop loopback", inet_ntop(AF_INET6, v6, buf, sizeof buf) && text_eq(buf, "::1"));
    expect_true("inet_ntop v4", inet_ntop(AF_INET, v4, buf, sizeof buf) && text_eq(buf, "10.20.30.40"));
    const char *r = inet_ntop(AF_INET, v4, buf, 4);
    int e = WSAGetLastError();
    expect_true("inet_ntop small", r == 0);
    observe("inet_ntop-small-error", e);
}

static DWORD WINAPI echo_server(LPVOID p) {
    SOCKET l = (SOCKET)p;
    SOCKET s = accept(l, 0, 0);
    char b[16];
    int n = 0;
    while (n < 4) {
        int r = recv(s, b + n, 4 - n, 0);
        if (r <= 0)
            break;
        n += r;
    }
    send(s, b, n, 0);
    closesocket(s);
    return n;
}

static void tcp_echo(void) {
    unsigned short port;
    SOCKET l = listener(&port);
    HANDLE t = CreateThread(0, 0, echo_server, (LPVOID)l, 0, 0);
    SOCKET c = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    struct sockaddr_in a;
    loopback(&a, port);
    expect("echo connect", connect(c, (struct sockaddr *)&a, sizeof a), 0);
    expect_fail("echo connect again", connect(c, (struct sockaddr *)&a, sizeof a), SOCKET_ERROR, WSAEISCONN);
    expect("echo send", send(c, "ping", 4, 0), 4);
    char b[8];
    int n = 0;
    while (n < 4) {
        int r = recv(c, b + n, 4 - n, 0);
        if (r <= 0)
            break;
        n += r;
    }
    expect("echo recv", n, 4);
    expect_true("echo data", bytes_eq(b, "ping", 4));
    expect("echo end", recv(c, b, sizeof b, 0), 0);
    struct sockaddr_in peer;
    int len = sizeof peer;
    expect("echo getpeername", getpeername(c, (struct sockaddr *)&peer, &len), 0);
    expect("echo getpeername port", ntohs(peer.sin_port), port);
    len = 4;
    expect_fail("echo getpeername short", getpeername(c, (struct sockaddr *)&peer, &len), SOCKET_ERROR, WSAEFAULT);
    expect("echo server wait", WaitForSingleObject(t, 10000), WAIT_OBJECT_0);
    DWORD code = 0;
    GetExitCodeThread(t, &code);
    expect("echo server got", code, 4);
    CloseHandle(t);
    expect("echo shutdown", shutdown(c, SD_SEND), 0);
    expect_fail("echo shutdown how", shutdown(c, 7), SOCKET_ERROR, WSAEINVAL);
    expect("echo closesocket", closesocket(c), 0);
    expect_fail("echo closesocket twice", closesocket(c), SOCKET_ERROR, WSAENOTSOCK);
    closesocket(l);
    SOCKET u = socket(AF_INET, SOCK_STREAM, 0);
    expect_fail("recv unconnected", recv(u, b, 4, 0), SOCKET_ERROR, WSAENOTCONN);
    len = sizeof peer;
    expect_fail("getsockname unbound", getsockname(u, (struct sockaddr *)&peer, &len), SOCKET_ERROR, WSAEINVAL);
    expect_fail("listen unbound", listen(u, 1), SOCKET_ERROR, WSAEINVAL);
    closesocket(u);
    observe_call("socket-raw", socket(AF_INET, SOCK_RAW, 0) == INVALID_SOCKET);
    observe_call("socket-unix", socket(AF_UNIX, SOCK_STREAM, 0) == INVALID_SOCKET);
    expect_fail("socket family", socket(77, SOCK_STREAM, 0) == INVALID_SOCKET, 1, WSAEAFNOSUPPORT);
    observe_call("socket-stream-udp", socket(AF_INET, SOCK_STREAM, IPPROTO_UDP) == INVALID_SOCKET);
}

static void udp(void) {
    SOCKET a = socket(AF_INET, SOCK_DGRAM, 0), b = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    struct sockaddr_in at, bt;
    loopback(&at, 0);
    loopback(&bt, 0);
    expect("udp bind a", bind(a, (struct sockaddr *)&at, sizeof at), 0);
    expect("udp bind b", bind(b, (struct sockaddr *)&bt, sizeof bt), 0);
    int len = sizeof at;
    getsockname(a, (struct sockaddr *)&at, &len);
    len = sizeof bt;
    getsockname(b, (struct sockaddr *)&bt, &len);
    expect_fail("udp send unconnected", send(b, "x", 1, 0), SOCKET_ERROR, WSAENOTCONN);
    expect("udp sendto", sendto(b, "0123456789", 10, 0, (struct sockaddr *)&at, sizeof at), 10);
    unsigned long n = 0;
    Sleep(50);
    expect("udp FIONREAD", ioctlsocket(a, FIONREAD, &n), 0);
    observe("udp-fionread", n);
    char buf[16];
    struct sockaddr_in from;
    len = sizeof from;
    expect_fail("udp recvfrom short", recvfrom(a, buf, 4, 0, (struct sockaddr *)&from, &len), SOCKET_ERROR,
                WSAEMSGSIZE);
    expect_true("udp short data", bytes_eq(buf, "0123", 4));
    expect("udp from len", len, sizeof from);
    expect("udp from port", from.sin_port, bt.sin_port);
    // A connected datagram socket: send and recv with its peer.
    expect("udp connect", connect(b, (struct sockaddr *)&at, sizeof at), 0);
    expect("udp send connected", send(b, "abc", 3, 0), 3);
    len = sizeof from;
    expect("udp recvfrom", recvfrom(a, buf, sizeof buf, 0, (struct sockaddr *)&from, &len), 3);
    expect("udp reply", sendto(a, "xyz", 3, 0, (struct sockaddr *)&bt, sizeof bt), 3);
    expect("udp recv connected", recv(b, buf, sizeof buf, 0), 3);
    expect_true("udp recv data", bytes_eq(buf, "xyz", 3));
    // Non-blocking with nothing queued.
    unsigned long on = 1;
    expect("udp FIONBIO", ioctlsocket(a, FIONBIO, &on), 0);
    expect_fail("udp would block", recv(a, buf, sizeof buf, 0), SOCKET_ERROR, WSAEWOULDBLOCK);
    observe_call("ioctlsocket-unknown", ioctlsocket(a, 0x12345, &on));
    int type = 0, tlen = sizeof type;
    expect("udp SO_TYPE", getsockopt(a, SOL_SOCKET, SO_TYPE, (char *)&type, &tlen), 0);
    expect("udp SO_TYPE value", type, SOCK_DGRAM);
    closesocket(a);
    closesocket(b);
}

static ULONGLONG now(void) {
    return GetTickCount64();
}

static void connects(void) {
    // Non-blocking connect to a listener: WSAEWOULDBLOCK, then writable.
    unsigned short port;
    SOCKET l = listener(&port);
    SOCKET c = socket(AF_INET, SOCK_STREAM, 0);
    unsigned long on = 1;
    ioctlsocket(c, FIONBIO, &on);
    struct sockaddr_in a;
    loopback(&a, port);
    int r = connect(c, (struct sockaddr *)&a, sizeof a);
    int e = WSAGetLastError();
    expect_true("nb connect pending", r == 0 || e == WSAEWOULDBLOCK);
    fd_set w, x;
    FD_ZERO(&w);
    FD_ZERO(&x);
    FD_SET(c, &w);
    FD_SET(c, &x);
    struct timeval tv = {5, 0};
    expect("nb connect select", select(0, 0, &w, &x, &tv), 1);
    expect_true("nb connect writable", FD_ISSET(c, &w));
    expect("nb connect not exception", x.fd_count, 0);
    int err = -1, elen = sizeof err;
    expect("nb connect SO_ERROR", getsockopt(c, SOL_SOCKET, SO_ERROR, (char *)&err, &elen), 0);
    expect("nb connect SO_ERROR value", err, 0);
    expect_fail("nb connect again", connect(c, (struct sockaddr *)&a, sizeof a), SOCKET_ERROR, WSAEISCONN);
    SOCKET s = accept(l, 0, 0);
    expect_true("nb accept", s != INVALID_SOCKET);
    closesocket(s);
    closesocket(c);
    closesocket(l);

    // Refused: exceptfds, not writefds; SO_ERROR WSAECONNREFUSED.
    loopback(&a, free_port());
    c = socket(AF_INET, SOCK_STREAM, 0);
    ioctlsocket(c, FIONBIO, &on);
    r = connect(c, (struct sockaddr *)&a, sizeof a);
    e = WSAGetLastError();
    expect_true("refused pending", r == SOCKET_ERROR && e == WSAEWOULDBLOCK);
    FD_ZERO(&w);
    FD_ZERO(&x);
    FD_SET(c, &w);
    FD_SET(c, &x);
    tv.tv_sec = 5;
    expect("refused select", select(0, 0, &w, &x, &tv), 1);
    expect("refused not writable", w.fd_count, 0);
    expect_true("refused exception", FD_ISSET(c, &x));
    err = -1;
    expect("refused SO_ERROR", getsockopt(c, SOL_SOCKET, SO_ERROR, (char *)&err, &elen), 0);
    expect("refused SO_ERROR value", err, WSAECONNREFUSED);
    getsockopt(c, SOL_SOCKET, SO_ERROR, (char *)&err, &elen);
    observe("refused-SO_ERROR-again", err);
    closesocket(c);

    // Refused, as WSAPoll sees it.
    c = socket(AF_INET, SOCK_STREAM, 0);
    ioctlsocket(c, FIONBIO, &on);
    connect(c, (struct sockaddr *)&a, sizeof a);
    WSAPOLLFD p;
    p.fd = c;
    p.events = POLLWRNORM;
    p.revents = 0;
    expect("refused WSAPoll", WSAPoll(&p, 1, 5000), 1);
    observe("refused-wsapoll-revents", p.revents);
    closesocket(c);

    // Blocking: the error at once.
    c = socket(AF_INET, SOCK_STREAM, 0);
    expect_fail("blocking refused", connect(c, (struct sockaddr *)&a, sizeof a), SOCKET_ERROR, WSAECONNREFUSED);
    closesocket(c);

    // WSAConnect with no connection data and no QoS: connect (D979).
    c = socket(AF_INET, SOCK_STREAM, 0);
    expect_fail("WSAConnect refused", WSAConnect(c, (struct sockaddr *)&a, sizeof a, 0, 0, 0, 0), SOCKET_ERROR,
                WSAECONNREFUSED);
    closesocket(c);
    l = listener(&port);
    loopback(&a, port);
    c = socket(AF_INET, SOCK_STREAM, 0);
    expect("WSAConnect", WSAConnect(c, (struct sockaddr *)&a, sizeof a, 0, 0, 0, 0), 0);
    s = accept(l, 0, 0);
    expect_true("WSAConnect accepted", s != INVALID_SOCKET);
    closesocket(s);
    closesocket(c);
    closesocket(l);
}

static void selects(void) {
    struct timeval tv = {0, 0};
    expect_fail("select no sets", select(0, 0, 0, 0, &tv), SOCKET_ERROR, WSAEINVAL);
    fd_set rd;
    FD_ZERO(&rd);
    expect_fail("select empty sets", select(0, &rd, 0, 0, &tv), SOCKET_ERROR, WSAEINVAL);
    SOCKET u = socket(AF_INET, SOCK_DGRAM, 0);
    struct sockaddr_in a;
    loopback(&a, 0);
    bind(u, (struct sockaddr *)&a, sizeof a);
    int len = sizeof a;
    getsockname(u, (struct sockaddr *)&a, &len);
    FD_SET(u, &rd);
    expect("select poll", select(0, &rd, 0, 0, &tv), 0);
    expect("select poll cleared", rd.fd_count, 0);
    FD_SET(u, &rd);
    tv.tv_usec = 150000;
    ULONGLONG t0 = now();
    expect("select timeout", select(0, &rd, 0, 0, &tv), 0);
    ULONGLONG dt = now() - t0;
    expect_true("select waited", dt >= 120);
    observe("select-150ms-took", dt);
    tv.tv_usec = -1;
    FD_SET(u, &rd);
    expect("select negative", select(0, &rd, 0, 0, &tv), 0);
    tv.tv_usec = 0;
    fd_set bad;
    FD_ZERO(&bad);
    HANDLE ev = CreateEventW(0, TRUE, FALSE, 0);
    FD_SET((SOCKET)ev, &bad);
    expect_fail("select non-socket", select(0, &bad, 0, 0, &tv), SOCKET_ERROR, WSAENOTSOCK);
    // Readable and writable at once, both counted.
    SOCKET s = socket(AF_INET, SOCK_DGRAM, 0);
    sendto(s, "hi", 2, 0, (struct sockaddr *)&a, sizeof a);
    fd_set wr;
    FD_ZERO(&rd);
    FD_ZERO(&wr);
    FD_SET(u, &rd);
    FD_SET(u, &wr);
    tv.tv_sec = 5;
    expect("select both", select(0, &rd, &wr, 0, &tv), 2);
    expect_true("select FD_ISSET read", FD_ISSET(u, &rd));
    expect_true("__WSAFDIsSet", __WSAFDIsSet(u, &wr));

    // WSAPoll.
    WSAPOLLFD p[3];
    p[0].fd = u;
    p[0].events = POLLRDNORM | POLLWRNORM;
    p[0].revents = 0x7777;
    p[1].fd = INVALID_SOCKET;
    p[1].events = POLLRDNORM;
    p[1].revents = 0x7777;
    p[2].fd = (SOCKET)ev;
    p[2].events = POLLRDNORM;
    p[2].revents = 0;
    // Those that are no socket do not count.
    expect("WSAPoll", WSAPoll(p, 3, 1000), 1);
    expect("WSAPoll revents", p[0].revents, POLLRDNORM | POLLWRNORM);
    expect("WSAPoll no socket", p[1].revents, POLLNVAL);
    expect("WSAPoll nval", p[2].revents, POLLNVAL);
    p[0].events = POLLIN;
    expect("WSAPoll POLLIN", WSAPoll(p, 1, 0), 1);
    expect("WSAPoll POLLIN revents", p[0].revents, POLLRDNORM);
    p[0].events = POLLERR;
    expect_fail("WSAPoll bad events", WSAPoll(p, 1, 0), SOCKET_ERROR, WSAEINVAL);
    char b[4];
    recv(u, b, sizeof b, 0);
    p[0].events = POLLRDNORM;
    t0 = now();
    expect("WSAPoll timeout", WSAPoll(p, 1, 100), 0);
    expect_true("WSAPoll waited", now() - t0 >= 80);
    CloseHandle(ev);
    closesocket(s);
    closesocket(u);
}

static void events(void) {
    unsigned short port;
    SOCKET l = listener(&port);
    WSAEVENT ev = WSACreateEvent();
    expect_true("WSACreateEvent", ev != WSA_INVALID_EVENT);
    expect("WSAEventSelect accept", WSAEventSelect(l, ev, FD_ACCEPT), 0);
    unsigned long off = 0;
    expect_fail("FIONBIO 0 while selected", ioctlsocket(l, FIONBIO, &off), SOCKET_ERROR, WSAEINVAL);
    SOCKET c = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in a;
    loopback(&a, port);
    expect("events connect", connect(c, (struct sockaddr *)&a, sizeof a), 0);
    expect("events accept wait", WSAWaitForMultipleEvents(1, &ev, FALSE, 5000, FALSE), WSA_WAIT_EVENT_0);
    WSANETWORKEVENTS ne;
    expect("enum accept", WSAEnumNetworkEvents(l, ev, &ne), 0);
    expect("enum accept events", ne.lNetworkEvents, FD_ACCEPT);
    expect("enum accept error", ne.iErrorCode[FD_ACCEPT_BIT], 0);
    expect("enum resets event", WSAWaitForMultipleEvents(1, &ev, FALSE, 0, FALSE), WSA_WAIT_TIMEOUT);
    SOCKET s = accept(l, 0, 0);
    expect_true("events accept", s != INVALID_SOCKET);
    // The accepted socket has the listener's selection (Learn); take its own.
    WSAEVENT sev = WSACreateEvent();
    expect("WSAEventSelect read", WSAEventSelect(s, sev, FD_READ | FD_WRITE | FD_CLOSE), 0);
    expect("first write wait", WSAWaitForMultipleEvents(1, &sev, FALSE, 5000, FALSE), WSA_WAIT_EVENT_0);
    expect("enum write", WSAEnumNetworkEvents(s, sev, &ne), 0);
    expect_true("enum write events", ne.lNetworkEvents & FD_WRITE);
    send(c, "abcdef", 6, 0);
    expect("read wait", WSAWaitForMultipleEvents(1, &sev, FALSE, 5000, FALSE), WSA_WAIT_EVENT_0);
    expect("enum read", WSAEnumNetworkEvents(s, sev, &ne), 0);
    expect("enum read events", ne.lNetworkEvents, FD_READ);
    // Learn has FD_READ wait for recv; Windows sets the event for more data too.
    send(c, "gh", 2, 0);
    observe("read-reposted-for-data", WSAWaitForMultipleEvents(1, &sev, FALSE, 200, FALSE));
    char b[16];
    expect("events recv part", recv(s, b, 3, 0), 3);
    expect("read reposted", WSAWaitForMultipleEvents(1, &sev, FALSE, 5000, FALSE), WSA_WAIT_EVENT_0);
    expect("enum read again", WSAEnumNetworkEvents(s, sev, &ne), 0);
    expect("enum read again events", ne.lNetworkEvents, FD_READ);
    expect("events recv rest", recv(s, b, sizeof b, 0), 5);
    // The peer's close, once the data is drained.
    closesocket(c);
    int got_close = 0;
    for (int i = 0; i < 10 && !got_close; i++) {
        if (WSAWaitForMultipleEvents(1, &sev, FALSE, 1000, FALSE) != WSA_WAIT_EVENT_0)
            continue;
        WSAEnumNetworkEvents(s, sev, &ne);
        if (ne.lNetworkEvents & FD_CLOSE) {
            got_close = 1;
            expect("enum close error", ne.iErrorCode[FD_CLOSE_BIT], 0);
        }
        if (ne.lNetworkEvents & FD_READ)
            recv(s, b, sizeof b, 0);
    }
    expect_true("enum close", got_close);
    expect("events recv end", recv(s, b, sizeof b, 0), 0);
    closesocket(s);
    closesocket(l);

    // FD_CONNECT with WSAECONNREFUSED in its slot.
    loopback(&a, free_port());
    c = socket(AF_INET, SOCK_STREAM, 0);
    expect("WSAEventSelect connect", WSAEventSelect(c, ev, FD_CONNECT), 0);
    expect_fail("events connect pending", connect(c, (struct sockaddr *)&a, sizeof a), SOCKET_ERROR, WSAEWOULDBLOCK);
    expect("connect event", WSAWaitForMultipleEvents(1, &ev, FALSE, 5000, FALSE), WSA_WAIT_EVENT_0);
    expect("enum connect", WSAEnumNetworkEvents(c, 0, &ne), 0);
    expect("enum connect events", ne.lNetworkEvents, FD_CONNECT);
    expect("enum connect error", ne.iErrorCode[FD_CONNECT_BIT], WSAECONNREFUSED);
    expect("WSAEventSelect cancel", WSAEventSelect(c, 0, 0), 0);
    expect_fail("WSAEventSelect NULL event", WSAEventSelect(c, 0, FD_READ), SOCKET_ERROR, WSAEINVAL);
    closesocket(c);

    // The event calls.
    expect("WSAResetEvent", WSAResetEvent(ev), TRUE);
    expect("WSASetEvent", WSASetEvent(ev), TRUE);
    WSAEVENT both[2] = {sev, ev};
    expect("wait any", WSAWaitForMultipleEvents(2, both, FALSE, 0, FALSE), WSA_WAIT_EVENT_0 + 1);
    expect("wait all", WSAWaitForMultipleEvents(2, both, TRUE, 0, FALSE), WSA_WAIT_TIMEOUT);
    expect_fail("wait zero", WSAWaitForMultipleEvents(0, both, FALSE, 0, FALSE), WSA_WAIT_FAILED,
                WSA_INVALID_PARAMETER);
    expect("WSACloseEvent", WSACloseEvent(sev), TRUE);
    expect_fail("WSASetEvent closed", WSASetEvent(sev), FALSE, WSA_INVALID_HANDLE);
    WSACloseEvent(ev);
}

static SOCKET blocked;
static int blocked_result, blocked_error;

static DWORD WINAPI blocked_recv(LPVOID unused) {
    (void)unused;
    char b[8];
    blocked_result = recv(blocked, b, sizeof b, 0);
    blocked_error = WSAGetLastError();
    return 0;
}

static void close_wakes(void) {
    SOCKET c, s;
    pair(&c, &s);
    blocked = s;
    HANDLE t = CreateThread(0, 0, blocked_recv, 0, 0, 0);
    Sleep(200);
    expect("still blocked", WaitForSingleObject(t, 0), WAIT_TIMEOUT);
    expect("close blocked", closesocket(s), 0);
    expect("woken", WaitForSingleObject(t, 5000), WAIT_OBJECT_0);
    expect("woken result", blocked_result, SOCKET_ERROR);
    observe("woken-error", blocked_error);
    CloseHandle(t);
    closesocket(c);
}

static void resolver(void) {
    struct addrinfo hints, *res = 0;
    zero(&hints, sizeof hints);
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    expect("getaddrinfo localhost", getaddrinfo("localhost", "80", &hints, &res), 0);
    if (res) {
        expect("ai family", res->ai_family, AF_INET);
        expect("ai socktype", res->ai_socktype, SOCK_STREAM);
        // As the hints have it.
        expect("ai protocol", res->ai_protocol, 0);
        expect("ai addrlen", res->ai_addrlen, sizeof(struct sockaddr_in));
        struct sockaddr_in *sa = (struct sockaddr_in *)res->ai_addr;
        expect("ai addr", sa->sin_addr.s_addr, htonl(INADDR_LOOPBACK));
        expect("ai port", ntohs(sa->sin_port), 80);
        expect_true("ai canonname", res->ai_canonname == 0);
        freeaddrinfo(res);
    }
    res = 0;
    hints.ai_flags = AI_NUMERICHOST | AI_CANONNAME;
    hints.ai_socktype = 0;
    expect("getaddrinfo numeric", getaddrinfo("127.0.0.1", 0, &hints, &res), 0);
    int count = 0;
    for (struct addrinfo *p = res; p; p = p->ai_next)
        count++;
    observe("getaddrinfo-numeric-any-type-count", count);
    if (res) {
        observe_str("numeric-canonname", res->ai_canonname);
        freeaddrinfo(res);
    }
    res = 0;
    hints.ai_flags = AI_PASSIVE;
    hints.ai_socktype = SOCK_DGRAM;
    expect("getaddrinfo passive", getaddrinfo(0, "8080", &hints, &res), 0);
    if (res) {
        struct sockaddr_in *sa = (struct sockaddr_in *)res->ai_addr;
        expect("passive addr", sa->sin_addr.s_addr, 0);
        expect("passive port", ntohs(sa->sin_port), 8080);
        expect("passive protocol", res->ai_protocol, 0);
        freeaddrinfo(res);
    }
    // AI_RETURN_PREFERRED_NAMES, which only GetAddrInfoEx knows.
    hints.ai_flags = 0x10000;
    res = 0;
    int r = getaddrinfo("localhost", 0, &hints, &res);
    observe("getaddrinfo-flag-0x10000", r);
    if (r == 0)
        freeaddrinfo(res);
    hints.ai_flags = 0;
    hints.ai_next = &hints;
    expect("getaddrinfo hints next", getaddrinfo("localhost", 0, &hints, &res), WSANO_RECOVERY);
    hints.ai_next = 0;
    expect("getaddrinfo nothing", getaddrinfo(0, 0, &hints, &res), WSAHOST_NOT_FOUND);
    expect("getaddrinfo nothing error", WSAGetLastError(), WSAHOST_NOT_FOUND);
    hints.ai_family = AF_UNIX;
    expect("getaddrinfo family", getaddrinfo("localhost", 0, &hints, &res), WSAEAFNOSUPPORT);
    hints.ai_family = AF_INET;
    hints.ai_flags = AI_NUMERICHOST;
    expect("getaddrinfo not numeric", getaddrinfo("localhost", 0, &hints, &res), WSAHOST_NOT_FOUND);

    ADDRINFOW wh, *wres = 0;
    zero(&wh, sizeof wh);
    wh.ai_family = AF_INET;
    wh.ai_socktype = SOCK_STREAM;
    wh.ai_flags = AI_CANONNAME;
    expect("GetAddrInfoW", GetAddrInfoW(L"127.0.0.1", L"443", &wh, &wres), 0);
    if (wres) {
        expect("GetAddrInfoW port", ntohs(((struct sockaddr_in *)wres->ai_addr)->sin_port), 443);
        observe("GetAddrInfoW-numeric-canonname", wres->ai_canonname && wtext_eq(wres->ai_canonname, L"127.0.0.1"));
        FreeAddrInfoW(wres);
    }

    struct sockaddr_in sa;
    loopback(&sa, 80);
    char host[NI_MAXHOST], serv[NI_MAXSERV];
    expect("getnameinfo numeric",
           getnameinfo((struct sockaddr *)&sa, sizeof sa, host, sizeof host, serv, sizeof serv,
                       NI_NUMERICHOST | NI_NUMERICSERV),
           0);
    expect_true("getnameinfo host", text_eq(host, "127.0.0.1"));
    expect_true("getnameinfo serv", text_eq(serv, "80"));
    expect("getnameinfo short",
           getnameinfo((struct sockaddr *)&sa, sizeof sa, host, 4, 0, 0, NI_NUMERICHOST),
           ERROR_INSUFFICIENT_BUFFER);
    observe("getnameinfo-flag-0x100", getnameinfo((struct sockaddr *)&sa, sizeof sa, host, sizeof host, 0, 0, 0x100));
    expect("getnameinfo short sockaddr",
           getnameinfo((struct sockaddr *)&sa, 8, host, sizeof host, 0, 0, NI_NUMERICHOST), WSAEFAULT);
    WCHAR whost[64], wserv[16];
    expect("GetNameInfoW",
           GetNameInfoW((struct sockaddr *)&sa, sizeof sa, whost, 64, wserv, 16, NI_NUMERICHOST | NI_NUMERICSERV), 0);
    expect_true("GetNameInfoW host", wtext_eq(whost, L"127.0.0.1"));
    expect_true("GetNameInfoW serv", wtext_eq(wserv, L"80"));

    struct hostent *h = gethostbyname("localhost");
    expect_true("gethostbyname localhost", h != 0);
    if (h) {
        expect("hostent addrtype", h->h_addrtype, AF_INET);
        expect("hostent length", h->h_length, 4);
        expect_true("hostent first", h->h_addr_list[0] && bytes_eq(h->h_addr_list[0], "\x7f\0\0\x01", 4));
        expect_true("hostent aliases", h->h_aliases && h->h_aliases[0] == 0);
        observe_str("hostent-name", h->h_name);
    }
    char name[64];
    expect("gethostname", gethostname(name, sizeof name), 0);
    observe_str("gethostname", name);
    expect_fail("gethostname short", gethostname(name, 2), SOCKET_ERROR, WSAEFAULT);
    h = gethostbyname(name);
    expect_true("gethostbyname own name", h != 0);
    if (h)
        expect("own name addrtype", h->h_addrtype, AF_INET);
    unsigned char lo[4] = {127, 0, 0, 1};
    h = gethostbyaddr((const char *)lo, 4, AF_INET);
    observe_str("gethostbyaddr-127.0.0.1", h ? h->h_name : 0);
    observe("gethostbyaddr-unix", gethostbyaddr((const char *)lo, 4, AF_UNIX) == 0);
}

static void options(void) {
    SOCKET t = socket(AF_INET, SOCK_STREAM, 0);
    int v = 65536, got = 0, len = sizeof got;
    expect("SO_RCVBUF set", setsockopt(t, SOL_SOCKET, SO_RCVBUF, (char *)&v, sizeof v), 0);
    expect("SO_RCVBUF get", getsockopt(t, SOL_SOCKET, SO_RCVBUF, (char *)&got, &len), 0);
    expect("SO_RCVBUF value", got, 65536);
    v = 1;
    expect("SO_REUSEADDR set", setsockopt(t, SOL_SOCKET, SO_REUSEADDR, (char *)&v, sizeof v), 0);
    got = 0;
    getsockopt(t, SOL_SOCKET, SO_REUSEADDR, (char *)&got, &len);
    expect("SO_REUSEADDR value", got, 1);
    expect("TCP_NODELAY set", setsockopt(t, IPPROTO_TCP, TCP_NODELAY, (char *)&v, sizeof v), 0);
    got = 0;
    getsockopt(t, IPPROTO_TCP, TCP_NODELAY, (char *)&got, &len);
    expect("TCP_NODELAY value", got, 1);
    char one = 1;
    expect("TCP_NODELAY char", setsockopt(t, IPPROTO_TCP, TCP_NODELAY, &one, 1), 0);
    struct linger lg = {1, 5};
    expect("SO_LINGER set", setsockopt(t, SOL_SOCKET, SO_LINGER, (char *)&lg, sizeof lg), 0);
    lg.l_onoff = 0;
    lg.l_linger = 0;
    len = sizeof lg;
    expect("SO_LINGER get", getsockopt(t, SOL_SOCKET, SO_LINGER, (char *)&lg, &len), 0);
    expect("SO_LINGER onoff", lg.l_onoff, 1);
    expect("SO_LINGER linger", lg.l_linger, 5);
    len = sizeof got;
    getsockopt(t, SOL_SOCKET, SO_DONTLINGER, (char *)&got, &len);
    expect("SO_DONTLINGER value", got, 0);
    len = 2;
    expect_fail("getsockopt short", getsockopt(t, SOL_SOCKET, SO_RCVBUF, (char *)&got, &len), SOCKET_ERROR,
                WSAEFAULT);
    len = sizeof got;
    expect_fail("getsockopt unknown", getsockopt(t, SOL_SOCKET, 0x7777, (char *)&got, &len), SOCKET_ERROR,
                WSAENOPROTOOPT);
    // It said that there is nothing.
    expect("getsockopt unknown len", len, 0);
    len = sizeof got;
    v = 3000;
    expect("SO_RCVTIMEO set", setsockopt(t, SOL_SOCKET, SO_RCVTIMEO, (char *)&v, sizeof v), 0);
    got = 0;
    getsockopt(t, SOL_SOCKET, SO_RCVTIMEO, (char *)&got, &len);
    expect("SO_RCVTIMEO value", got, 3000);
    int r = setsockopt(t, IPPROTO_IPV6, IPV6_V6ONLY, (char *)&v, sizeof v);
    observe("ipv6-option-on-v4-socket", r == 0 ? 0 : WSAGetLastError());
    closesocket(t);
    SOCKET u = socket(AF_INET, SOCK_DGRAM, 0);
    r = setsockopt(u, IPPROTO_TCP, TCP_NODELAY, (char *)&v, sizeof v);
    observe("tcp-option-on-udp-socket", r == 0 ? 0 : WSAGetLastError());
    expect_fail("setsockopt non-socket", setsockopt(0x7770, SOL_SOCKET, SO_RCVBUF, (char *)&v, sizeof v),
                SOCKET_ERROR, WSAENOTSOCK);
    closesocket(u);

    SOCKET six = socket(AF_INET6, SOCK_STREAM, 0);
    if (six == INVALID_SOCKET) {
        observe("ipv6-unavailable", WSAGetLastError());
        return;
    }
    got = 0;
    len = sizeof got;
    expect("IPV6_V6ONLY get", getsockopt(six, IPPROTO_IPV6, IPV6_V6ONLY, (char *)&got, &len), 0);
    expect("IPV6_V6ONLY default", got, 1);
    struct sockaddr_in6 a6;
    zero(&a6, sizeof a6);
    a6.sin6_family = AF_INET6;
    a6.sin6_addr.s6_addr[15] = 1;
    expect("v6 bind", bind(six, (struct sockaddr *)&a6, sizeof a6), 0);
    len = sizeof a6;
    expect("v6 getsockname", getsockname(six, (struct sockaddr *)&a6, &len), 0);
    expect("v6 getsockname len", len, sizeof a6);
    expect("v6 family", a6.sin6_family, AF_INET6);
    closesocket(six);
}

static void ioctls(void) {
    SOCKET c, s;
    pair(&c, &s);
    send(c, "1234", 4, 0);
    Sleep(50);
    unsigned long n = 0;
    expect("FIONREAD", ioctlsocket(s, FIONREAD, &n), 0);
    expect("FIONREAD value", n, 4);
    DWORD ret = 0;
    unsigned long m = 0;
    expect("WSAIoctl FIONREAD", WSAIoctl(s, FIONREAD, 0, 0, &m, sizeof m, &ret, 0, 0), 0);
    expect("WSAIoctl FIONREAD value", m, 4);
    expect("WSAIoctl FIONREAD returned", ret, 4);
    unsigned long on = 1;
    expect("WSAIoctl FIONBIO", WSAIoctl(s, FIONBIO, &on, sizeof on, 0, 0, &ret, 0, 0), 0);
    char b[8];
    recv(s, b, sizeof b, 0);
    expect_fail("FIONBIO took", recv(s, b, sizeof b, 0), SOCKET_ERROR, WSAEWOULDBLOCK);
    // Recorded limits (D749 item 12): no extension functions, no
    // overlapped calls.
    observe_call("wsaioctl-extension-pointer", WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, 0, 0, b, 8, &ret, 0, 0));
    WSAOVERLAPPED ov;
    zero(&ov, sizeof ov);
    observe_call("wsaioctl-overlapped", WSAIoctl(s, FIONREAD, 0, 0, &m, sizeof m, &ret, &ov, 0));
    static INTERFACE_INFO list[16];
    expect_fail("interface list small", WSAIoctl(s, SIO_GET_INTERFACE_LIST, 0, 0, list, 4, &ret, 0, 0), SOCKET_ERROR,
                WSAEFAULT);
    expect("interface list", WSAIoctl(s, SIO_GET_INTERFACE_LIST, 0, 0, list, sizeof list, &ret, 0, 0), 0);
    int count = ret / sizeof(INTERFACE_INFO);
    expect("INTERFACE_INFO size", sizeof(INTERFACE_INFO), 76);
    expect_true("interface count", count >= 1);
    int loop = 0;
    for (int i = 0; i < count; i++)
        if ((list[i].iiFlags & IFF_LOOPBACK) && list[i].iiAddress.AddressIn.sin_addr.s_addr == htonl(INADDR_LOOPBACK))
            loop = 1;
    observe("interface-count", count);
    observe("interface-loopback", loop);
    closesocket(c);
    closesocket(s);
}

static void duplicates(void) {
    SOCKET c, s;
    pair(&c, &s);
    static WSAPROTOCOL_INFOW info;
    expect("WSAPROTOCOL_INFOW size", sizeof info, 628);
    // Another process is a recorded limit (D749 item 11).
    observe_call("duplicate-other-process", WSADuplicateSocketW(s, GetCurrentProcessId() + 4, &info));
    expect("duplicate", WSADuplicateSocketW(s, GetCurrentProcessId(), &info), 0);
    expect("duplicate family", info.iAddressFamily, AF_INET);
    expect("duplicate type", info.iSocketType, SOCK_STREAM);
    expect("duplicate protocol", info.iProtocol, IPPROTO_TCP);
    SOCKET d = WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &info, 0, WSA_FLAG_OVERLAPPED);
    expect_true("WSASocketW duplicate", d != INVALID_SOCKET);
    observe("duplicate-same-value", d == s);
    send(c, "dup", 3, 0);
    char b[8];
    expect("duplicate recv", recv(d, b, sizeof b, 0), 3);
    SOCKET again = WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &info, 0, 0);
    observe("duplicate-reuse", again == INVALID_SOCKET ? WSAGetLastError() : 0);
    if (again != INVALID_SOCKET)
        closesocket(again);
    closesocket(d);
    // The original stays open: a duplicate is its own handle.
    send(c, "x", 1, 0);
    expect("original after duplicate", recv(s, b, sizeof b, 0), 1);
    closesocket(s);
    closesocket(c);
    SOCKET w = WSASocketW(AF_INET, SOCK_DGRAM, 0, 0, 0, WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT);
    expect_true("WSASocketW", w != INVALID_SOCKET);
    DWORD flags = 7;
    expect("no inherit", GetHandleInformation((HANDLE)w, &flags), TRUE);
    expect("no inherit flags", flags & HANDLE_FLAG_INHERIT, 0);
    closesocket(w);
    SOCKET a = WSASocketA(AF_INET, SOCK_STREAM, 0, 0, 0, 0);
    expect_true("WSASocketA", a != INVALID_SOCKET);
    flags = 0;
    GetHandleInformation((HANDLE)a, &flags);
    expect("socket inherits", flags & HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
    closesocket(a);
    SOCKET g = WSASocketW(AF_INET, SOCK_STREAM, 0, 0, 1, 0);
    observe_call("wsasocket-group", g == INVALID_SOCKET);
    if (g != INVALID_SOCKET)
        closesocket(g);
}

void entry(void) {
    startup();
    text();
    tcp_echo();
    udp();
    connects();
    selects();
    events();
    close_wakes();
    resolver();
    options();
    ioctls();
    duplicates();
    expect("WSACleanup last", WSACleanup(), 0);
    expect_fail("socket after WSACleanup", socket(AF_INET, SOCK_STREAM, 0) == INVALID_SOCKET, 1, WSANOTINITIALISED);
    out(failures ? "m9_winsock failed\n" : "m9_winsock ok\n");
    ExitProcess(failures);
}
