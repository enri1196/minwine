// level: crt
// link: ntdll
// ntdll's address text (D1277): IPv4 and IPv6 addresses to and from
// ANSI and wide text. The forms are Learn's (ip2string.h) and RFC 4291's
// section 2.2; each parse prints what is left at the terminator.

#include "m11_b_p04.h"

NT(char *) RtlIpv4AddressToStringA(const IN_ADDR *, char *);
NT(WCHAR *) RtlIpv4AddressToStringW(const IN_ADDR *, WCHAR *);
NT(LONG) RtlIpv4AddressToStringExA(const IN_ADDR *, USHORT, char *, ULONG *);
NT(LONG) RtlIpv4AddressToStringExW(const IN_ADDR *, USHORT, WCHAR *, ULONG *);
NT(LONG) RtlIpv4StringToAddressA(const char *, BOOLEAN, const char **, IN_ADDR *);
NT(LONG) RtlIpv4StringToAddressW(const WCHAR *, BOOLEAN, const WCHAR **, IN_ADDR *);
NT(LONG) RtlIpv4StringToAddressExA(const char *, BOOLEAN, IN_ADDR *, USHORT *);
NT(LONG) RtlIpv4StringToAddressExW(const WCHAR *, BOOLEAN, IN_ADDR *, USHORT *);
NT(char *) RtlIpv6AddressToStringA(const IN6_ADDR *, char *);
NT(WCHAR *) RtlIpv6AddressToStringW(const IN6_ADDR *, WCHAR *);
NT(LONG) RtlIpv6AddressToStringExA(const IN6_ADDR *, ULONG, USHORT, char *, ULONG *);
NT(LONG) RtlIpv6AddressToStringExW(const IN6_ADDR *, ULONG, USHORT, WCHAR *, ULONG *);
NT(LONG) RtlIpv6StringToAddressA(const char *, const char **, IN6_ADDR *);
NT(LONG) RtlIpv6StringToAddressW(const WCHAR *, const WCHAR **, IN6_ADDR *);
NT(LONG) RtlIpv6StringToAddressExA(const char *, IN6_ADDR *, ULONG *, USHORT *);
NT(LONG) RtlIpv6StringToAddressExW(const WCHAR *, IN6_ADDR *, ULONG *, USHORT *);

static WCHAR *widen(const char *s) {
    static WCHAR w[200];
    int i = 0;
    do
        w[i] = (UCHAR)s[i];
    while (s[i++]);
    return w;
}

static void hex(const void *p, int n) {
    for (int i = 0; i < n; i++)
        printf("%02x", ((const UCHAR *)p)[i]);
}

static void v4_parse(const char *s) {
    printf("v4 '%s':", s);
    for (int strict = 0; strict < 2; strict++) {
        IN_ADDR a, w;
        const char *end = "-";
        const WCHAR *wide = widen(s), *wend = L"-";
        memset(&a, 0xEE, 4), memset(&w, 0xEE, 4);
        LONG r = RtlIpv4StringToAddressA(s, strict, &end, &a);
        LONG q = RtlIpv4StringToAddressW(wide, strict, &wend, &w);
        printf(" %s %08lx ", strict ? "strict" : "any", r);
        if (!r)
            hex(&a, 4), printf(" ");
        printf("left '%s'", end);
        printf("%s", r == q && (r || !memcmp(&a, &w, 4)) && lstrlenA(end) == lstrlenW(wend) ? "" : " W differs");
        USHORT port = 0xEEEE, wport = 0xEEEE;
        memset(&a, 0xEE, 4), memset(&w, 0xEE, 4);
        r = RtlIpv4StringToAddressExA(s, strict, &a, &port);
        q = RtlIpv4StringToAddressExW(wide, strict, &w, &wport);
        printf(" ex %08lx", r);
        // Without a port Wine leaves Port alone, where Learn has it zeroed:
        // m11_b_p04_text_checks looks at that.
        if (!r && strchr(s, ':'))
            printf(" port %u", swap16(port));
        printf("%s;", r == q && (r || ((port == wport || !strchr(s, ':')) && !memcmp(&a, &w, 4))) ? "" : " W differs");
    }
    printf("\n");
}

static void v6_parse(const char *s) {
    IN6_ADDR a, w;
    const char *end = "-";
    const WCHAR *wide = widen(s), *wend = L"-";
    memset(&a, 0xEE, 16), memset(&w, 0xEE, 16);
    LONG r = RtlIpv6StringToAddressA(s, &end, &a);
    LONG q = RtlIpv6StringToAddressW(wide, &wend, &w);
    printf("v6 '%s': %08lx ", s, r);
    if (!r)
        hex(&a, 16), printf(" ");
    printf("left '%s'", end);
    printf("%s", r == q && (r || !memcmp(&a, &w, 16)) && lstrlenA(end) == lstrlenW(wend) ? "" : " W differs");
    ULONG scope = 77, wscope = 77;
    USHORT port = 0xEEEE, wport = 0xEEEE;
    r = RtlIpv6StringToAddressExA(s, &a, &scope, &port);
    q = RtlIpv6StringToAddressExW(wide, &w, &wscope, &wport);
    printf(" ex %08lx", r);
    if (!r)
        printf(" scope %lu port %u", scope, swap16(port));
    printf("%s\n", r == q && (r || (scope == wscope && port == wport)) ? "" : " W differs");
}

static void v4_text(UCHAR a, UCHAR b, UCHAR c, UCHAR d, USHORT port) {
    UCHAR raw[4] = {a, b, c, d};
    const IN_ADDR *ip = (const IN_ADDR *)raw;
    char s[64];
    WCHAR w[64];
    char *end = RtlIpv4AddressToStringA(ip, s);
    WCHAR *wend = RtlIpv4AddressToStringW(ip, w);
    printf("v4 text %s end %d %d %ls;", s, (int)(end - s), (int)(wend - w), w);
    ULONG n = 64, m = 64;
    LONG r = RtlIpv4AddressToStringExA(ip, swap16(port), s, &n), q = RtlIpv4AddressToStringExW(ip, swap16(port), w, &m);
    printf(" ex %08lx %lu %s %08lx %lu %ls;", r, n, s, q, m, w);
    ULONG exact = n, less = n - 1, none = 0;
    r = RtlIpv4AddressToStringExA(ip, swap16(port), s, &exact);
    q = RtlIpv4AddressToStringExW(ip, swap16(port), w, &less);
    printf(" exact %08lx %lu less %08lx %lu", r, exact, q, less);
    r = RtlIpv4AddressToStringExA(ip, swap16(port), s, &none);
    printf(" none %08lx %lu\n", r, none);
}

static void v6_text(const char *what, const USHORT group[8], ULONG scope, USHORT port) {
    USHORT raw[8];
    for (int i = 0; i < 8; i++)
        raw[i] = swap16(group[i]);
    const IN6_ADDR *ip = (const IN6_ADDR *)raw;
    char s[80];
    WCHAR w[80];
    char *end = RtlIpv6AddressToStringA(ip, s);
    WCHAR *wend = RtlIpv6AddressToStringW(ip, w);
    printf("v6 text %s: %s end %d %s;", what, s, (int)(end - s), wend - w == end - s && lstrlenW(w) == end - s ? "same" : "W differs");
    ULONG n = 80, m = 80;
    LONG r = RtlIpv6AddressToStringExA(ip, scope, swap16(port), s, &n);
    LONG q = RtlIpv6AddressToStringExW(ip, scope, swap16(port), w, &m);
    printf(" ex %08lx %lu %s %08lx %lu %ls;", r, n, s, q, m, w);
    ULONG less = n - 1;
    r = RtlIpv6AddressToStringExA(ip, scope, swap16(port), s, &less);
    printf(" less %08lx %lu\n", r, less);
}

int main(void) {
    static const char *const v4[] = {
        // Four parts, and what follows them.
        "192.0.2.33", "0.0.0.0", "255.255.255.255", "198.51.100.7/24", "198.51.100.7 x", "198.51.100.7.", "198.51.100.7.9",
        // Learn's shorter forms: a 16-, 24- and 32-bit last part.
        "128.10.770", "10.66051", "3405803777", "128.10.65536", "10.16777216", "4294967296", "128.256.1",
        // Hexadecimal and octal parts, and digits that are not of the base.
        "0xC0.0x0.0x2.0x21", "0300.0.02.041", "0xC0000221", "030000001041", "0x", "0xg", "09.1.1.1", "192.0.2.08", "192.0.2.0",
        // Parts out of range or missing.
        "256.1.1.1", "192.0.2.300", "192.0.2", "192..2.1", ".192.0.2.1", "192.0.2.", "", "host", "-1.2.3.4", " 192.0.2.1", "1920.0.2.1",
        "192.0.2.0001", "192.0.2.1a", "0", "00", "192.017x", "0578.1", "7.", ".", "0x7.0x", "192.0.2.4294967299",
        // A port.
        "192.0.2.33:80", "192.0.2.33:65535", "192.0.2.33:0x1F90", "192.0.2.33:0120",
        "192.0.2.33 80", "3405803777:443",
    };
    // Not a port. Wine's plain form refuses these too, where by Learn it ends
    // at the colon: m11_b_p04_text_checks looks at that.
    static const char *const bad_port[] = {
        "192.0.2.33:65536", "192.0.2.33:0", "192.0.2.33:", "192.0.2.33:80x", "192.0.2.33:-1",
    };
    static const char *const v6[] = {
        // RFC 4291's preferred and compressed forms.
        "2001:db8:1:2:3:4:5:6", "2001:DB8::a:B:c", "::", "::7", "7::", "ff02::1:ff00:0", "2001:db8:0:0:9::", "::2:3:4:5:6:7:8",
        "1:2:3:4:5:6:7::", "1:2:3::4:5:6:7:8", "2001:0db8:0001:0000:0000:0000:0000:000f",
        // An IPv4 address at the end.
        "::198.51.100.9", "::ffff:198.51.100.9", "64:ff9b::198.51.100.9", "1:2:3:4:5:6:198.51.100.9", "1:2:3:4:5:6:7:198.51.100.9",
        "::198.51.100", "::198.51.100.256", "::198.51.100.9:5", "::ffff:198.051.100.9", "::ffff:1.2.3.0004", "1:2:3:4:5::198.51.100.9", "1:2:3:4:5:6::198.51.100.9",
        // Learn's malformed "::::", and other text after an address.
        "::::", "2001:db8::1::2", "2001:db8::1/64", "2001:db8::1 z", "1:2:3:4:5:6:7:8:9", "1:2:3:4:5:6:7:8:", "2001:db8::12345", "2001:db8::g",
        // Not addresses.
        "", ":", ":1", "1:2:3:4:5:6:7", "g::1", "7:6:", "7:q", "::7:", "::7.7", "::7.7.7.777", "::7.7.7.x", "2001:db8:", "198.51.100.9", "1:2:3:4:5:6:7:8g", "1::2:",
        // A scope and a port. Wine refuses "%007", "]:" and "]:0", which
        // Windows takes: m11_b_p04_text_checks has them.
        "fe80::5%9", "fe80::5%", "fe80::5%4294967295", "fe80::5%4294967296", "fe80::5%eth0", "fe80::5%0x1", "fe80::5%0", "fe80::5%10", "fe80::5%9 ",
        "[fe80::5]", "[fe80::5%9]:8080", "[fe80::5]:0x50", "[fe80::5]:010", "[fe80::5]:65536", "[fe80::5", "fe80::5]", "fe80::5:",
        "[fe80::5]80", "[fe80::5]:80 ", "[[fe80::5]]", "[]", "[fe80::5%9",
    };
    v4_text(192, 0, 2, 33, 0);
    v4_text(10, 200, 30, 4, 8443);
    v4_text(255, 255, 255, 255, 65535);
    v4_text(0, 0, 0, 0, 1);
    for (size_t i = 0; i < COUNT(v4); i++)
        v4_parse(v4[i]);
    for (size_t i = 0; i < COUNT(bad_port); i++) {
        IN_ADDR a;
        USHORT port;
        printf("v4 '%s': ex %08lx\n", bad_port[i], RtlIpv4StringToAddressExA(bad_port[i], TRUE, &a, &port));
    }
    v6_text("zeroes", (const USHORT[8]){0}, 0, 0);
    v6_text("loopback", (const USHORT[8]){0, 0, 0, 0, 0, 0, 0, 1}, 0, 443);
    v6_text("no zeroes", (const USHORT[8]){0x2001, 0xdb8, 0xa, 0xbc, 0xdef, 0x1234, 0xffff, 1}, 0, 0);
    v6_text("scope", (const USHORT[8]){0xfe80, 0, 0, 0, 0, 0, 0, 5}, 12, 0);
    v6_text("scope and port", (const USHORT[8]){0xfe80, 0, 0, 0, 0, 0, 0, 5}, 4294967295u, 65535);
    v6_text("one zero", (const USHORT[8]){0x2001, 0xdb8, 0, 1, 2, 3, 4, 5}, 0, 0);
    v6_text("the longer run", (const USHORT[8]){0x2001, 0, 0, 4, 0, 0, 0, 8}, 0, 0);
    v6_text("two equal runs", (const USHORT[8]){0x2001, 0, 0, 4, 0, 0, 7, 8}, 0, 0);
    v6_text("run at the end", (const USHORT[8]){0x2001, 0xdb8, 3, 4, 5, 6, 0, 0}, 0, 0);
    v6_text("run at the start", (const USHORT[8]){0, 0, 0, 4, 5, 6, 7, 8}, 0, 0);
    v6_text("seven groups", (const USHORT[8]){0, 0, 0, 0, 0, 0, 0, 0xffff}, 0, 0);
    v6_text("mapped", (const USHORT[8]){0, 0, 0, 0, 0, 0xffff, 0xc633, 0x6409}, 0, 0);
    v6_text("mapped zero", (const USHORT[8]){0, 0, 0, 0, 0, 0xffff, 0, 0}, 0, 0);
    v6_text("mapped, small", (const USHORT[8]){0, 0, 0, 0, 0, 0xffff, 0, 9}, 0, 0);
    v6_text("translated, small", (const USHORT[8]){0, 0, 0, 0, 0xffff, 0, 0, 9}, 0, 0);
    v6_text("ISATAP, small", (const USHORT[8]){0xfe80, 0, 0, 0, 0, 0x5efe, 0, 9}, 0, 0);
    v6_text("compatible", (const USHORT[8]){0, 0, 0, 0, 0, 0, 0xc633, 0x6409}, 0, 0);
    v6_text("compatible, small", (const USHORT[8]){0, 0, 0, 0, 0, 0, 1, 0}, 0, 0);
    v6_text("ISATAP", (const USHORT[8]){0xfe80, 0, 0, 0, 0, 0x5efe, 0xc633, 0x6409}, 0, 0);
    v6_text("ISATAP, global", (const USHORT[8]){0x2001, 0xdb8, 1, 2, 0x200, 0x5efe, 0xc633, 0x6409}, 0, 0);
    v6_text("ISATAP, neither", (const USHORT[8]){0x2001, 0xdb8, 1, 2, 0x100, 0x5efe, 0xc633, 0x6409}, 0, 0);
    v6_text("translated", (const USHORT[8]){0, 0, 0, 0, 0xffff, 0, 0xc633, 0x6409}, 0, 0);
    v6_text("NAT64", (const USHORT[8]){0x64, 0xff9b, 0, 0, 0, 0, 0xc633, 0x6409}, 0, 0);
    for (size_t i = 0; i < COUNT(v6); i++)
        v6_parse(v6[i]);
    IN_ADDR a = {0};
    IN6_ADDR a6 = {0};
    ULONG n = 40;
    char s[40];
    USHORT port;
    printf("null: %08lx %08lx %08lx %08lx\n", RtlIpv4AddressToStringExA(&a, 0, NULL, &n), RtlIpv4AddressToStringExA(&a, 0, s, NULL),
           RtlIpv6AddressToStringExA(&a6, 0, 0, NULL, &n), RtlIpv6AddressToStringExA(&a6, 0, 0, s, NULL));
    printf("null: %08lx %08lx\n", RtlIpv4StringToAddressExA("1.2.3.4", TRUE, &a, NULL), RtlIpv4StringToAddressExA(NULL, TRUE, &a, &port));
    return 0;
}
