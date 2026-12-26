// The checks both m11_b_p17_lookup programs use (D1325); winsock2.h and
// ws2tcpip.h come first.
#include "m11_b_p17.h"

/// Whether the call failed with `want`.
static int lost(int failed, int want) {
    int e = WSAGetLastError();
    if (!failed || e != want) printf("  failed %d with %d, want %d\n", failed, e, want);
    return failed && e == want;
}

/// Whether the first node of `r` is the IPv4 address `ip` with `port`.
static int one(const ADDRINFOEXW *r, ULONG ip, int port) {
    const struct sockaddr_in *a = (const void *)r->ai_addr;
    return r->ai_family == AF_INET && r->ai_addrlen == sizeof *a && a->sin_family == AF_INET
        && ntohl(a->sin_addr.s_addr) == ip && ntohs(a->sin_port) == port;
}

/// `GetAddrInfoExOverlappedResult`, which the toolchain's header lacks.
static int result_of(OVERLAPPED *o) {
    FN("ws2_32.dll", INT, GetAddrInfoExOverlappedResult, LPOVERLAPPED);
    return pGetAddrInfoExOverlappedResult(o);
}
