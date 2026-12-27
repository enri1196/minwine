// level: crt
// link: ws2_32
// cflags: -fms-extensions
//
// M11, D1441: random calls of ws2_32's functions, one line for each answer, to
// lay the answers of two DLLs, or of Windows, side by side. It only observes.
// Loopback only: every name is a number, `localhost` or empty. The computer's
// name is printed as OWN and an address of its own as "own". Each step has a
// seed of its own, and every 60 steps the sockets are new, so that one
// difference does not make others. Arguments: seed, thousands of steps.
#define _WIN32_WINNT 0x0A00
#define _WINSOCK_DEPRECATED_NO_WARNINGS
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <svcguid.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "fault_code.h"
static unsigned long long rs;
static unsigned r(void) { rs = rs * 6364136223846793005ull + 1442695040888963407ull; return (unsigned)(rs >> 33); }
static unsigned below(unsigned n) { return r() % n; }
static unsigned hash(const void *p, size_t n) { const BYTE *b = p; unsigned h = 2166136261u; while (n--) h = (h ^ *b++) * 16777619u; return h; }
#define SAY(...) printf(__VA_ARGS__)
#define E (WSASetLastError(777))
#define L WSAGetLastError()
static const char *TEXT[] = {"127.0.0.1","1.2.3","0x7f.1","010.1.1.1","4294967295","4294967296","1.2.3.4.5","","::1","fe80::1%3","1:2:3:4:5:6:7:8","::ffff:1.2.3.4","[::1]:80","127.0.0.1:80","1.2.3.4:99999","::","1::2::3"," 1.2.3.4","1.2.3.4 x","256.1.1.1","a.b","2001:db8::","[fe80::1%5]:70","1.2.3.4:","0","-1",":","255.255.255.255"};
static void text(char *a) { strcpy(a, TEXT[below(sizeof TEXT / sizeof *TEXT)]); int n = strlen(a); if (n && !below(3)) a[below(n)] = "0123456789abcdefx.:%[] "[below(23)]; if (!below(8) && n > 1) a[below(n)] = 0; }
static void widen(WCHAR *w, const char *a) { while ((*w++ = (BYTE)*a++)) ; }
static void texts(int i) {
    char a[80], out[80]; WCHAR w[80], wo[80]; BYTE bin[32]; text(a); widen(w, a); if (!below(30)) w[below(4)] = 0x661;
    int af = (int[]){AF_INET, AF_INET6, AF_INET, AF_INET6, 0, 77}[below(6)];
    switch (below(9)) {
    case 0: E; { unsigned long v = inet_addr(a); SAY("%d inet_addr %s: %lx %d\n", i, a, v, L); } break;
    case 1: { struct in_addr v = {.s_addr = r() * 5}; SAY("%d inet_ntoa %s\n", i, inet_ntoa(v)); } break;
    case 2: memset(bin, 7, 32); E; { int x = inet_pton(af, a, bin); SAY("%d pton %d %s: %d %d %08x\n", i, af, a, x, L, hash(bin, 32)); } break;
    case 3: memset(bin, 7, 32); E; { int x = InetPtonW(af, w, bin); SAY("%d ptonw %d %s: %d %d %08x\n", i, af, a, x, L, hash(bin, 32)); } break;
    case 4: for (int k = 0; k < 32; k++) bin[k] = below(2) ? 0 : r(); { int n = below(70); memset(out, 7, 80); E; const char *x = inet_ntop(af, bin, out, n); SAY("%d ntop %d %d: %s %d %08x\n", i, af, n, x ? x : "-", x ? 0 : L, hash(out, 80)); } break;
    case 5: for (int k = 0; k < 32; k++) bin[k] = below(2) ? 0 : r(); { int n = below(70); memset(wo, 7, 160); E; const WCHAR *x = InetNtopW(af, bin, wo, n); SAY("%d ntopw %d %d: %d %d %08x\n", i, af, n, x != 0, x ? 0 : L, hash(wo, 160)); } break;
    case 6: { SOCKADDR_STORAGE ss; memset(&ss, 7, sizeof ss); int n = below(3) ? sizeof ss : below(40); E; int x = WSAStringToAddressA(a, af, NULL, (void *)&ss, &n); SAY("%d s2a %d %s: %d %d %d %08x\n", i, af, a, x, x ? L : 0, n, hash(&ss, sizeof ss)); } break;
    case 7: { SOCKADDR_STORAGE ss; memset(&ss, 7, sizeof ss); int n = below(3) ? sizeof ss : below(40); E; int x = WSAStringToAddressW(w, af, NULL, (void *)&ss, &n); SAY("%d s2aw %d %s: %d %d %d %08x\n", i, af, a, x, x ? L : 0, n, hash(&ss, sizeof ss)); } break;
    case 8: { SOCKADDR_STORAGE ss; BYTE *p = (void *)&ss; for (int k = 0; k < (int)sizeof ss; k++) p[k] = below(2) ? 0 : r(); ss.ss_family = af; DWORD n = below(80), in = below(3) ? (af == AF_INET6 ? 28 : 16) : below(40); memset(out, 7, 80), memset(wo, 7, 160); E;
        int wide = below(2); int x = wide ? WSAAddressToStringW((void *)&ss, in, NULL, wo, &n) : WSAAddressToStringA((void *)&ss, in, NULL, out, &n); SAY("%d a2s%d %d %lu: %d %d %lu %08x %08x\n", i, wide, af, in, x, x ? L : 0, n, hash(out, 80), hash(wo, 160)); } break;
    }
}
/// A name, or OWN for the computer's.
static const char *whose(const char *name) {
    static char own[256];
    if (!own[0]) gethostname(own, sizeof own);
    size_t n = strlen(own);
    return !name ? "-" : n && !_strnicmp(name, own, n) && (!name[n] || name[n] == '.') ? "OWN" : name;
}
/// An address: its bytes' sum, but only whether it is there for one of the computer's own.
static unsigned sa(const struct sockaddr *a, size_t n) {
    static const BYTE LINK[16] = {0xFE, 0x80, [15] = 1};
    if (!a) return 0;
    if (a->sa_family == AF_INET) {
        u_long ip = ntohl(((const struct sockaddr_in *)a)->sin_addr.s_addr);
        if (ip >> 24 != 127 && ip && ip != 0x01020304) return 1;
    } else if (a->sa_family == AF_INET6) {
        const struct in6_addr *ip = &((const struct sockaddr_in6 *)a)->sin6_addr;
        if (!IN6_IS_ADDR_LOOPBACK(ip) && !IN6_IS_ADDR_UNSPECIFIED(ip) && memcmp(ip, LINK, 16)) return 1;
    } else return 2;
    return hash(a, n);
}
static void names(int i) {
    static const char *NODE[] = {"127.0.0.1", "localhost", "::1", "", "1.2.3.4", "fe80::1", "0x7f.1"}, *SERV[] = {"80", "http", "0", "65536", "", "domain", "nope", "-1"};
    const char *n = NODE[below(7)], *s = SERV[below(8)]; WCHAR nw[40], sw[40]; widen(nw, n), widen(sw, s);
    if (!below(5)) n = NULL; if (!below(4)) s = NULL;
    int fam = (int[]){0, AF_INET, AF_INET6, 5}[below(4)], ty = below(5), pr = (int[]){0, 6, 17, 1}[below(4)], fl = below(3) ? below(8) : 1 << below(12);
    switch (below(6)) {
    case 0: case 1: { ADDRINFOA h = {0}, *a = NULL; h.ai_family = fam, h.ai_socktype = ty, h.ai_protocol = pr, h.ai_flags = fl; BOOL hints = below(5); E;
        int x = getaddrinfo(n, s, hints ? &h : NULL, &a); SAY("%d gai %s %s %d %d %d %d %x: %d", i, n ? n : "-", s ? s : "-", hints, fam, ty, pr, fl, x);
        for (ADDRINFOA *p = a; p; p = p->ai_next) SAY(" (%x %d %d %d %d %s %08x)", p->ai_flags, p->ai_family, p->ai_socktype, p->ai_protocol, (int)p->ai_addrlen, whose(p->ai_canonname), sa(p->ai_addr, p->ai_addrlen));
        SAY("\n"); if (a) freeaddrinfo(a); } break;
    case 2: { ADDRINFOEXW h = {0}, *a = NULL; h.ai_family = fam, h.ai_socktype = ty, h.ai_protocol = pr, h.ai_flags = fl; E;
        int x = GetAddrInfoExW(n ? nw : NULL, s ? sw : NULL, below(4) ? NS_DNS : below(40), NULL, &h, &a, NULL, NULL, NULL, NULL); SAY("%d gaix %s %s %d %d %d %x: %d", i, n ? n : "-", s ? s : "-", fam, ty, pr, fl, x);
        for (ADDRINFOEXW *p = a; p; p = p->ai_next) SAY(" (%x %d %d %d %d %08x)", p->ai_flags, p->ai_family, p->ai_socktype, p->ai_protocol, (int)p->ai_addrlen, sa(p->ai_addr, p->ai_addrlen));
        SAY("\n"); if (a) FreeAddrInfoExW(a); } break;
    case 3: { struct sockaddr_in a = {0}; a.sin_family = below(5) ? AF_INET : fam; a.sin_addr.s_addr = htonl(0x7F000001), a.sin_port = htons(below(2) ? 80 : below(200)); char h[64] = "", v[32] = ""; int hn = below(3) ? 64 : below(12), vn = below(3) ? 32 : below(4); int f = below(16) | 2; E;
        int x = getnameinfo((void *)&a, below(8) ? sizeof a : below(20), h, hn, v, vn, f); SAY("%d gni %d %d %x: %d %s %s\n", i, hn, vn, f, x, x ? "-" : whose(h), x ? "-" : v); } break;
    case 4: { E; struct servent *p = below(2) ? getservbyname(s ? s : "ftp", below(2) ? NULL : below(2) ? "tcp" : "udp") : getservbyport(htons(below(200)), below(2) ? NULL : "tcp"); SAY("%d serv %s: %s %d %d\n", i, s ? s : "-", p ? p->s_name : "-", p ? p->s_port : 0, p ? 0 : L); } break;
    case 5: { E; struct protoent *p = below(2) ? getprotobyname((const char *[]){"tcp", "udp", "icmp", "no", "TCP"}[below(5)]) : getprotobynumber(below(60)); SAY("%d proto: %s %d %d\n", i, p ? p->p_name : "-", p ? p->p_proto : 0, p ? 0 : L);
        struct hostent *h = gethostbyname(n && n[0] && n[0] != ':' && n[0] != 'f' ? n : "127.0.0.1"); SAY("%d host %s %d %08lx\n", i, whose(h ? h->h_name : NULL), h ? h->h_length : 0, h ? *(u_long *)h->h_addr : 0); } break;
    }
}
#define MANY 12
static SOCKET pool[MANY]; static struct sockaddr_storage at[MANY]; static int fam_of[MANY], ty_of[MANY], live[MANY];
static BYTE big[70000];
static void make(int k) {
    fam_of[k] = below(3) ? AF_INET : AF_INET6, ty_of[k] = 1 + below(2);
    pool[k] = socket(fam_of[k], ty_of[k], 0); live[k] = 1; memset(&at[k], 0, sizeof at[k]);
    u_long on = 1; ioctlsocket(pool[k], FIONBIO, &on);
}
static int lenof(int k) { return fam_of[k] == AF_INET ? 16 : 28; }
static void lo(int fam, struct sockaddr_storage *a) { memset(a, 0, sizeof *a); a->ss_family = fam; if (fam == AF_INET) ((struct sockaddr_in *)a)->sin_addr.s_addr = htonl(INADDR_LOOPBACK); else ((struct sockaddr_in6 *)a)->sin6_addr = in6addr_loopback; }
static void socks(int i) {
    int k = below(MANY), j = below(MANY); SOCKET s = pool[k]; if (!live[k]) { make(k); return; }
    if (!below(60)) s = (SOCKET)(below(2) ? 0x7F00 : INVALID_SOCKET);
    int x; DWORD n = 0, f = 0; char what[8]; sprintf(what, "%s%d", ty_of[k] == 1 ? "tcp" : "udp", fam_of[k] == AF_INET ? 4 : 6);
    switch (below(20)) {
    case 0: { struct sockaddr_storage a; lo(below(12) ? fam_of[k] : AF_INET, &a); int l = below(8) ? (int)sizeof a : (int)below(40); E; x = bind(s, (void *)&a, l); int e = x ? L : 0; int m = sizeof at[k]; if (!x) getsockname(s, (void *)&at[k], &m); SAY("%d %s bind %d: %d %d len %d fam %d\n", i, what, l, x, e, x ? 0 : m, at[k].ss_family); } break;
    case 1: { int b = below(40) - 2; E; x = listen(s, b); SAY("%d %s listen %d: %d %d\n", i, what, b, x, x ? L : 0); } break;
    case 2: case 3: if (!at[j].ss_family || j == k) break; { E; x = connect(s, (void *)&at[j], below(10) ? lenof(j) : below(30)); SAY("%d %s connect %d: %d %d\n", i, what, ty_of[j], x, x ? L : 0); } break;
    case 4: { struct sockaddr_storage a; int l = below(5) ? (int)sizeof a : (int)below(30); BOOL no = below(2); E; SOCKET c = accept(s, no ? NULL : (void *)&a, no ? NULL : &l); SAY("%d %s accept: %d %d len %d\n", i, what, c != INVALID_SOCKET, c == INVALID_SOCKET ? L : 0, no ? 0 : l); if (c != INVALID_SOCKET) { closesocket(pool[j]); pool[j] = c, live[j] = 1, ty_of[j] = 1, fam_of[j] = fam_of[k]; memset(&at[j], 0, sizeof at[j]); } } break;
    case 5: case 6: { int l = below(3) ? (int)below(100) : (int)below(66000); int fl = below(4) ? 0 : 1 << below(17); E; x = send(s, (char *)big + below(1000), l, fl); SAY("%d %s send %d %x: %d %d\n", i, what, l, fl, x, x < 0 ? L : 0); } break;
    case 7: case 8: { int l = below(3) ? (int)below(100) : (int)below(66000); int fl = below(4) ? 0 : 1 << below(17); static BYTE in[70000]; memset(in, 0, l); E; x = recv(s, (char *)in, l, fl); SAY("%d %s recv %d %x: %d %d %08x\n", i, what, l, fl, x, x < 0 ? L : 0, hash(in, l)); } break;
    case 9: if (!at[j].ss_family) break; { int l = below(200); E; x = sendto(s, (char *)big, l, 0, (void *)&at[j], lenof(j)); SAY("%d %s sendto %d: %d %d\n", i, what, l, x, x < 0 ? L : 0); } break;
    case 10: { struct sockaddr_storage a; int l = below(5) ? (int)sizeof a : (int)below(30), m = below(200); static BYTE in[200]; memset(in, 0, 200); E; x = recvfrom(s, (char *)in, m, 0, (void *)&a, &l); SAY("%d %s recvfrom %d: %d %d len %d %08x\n", i, what, m, x, x < 0 ? L : 0, l, hash(in, 200)); } break;
    case 11: { WSABUF b[4]; int c = below(5); static BYTE in[4][3000]; memset(in, 0, sizeof in); for (int q = 0; q < 4; q++) b[q].len = below(3000), b[q].buf = (char *)in[q]; f = below(5) ? 0 : MSG_PEEK; E; x = WSARecv(s, b, c, &n, &f, NULL, NULL); SAY("%d %s WSARecv %d: %d %d %lu %lx %08x\n", i, what, c, x, x ? L : 0, n, f, hash(in, sizeof in)); } break;
    case 12: { WSABUF b[4]; int c = below(5); for (int q = 0; q < 4; q++) b[q].len = below(3000), b[q].buf = (char *)big + below(5000); E; x = WSASend(s, b, c, &n, 0, NULL, NULL); SAY("%d %s WSASend %d: %d %d %lu\n", i, what, c, x, x ? L : 0, n); } break;
    case 13: { int h = below(4); E; x = shutdown(s, h); SAY("%d %s shutdown %d: %d %d\n", i, what, h, x, x ? L : 0); } break;
    case 14: { E; x = closesocket(s); SAY("%d %s close: %d %d\n", i, what, x, x ? L : 0); if (s == pool[k]) live[k] = 0; } break;
    case 15: { fd_set rd, w, e; FD_ZERO(&rd), FD_ZERO(&w), FD_ZERO(&e); for (int q = 0; q < MANY; q++) if (live[q]) { if (below(2)) FD_SET(pool[q], &rd); if (below(2)) FD_SET(pool[q], &w); if (below(2)) FD_SET(pool[q], &e); } struct timeval t = {0, 0}; E; x = select(0, below(5) ? &rd : NULL, below(5) ? &w : NULL, below(5) ? &e : NULL, &t); int bits = 0; for (int q = 0; q < MANY; q++) if (live[q]) bits = bits * 8 + !!FD_ISSET(pool[q], &rd) + 2 * !!FD_ISSET(pool[q], &w) + 4 * !!FD_ISSET(pool[q], &e); SAY("%d select: %d %d %x\n", i, x, x < 0 ? L : 0, bits); } break;
    case 16: { WSAPOLLFD p[MANY]; for (int q = 0; q < MANY; q++) p[q].fd = live[q] ? pool[q] : INVALID_SOCKET, p[q].events = below(3) ? (below(2) ? POLLIN : 0) | (below(2) ? POLLOUT : 0) : 1 << below(12), p[q].revents = 5; E; x = WSAPoll(p, MANY, 0); SAY("%d WSAPoll: %d %d", i, x, x < 0 ? L : 0); for (int q = 0; q < MANY; q++) SAY(" %x", p[q].revents); SAY("\n"); } break;
    case 17: { int level = (int[]){SOL_SOCKET, SOL_SOCKET, SOL_SOCKET, IPPROTO_IP, IPPROTO_TCP, IPPROTO_IPV6, 1234}[below(7)]; static const int SO[] = {1, 2, 4, 8, 0x10, 0x20, 0x40, 0x80, 0x100, 0x1001, 0x1002, 0x1005, 0x1006, 0x1007, 0x1008, ~0x80, ~4, 0x7777}; int o = level == SOL_SOCKET ? SO[below(18)] : (int)below(32); BYTE v[24]; memset(v, 0xEE, 24); int l = below(3) ? 4 : (int)below(20); E; x = getsockopt(s, level, o, (char *)v, &l); SAY("%d %s get %x %x: %d %d %d %08x\n", i, what, level, o, x, x ? L : 0, l, hash(v, 24)); } break;
    case 18: { static const int SO[] = {4, 8, 0x20, 0x80, 0x100, 0x1005, 0x1006, ~0x80, ~4, 0x1008}; int level = (int[]){SOL_SOCKET, IPPROTO_IP, IPPROTO_TCP, IPPROTO_IPV6}[below(4)]; int o = level == SOL_SOCKET ? SO[below(10)] : (int)(1 + below(30)); DWORD v[2] = {below(2) ? below(2) : r() >> below(32), 0}; int l = below(4) ? 4 : (int)below(9); if (o == 0x80 || o == ~0x80) v[0] = 0; E; x = setsockopt(s, level, o, (char *)v, l); SAY("%d %s set %x %x %lx %d: %d %d\n", i, what, level, o, v[0], l, x, x ? L : 0); } break;
    case 19: { u_long v = 1; long c = (long[]){FIONREAD, FIONBIO, SIOCATMARK, 0x1234}[below(4)]; E; x = ioctlsocket(s, c, &v); SAY("%d %s ioctl %lx: %d %d %lu\n", i, what, c, x, x ? L : 0, v); } break;
    }
}
static void catalog(void) {
    static BYTE out[20000]; char h[256]; DWORD n = sizeof out; int x = WSAEnumProtocolsW(NULL, (void *)out, &n); SAY("protocols %d %lu %08x\n", x, n, hash(out, n)); n = sizeof out; x = WSAEnumProtocolsA(NULL, (void *)out, &n); SAY("protocolsA %d %lu %08x\n", x, n, hash(out, n));
    n = 10; x = WSAEnumProtocolsW(NULL, (void *)out, &n); SAY("protocols %d %d %lu\n", x, L, n); n = sizeof out; x = WSAEnumNameSpaceProvidersW(&n, (void *)out); SAY("providers %d\n", x);
    for (int k = 0; k < 3000; k++) { int af = below(30), t = below(7), p = below(260); E; SOCKET s = socket(af, t, p); SAY("socket %d %d %d: %d %d\n", af, t, p, s != INVALID_SOCKET, s == INVALID_SOCKET ? L : 0); if (s != INVALID_SOCKET) closesocket(s); }
    gethostname(h, 0); SAY("hostname %d\n", L);
}
/// One step, whose exception ends it alone.
static void step(void (*f)(int), int i) {
    DWORD code = 0;
    FAULT_CODE(code, f(i));
    if (code) SAY("%d exception %lx in %s\n", i, code, f == texts ? "texts" : f == names ? "names" : "socks");
    if (i % 100 == 0) fflush(stdout);
}
int main(int c, char **v) {
    setvbuf(stdout, NULL, _IOFBF, 1 << 16);
    WSADATA d; rs = (c > 1 ? strtoull(v[1], 0, 0) : 7) * 977 + 5; int k = (c > 2 ? atoi(v[2]) : 4) * 1000; WSAStartup(0x202, &d);
    for (int i = 0; i < (int)sizeof big; i++) big[i] = r();
    catalog();
    unsigned long long base = rs;
    for (int i = 0; i < k; i++) rs = base * 31 + i, step(texts, i);
    for (int i = 0; i < k / 2; i++) rs = base * 37 + i, step(names, i);
    for (int i = 0; i < k * 3; i++) {
        if (i % 60 == 0) { for (int q = 0; q < MANY; q++) if (live[q]) closesocket(pool[q]), live[q] = 0; memset(at, 0, sizeof at); }
        rs = base * 41 + i, r(), r(); step(socks, i);
    }
    SAY("end\n"); return 0;
}
