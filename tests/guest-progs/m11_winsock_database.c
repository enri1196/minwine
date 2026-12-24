// level: kernel32-only
// link: ws2_32
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D1074): getprotobyname, getprotobynumber, getservbyname and
// getservbyport, which a game's online SDK imports by ordinal.
//
// - WSANOTINITIALISED before WSAStartup; NULL names (WSAEFAULT, Learn).
// - tcp, udp, icmp and ip by name and number; http, https, domain and ntp
//   by name and port, with and without a protocol.
// - The structures' Win64 layouts, the port in network order, the alias
//   list's NULL; the same thread's next call reuses the buffer (Learn).
// - The exports' ordinals, 53 to 56, in ws2_32 and wsock32 (observed).
//
// Self-checking (D49): "FAIL <name> got <value> want <value>" for each
// difference and the failure count as the exit code. What D1074 marks
// inferred is printed as "observe" lines, for a native run to compare; so
// are the entries of Windows' own protocol and services files (minwine has
// neither file and prints "absent").

#define WIN32_LEAN_AND_MEAN
#include <winsock2.h>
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

static int text_eq(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static void expect_text(const char *name, const char *got, const char *want) {
    if (!got || !text_eq(got, want)) {
        failures++;
        out("FAIL ");
        out(name);
        out(" got ");
        out(got ? got : "(null)");
        out(" want ");
        out(want);
        out("\n");
    }
}

static void expect_null(const char *name, const void *got, int error) {
    int e = WSAGetLastError();
    expect(name, got != 0, 0);
    expect(name, e, error);
}

static void aliases(char **a) {
    for (; *a; a++) {
        out(" ");
        out(*a);
    }
    out("\n");
}

static void observe_proto(const char *name, const struct protoent *p) {
    int e = WSAGetLastError();
    out("observe ");
    out(name);
    if (!p) {
        out(" NULL err=");
        dec(e);
        out("\n");
        return;
    }
    out(" ");
    out(p->p_name);
    out(" ");
    dec(p->p_proto);
    aliases(p->p_aliases);
}

static void observe_serv(const char *name, const struct servent *s) {
    int e = WSAGetLastError();
    out("observe ");
    out(name);
    if (!s) {
        out(" NULL err=");
        dec(e);
        out("\n");
        return;
    }
    out(" ");
    out(s->s_name);
    out(" ");
    dec(ntohs(s->s_port));
    out("/");
    out(s->s_proto);
    aliases(s->s_aliases);
}

static void protocols(void) {
    static const struct {
        const char *name;
        int number;
    } known[] = {{"ip", 0}, {"icmp", 1}, {"tcp", 6}, {"udp", 17}};
    for (int i = 0; i < 4; i++) {
        struct protoent *p = getprotobyname(known[i].name);
        expect(known[i].name, p != 0, 1);
        if (p) {
            expect("p_proto", p->p_proto, known[i].number);
            expect_text("p_name", p->p_name, known[i].name);
            expect("p_aliases", p->p_aliases != 0, 1);
        }
        struct protoent *q = getprotobynumber(known[i].number);
        expect("getprotobynumber", q != 0, 1);
        if (q) {
            expect_text("p_name by number", q->p_name, known[i].name);
            expect("p_proto by number", q->p_proto, known[i].number);
        }
        expect("one protoent a thread", p == q, 1);
    }
    expect("protoent size", sizeof(struct protoent), sizeof(void *) == 8 ? 24 : 12);
    WSASetLastError(0);
    expect_null("getprotobyname NULL", getprotobyname(0), WSAEFAULT);
    observe_proto("proto-TCP", getprotobyname("TCP"));
    observe_proto("proto-tCp", getprotobyname("tCp"));
    observe_proto("proto-unknown", getprotobyname("nosuchproto"));
    observe_proto("proto-empty", getprotobyname(""));
    observe_proto("proto-number-as-name", getprotobyname("6"));
    observe_proto("proto-number-255", getprotobynumber(255));
    observe_proto("proto-number-minus-1", getprotobynumber(-1));
    observe_proto("proto-number-65542", getprotobynumber(65542));
}

static void service(const char *name, const char *proto, int port, const char *want_proto) {
    struct servent *s = getservbyname(name, proto);
    expect(name, s != 0, 1);
    if (s) {
        expect_text("s_name", s->s_name, name);
        expect("s_port", (unsigned short)s->s_port, htons(port));
        expect_text("s_proto", s->s_proto, want_proto);
        expect("s_aliases", s->s_aliases != 0, 1);
    }
    struct servent *t = getservbyport(htons(port), proto);
    expect("getservbyport", t != 0, 1);
    if (t) {
        expect_text("s_name by port", t->s_name, name);
        expect_text("s_proto by port", t->s_proto, want_proto);
    }
    expect("one servent a thread", s == t, 1);
}

static void services(void) {
    service("http", "tcp", 80, "tcp");
    service("https", "tcp", 443, "tcp");
    service("domain", "udp", 53, "udp");
    service("domain", "tcp", 53, "tcp");
    service("ntp", "udp", 123, "udp");
    service("http", 0, 80, "tcp");
    expect("servent size", sizeof(struct servent), sizeof(void *) == 8 ? 32 : 16);
    WSASetLastError(0);
    expect_null("getservbyname NULL", getservbyname(0, "tcp"), WSAEFAULT);
    observe_serv("serv-alias-www", getservbyname("www", "tcp"));
    observe_serv("serv-case", getservbyname("HTTP", "TCP"));
    observe_serv("serv-domain-any", getservbyname("domain", 0));
    observe_serv("serv-unknown", getservbyname("nosuchservice", "tcp"));
    observe_serv("serv-unknown-proto", getservbyname("http", "nosuchproto"));
    observe_serv("serv-empty-proto", getservbyname("http", ""));
    observe_serv("serv-number-as-name", getservbyname("80", "tcp"));
    observe_serv("serv-ntp-tcp", getservbyname("ntp", "tcp"));
    observe_serv("serv-port-53-any", getservbyport(htons(53), 0));
    observe_serv("serv-port-1", getservbyport(htons(1), "tcp"));
    observe_serv("serv-port-high-bits", getservbyport(0x10000 | htons(80), "tcp"));
}

static void ordinals(const WCHAR *dll) {
    static const char *names[] = {"getprotobyname", "getprotobynumber", "getservbyname", "getservbyport"};
    HMODULE m = LoadLibraryW(dll);
    expect("module", m != 0, 1);
    for (int i = 0; m && i < 4; i++) {
        FARPROC f = GetProcAddress(m, names[i]);
        expect(names[i], f != 0, 1);
        expect("ordinal", f == GetProcAddress(m, (const char *)(ULONG_PTR)(53 + i)), 1);
    }
}

/// The entries of `drivers\etc\<name>`, without comments.
static void file(const char *name, const WCHAR *path) {
    static char text[65536];
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE) {
        out("observe ");
        out(name);
        out(" absent\n");
        return;
    }
    DWORD n = 0;
    ReadFile(h, text, sizeof text - 1, &n, 0);
    CloseHandle(h);
    text[n] = 0;
    for (char *p = text; *p;) {
        char *line = p;
        while (*p && *p != '\n')
            p++;
        if (*p)
            *p++ = 0;
        char *end = line;
        while (*end && *end != '#' && *end != '\r')
            end++;
        *end = 0;
        while (*line == ' ' || *line == '\t')
            line++;
        if (!*line)
            continue;
        out("observe ");
        out(name);
        out(" ");
        out(line);
        out("\n");
    }
}

void entry(void) {
    expect_null("getprotobyname early", getprotobyname("tcp"), WSANOTINITIALISED);
    expect_null("getprotobynumber early", getprotobynumber(6), WSANOTINITIALISED);
    expect_null("getservbyname early", getservbyname("http", "tcp"), WSANOTINITIALISED);
    expect_null("getservbyport early", getservbyport(htons(80), "tcp"), WSANOTINITIALISED);
    WSADATA d;
    expect("WSAStartup", WSAStartup(MAKEWORD(2, 2), &d), 0);
    protocols();
    services();
    ordinals(L"ws2_32.dll");
    ordinals(L"wsock32.dll");
    WSACleanup();
    file("protocol-file", L"C:\\Windows\\System32\\drivers\\etc\\protocol");
    file("services-file", L"C:\\Windows\\System32\\drivers\\etc\\services");
    out(failures ? "m11_winsock_database failed\n" : "m11_winsock_database ok\n");
    ExitProcess(failures);
}
