// level: crt
// link: ws2_32
// cflags: -fms-extensions
//
// M11, D1325: the parts of Winsock's socket calls that Wine lacks or answers
// differently, by Learn's pages, and minwine's inferred answers, marked
// "inferred" at their check. Loopback alone. Self-checking (D49); the
// "observe" lines are for a native run to compare.
// Native run 52106714478 confirmed nothing here: the program hung on Windows
// before its buffered output was written (D1418).
#include "m11_b_p17_winsock.h"
#include "fault_code.h"

/// `call` fails as it says; in 32 bits Windows takes the exception of a bad
/// pointer to the program.
#define BAD(what, call)                                                                          \
    do {                                                                                         \
        volatile DWORD code_ = 0;                                                                \
        volatile int r_ = 0;                                                                     \
        FAULT_CODE(code_, r_ = (call));                                                          \
        check(what, code_ ? sizeof(void *) == 4 && code_ == EXCEPTION_ACCESS_VIOLATION : r_);    \
    } while (0)

static int asked;

static int CALLBACK answer(LPWSABUF caller, LPWSABUF caller_data, LPQOS sqos, LPQOS gqos, LPWSABUF callee,
                           LPWSABUF callee_data, GROUP *g, DWORD_PTR data) {
    (void)caller, (void)caller_data, (void)sqos, (void)gqos, (void)callee, (void)callee_data, (void)g;
    asked++;
    return (int)data;
}

static void deferred(void) {
    SOCKET l = bound(SOCK_STREAM), c = connected(l);
    check("defer", lost(WSAAccept(l, NULL, NULL, answer, CF_DEFER) == INVALID_SOCKET, WSATRY_AGAIN));
    // The deferred connection is the next one, for WSAAccept and for accept.
    check("defer-again", lost(WSAAccept(l, NULL, NULL, answer, CF_DEFER) == INVALID_SOCKET, WSATRY_AGAIN) && asked == 2);
    struct sockaddr_in a = {0};
    int n = sizeof a;
    SOCKET s = accept(l, (struct sockaddr *)&a, &n);
    check("defer-accepted", s != INVALID_SOCKET && ntohs(a.sin_port) == port_of(c));
    char b;
    patient(s);
    check("defer-works", send(c, "q", 1, 0) == 1 && recv(s, &b, 1, 0) == 1 && b == 'q');
    closesocket(s);
    closesocket(c);
    // Learn: "The return value of the condition function is not a valid one".
    c = connected(l);
    check("invalid", lost(WSAAccept(l, NULL, NULL, answer, 77) == INVALID_SOCKET, WSAEINVAL));
    // The connection does not stay (native run B8, 52152413497, D1441).
    u_long on = 1;
    ioctlsocket(l, FIONBIO, &on);
    check("invalid-gone", lost(WSAAccept(l, NULL, NULL, answer, CF_ACCEPT) == INVALID_SOCKET, WSAEWOULDBLOCK));
    closesocket(c);
    // Closing the listening socket refuses what was deferred on it.
    c = connected(l);
    WSAAccept(l, NULL, NULL, answer, CF_DEFER);
    closesocket(l);
    patient(c);
    check("defer-closed", recv(c, &b, 1, 0) <= 0 && WSAGetLastError() != WSAETIMEDOUT);
    closesocket(c);
}

static SOCKET closing, next;

/// Closes the listening socket, makes another one, and defers.
static int CALLBACK closes(LPWSABUF caller, LPWSABUF caller_data, LPQOS sqos, LPQOS gqos, LPWSABUF callee,
                           LPWSABUF callee_data, GROUP *g, DWORD_PTR data) {
    (void)caller, (void)caller_data, (void)sqos, (void)gqos, (void)callee, (void)callee_data, (void)g;
    closesocket(closing);
    next = bound(SOCK_STREAM);
    return (int)data;
}

/// Nothing stays for a socket that its condition function closed, nor for the
/// next one, which may have the same number.
static void closed_while_asked(void) {
    static const int answers[] = {CF_DEFER, 77, CF_REJECT, CF_ACCEPT};
    char what[40], b;
    for (int i = 0; i < 4; i++) {
        closing = bound(SOCK_STREAM);
        SOCKET c = connected(closing), s = WSAAccept(closing, NULL, NULL, closes, answers[i]);
        int e = WSAGetLastError();
        u_long on = 1;
        ioctlsocket(next, FIONBIO, &on);
        sprintf(what, "closed-%d-next", i);
        check(what, lost(accept(next, NULL, NULL) == INVALID_SOCKET, WSAEWOULDBLOCK));
        patient(c);
        sprintf(what, "closed-%d", i);
        // Native run B11 (52157633207, D1441).
        check(what, s == INVALID_SOCKET && e == WSAEINVAL && recv(c, &b, 1, 0) <= 0 && WSAGetLastError() != WSAETIMEDOUT);
        closesocket(c);
        closesocket(next);
    }
}

/// minwine has no extension functions: a program that asks for one is told so
/// and takes its other path (D749).
static void extensions(void) {
    static const struct { const char *name; GUID id; } of[] = {
        {"AcceptEx", WSAID_ACCEPTEX},
        {"ConnectEx", WSAID_CONNECTEX},
        {"DisconnectEx", WSAID_DISCONNECTEX},
        {"GetAcceptExSockaddrs", WSAID_GETACCEPTEXSOCKADDRS},
        {"WSARecvMsg", WSAID_WSARECVMSG},
    };
    SOCKET s = bound(SOCK_STREAM);
    for (int i = 0; i < 5; i++) {
        GUID id = of[i].id;
        void *f = NULL;
        DWORD got = 0;
        int r = WSAIoctl(s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof id, &f, sizeof f, &got, NULL, NULL);
        int e = WSAGetLastError();
        check(of[i].name, r ? !f && e == WSAEOPNOTSUPP : f != NULL);
    }
    closesocket(s);
}

static void accept_errors(void) {
    SOCKET l = bound(SOCK_STREAM), u = bound(SOCK_DGRAM), c = connected(l);
    struct sockaddr_in a;
    int small = 4;
    check("accept-small", lost(WSAAccept(l, (struct sockaddr *)&a, &small, NULL, 0) == INVALID_SOCKET, WSAEFAULT));
    // The connection stayed. Without a length the address is not asked for
    // (native run B11, 52157633207, D1441).
    memset(&a, 0x5A, sizeof a);
    SOCKET s = WSAAccept(l, (struct sockaddr *)&a, NULL, NULL, 0);
    check("accept-no-length", s != INVALID_SOCKET && a.sin_family == 0x5A5A);
    check("accept-datagram", lost(WSAAccept(u, NULL, NULL, NULL, 0) == INVALID_SOCKET, WSAEOPNOTSUPP));
    u_long on = 1;
    ioctlsocket(l, FIONBIO, &on);
    check("accept-none", lost(WSAAccept(l, NULL, NULL, answer, CF_ACCEPT) == INVALID_SOCKET, WSAEWOULDBLOCK));
    closesocket(s), closesocket(c), closesocket(u), closesocket(l);
    check("accept-closed", lost(WSAAccept(l, NULL, NULL, NULL, 0) == INVALID_SOCKET, WSAENOTSOCK));
}

static void by_list(void) {
    SOCKET l = bound(SOCK_STREAM), gone = bound(SOCK_STREAM);
    struct sockaddr_in none = at_loopback(port_of(gone)), good = at_loopback(port_of(l)), local = {0}, remote = {0};
    closesocket(gone);
    struct {
        SOCKET_ADDRESS_LIST list;
        SOCKET_ADDRESS more;
    } to = {{2, {{(struct sockaddr *)&none, sizeof none}}}, {(struct sockaddr *)&good, sizeof good}};
    DWORD nl = sizeof local, nr = sizeof remote;
    struct timeval limit = {20, 0};
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    // The first address refuses; the second is taken.
    BOOL ok = WSAConnectByList(s, &to.list, &nl, (struct sockaddr *)&local, &nr, (struct sockaddr *)&remote, &limit, NULL);
    if (!ok) printf("  error %d\n", WSAGetLastError());
    check("list", ok);
    check("list-remote", nr == sizeof remote && remote.sin_port == good.sin_port);
    printf("observe list-local: %lu bytes, family %d, port %s\n", nl, local.sin_family,
           !local.sin_port ? "0" : ntohs(local.sin_port) == port_of(s) ? "the socket's" : "another");
    closesocket(s);

    s = socket(AF_INET, SOCK_STREAM, 0);
    to.list.iAddressCount = 1;
    check("list-refused", lost(!WSAConnectByList(s, &to.list, NULL, NULL, NULL, NULL, NULL, NULL), WSAECONNREFUSED));
    to.list.iAddressCount = 0;
    check("list-empty", lost(!WSAConnectByList(s, &to.list, NULL, NULL, NULL, NULL, NULL, NULL), WSAEINVAL));
    check("list-null", lost(!WSAConnectByList(s, NULL, NULL, NULL, NULL, NULL, NULL, NULL), WSAEINVAL));
    WSAOVERLAPPED o = {0};
    to.list.iAddressCount = 1;
    check("list-reserved", lost(!WSAConnectByList(s, &to.list, NULL, NULL, NULL, NULL, NULL, &o), WSAEINVAL));
    nr = 3;
    to.list.Address[0].lpSockaddr = (struct sockaddr *)&good;
    check("list-small", lost(!WSAConnectByList(s, &to.list, NULL, NULL, &nr, (struct sockaddr *)&remote, NULL, NULL), WSAEFAULT));
    // It may be connected by now (native run B12, 52159073815, D1441).
    closesocket(s);
    s = socket(AF_INET, SOCK_STREAM, 0);
    limit.tv_sec = -1;
    check("list-negative", lost(!WSAConnectByList(s, &to.list, NULL, NULL, NULL, NULL, &limit, NULL), WSAEINVAL));
    closesocket(s);
    // Only for connection-oriented sockets (the code is inferred).
    s = socket(AF_INET, SOCK_DGRAM, 0);
    check("list-datagram", lost(!WSAConnectByList(s, &to.list, NULL, NULL, NULL, NULL, NULL, NULL), WSAEINVAL));
    closesocket(s);
    closesocket(l);
}

static void by_name(void) {
    SOCKET l = bound(SOCK_STREAM);
    char port[8], host[] = "127.0.0.1", bad[] = "";
    sprintf(port, "%d", port_of(l));
    struct sockaddr_in remote = {0}, local = {0};
    DWORD nr = sizeof remote, nl = sizeof local;
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    check("name-a", WSAConnectByNameA(s, host, port, &nl, (struct sockaddr *)&local, &nr, (struct sockaddr *)&remote, NULL, NULL));
    check("name-a-remote", nr == sizeof remote && ntohs(remote.sin_port) == port_of(l));
    printf("observe name-a-local: %lu bytes, family %d, port %s\n", nl, local.sin_family,
           !local.sin_port ? "0" : ntohs(local.sin_port) == port_of(s) ? "the socket's" : "another");
    closesocket(s);
    // Works on a non-blocking socket too, which stays one.
    s = socket(AF_INET, SOCK_STREAM, 0);
    u_long on = 1;
    ioctlsocket(s, FIONBIO, &on);
    check("name-nonblocking", WSAConnectByNameA(s, host, port, NULL, NULL, NULL, NULL, NULL, NULL));
    char b;
    check("name-stays", lost(recv(s, &b, 1, 0) == SOCKET_ERROR, WSAEWOULDBLOCK));
    closesocket(s);
    // An IPv6 socket for both families reaches an IPv4 name.
    s = socket(AF_INET6, SOCK_STREAM, 0);
    DWORD both = 0;
    setsockopt(s, IPPROTO_IPV6, IPV6_V6ONLY, (char *)&both, sizeof both);
    struct sockaddr_in6 six = {0};
    nr = sizeof six;
    check("name-mapped", WSAConnectByNameA(s, host, port, NULL, NULL, &nr, (struct sockaddr *)&six, NULL, NULL));
    check("name-mapped-remote", nr == sizeof six && IN6_IS_ADDR_V4MAPPED(&six.sin6_addr) && ntohs(six.sin6_port) == port_of(l));
    closesocket(s);
    s = socket(AF_INET, SOCK_STREAM, 0);
    check("name-null", lost(!WSAConnectByNameA(s, NULL, port, NULL, NULL, NULL, NULL, NULL, NULL), WSAEINVAL));
    check("name-no-service", lost(!WSAConnectByNameA(s, host, NULL, NULL, NULL, NULL, NULL, NULL, NULL), WSAEINVAL));
    // A name without an address the socket reaches: Learn has WSAEHOSTUNREACH,
    // native run B12 this.
    char v6[] = "::1";
    check("name-unreachable", lost(!WSAConnectByNameA(s, v6, port, NULL, NULL, NULL, NULL, NULL, NULL), WSAHOST_NOT_FOUND));
    observe("name-empty", WSAConnectByNameA(s, bad, port, NULL, NULL, NULL, NULL, NULL, NULL) ? 0 : WSAGetLastError());
    closesocket(s);
    closesocket(l);
}

static void messages(void) {
    SOCKET a = bound(SOCK_DGRAM), b = bound(SOCK_DGRAM), l = bound(SOCK_STREAM), c = connected(l), t = accept(l, NULL, NULL);
    struct sockaddr_in to = at_loopback(port_of(b)), from;
    char text[] = "quince", in[8], control[64] = {0};
    WSABUF out = {6, text}, into = {8, in};
    WSAMSG m = {(struct sockaddr *)&to, sizeof to, &out, 1, {0, NULL}, 0};
    DWORD n = 0, flags = 0;
    patient(b);
    WSAOVERLAPPED o = {0};
    o.hEvent = WSACreateEvent();
    int r = WSASendMsg(a, &m, 0, NULL, &o, NULL);
    check("msg-overlapped", (!r || WSAGetLastError() == WSA_IO_PENDING) && WSAGetOverlappedResult(a, &o, &n, TRUE, &flags) && n == 6);
    check("msg-arrived", recv(b, in, 8, 0) == 6 && !memcmp(in, "quince", 6));
    WSACloseEvent(o.hEvent);
    m.name = NULL;
    check("msg-name", lost(WSASendMsg(a, &m, 0, &n, NULL, NULL) == SOCKET_ERROR, WSAEFAULT));
    m.name = (struct sockaddr *)&to;
    m.Control.len = sizeof control;
    check("msg-control-null", lost(WSASendMsg(a, &m, 0, &n, NULL, NULL) == SOCKET_ERROR, WSAEFAULT));
    // Control data that is none.
    m.Control.buf = control;
    check("msg-control", lost(WSASendMsg(a, &m, 0, &n, NULL, NULL) == SOCKET_ERROR, WSAEINVAL));
    m.Control.len = 0;
    observe("msg-oob", WSASendMsg(a, &m, MSG_OOB, &n, NULL, NULL) ? WSAGetLastError() : 0);
    BAD("msg-null", lost(WSASendMsg(a, NULL, 0, &n, NULL, NULL) == SOCKET_ERROR, WSAEFAULT));
    check("msg-no-count", lost(WSASendMsg(a, &m, 0, NULL, NULL, NULL) == SOCKET_ERROR, WSAEFAULT));

    // The sender's room is looked at before a datagram is taken.
    int small = 5, room = sizeof from;
    WSASendTo(a, &out, 1, &n, 0, (struct sockaddr *)&to, sizeof to, NULL, NULL);
    check("from-small", lost(WSARecvFrom(b, &into, 1, &n, &flags, (struct sockaddr *)&from, &small, NULL, NULL) == SOCKET_ERROR, WSAEFAULT));
    check("from-no-length", lost(WSARecvFrom(b, &into, 1, &n, &flags, (struct sockaddr *)&from, NULL, NULL, NULL) == SOCKET_ERROR, WSAEFAULT));
    check("from-kept", !WSARecvFrom(b, &into, 1, &n, &flags, NULL, NULL, NULL, NULL) && n == 6);
    // A datagram longer than the buffers is cut (the sender is still given).
    into.len = 2;
    WSASendTo(a, &out, 1, &n, 0, (struct sockaddr *)&to, sizeof to, NULL, NULL);
    check("from-cut", lost(WSARecvFrom(b, &into, 1, &n, &flags, (struct sockaddr *)&from, &room, NULL, NULL) == SOCKET_ERROR, WSAEMSGSIZE));
    check("to-bad-length", lost(WSASendTo(a, &out, 1, &n, 0, (struct sockaddr *)&to, 3, NULL, NULL) == SOCKET_ERROR, WSAEFAULT));
    check("to-nowhere", lost(WSASendTo(a, &out, 1, &n, 0, NULL, 0, NULL, NULL) == SOCKET_ERROR, WSAENOTCONN));
    // A stream socket: the addresses are ignored (Learn).
    into.len = 8;
    memset(&from, 0x5A, sizeof from);
    room = sizeof from;
    patient(t);
    check("stream-to", !WSASendTo(c, &out, 1, &n, 0, (struct sockaddr *)&to, sizeof to, NULL, NULL) && n == 6);
    check("stream-from", !WSARecvFrom(t, &into, 1, &n, &flags, (struct sockaddr *)&from, &room, NULL, NULL) && n == 6
        && from.sin_family == 0x5A5A);
    closesocket(a), closesocket(b), closesocket(c), closesocket(t), closesocket(l);
}

/// The calls with nothing behind them in minwine, or on Windows either:
/// each fails with the documented error, or the inferred one named.
static void refusals(void) {
    SOCKET s = bound(SOCK_DGRAM), l = bound(SOCK_STREAM);
    struct sockaddr_in group = at_loopback(port_of(s));
    group.sin_addr.s_addr = htonl(0xEFFF1105); // 239.255.17.5, administratively scoped
    observe("join-leaf", WSAJoinLeaf(s, (struct sockaddr *)&group, sizeof group, NULL, NULL, NULL, NULL, JL_BOTH) == INVALID_SOCKET
        ? WSAGetLastError() : 0);
    struct sockaddr_in to = at_loopback(1);
    check("join-leaf-stream", WSAJoinLeaf(l, (struct sockaddr *)&to, sizeof to, NULL, NULL, NULL, NULL, JL_BOTH) == INVALID_SOCKET);
    char data[4], name[] = "GOLD", none[1] = {0};
    WSABUF b = {4, data};
    // As in native run B10 (52155015800, D1441).
    check("disconnect-data", lost(WSARecvDisconnect(l, &b) == SOCKET_ERROR, WSAENOTCONN));
    check("disconnect-datagram", !WSARecvDisconnect(s, NULL));
    QOS q;
    WSABUF gold = {5, name}, list = {1, none};
    // No template is installed: the list is empty. Windows says TRUE to a name
    // that is unknown too, and to none (native run B12).
    observe("qos-name", WSAGetQOSByName(s, &gold, &q));
    check("qos-list", WSAGetQOSByName(s, &list, &q) && !none[0]);
    observe("qos-null", WSAGetQOSByName(s, NULL, &q));
    // Windows Sockets 1.1's blocking hooks (the codes are inferred).
    check("is-blocking", !WSAIsBlocking());
    check("cancel-blocking", lost(WSACancelBlockingCall() == SOCKET_ERROR, WSAEOPNOTSUPP));
    check("set-hook", lost(!WSASetBlockingHook(NULL), WSAEOPNOTSUPP));
    check("unhook", lost(WSAUnhookBlockingHook() == SOCKET_ERROR, WSAEOPNOTSUPP));
    u_long v;
    check("order-null", lost(WSAHtonl(s, 1, NULL) == SOCKET_ERROR, WSAEFAULT));
    closesocket(s);
    closesocket(l);
    check("order-closed", lost(WSAHtonl(s, 1, &v) == SOCKET_ERROR, WSAENOTSOCK));
}

static void catalog(void) {
    static WSAPROTOCOL_INFOW w[16];
    DWORD len = sizeof w;
    int n = WSAEnumProtocolsW(NULL, w, &len);
    for (int i = 0; i < n; i++) {
        char what[64];
        sprintf(what, "protocol-%d", i);
        printf("observe %s: %d %d %d %#lx %#lx %lu %ls\n", what, w[i].iAddressFamily, w[i].iSocketType, w[i].iProtocol,
               w[i].dwServiceFlags1, w[i].dwProviderFlags, w[i].dwMessageSize, w[i].szProtocol);
    }
    int none[] = {250, 0};
    len = sizeof w;
    check("filter-none", WSAEnumProtocolsW(none, w, &len) == 0);
    BAD("filter-null", lost(WSAEnumProtocolsW(NULL, w, NULL) == SOCKET_ERROR, WSAEFAULT));
    SOCKET s = bound(SOCK_DGRAM);
    BAD("duplicate-null", lost(WSADuplicateSocketA(s, GetCurrentProcessId(), NULL) == SOCKET_ERROR, WSAEFAULT));
    // The own process alone (minwine's own limit, D749).
    WSAPROTOCOL_INFOA a;
    check("duplicate-other", lost(WSADuplicateSocketA(s, 4, &a) == SOCKET_ERROR, WSAEINVAL));
    closesocket(s);
}

/// One part; an exception ends it alone.
static void part(const char *name, void (*run)(void)) {
    DWORD code = 0;
    FAULT_CODE(code, run());
    if (code) printf("  exception %#lx\n", code), check(name, 0);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    WSADATA d;
    DWORD n = 0;
    check("before", lost(WSAAccept(1, NULL, NULL, NULL, 0) == INVALID_SOCKET, WSANOTINITIALISED));
    check("before-list", lost(WSAEnumProtocolsW(NULL, NULL, &n) == SOCKET_ERROR, WSANOTINITIALISED));
    check("startup", !WSAStartup(MAKEWORD(2, 2), &d));
    part("deferred", deferred);
    part("closed_while_asked", closed_while_asked);
    part("extensions", extensions);
    part("accept_errors", accept_errors);
    part("by_list", by_list);
    part("by_name", by_name);
    part("messages", messages);
    part("refusals", refusals);
    part("catalog", catalog);
    check("cleanup", !WSACleanup());
    printf("failures: %d\n", fails);
    return fails != 0;
}
