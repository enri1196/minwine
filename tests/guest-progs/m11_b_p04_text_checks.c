// level: crt
// link: ntdll
// ntdll's text functions (D1277) where Wine has none or departs from
// Learn. Every expectation is Learn's or phnt's unless its comment says
// "inferred", or is native run 51923981536's (D1400): "run r1".

#include "m11_b_p04.h"

NT(char *) RtlEthernetAddressToStringA(const void *, char *);
NT(WCHAR *) RtlEthernetAddressToStringW(const void *, WCHAR *);
NT(ULONG) RtlEthernetStringToAddressA(const char *, const char **, void *);
NT(ULONG) RtlEthernetStringToAddressW(const WCHAR *, const WCHAR **, void *);
NT(ULONG) RtlIpv4StringToAddressW(const WCHAR *, BOOLEAN, const WCHAR **, IN_ADDR *);
NT(ULONG) RtlIpv6StringToAddressW(const WCHAR *, const WCHAR **, IN6_ADDR *);
NT(ULONG) RtlIpv4StringToAddressExW(const WCHAR *, BOOLEAN, IN_ADDR *, USHORT *);
NT(ULONG) RtlIpv6StringToAddressExW(const WCHAR *, IN6_ADDR *, ULONG *, USHORT *);
NT(ULONG) RtlStringFromGUIDEx(const GUID *, Unicode *, BOOLEAN);
NT(void) RtlFreeUnicodeString(Unicode *);
NT(void) RtlFreeOemString(Ansi *);
NT(ULONG) RtlUnicodeToOemN(char *, ULONG, ULONG *, const WCHAR *, ULONG);
NT(ULONG) RtlUpcaseUnicodeToOemN(char *, ULONG, ULONG *, const WCHAR *, ULONG);
NT(ULONG) RtlUnicodeStringToOemString(Ansi *, const Unicode *, BOOLEAN);
NT(ULONG) RtlUpcaseUnicodeStringToOemString(Ansi *, const Unicode *, BOOLEAN);
NT(BOOLEAN) RtlEqualComputerName(const Unicode *, const Unicode *);
NT(BOOLEAN) RtlEqualDomainName(const Unicode *, const Unicode *);
NT(ULONG) RtlUnicodeStringToCountedOemString(Ansi *, const Unicode *, BOOLEAN);
NT(ULONG) RtlUpcaseUnicodeStringToCountedOemString(Ansi *, const Unicode *, BOOLEAN);
NT(ULONG) RtlCustomCPToUnicodeN(void *, WCHAR *, ULONG, ULONG *, const char *, ULONG);
NT(ULONG) RtlUnicodeToCustomCPN(void *, char *, ULONG, ULONG *, const WCHAR *, ULONG);
NT(void) RtlInitNlsTables(void *, void *, void *, void *);
NT(void) RtlResetRtlTranslations(void *);
NT(ULONG) RtlDnsHostNameToComputerName(Unicode *, const Unicode *, BOOLEAN);
NT(BOOLEAN) RtlIsNameLegalDOS8Dot3(const Unicode *, Ansi *, BOOLEAN *);
NT(ULONG) RtlGenerate8dot3Name(const Unicode *, BOOLEAN, void *, Unicode *);
NT(BOOLEAN) RtlIsNameInUnUpcasedExpression(const Unicode *, const Unicode *, BOOLEAN, const WCHAR *);
NT(ULONG) RtlLocaleNameToLcid(const WCHAR *, LCID *, ULONG);
NT(ULONG) RtlLcidToLocaleName(LCID, Unicode *, ULONG, BOOLEAN);
NT(BOOLEAN) RtlIsValidLocaleName(const WCHAR *, ULONG);
NT(ULONG) RtlGetParentLocaleName(const WCHAR *, Unicode *, ULONG, BOOLEAN);
NT(BOOLEAN) RtlCultureNameToLCID(const Unicode *, LCID *);
NT(BOOLEAN) RtlLCIDToCultureName(LCID, Unicode *);
NT(ULONG) RtlConvertLCIDToString(LCID, ULONG, ULONG, WCHAR *, ULONG);
NT(BOOLEAN) RtlIsTextUnicode(const void *, ULONG, ULONG *);
NT(WCHAR *) RtlFindUnicodeSubstring(const Unicode *, const Unicode *, BOOLEAN);

typedef struct {
    Unicode String;
    struct {
        UCHAR *Buffer, *StaticBuffer;
        SIZE_T Size, StaticSize;
    } ByteBuffer;
    UCHAR Minimum[2];
} StringBuffer;
NT(ULONG) RtlMultiAppendUnicodeStringBuffer(StringBuffer *, ULONG, const Unicode *);
NT(ULONG) RtlAppendPathElement(ULONG, StringBuffer *, const Unicode *);

static BOOL is(const Unicode *u, const WCHAR *text) {
    size_t n = lstrlenW(text) * sizeof(WCHAR);
    return u->Length == n && !memcmp(u->Buffer, text, n);
}

static void ethernet(void) {
    // Learn's text form is six pairs of hexadecimal digits with '-'.
    const UCHAR mac[6] = {0x00, 0x1B, 0x63, 0x84, 0x45, 0xE6};
    UCHAR a[6], w[6];
    char text[32];
    WCHAR wide[32];
    CHECK(RtlEthernetAddressToStringA(mac, text) == text + 17 && !strcmp(text, "00-1B-63-84-45-E6"));
    CHECK(RtlEthernetAddressToStringW(mac, wide) == wide + 17 && !lstrcmpW(wide, L"00-1B-63-84-45-E6"));
    const char *end;
    const WCHAR *wend;
    EQUAL(RtlEthernetStringToAddressA("00-1b-63-84-45-e6 x", &end, a), 0);
    CHECK(!strcmp(end, " x") && !memcmp(a, mac, 6));
    EQUAL(RtlEthernetStringToAddressW(wide, &wend, w), 0);
    CHECK(wend == wide + 17 && !memcmp(w, mac, 6));
    // Where each stops is inferred, and run r1 confirms it. Windows reads
    // "00:1B:63:84:45:E6" in some way, as far as "00:1B:63:84": which address
    // that makes is open, so it is not asserted.
    static const struct { const char *text; int at; } bad[] = {{"", 0}, {"00-1B-63-84-45", 14}, {"00-1B-63-84-45-G6", 15}, {" 00-1B-63-84-45-E6", 0}};
    for (size_t i = 0; i < COUNT(bad); i++) {
        EQUAL(RtlEthernetStringToAddressA(bad[i].text, &end, a), ST_INVALID_PARAMETER);
        EQUAL(end - bad[i].text, bad[i].at);
    }
}

static void ports(void) {
    // Learn: without a port Port "is zeroed".
    IN_ADDR v4;
    IN6_ADDR v6;
    USHORT port = 0xEEEE;
    ULONG scope = 77;
    EQUAL(RtlIpv4StringToAddressExW(L"203.0.113.9", TRUE, &v4, &port), 0);
    EQUAL(port, 0);
    port = 0xEEEE;
    EQUAL(RtlIpv6StringToAddressExW(L"2001:db8::9", &v6, &scope, &port), 0);
    EQUAL(port, 0);
    EQUAL(scope, 0);
    // Run r1's, where Wine refuses them: a scope with zeroes in front, and a
    // port that is empty or 0 behind the bracket.
    port = 0xEEEE;
    EQUAL(RtlIpv6StringToAddressExW(L"fe80::5%007", &v6, &scope, &port), 0);
    CHECK(scope == 7 && !port);
    static const WCHAR *const no_port[] = {L"[fe80::5]:", L"[fe80::5]:0"};
    for (size_t i = 0; i < COUNT(no_port); i++) {
        port = 0xEEEE, scope = 77;
        EQUAL(RtlIpv6StringToAddressExW(no_port[i], &v6, &scope, &port), 0);
        CHECK(!scope && !port);
    }
    // Learn: the plain form ends at the character after the address, whatever
    // follows it (Wine fails here).
    const WCHAR *end = NULL;
    EQUAL(RtlIpv4StringToAddressW(L"203.0.113.9:0", TRUE, &end, &v4), 0);
    CHECK(end && !lstrcmpW(end, L":0"));
    EQUAL(RtlIpv6StringToAddressW(L"2001:db8::0x7.0.0.1", &end, &v6), 0);
    CHECK(end && !lstrcmpW(end, L"x7.0.0.1") && ((UCHAR *)&v6)[15] == 7);
    // Run r1's, where Wine does otherwise: a part of more than 32 bits is
    // refused at the digit too much, and after a group too long the end is not
    // stored.
    EQUAL(RtlIpv4StringToAddressW(L"203.0x500000007", FALSE, &end, &v4), ST_INVALID_PARAMETER);
    CHECK(end && !lstrcmpW(end, L"7"));
    end = NULL;
    EQUAL(RtlIpv6StringToAddressW(L"fedcb::9", &end, &v6), ST_INVALID_PARAMETER);
    CHECK(!end);
}

static void guids(void) {
    const GUID g = {0x0A1B2C3D, 0x4E5F, 0x6071, {0x82, 0x93, 0xA4, 0xB5, 0xC6, 0xD7, 0xE8, 0xF9}};
    WCHAR buffer[39];
    Unicode s = {4, 76, buffer};
    EQUAL(RtlStringFromGUIDEx(&g, &s, FALSE), ST_BUFFER_TOO_SMALL);
    s.MaximumLength = 78;
    EQUAL(RtlStringFromGUIDEx(&g, &s, FALSE), 0);
    // The small letters are run r1's.
    CHECK(is(&s, L"{0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9}") && s.Buffer == buffer && !buffer[38]);
    EQUAL(RtlStringFromGUIDEx(&g, &s, TRUE), 0);
    CHECK(s.Buffer != buffer && s.Length == 76 && s.MaximumLength == 78 && !lstrcmpW(s.Buffer, buffer));
    RtlFreeUnicodeString(&s);
}

static void oem(void) {
    char out[8];
    ULONG n = 99;
    // Learn: STATUS_BUFFER_OVERFLOW when the buffer takes only a part.
    EQUAL(RtlUpcaseUnicodeToOemN(out, 2, &n, L"abc", 6), ST_BUFFER_OVERFLOW);
    CHECK(n == 2 && !memcmp(out, "AB", 2));
    EQUAL(RtlUnicodeToOemN(out, 2, &n, L"abc", 6), ST_BUFFER_OVERFLOW);
    CHECK(n == 2 && !memcmp(out, "ab", 2));
    EQUAL(RtlUnicodeToOemN(out, 3, NULL, L"abc", 6), 0);
    // Learn: a counted string takes no character without an OEM form.
    Unicode u = us(L"a\x4E2D"), plain = us(L"caf\xE9");
    Ansi d = {0, 8, out};
    EQUAL(RtlUnicodeStringToCountedOemString(&d, &u, FALSE), 0xC0000162);
    EQUAL(RtlUpcaseUnicodeStringToCountedOemString(&d, &u, TRUE), 0xC0000162);
    // Run r1: the descriptor has lost its buffer; so it has without a
    // counted string.
    CHECK(!d.Buffer);
    d = (Ansi){0, 8, out};
    EQUAL(RtlUpcaseUnicodeStringToOemString(&d, &u, FALSE), 0xC0000162);
    CHECK(d.Buffer == out);
    // Run r1: only the upper-case functions write the OEM code page; the
    // others write the ANSI one's bytes (the counted one's are inferred).
    EQUAL(RtlUnicodeStringToCountedOemString(&d, &plain, FALSE), 0);
    CHECK(d.Length == 4 && !memcmp(out, "caf\xE9", 4));
    EQUAL(RtlUpcaseUnicodeStringToCountedOemString(&d, &plain, FALSE), 0);
    CHECK(d.Length == 4 && !memcmp(out, "CAF\x90", 4));
    EQUAL(RtlUnicodeStringToOemString(&d, &plain, FALSE), 0);
    CHECK(d.Length == 4 && !memcmp(out, "caf\xE9", 5));
    EQUAL(RtlUnicodeToOemN(out, 3, &n, L"\xDF\xE9", 4), 0);
    CHECK(n == 2 && !memcmp(out, "\xDF\xE9", 2));
    // Run r1: an empty counted string has no buffer, given or new.
    Unicode empty = us(L"");
    for (BOOLEAN allocate = 0; allocate < 2; allocate++) {
        d = (Ansi){7, 8, out};
        EQUAL(RtlUpcaseUnicodeStringToCountedOemString(&d, &empty, allocate), 0);
        CHECK(!d.Length && !d.MaximumLength && !d.Buffer);
    }
    d = (Ansi){0, 8, out};
    d.MaximumLength = 3;
    EQUAL(RtlUnicodeStringToCountedOemString(&d, &plain, FALSE), ST_BUFFER_OVERFLOW);
    // phnt: RtlFreeOemString leaves the descriptor alone.
    EQUAL(RtlUnicodeStringToOemString(&d, &plain, TRUE), 0);
    char *was = d.Buffer;
    RtlFreeOemString(&d);
    CHECK(d.Buffer == was && d.Length == 4);
    RtlInitNlsTables(NULL, NULL, NULL, NULL);
    RtlResetRtlTranslations(NULL);
}

static void utf8_page(void) {
    // phnt: no table, or one whose code page is 65001, is UTF-8, and its
    // full buffer is STATUS_BUFFER_OVERFLOW.
    USHORT table[32] = {65001};
    for (int i = 0; i < 2; i++) {
        WCHAR w[8];
        char c[8];
        ULONG n = 99;
        EQUAL(RtlCustomCPToUnicodeN(i ? table : NULL, w, sizeof w, &n, "\xC3\xA9x", 3), 0);
        CHECK(n == 4 && w[0] == 0xE9 && w[1] == 'x');
        EQUAL(RtlUnicodeToCustomCPN(i ? table : NULL, c, sizeof c, &n, L"\xE9x", 4), 0);
        CHECK(n == 3 && !memcmp(c, "\xC3\xA9x", 3));
        EQUAL(RtlCustomCPToUnicodeN(i ? table : NULL, w, 2, &n, "\xC3\xA9x", 3), ST_BUFFER_OVERFLOW);
        EQUAL(RtlUnicodeToCustomCPN(i ? table : NULL, c, 2, &n, L"\xE9x", 4), ST_BUFFER_OVERFLOW);
        EQUAL(RtlUnicodeToCustomCPN(i ? table : NULL, c, 8, NULL, L"\xE9x", 4), 0);
    }
}

static void computers(void) {
    // winbase.h: the leftmost label, cut to 15 characters. The upper case
    // and the statuses are inferred.
    WCHAR buffer[16];
    Unicode d = {0, sizeof buffer, buffer}, host = us(L"lathe-seven.shop.example"), longer = us(L"an-overlong-host-name");
    EQUAL(RtlDnsHostNameToComputerName(&d, &host, FALSE), 0);
    CHECK(is(&d, L"LATHE-SEVEN"));
    EQUAL(RtlDnsHostNameToComputerName(&d, &longer, FALSE), 0);
    CHECK(is(&d, L"AN-OVERLONG-HOS"));
    d.MaximumLength = 30;
    EQUAL(RtlDnsHostNameToComputerName(&d, &longer, FALSE), ST_BUFFER_OVERFLOW);
    EQUAL(RtlDnsHostNameToComputerName(&d, &host, TRUE), 0);
    CHECK(is(&d, L"LATHE-SEVEN") && d.Buffer != buffer);
    RtlFreeUnicodeString(&d);
    host = us(L".example");
    EQUAL(RtlDnsHostNameToComputerName(&d, &host, TRUE), 0xC0000122);
    // Run r1: empty names are not the same one.
    host = us(L"");
    CHECK(!RtlEqualComputerName(&host, &host) && !RtlEqualDomainName(&host, &host));
}

static void short_names(void) {
    // "Naming Files, Paths, and Namespaces": 1 to 31 are not for names.
    Unicode s = us(L"a\tb");
    CHECK(!RtlIsNameLegalDOS8Dot3(&s, NULL, NULL));
    // Run r1: a space may stand first.
    char text[12];
    Ansi legal = {0, 12, text};
    BOOLEAN blank = 9;
    s = us(L" a");
    CHECK(RtlIsNameLegalDOS8Dot3(&s, &legal, &blank) && blank == 1 && legal.Length == 2 && !memcmp(text, " A", 2));

    ULONG context[9] = {0};
    WCHAR out[12], seen[12][12];
    Unicode name = us(L"..Turret + lathe [old].notes"), d = {0, sizeof out, out};
    memset(seen, 0, sizeof seen);
    for (int i = 0; i < 12; i++) {
        BOOLEAN spaces = 9;
        EQUAL(RtlGenerate8dot3Name(&name, FALSE, context, &d), 0);
        // Learn: at most 8.3, upper case, legal, and another each time.
        CHECK(d.Length <= 24 && RtlIsNameLegalDOS8Dot3(&d, NULL, &spaces) && !spaces);
        memcpy(seen[i], out, d.Length);
        for (int k = 0; k < i; k++)
            CHECK(memcmp(seen[k], seen[i], sizeof seen[i]));
    }
    // Leading periods and spaces are left out, and a longer extension keeps
    // two characters (run r1).
    CHECK(!memcmp(seen[0], L"TURRET~1.NO~", 24));
    memset(context, 0, sizeof context);
    name = us(L"a;b,c+d=e");
    EQUAL(RtlGenerate8dot3Name(&name, FALSE, context, &d), 0);
    CHECK(is(&d, L"A_B_C_~1"));
    // Run r1's check digits.
    static const struct { const WCHAR *name, *fifth, *tenth; } digits[] = {
        {L"Long name of a file.text", L"LO2316~1.TE~", L"LO2316~6.TE~"},
        {L"...", L"A535~5", L"A53~10"},
        {L"nine45678", L"NI9449~1", L"NI9449~6"},
        {L"ab", L"AB69D1~5", L"AB69D~10"},
    };
    for (size_t i = 0; i < COUNT(digits); i++) {
        memset(context, 0, sizeof context);
        name = us(digits[i].name);
        for (int k = 1; k <= 10; k++) {
            EQUAL(RtlGenerate8dot3Name(&name, FALSE, context, &d), 0);
            CHECK((k != 5 || is(&d, digits[i].fifth)) && (k != 10 || is(&d, digits[i].tenth)));
        }
    }
}

static WCHAR rot[0x10000];

static void expressions(void) {
    Unicode e = us(L"*.Txt"), n = us(L"notes.tXT"), other = us(L"notes.uyu");
    CHECK(RtlIsNameInUnUpcasedExpression(&e, &n, TRUE, NULL));
    CHECK(!RtlIsNameInUnUpcasedExpression(&e, &n, FALSE, NULL));
    CHECK(!RtlIsNameInUnUpcasedExpression(&e, &other, TRUE, NULL));
    // A table of the caller's: here t and u are the same letter, x and y.
    for (int i = 0; i < 0x10000; i++)
        rot[i] = (WCHAR)i;
    rot['T'] = rot['t'] = rot['u'] = 'T';
    rot['X'] = rot['x'] = rot['y'] = 'X';
    CHECK(RtlIsNameInUnUpcasedExpression(&e, &other, TRUE, rot));
}

static void locales(void) {
    // phnt: which flags each function takes. INVALID_PARAMETER_3 for the
    // others is inferred.
    LCID id = 0;
    WCHAR buffer[16];
    Unicode s = {0, sizeof buffer, buffer};
    EQUAL(RtlLocaleNameToLcid(L"en-US", &id, 3), 0);
    EQUAL(RtlLocaleNameToLcid(L"en-US", &id, 4), ST_INVALID_PARAMETER_3);
    EQUAL(RtlLcidToLocaleName(0x409, &s, 1, FALSE), ST_INVALID_PARAMETER_3);
    CHECK(!RtlIsValidLocaleName(L"en-US", 1) && RtlIsValidLocaleName(L"en-US", 2));
    // The parents are those of [MS-LCID]. A neutral name needs its flag (run
    // r1); that it is then taken is inferred.
    static const struct { const WCHAR *name, *parent; } parents[] = {{L"en-US", L"en"}, {L"fr-ca", L"fr"}, {L"zh-HK", L"zh-Hant"}, {L"zh-CN", L"zh-Hans"}, {L"", L""}};
    EQUAL(RtlGetParentLocaleName(L"en", &s, 0, FALSE), ST_INVALID_PARAMETER_1);
    EQUAL(RtlGetParentLocaleName(L"en", &s, 2, FALSE), 0);
    CHECK(is(&s, L""));
    for (size_t i = 0; i < COUNT(parents); i++) {
        EQUAL(RtlGetParentLocaleName(parents[i].name, &s, 0, FALSE), 0);
        CHECK(is(&s, parents[i].parent));
    }
    s.MaximumLength = 4;
    EQUAL(RtlGetParentLocaleName(L"en-US", &s, 0, FALSE), ST_BUFFER_TOO_SMALL);
    EQUAL(RtlGetParentLocaleName(L"qq-QQ", &s, 0, FALSE), ST_INVALID_PARAMETER_1);
    EQUAL(RtlGetParentLocaleName(L"en-US", &s, 0, TRUE), 0);
    CHECK(is(&s, L"en") && s.Buffer != buffer);
    RtlFreeUnicodeString(&s);
    // phnt: a string without a buffer is refused even then.
    CHECK(RtlGetParentLocaleName(L"en-US", &s, 0, TRUE));

    Unicode name = us(L"de-AT"), bad = us(L"qq-QQ");
    CHECK(RtlCultureNameToLCID(&name, &id) && id == 0xC07);
    CHECK(!RtlCultureNameToLCID(&bad, &id));
    s = (Unicode){0, sizeof buffer, buffer};
    CHECK(RtlLCIDToCultureName(0xC07, &s) && is(&s, L"de-AT"));
    CHECK(!RtlLCIDToCultureName(0x123, &s));
    s.MaximumLength = 10;
    CHECK(!RtlLCIDToCultureName(0xC07, &s));

    // Zeroes up to Padding digits.
    EQUAL(RtlConvertLCIDToString(0x409, 16, 8, buffer, 16), 0);
    CHECK(!lstrcmpW(buffer, L"00000409"));
    EQUAL(RtlConvertLCIDToString(0x409, 10, 0, buffer, 5), 0);
    CHECK(!lstrcmpW(buffer, L"1033"));
    EQUAL(RtlConvertLCIDToString(0x409, 7, 0, buffer, 16), ST_INVALID_PARAMETER);
    EQUAL(RtlConvertLCIDToString(0x409, 10, 0, buffer, 4), ST_BUFFER_OVERFLOW);
}

static ULONG tests(const void *p, ULONG len, ULONG ask, BOOLEAN want) {
    EQUAL(RtlIsTextUnicode(p, len, &ask), want);
    return ask;
}

static void text_kinds(void) {
    // Learn's IsTextUnicode, test by test.
    const WCHAR words[] = L"two words";
    EQUAL(tests(words, 18, IS_TEXT_UNICODE_ASCII16, TRUE), IS_TEXT_UNICODE_ASCII16);
    EQUAL(tests(L"\x4E2D\x6587", 4, IS_TEXT_UNICODE_ASCII16, FALSE), 0);
    EQUAL(tests(words, 18, IS_TEXT_UNICODE_CONTROLS | IS_TEXT_UNICODE_SIGNATURE, TRUE), IS_TEXT_UNICODE_CONTROLS);
    // "Nonzero if the data in the buffer passes the specified tests" (Learn):
    // that this counts for a reversed text's tests alone is inferred.
    EQUAL(tests("\0t\0w\0o\0 ", 8, IS_TEXT_UNICODE_REVERSE_ASCII16, TRUE), IS_TEXT_UNICODE_REVERSE_ASCII16);
    EQUAL(tests(L"\xFFFEz", 4, IS_TEXT_UNICODE_REVERSE_SIGNATURE, TRUE), IS_TEXT_UNICODE_REVERSE_SIGNATURE);
    // A text's terminator is no illegal character, nor ASCII (inferred).
    EQUAL(tests(words, 20, IS_TEXT_UNICODE_ILLEGAL_CHARS | IS_TEXT_UNICODE_ASCII16, FALSE), 0);
    CHECK(RtlIsTextUnicode(words, 20, NULL));
    EQUAL(tests(L"z\xFFFF", 4, IS_TEXT_UNICODE_ILLEGAL_CHARS, FALSE), IS_TEXT_UNICODE_ILLEGAL_CHARS);
    EQUAL(tests(words, 17, IS_TEXT_UNICODE_ODD_LENGTH, FALSE), IS_TEXT_UNICODE_ODD_LENGTH);
    // The text of Learn's remark.
    EQUAL(tests("\x41\x0A\x0D\x1D", 4, IS_TEXT_UNICODE_STATISTICS, TRUE), IS_TEXT_UNICODE_STATISTICS);
    CHECK(RtlIsTextUnicode(words, 18, NULL) && !RtlIsTextUnicode("t", 1, NULL));
}

static void strings(void) {
    Unicode full = us(L"Mill, lathe, mill"), a = us(L"mill"), b = us(L"drill"), none = us(L"");
    CHECK(RtlFindUnicodeSubstring(&full, &a, FALSE) == full.Buffer + 13);
    CHECK(RtlFindUnicodeSubstring(&full, &a, TRUE) == full.Buffer);
    CHECK(!RtlFindUnicodeSubstring(&full, &b, TRUE) && !RtlFindUnicodeSubstring(&a, &full, TRUE));
    CHECK(RtlFindUnicodeSubstring(&full, &none, TRUE) == full.Buffer); // inferred

    WCHAR fixed[8];
    StringBuffer s = {{0, sizeof fixed, fixed}, {(UCHAR *)fixed, (UCHAR *)fixed, sizeof fixed, sizeof fixed}, {0}};
    Unicode parts[3] = {us(L"one"), us(L""), us(L"two")};
    EQUAL(RtlMultiAppendUnicodeStringBuffer(&s, 3, parts), 0);
    CHECK(is(&s.String, L"onetwo") && s.String.Buffer == fixed && !fixed[6]);
    EQUAL(RtlMultiAppendUnicodeStringBuffer(&s, 3, parts), 0);
    CHECK(is(&s.String, L"onetwoonetwo") && s.String.Buffer != fixed && (UCHAR *)s.String.Buffer == s.ByteBuffer.Buffer && !s.String.Buffer[12]);
    // RtlFreeBuffer, an inline of phnt's, frees the process heap's block.
    CHECK(HeapFree(GetProcessHeap(), 0, s.ByteBuffer.Buffer));

    s = (StringBuffer){{0, sizeof fixed, fixed}, {(UCHAR *)fixed, (UCHAR *)fixed, sizeof fixed, sizeof fixed}, {0}};
    Unicode path[3] = {us(L"C:"), us(L"a"), us(L"b\\")};
    for (int i = 0; i < 3; i++)
        EQUAL(RtlAppendPathElement(0, &s, &path[i]), 0);
    // Ours is "C:\a\b\" (inferred). Run r1's is another text, but the run does
    // not say which, so it is only printed here.
    printf("path elements C:, a and b\\: '%.*ls'\n", s.String.Length / 2, s.String.Buffer);
}

int main(void) {
    ethernet();
    ports();
    guids();
    oem();
    utf8_page();
    computers();
    short_names();
    expressions();
    locales();
    text_kinds();
    strings();
    return checked();
}
