// level: crt
// link: ntdll
// ntdll's GUID, OEM, code page and locale name text, computer names and
// short names (D1277), as far as Wine has them and agrees with Learn
// (ntifs.h, wdm.h) and phnt; m11_b_p04_text_checks has the rest.

#include "m11_b_p04.h"

typedef struct {
    USHORT CodePage, MaximumCharacterSize, DefaultChar, UniDefaultChar, TransDefaultChar, TransUniDefaultChar, DBCSCodePage;
    UCHAR LeadByte[12];
    USHORT *MultiByteTable;
    void *WideCharTable;
    USHORT *DBCSRanges, *DBCSOffsets;
} CodePageTable;

NT(LONG) RtlGUIDFromString(const Unicode *, GUID *);
NT(LONG) RtlStringFromGUID(const GUID *, Unicode *);
NT(void) RtlFreeUnicodeString(Unicode *);
NT(LONG) RtlLocaleNameToLcid(const WCHAR *, LCID *, ULONG);
NT(LONG) RtlLcidToLocaleName(LCID, Unicode *, ULONG, BOOLEAN);
NT(BOOLEAN) RtlIsValidLocaleName(const WCHAR *, ULONG);
NT(void) RtlFreeOemString(Ansi *);
NT(LONG) RtlOemStringToUnicodeString(Unicode *, const Ansi *, BOOLEAN);
NT(LONG) RtlUnicodeStringToOemString(Ansi *, const Unicode *, BOOLEAN);
NT(LONG) RtlUpcaseUnicodeStringToOemString(Ansi *, const Unicode *, BOOLEAN);
NT(LONG) RtlUpcaseUnicodeStringToCountedOemString(Ansi *, const Unicode *, BOOLEAN);
NT(LONG) RtlUnicodeToOemN(char *, ULONG, ULONG *, const WCHAR *, ULONG);
NT(LONG) RtlUpcaseUnicodeToOemN(char *, ULONG, ULONG *, const WCHAR *, ULONG);
NT(ULONG) RtlOemStringToUnicodeSize(const Ansi *);
NT(ULONG) RtlxOemStringToUnicodeSize(const Ansi *);
NT(ULONG) RtlUnicodeStringToOemSize(const Unicode *);
NT(ULONG) RtlxUnicodeStringToOemSize(const Unicode *);
NT(void) RtlInitCodePageTable(USHORT *, CodePageTable *);
NT(LONG) RtlCustomCPToUnicodeN(CodePageTable *, WCHAR *, ULONG, ULONG *, const char *, ULONG);
NT(LONG) RtlUnicodeToCustomCPN(CodePageTable *, char *, ULONG, ULONG *, const WCHAR *, ULONG);
NT(LONG) RtlUpcaseUnicodeToCustomCPN(CodePageTable *, char *, ULONG, ULONG *, const WCHAR *, ULONG);
NT(BOOLEAN) RtlEqualComputerName(const Unicode *, const Unicode *);
NT(BOOLEAN) RtlEqualDomainName(const Unicode *, const Unicode *);
NT(BOOLEAN) RtlIsNameLegalDOS8Dot3(const Unicode *, Ansi *, BOOLEAN *);

static void bytes(const void *p, int n) {
    printf("'");
    for (int i = 0; i < n; i++) {
        UCHAR c = ((const UCHAR *)p)[i];
        printf(c >= 0x20 && c < 0x7F ? "%c" : "\\%02x", c);
    }
    printf("'");
}
static void wide(const WCHAR *p, int n) {
    printf("'");
    for (int i = 0; i < n; i++)
        printf(p[i] >= 0x20 && p[i] < 0x7F ? "%c" : "\\%04x", p[i]);
    printf("'");
}

static void guid(const WCHAR *text) {
    Unicode s = us(text), back = {0, 0, NULL};
    GUID g;
    memset(&g, 0xEE, sizeof g);
    LONG r = RtlGUIDFromString(&s, &g);
    printf("guid %ls: %08lx", text, r);
    if (!r) {
        r = RtlStringFromGUID(&g, &back);
        printf(" %08lx-%04x-%04x %02x%02x, back %08lx %u %u %ls", g.Data1, g.Data2, g.Data3, g.Data4[0], g.Data4[7], r, back.Length,
               back.MaximumLength, lstrcmpiW(back.Buffer, text) ? L"another text" : L"the same text");
        RtlFreeUnicodeString(&back);
    }
    printf("\n");
}

typedef LONG(NTAPI *ToOem)(Ansi *, const Unicode *, BOOLEAN);

static void to_oem(const char *what, ToOem f, const WCHAR *text, int room) {
    char buffer[40];
    Unicode s = us(text);
    Ansi d = {7, (USHORT)room, buffer};
    memset(buffer, '#', sizeof buffer);
    LONG r = f(&d, &s, room < 0);
    printf("%s ", what);
    wide(text, s.Length / 2);
    printf(" room %d: %08lx", room, r);
    if (!r && d.Buffer)
        printf(" %u %u ", d.Length, d.MaximumLength), bytes(d.Buffer, room < 0 ? d.Length : 12);
    else if (!r)
        printf(" %u %u null", d.Length, d.MaximumLength);
    printf("\n");
    if (room < 0 && !r)
        RtlFreeOemString(&d);
}

static void to_unicode(const char *text, int room) {
    WCHAR buffer[40];
    Ansi s = as(text);
    Unicode d = {7, (USHORT)room, buffer};
    memset(buffer, '#', sizeof buffer);
    LONG r = RtlOemStringToUnicodeString(&d, &s, room < 0);
    printf("from oem ");
    bytes(text, s.Length);
    printf(" room %d: %08lx", room, r);
    if (!r)
        printf(" %u %u ", d.Length, d.MaximumLength), wide(d.Buffer, d.Length / 2 + 1);
    printf(" sizes %lu %lu\n", RtlOemStringToUnicodeSize(&s), RtlxOemStringToUnicodeSize(&s));
    if (room < 0 && !r)
        RtlFreeUnicodeString(&d);
}

static void oem_n(const WCHAR *text, const WCHAR *other, ULONG room) {
    char out[24];
    ULONG n = 99, len = 2 * lstrlenW(text);
    memset(out, '#', sizeof out);
    LONG r = RtlUnicodeToOemN(out, room, &n, text, len);
    printf("oem n ");
    wide(text, len / 2);
    printf(" room %lu: %08lx %lu ", room, r, n);
    bytes(out, 10);
    memset(out, '#', sizeof out);
    n = 99;
    r = RtlUpcaseUnicodeToOemN(out, room, &n, other, 2 * lstrlenW(other));
    printf(", upper ");
    wide(other, lstrlenW(other));
    printf(" %08lx %lu ", r, n);
    bytes(out, 10);
    printf("\n");
}

// A code page file's words as RtlInitCodePageTable reads them: the header of
// 13, the count of words up to the reverse table, 256 characters, no glyphs,
// no lead bytes, and the byte of each character. The page is ours: the upper
// half counts down from U+04FF, and everything else is `?` (0x3F).
static USHORT page[13 + 1 + 256 + 1 + 1 + 1 + 0x8000];

static void custom(void) {
    CodePageTable t;
    memset(&t, 0xEE, sizeof t);
    USHORT head[13] = {13, 9001, 1, '?', '?', '?', '?'};
    memcpy(page, head, sizeof head);
    page[13] = 256 + 1 + 1;
    for (int i = 0; i < 256; i++)
        page[14 + i] = (USHORT)(i < 128 ? i : 0x4FF - (i - 128));
    UCHAR *reverse = (UCHAR *)&page[13 + 1 + 256 + 1 + 1];
    memset(reverse, '?', 0x10000);
    for (int i = 0; i < 256; i++)
        reverse[page[14 + i]] = (UCHAR)i;
    RtlInitCodePageTable(page, &t);
    printf("code page %u size %u defaults %x %x %x %x dbcs %u tables %d %d\n", t.CodePage, t.MaximumCharacterSize, t.DefaultChar,
           t.UniDefaultChar, t.TransDefaultChar, t.TransUniDefaultChar, t.DBCSCodePage, t.MultiByteTable == page + 14,
           t.WideCharTable == reverse);
    WCHAR w[8];
    char c[8];
    ULONG n;
    for (ULONG room = 6; room <= 8; room += 2) {
        memset(w, 0x55, sizeof w);
        n = 99;
        LONG r = RtlCustomCPToUnicodeN(&t, w, room, &n, "k\x80\xFF", 3);
        printf("custom to unicode room %lu: %08lx %lu ", room, r, n);
        wide(w, 4);
        memset(c, '#', sizeof c);
        n = 99;
        r = RtlUnicodeToCustomCPN(&t, c, room / 2, &n, L"k\x04FF\x20AC", 6);
        printf(", from %08lx %lu ", r, n);
        bytes(c, 4);
        memset(c, '#', sizeof c);
        n = 99;
        r = RtlUpcaseUnicodeToCustomCPN(&t, c, room / 2, &n, L"k\x20AC\x04FF", 6);
        printf(", upper %08lx %lu ", r, n);
        bytes(c, 4);
        printf("\n");
    }
}

static void short_name(const WCHAR *text) {
    char buffer[13];
    Unicode s = us(text);
    Ansi oem = {9, 12, buffer};
    BOOLEAN spaces = 9;
    memset(buffer, '#', sizeof buffer);
    BOOLEAN r = RtlIsNameLegalDOS8Dot3(&s, &oem, &spaces);
    printf("8.3 ");
    wide(text, s.Length / 2);
    printf(": %u", r);
    if (r)
        printf(" spaces %u %u ", spaces, oem.Length), bytes(oem.Buffer, oem.Length);
    printf("%s\n", RtlIsNameLegalDOS8Dot3(&s, NULL, NULL) == r ? "" : " differs without outputs");
}

static void locales(void) {
    static const WCHAR *const names[] = {L"en-US", L"EN-us", L"de-DE", L"zh-CN", L"", L"en_US", L"en", L"zh-Hans", L"qq-QQ", L"qq", L"e", L"en-US-east"};
    static const LCID ids[] = {0x409, 0x407, 0xC0C, 0x804, 0x7F, 0x400, 0x800, 9, 7, 4, 0x7C04, 0, 0x1000, 0x123};
    WCHAR buffer[90];
    for (ULONG flags = 0; flags <= 2; flags += 2) {
        for (size_t i = 0; i < COUNT(names); i++) {
            LCID id = 77;
            LONG r = RtlLocaleNameToLcid(names[i], &id, flags);
            printf("locale '%ls' %lu: %08lx %lx valid %d\n", names[i], flags, r, id, RtlIsValidLocaleName(names[i], flags));
        }
        for (size_t i = 0; i < COUNT(ids); i++) {
            Unicode u = {6, sizeof buffer, buffer};
            LONG r = RtlLcidToLocaleName(ids[i], &u, flags, FALSE);
            printf("locale %lx %lu: %08lx", ids[i], flags, r);
            if (!r)
                printf(" %u %u '%ls'", u.Length, u.MaximumLength, u.Buffer);
            printf("\n");
        }
    }
    for (USHORT room = 8; room <= 14; room += 2) {
        Unicode u = {6, room, buffer};
        LONG r = RtlLcidToLocaleName(0x409, &u, 0, FALSE);
        printf("locale room %u: %08lx %u %u\n", room, r, u.Length, u.MaximumLength);
    }
    Unicode u = {0, 0, NULL};
    LONG r = RtlLcidToLocaleName(0x409, &u, 0, TRUE);
    printf("locale allocated: %08lx %u %u %ls\n", r, u.Length, u.MaximumLength, u.Buffer);
    RtlFreeUnicodeString(&u);
    LCID id;
    printf("locale null: %08lx %08lx\n", RtlLcidToLocaleName(0x409, NULL, 0, FALSE), RtlLocaleNameToLcid(NULL, &id, 0));
}

int main(void) {
    guid(L"{0A1B2C3D-4e5f-6071-8293-A4b5C6d7E8f9}");
    guid(L"{0A1B2C3D-4e5f-6071-8293-A4b5C6d7E8f9");
    guid(L"0A1B2C3D-4e5f-6071-8293-A4b5C6d7E8f9}");
    guid(L"{0A1B2C3D-4e5f-6071-8293A-4b5C6d7E8f9}");
    guid(L"{0A1B2C3D4e5f-6071-8293-A4b5C6d7E8f90}");
    guid(L"{0A1B2C3G-4e5f-6071-8293-A4b5C6d7E8f9}");
    guid(L"{A1B2C3D-4e5f-6071-8293-A4b5C6d7E8f9}");
    guid(L" {0A1B2C3D-4e5f-6071-8293-A4b5C6d7E8f9}");
    guid(L"");

    static const WCHAR *const names[] = {(L"Stra\xDF" L"e\xE9"), L"cig\xFC\xF1", L"", L"abcdefghijk"};
    // m11_b_p04_text_checks has what Wine does otherwise: characters above
    // 0x7F in their own case and an empty counted string.
    for (size_t i = 0; i < COUNT(names); i++)
        for (int room = -1; room <= 12; room += room < 0 ? 1 : 4) {
            to_oem("oem", RtlUnicodeStringToOemString, i < 2 ? L"Kiln (2)" : names[i], room);
            to_oem("upper", RtlUpcaseUnicodeStringToOemString, names[i], room);
            if (*names[i])
                to_oem("counted", RtlUpcaseUnicodeStringToCountedOemString, names[i], room);
        }
    Unicode u = us(names[0]);
    printf("oem sizes %lu %lu\n", RtlUnicodeStringToOemSize(&u), RtlxUnicodeStringToOemSize(&u));
    to_oem("no such character", RtlUnicodeStringToOemString, L"a\x4E2D", -1);
    to_oem("a question mark, counted", RtlUpcaseUnicodeStringToCountedOemString, L"a?", -1);
    to_unicode("caf\x82 \xE1", -1);
    to_unicode("", -1);
    for (int room = 0; room <= 16; room += 2)
        to_unicode("caf\x82 \xE1", room);
    for (ULONG room = 5; room <= 6; room++)
        oem_n(L"eta x", L"\xE9t\xE9 x", room);
    custom();

    static const WCHAR *const computers[][2] = {{L"Lathe-9", L"LATHE-9"}, {L"lathe", L"lathes"}, {L"\xE9t\xE9", L"\xC9T\xC9"}, {L"a.b", L"A.B"}, {L"a.b", L"a.b."}};
    for (size_t i = 0; i < COUNT(computers); i++) {
        Unicode a = us(computers[i][0]), b = us(computers[i][1]);
        printf("computers %d domains %d\n", RtlEqualComputerName(&a, &b), RtlEqualDomainName(&a, &b));
    }

    static const WCHAR *const files[] = {
        L"abcdefgh.xyz", L"abcdefghi.x", L"abcdefgh.wxyz", L"a", L"a.", L".a", L"a.b.c", L".", L"..", L"...", L"", L"a b.c", L"a b", L"a.b ", L"a .b",
        L"a\"b", L"a+b", L"a,b", L"a;b", L"a=b", L"a[b", L"a]b", L"a*b", L"a?b", L"a<b", L"a|b", L"a/b", L"a\\b", L"a:b", L"a~1.b", L"A{}$%'`-@!#()&_^.~",
        L"\xE9t\xE9.txt", L"Lower.Txt", L"\x4E2D.a",
    };
    for (size_t i = 0; i < COUNT(files); i++)
        short_name(files[i]);
    locales();
    return 0;
}
