// The loopback sockets of the m11_b_p17_winsock programs (D1325).
#include <winsock2.h>
#include <ws2tcpip.h>
#include <mswsock.h>
#include "m11_b_p17.h"

static struct sockaddr_in at_loopback(int port) {
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_port = htons((u_short)port);
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    return a;
}

/// The port `s` is bound to.
static int port_of(SOCKET s) {
    struct sockaddr_in a = {0};
    int n = sizeof a;
    getsockname(s, (struct sockaddr *)&a, &n);
    return ntohs(a.sin_port);
}

/// A socket of `type` on a loopback port of the system's choice, a stream
/// one listening.
static SOCKET bound(int type) {
    SOCKET s = WSASocketW(AF_INET, type, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    struct sockaddr_in a = at_loopback(0);
    if (bind(s, (struct sockaddr *)&a, sizeof a)) printf("bind: FAIL\n"), fails++;
    if (type == SOCK_STREAM && listen(s, 4)) printf("listen: FAIL\n"), fails++;
    return s;
}

static SOCKET connected(SOCKET listener) {
    SOCKET s = WSASocketW(AF_INET, SOCK_STREAM, 0, NULL, 0, WSA_FLAG_OVERLAPPED);
    struct sockaddr_in a = at_loopback(port_of(listener));
    if (connect(s, (struct sockaddr *)&a, sizeof a)) printf("connect: FAIL\n"), fails++;
    return s;
}

/// No receive on `s` waits longer than ten seconds.
static __attribute__((unused)) void patient(SOCKET s) {
    DWORD ms = 10000;
    setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, (char *)&ms, sizeof ms);
}

/// Whether the call failed with `want`.
static int lost(int failed, int want) {
    int e = WSAGetLastError();
    if (!failed || e != want) printf("  failed %d with %d, want %d\n", failed, e, want);
    return failed && e == want;
}
