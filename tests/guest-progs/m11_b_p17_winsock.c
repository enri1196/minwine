// level: crt
// link: ws2_32
//
// M11, D1325: Winsock's socket calls that ws2_32 lacked, on loopback alone:
// connections with a condition function, connects by a list and by name,
// datagrams with addresses in overlapped form, the protocol catalog and a
// socket duplicated in its own process. Rules of Learn's pages that Wine
// follows too.
#include "m11_b_p17_winsock.h"

static void byte_order(SOCKET s) {
    u_long l = 0;
    u_short h = 0;
    check("htonl", !WSAHtonl(s, 0x01020304, &l) && l == 0x04030201);
    check("ntohl", !WSANtohl(s, 0xA0B0C0D0, &l) && l == 0xD0C0B0A0);
    check("htons", !WSAHtons(s, 0x1234, &h) && h == 0x3412);
    check("ntohs", !WSANtohs(s, 0xFE01, &h) && h == 0x01FE);
}

static int asked;
static int saw_caller, saw_callee, saw_data;
static int client_port, server_port;

static int port_in(const WSABUF *id) {
    const struct sockaddr_in *a = id && id->buf && id->len >= sizeof *a ? (const void *)id->buf : NULL;
    return a && a->sin_family == AF_INET && a->sin_addr.s_addr == htonl(INADDR_LOOPBACK) ? ntohs(a->sin_port) : -1;
}

/// Answers what its callback data says.
static int CALLBACK condition(LPWSABUF caller, LPWSABUF caller_data, LPQOS sqos, LPQOS gqos, LPWSABUF callee,
                              LPWSABUF callee_data, GROUP *g, DWORD_PTR data) {
    (void)caller_data, (void)sqos, (void)gqos, (void)callee_data, (void)g;
    asked++;
    saw_caller = port_in(caller) == client_port;
    saw_callee = port_in(callee) == server_port;
    saw_data = data >> 8 == 0x51;
    return (int)(data & 0xFF);
}

static void conditional_accept(void) {
    SOCKET l = bound(SOCK_STREAM);
    server_port = port_of(l);
    SOCKET c = connected(l);
    client_port = port_of(c);
    struct sockaddr_in a = {0};
    int n = sizeof a;
    SOCKET s = WSAAccept(l, (struct sockaddr *)&a, &n, condition, 0x5100 | CF_ACCEPT);
    check("accept", s != INVALID_SOCKET && n == sizeof a && ntohs(a.sin_port) == client_port);
    check("accept-asked", asked == 1 && saw_caller && saw_data);
    check("accept-callee", saw_callee);
    char b[4] = {0};
    patient(s);
    check("accept-works", send(c, "fig", 3, 0) == 3 && recv(s, b, 3, 0) == 3 && same_a(b, "fig"));
    closesocket(s);
    closesocket(c);
    c = connected(l);
    s = WSAAccept(l, NULL, NULL, NULL, 0);
    check("accept-plain", s != INVALID_SOCKET && asked == 1);
    closesocket(s);
    closesocket(c);
    c = connected(l);
    client_port = port_of(c);
    check("reject", lost(WSAAccept(l, NULL, NULL, condition, 0x5100 | CF_REJECT) == INVALID_SOCKET, WSAECONNREFUSED));
    check("reject-asked", asked == 2 && saw_caller);
    patient(c);
    check("reject-seen", recv(c, b, 1, 0) <= 0);
    closesocket(c);
    closesocket(l);
}

static void connect_calls(void) {
    SOCKET l = bound(SOCK_STREAM);
    WCHAR port[8];
    swprintf(port, 8, L"%d", port_of(l));
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in remote = {0};
    DWORD nr = sizeof remote;
    WCHAR host[] = L"127.0.0.1";
    check("by-name", WSAConnectByNameW(s, host, port, NULL, NULL, &nr, (struct sockaddr *)&remote, NULL, NULL));
    check("by-name-remote", nr == sizeof remote && ntohs(remote.sin_port) == port_of(l));
    SOCKET t = accept(l, NULL, NULL);
    char b[4] = {0};
    patient(t);
    check("by-name-works", send(s, "nut", 3, 0) == 3 && recv(t, b, 3, 0) == 3 && same_a(b, "nut"));
    closesocket(t);
    closesocket(s);
    closesocket(l);
}

static HANDLE event_of(WSAOVERLAPPED *o) {
    memset(o, 0, sizeof *o);
    return o->hEvent = WSACreateEvent();
}

static int routine_runs;
static DWORD routine_error, routine_bytes;
static LPWSAOVERLAPPED routine_overlapped;

static void CALLBACK routine(DWORD error, DWORD bytes, LPWSAOVERLAPPED o, DWORD flags) {
    (void)flags;
    routine_runs++;
    routine_error = error;
    routine_bytes = bytes;
    routine_overlapped = o;
}

static void datagrams(void) {
    SOCKET a = bound(SOCK_DGRAM), b = bound(SOCK_DGRAM);
    struct sockaddr_in to = at_loopback(port_of(b)), from = {0};
    int fromlen = sizeof from;
    char p1[] = "plum", p2[] = "tree", in1[3] = {0}, in2[8] = {0};
    WSABUF out[2] = {{4, p1}, {4, p2}}, in[2] = {{3, in1}, {8, in2}};
    DWORD n = 0, flags = 0;
    patient(b);
    check("sendto", !WSASendTo(a, out, 2, &n, 0, (struct sockaddr *)&to, sizeof to, NULL, NULL) && n == 8);
    check("recvfrom", !WSARecvFrom(b, in, 2, &n, &flags, (struct sockaddr *)&from, &fromlen, NULL, NULL) && n == 8);
    check("recvfrom-data", !memcmp(in1, "plu", 3) && !memcmp(in2, "mtree", 5));
    check("recvfrom-from", fromlen == sizeof from && ntohs(from.sin_port) == port_of(a)
        && from.sin_addr.s_addr == htonl(INADDR_LOOPBACK));

    // Pending, then completed by the datagram; the sender is written then.
    WSAOVERLAPPED o;
    event_of(&o);
    memset(&from, 0, sizeof from);
    fromlen = sizeof from;
    flags = 0;
    int r = WSARecvFrom(b, in, 2, NULL, &flags, (struct sockaddr *)&from, &fromlen, &o, NULL);
    check("pending", lost(r == SOCKET_ERROR, WSA_IO_PENDING));
    check("incomplete", lost(!WSAGetOverlappedResult(b, &o, &n, FALSE, &flags), WSA_IO_INCOMPLETE));
    WSASendTo(a, out, 1, &n, 0, (struct sockaddr *)&to, sizeof to, NULL, NULL);
    check("event", WaitForSingleObject(o.hEvent, 10000) == WAIT_OBJECT_0);
    check("result", WSAGetOverlappedResult(b, &o, &n, FALSE, &flags) && n == 4);
    check("result-from", fromlen == sizeof from && ntohs(from.sin_port) == port_of(a));
    WSACloseEvent(o.hEvent);

    // A completion routine runs in an alertable wait of this thread.
    memset(&o, 0, sizeof o);
    memset(&from, 0, sizeof from);
    fromlen = sizeof from;
    flags = 0;
    r = WSARecvFrom(b, in, 2, NULL, &flags, (struct sockaddr *)&from, &fromlen, &o, routine);
    check("routine-pending", lost(r == SOCKET_ERROR, WSA_IO_PENDING) && !routine_runs);
    WSASendTo(a, out, 2, &n, 0, (struct sockaddr *)&to, sizeof to, NULL, NULL);
    check("routine-wait", SleepEx(10000, TRUE) == WAIT_IO_COMPLETION);
    check("routine", routine_runs == 1 && !routine_error && routine_bytes == 8 && routine_overlapped == &o);
    check("routine-from", ntohs(from.sin_port) == port_of(a));

    event_of(&o);
    r = WSASendTo(a, out, 2, NULL, 0, (struct sockaddr *)&to, sizeof to, &o, NULL);
    check("sendto-event", (!r || WSAGetLastError() == WSA_IO_PENDING)
        && WSAGetOverlappedResult(a, &o, &n, TRUE, &flags) && n == 8);
    WSACloseEvent(o.hEvent);
    check("sendto-arrived", recv(b, in2, 8, 0) == 8 && !memcmp(in2, "plumtree", 8));

    WSAMSG m = {(struct sockaddr *)&to, sizeof to, out, 2, {0, NULL}, 0};
    n = 0;
    check("sendmsg", !WSASendMsg(a, &m, 0, &n, NULL, NULL) && n == 8);
    check("sendmsg-arrived", recv(b, in2, 8, 0) == 8 && !memcmp(in2, "plumtree", 8));
    closesocket(a);
    closesocket(b);
}

/// The first protocol of the list with this family and type.
static const WSAPROTOCOL_INFOW *protocol(const WSAPROTOCOL_INFOW *p, int n, int af, int type) {
    for (int i = 0; i < n; i++)
        if (p[i].iAddressFamily == af && p[i].iSocketType == type) return &p[i];
    return NULL;
}

static void protocols(void) {
    static WSAPROTOCOL_INFOW w[64];
    static WSAPROTOCOL_INFOA a[64];
    DWORD len = 0;
    check("protocols-size", lost(WSAEnumProtocolsW(NULL, NULL, &len) == SOCKET_ERROR, WSAENOBUFS)
        && len && len % sizeof w[0] == 0);
    len = sizeof w;
    int n = WSAEnumProtocolsW(NULL, w, &len);
    const WSAPROTOCOL_INFOW *tcp = protocol(w, n, AF_INET, SOCK_STREAM), *udp = protocol(w, n, AF_INET, SOCK_DGRAM);
    check("protocols", n > 0 && tcp && udp);
    if (!tcp || !udp) return;
    check("tcp", tcp->iProtocol == IPPROTO_TCP && tcp->iMaxSockAddr == 16 && tcp->iNetworkByteOrder == BIGENDIAN
        && !tcp->dwMessageSize && tcp->ProtocolChain.ChainLen == 1);
    check("tcp-flags", (tcp->dwServiceFlags1 & (XP1_GUARANTEED_DELIVERY | XP1_GUARANTEED_ORDER | XP1_CONNECTIONLESS))
        == (XP1_GUARANTEED_DELIVERY | XP1_GUARANTEED_ORDER));
    check("udp", udp->iProtocol == IPPROTO_UDP && udp->dwMessageSize
        && (udp->dwServiceFlags1 & (XP1_CONNECTIONLESS | XP1_MESSAGE_ORIENTED)) == (XP1_CONNECTIONLESS | XP1_MESSAGE_ORIENTED));
    // A filter of protocol numbers, ended by a zero.
    int only[] = {IPPROTO_UDP, 0}, all_udp = 1;
    len = sizeof a;
    int m = WSAEnumProtocolsA(only, a, &len);
    for (int i = 0; i < m; i++) all_udp &= a[i].iProtocol == IPPROTO_UDP;
    check("filter", m > 0 && m < n && all_udp);
    // An entry of the list makes a socket of its kind.
    WSAPROTOCOL_INFOW pick = *tcp;
    SOCKET s = WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &pick, 0, WSA_FLAG_OVERLAPPED);
    int type = 0, size = sizeof type;
    check("from-info", s != INVALID_SOCKET && !getsockopt(s, SOL_SOCKET, SO_TYPE, (char *)&type, &size) && type == SOCK_STREAM);
    closesocket(s);
}

static void duplicated(void) {
    SOCKET s = bound(SOCK_DGRAM);
    WSAPROTOCOL_INFOA i;
    memset(&i, 0, sizeof i);
    check("duplicate", !WSADuplicateSocketA(s, GetCurrentProcessId(), &i));
    check("duplicate-info", i.iAddressFamily == AF_INET && i.iSocketType == SOCK_DGRAM && i.iProtocol == IPPROTO_UDP);
    SOCKET d = WSASocketA(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &i, 0, 0);
    check("duplicate-same", d != INVALID_SOCKET && d != s && port_of(d) == port_of(s));
    closesocket(d);
    check("duplicate-closed", port_of(s) != 0);
    closesocket(s);
}

static void half_closed(void) {
    SOCKET l = bound(SOCK_STREAM), c = connected(l), s = accept(l, NULL, NULL);
    char b;
    check("recv-disconnect", !WSARecvDisconnect(s, NULL));
    check("recv-after", recv(s, &b, 1, 0) <= 0);
    check("send-after", send(s, "x", 1, 0) == 1);
    patient(c);
    check("peer-reads", recv(c, &b, 1, 0) == 1 && b == 'x');
    closesocket(s);
    closesocket(c);
    closesocket(l);
}

int main(void) {
    WSADATA d;
    check("startup", !WSAStartup(MAKEWORD(2, 2), &d));
    SOCKET s = socket(AF_INET, SOCK_STREAM, 0);
    byte_order(s);
    closesocket(s);
    conditional_accept();
    connect_calls();
    datagrams();
    protocols();
    duplicated();
    half_closed();
    check("cleanup", !WSACleanup());
    printf("failures: %d\n", fails);
    return fails != 0;
}
