// level: crt
// link: ws2_32
//
// M11, D1325: Winsock's name calls that ws2_32 lacked: addresses and text,
// GetAddrInfoEx with its asynchronous forms. No
// name leaves the computer: numeric ones, localhost and the computer's own.
// Rules of Learn's pages that Wine follows too.
#include <winsock2.h>
#include <ws2tcpip.h>
#include "m11_b_p17_lookup.h"

static void text(void) {
    char name[256] = "";
    WCHAR wide[256] = L"", same[256];
    gethostname(name, 256);
    MultiByteToWideChar(CP_ACP, 0, name, -1, same, 256);
    check("host-name", !GetHostNameW(wide, 256) && !wcscmp(wide, same));
    struct in_addr v4 = {0};
    struct in6_addr v6;
    check("pton", InetPtonW(AF_INET, L"192.0.2.33", &v4) == 1 && v4.s_addr == htonl(0xC0000221));
    check("pton-6", InetPtonW(AF_INET6, L"2001:db8::17", &v6) == 1 && v6.s6_addr[0] == 0x20 && v6.s6_addr[15] == 0x17);
    check("pton-bad", !InetPtonW(AF_INET, L"192.0.2", &v4) && !InetPtonW(AF_INET6, L"2001:db8", &v6));
    check("pton-family", InetPtonW(99, L"192.0.2.33", &v4) == -1 && WSAGetLastError() == WSAEAFNOSUPPORT);

    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_port = htons(8017);
    a.sin_addr.s_addr = htonl(0xC0000221);
    char t[64];
    DWORD n = sizeof t;
    check("to-text", !WSAAddressToStringA((struct sockaddr *)&a, sizeof a, NULL, t, &n) && same_a(t, "192.0.2.33:8017") && n == 16);
    n = 5;
    check("to-text-short", lost(WSAAddressToStringA((struct sockaddr *)&a, sizeof a, NULL, t, &n) == SOCKET_ERROR, WSAEFAULT) && n == 16);
    struct sockaddr_in back = {0};
    char in[] = "192.0.2.33:8017", bad[] = "192.0.2.333";
    INT len = sizeof back;
    check("from-text", !WSAStringToAddressA(in, AF_INET, NULL, (struct sockaddr *)&back, &len) && len == sizeof back
        && back.sin_port == a.sin_port && back.sin_addr.s_addr == a.sin_addr.s_addr);
    check("from-text-bad", lost(WSAStringToAddressA(bad, AF_INET, NULL, (struct sockaddr *)&back, &len) == SOCKET_ERROR, WSAEINVAL));
}

static void synchronous(void) {
    ADDRINFOEXW hints = {0}, *r = NULL;
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_flags = AI_NUMERICHOST;
    check("sync", !GetAddrInfoExW(L"192.0.2.44", L"8044", NS_ALL, NULL, &hints, &r, NULL, NULL, NULL, NULL) && r);
    check("sync-node", r && one(r, 0xC000022C, 8044) && r->ai_socktype == SOCK_STREAM);
    FreeAddrInfoExW(r);
    check("sync-numeric-only", GetAddrInfoExW(L"orchard", NULL, NS_DNS, NULL, &hints, &r, NULL, NULL, NULL, NULL) == WSAHOST_NOT_FOUND);
}

static void with_event(void) {
    ADDRINFOEXW hints = {0}, *r = NULL;
    OVERLAPPED o = {0};
    HANDLE cancel = NULL;
    o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    hints.ai_family = AF_INET;
    hints.ai_socktype = SOCK_STREAM;
    int e = GetAddrInfoExW(L"localhost", L"8045", NS_DNS, NULL, &hints, &r, NULL, &o, NULL, &cancel);
    check("event-started", e == WSA_IO_PENDING);
    check("event-set", WaitForSingleObject(o.hEvent, 20000) == WAIT_OBJECT_0);
    check("event-result", !result_of(&o) && r && one(r, INADDR_LOOPBACK, 8045));
    FreeAddrInfoExW(r);
    CloseHandle(o.hEvent);
}

int main(void) {
    WSADATA d;
    check("startup", !WSAStartup(MAKEWORD(2, 2), &d));
    text();
    synchronous();
    with_event();
    check("cleanup", !WSACleanup());
    printf("failures: %d\n", fails);
    return fails != 0;
}
