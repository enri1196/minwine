// level: kernel32-only
// link: ws2_32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D1075): WSAAddressToStringW and WSAStringToAddressW, which a game's
// online SDK imports.
//
// - WSANOTINITIALISED before WSAStartup.
// - IPv4 and IPv6 addresses, with and without a port and a scope, as text
//   and back; the lengths written back.
// - A buffer too small: WSAEFAULT and the length needed (Learn).
// - Text that is no address, and another family: WSAEINVAL (Learn).
// - The exports' ordinals, 43 and 122 (observed).
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. What D1075 marks
// inferred is printed as "observe" lines, for a native run to compare.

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

static int wlen(const WCHAR *s) {
    int n = 0;
    while (s[n])
        n++;
    return n;
}

static void narrow(const WCHAR *s) {
    char b[2] = {0, 0};
    for (; *s; s++) {
        b[0] = (char)*s;
        out(b);
    }
}

static void expect_text(const char *name, const WCHAR *got, const WCHAR *want) {
    int i = 0;
    while (got[i] && got[i] == want[i])
        i++;
    if (got[i] != want[i]) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        narrow(got);
        out(" want ");
        narrow(want);
        out("\n");
    }
}

static void zero(void *p, int n) {
    volatile char *c = (volatile char *)p;
    for (int i = 0; i < n; i++)
        c[i] = 0;
}

/// `text` to an address and back; the port and scope it must hold.
static void round_trip(const char *name, const WCHAR *text, int af, int port, unsigned scope) {
    struct sockaddr_in6 a;
    int size = af == AF_INET ? sizeof(struct sockaddr_in) : sizeof a, len = sizeof a;
    zero(&a, sizeof a);
    expect(name, WSAStringToAddressW((WCHAR *)text, af, 0, (struct sockaddr *)&a, &len), 0);
    expect("address length", len, size);
    expect("address family", a.sin6_family, af);
    // sin_port and sin6_port are at one offset.
    expect("address port", ntohs(a.sin6_port), port);
    if (af == AF_INET6)
        expect("address scope", a.sin6_scope_id, scope);
    WCHAR b[80];
    DWORD n = 80;
    expect(name, WSAAddressToStringW((struct sockaddr *)&a, size, 0, b, &n), 0);
    expect("text length", n, wlen(text) + 1);
    expect_text(name, b, text);
    // One character short, then exact.
    n = wlen(text);
    WSASetLastError(0);
    expect("text short", WSAAddressToStringW((struct sockaddr *)&a, size, 0, b, &n), SOCKET_ERROR);
    expect("text short error", WSAGetLastError(), WSAEFAULT);
    expect("text short length", n, wlen(text) + 1);
    expect("text exact", WSAAddressToStringW((struct sockaddr *)&a, size, 0, b, &n), 0);
    len = size - 1;
    WSASetLastError(0);
    expect("address short", WSAStringToAddressW((WCHAR *)text, af, 0, (struct sockaddr *)&a, &len), SOCKET_ERROR);
    expect("address short error", WSAGetLastError(), WSAEFAULT);
    expect("address short length", len, size);
}

static void refused(const char *name, const WCHAR *text, int af) {
    struct sockaddr_in6 a;
    int len = sizeof a;
    WSASetLastError(0);
    expect(name, WSAStringToAddressW((WCHAR *)text, af, 0, (struct sockaddr *)&a, &len), SOCKET_ERROR);
    expect(name, WSAGetLastError(), WSAEINVAL);
}

static void observe_parse(const char *name, const WCHAR *text, int af) {
    struct sockaddr_in6 a;
    zero(&a, sizeof a);
    int len = sizeof a;
    int r = WSAStringToAddressW((WCHAR *)text, af, 0, (struct sockaddr *)&a, &len);
    int e = r ? WSAGetLastError() : 0;
    out("observe ");
    out(name);
    out(" err=");
    dec(e);
    if (!r) {
        WCHAR b[80];
        DWORD n = 80;
        out(" ");
        if (!WSAAddressToStringW((struct sockaddr *)&a, len, 0, b, &n))
            narrow(b);
        out(" port ");
        dec(ntohs(a.sin6_port));
    }
    out("\n");
}

static void observe_format(const char *name, const void *a, DWORD size) {
    WCHAR b[80];
    DWORD n = 80;
    int r = WSAAddressToStringW((struct sockaddr *)a, size, 0, b, &n);
    out("observe ");
    out(name);
    out(" err=");
    dec(r ? WSAGetLastError() : 0);
    out("\n");
}

void entry(void) {
    struct sockaddr_in6 a;
    WCHAR b[80];
    int len = sizeof a;
    DWORD n = 80;
    zero(&a, sizeof a);
    a.sin6_family = AF_INET;
    expect("to string early", WSAAddressToStringW((struct sockaddr *)&a, 16, 0, b, &n), SOCKET_ERROR);
    expect("to string early error", WSAGetLastError(), WSANOTINITIALISED);
    WSASetLastError(0);
    expect("to address early", WSAStringToAddressW(L"1.2.3.4", AF_INET, 0, (struct sockaddr *)&a, &len), SOCKET_ERROR);
    expect("to address early error", WSAGetLastError(), WSANOTINITIALISED);
    WSADATA d;
    expect("WSAStartup", WSAStartup(MAKEWORD(2, 2), &d), 0);

    round_trip("v4", L"192.168.1.2", AF_INET, 0, 0);
    round_trip("v4 port", L"255.255.255.255:65535", AF_INET, 65535, 0);
    round_trip("v6", L"2001:db8::1", AF_INET6, 0, 0);
    round_trip("v6 loopback port", L"[::1]:80", AF_INET6, 80, 0);
    round_trip("v6 scope", L"fe80::1%12", AF_INET6, 0, 12);
    round_trip("v6 scope port", L"[fe80::1%12]:443", AF_INET6, 443, 12);

    refused("a host name", L"localhost", AF_INET);
    refused("an empty string", L"", AF_INET);
    refused("v6 as v4", L"::1", AF_INET);
    refused("v4 as v6", L"1.2.3.4", AF_INET6);
    refused("v4 part 256", L"1.2.3.256", AF_INET);
    refused("another family", L"1.2.3.4", AF_UNIX);

    observe_parse("v4-three-parts", L"1.2.3", AF_INET);
    observe_parse("v4-one-part", L"1", AF_INET);
    observe_parse("v4-hex-part", L"0x7f.0.0.1", AF_INET);
    observe_parse("v4-leading-zero", L"127.0.0.01", AF_INET);
    observe_parse("v4-port-0", L"1.2.3.4:0", AF_INET);
    observe_parse("v4-port-empty", L"1.2.3.4:", AF_INET);
    observe_parse("v4-port-65536", L"1.2.3.4:65536", AF_INET);
    observe_parse("v4-port-hex", L"1.2.3.4:0x50", AF_INET);
    observe_parse("v4-port-octal", L"1.2.3.4:0120", AF_INET);
    observe_parse("v4-trailing-space", L"1.2.3.4 ", AF_INET);
    observe_parse("v6-brackets", L"[::1]", AF_INET6);
    observe_parse("v6-scope-name", L"fe80::1%lo", AF_INET6);
    observe_parse("null-string", 0, AF_INET);

    zero(&a, sizeof a);
    a.sin6_family = AF_UNIX;
    observe_format("format-family", &a, sizeof a);
    a.sin6_family = AF_INET;
    observe_format("format-v4-short", &a, 8);
    observe_format("format-v4-long", &a, sizeof a);
    a.sin6_family = AF_INET6;
    observe_format("format-v6-short", &a, 16);
    observe_format("format-null", 0, 16);

    HMODULE m = LoadLibraryW(L"ws2_32.dll");
    expect("ordinal 43", GetProcAddress(m, "WSAAddressToStringW") == GetProcAddress(m, (const char *)(ULONG_PTR)43), 1);
    expect("ordinal 122", GetProcAddress(m, "WSAStringToAddressW") == GetProcAddress(m, (const char *)(ULONG_PTR)122),
           1);
    WSACleanup();
    out(failures ? "m11_winsock_address_text failed\n" : "m11_winsock_address_text ok\n");
    ExitProcess(failures);
}
