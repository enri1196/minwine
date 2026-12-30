// One random call of ntdll's C runtime on strings of CH: bytes, or with WIDE the UTF-16
// ones (m11_ntdll_crt_probe.c includes this twice).
#if WIDE
#define CH WCHAR
#define FN(name) name##_w
#define N(narrow, wide) wide
#else
#define CH char
#define FN(name) name##_n
#define N(narrow, wide) narrow
#endif

/// A text, whose terminator often is the last unit before a page that cannot be read.
static CH *FN(text)(int slot, int max) {
    static const CH letters[] = N("aAbBcCzZ[{ .,:;\\/0159-+xX_\xe9\xc9\xff\x80", L"aAbBcCzZ[{ .,:;\\/0159-+xX_\xe9\xc9\xff\x100");
    int n = dice(8) ? dice(max) : dice(300);
    CH *p = (CH *)(slots[slot + 3 * WIDE] + 8192) - n - 1 - (dice(2) ? 0 : dice(40));
    int few = dice(2) ? 3 : (int)(sizeof letters / sizeof *letters) - 1, at = dice((int)(sizeof letters / sizeof *letters) - few);
    for (int i = 0; i < n; i++) p[i] = letters[at + dice(few)];
    p[n] = 0;
    return p;
}

static void FN(show)(const CH *p, int n) {
    say("\"");
    for (int i = 0; i < n; i++) {
        unsigned c = N((unsigned char), ) p[i];
        if (c > 32 && c < 127) say("%c", c);
        else say("<%x>", c);
    }
    say("\"");
}
static int FN(len)(const CH *p) {
    int n = 0;
    while (p[n]) n++;
    return n;
}
static void FN(given)(const CH *p) { FN(show)(p, FN(len)(p) < 60 ? FN(len)(p) : 60), say(" "); }
static void FN(place)(const CH *base, const CH *at) {
    if (at) say(" at %d", (int)(at - base));
    else say(" none");
}

#define CALL(narrow, wide, ret, params, args) ret v = 0; NAME(N(narrow, wide)); CAUGHT(v = ((ret(__cdecl *) params)nt(N(narrow, wide))) args); if (raised) { say(" raises %lx", raised); break; }
#define NUMBER say(" %lld", (long long)v)
#define PLACE(base) FN(place)(base, (const CH *)v)
/// What the call left of the room, which was dots before.
#define ROOM FN(show)(o, 48)

static void FN(call)(int which) {
    CH *a = FN(text)(0, 24), *b = FN(text)(1, 5), *o = (CH *)(slots[2 + 3 * WIDE] + 8192) - 48;
    size_t n = dice(5) ? dice(30) : dice(3) ? (size_t)-1 : 400, size = dice(3) ? dice(48) : 48;
    int c = N("aAbB.\\0\xe9", L"aAbB.\\0\xe9")[dice(9)], base = dice(3) ? 2 + dice(35) : dice(2) ? 10 : dice(40) - 2;
    for (int i = 0; i < 48; i++) o[i] = '.';
    if (dice(2)) b = a + dice(FN(len)(a) + 1);
    switch (which) {
    case 0: { FN(given)(a), FN(given)(b); CALL("strcmp", "wcscmp", int, (P, P), (a, b)) NUMBER; break; }
    case 1: { FN(given)(a), FN(given)(b); say("%lld ", (long long)n); CALL("strncmp", "wcsncmp", int, (P, P, size_t), (a, b, n)) NUMBER; break; }
    case 2: { FN(given)(a), FN(given)(b); CALL("_stricmp", "_wcsicmp", int, (P, P), (a, b)) NUMBER; break; }
    case 3: { FN(given)(a), FN(given)(b); say("%lld ", (long long)n); CALL("_strnicmp", "_wcsnicmp", int, (P, P, size_t), (a, b, n)) NUMBER; break; }
    case 4: { FN(given)(a), say("%x ", c); CALL("strchr", "wcschr", P, (P, int), (a, c)) PLACE(a); break; }
    case 5: { FN(given)(a), say("%x ", c); CALL("strrchr", "wcsrchr", P, (P, int), (a, c)) PLACE(a); break; }
    case 6: { FN(given)(a), FN(given)(b); CALL("strspn", "wcsspn", size_t, (P, P), (a, b)) NUMBER; break; }
    case 7: { FN(given)(a), FN(given)(b); CALL("strcspn", "wcscspn", size_t, (P, P), (a, b)) NUMBER; break; }
    case 8: { FN(given)(a), FN(given)(b); CALL("strpbrk", "wcspbrk", P, (P, P), (a, b)) PLACE(a); break; }
    case 9: { FN(given)(a), FN(given)(b); CALL("strstr", "wcsstr", P, (P, P), (a, b)) PLACE(a); break; }
    case 10: { FN(given)(a); CALL("strlen", "wcslen", size_t, (P), (a)) NUMBER; break; }
    case 11: { FN(given)(a); say("%lld ", (long long)n); CALL("strnlen", "wcsnlen", size_t, (P, size_t), (a, n)) NUMBER; break; }
    case 12: { if (FN(len)(a) > 47) a += FN(len)(a) - 47; FN(given)(a); CALL("strcpy", "wcscpy", P, (P, P), (o, a)) PLACE(o), ROOM; break; }
    case 13: { FN(given)(a); if (n > 48) n = 48; say("%lld ", (long long)n); CALL("strncpy", "wcsncpy", P, (P, P, size_t), (o, a, n)) PLACE(o), ROOM; break; }
    case 14: { if (FN(len)(a) > 40) a += FN(len)(a) - 40; o[size % 8] = 0, FN(given)(o), FN(given)(a); CALL("strcat", "wcscat", P, (P, P), (o, a)) PLACE(o), ROOM; break; }
    case 15: { if (FN(len)(a) > 40) a += FN(len)(a) - 40; o[size % 8] = 0, FN(given)(o), FN(given)(a), say("%lld ", (long long)n); CALL("strncat", "wcsncat", P, (P, P, size_t), (o, a, n)) PLACE(o), ROOM; break; }
    case 16: { FN(given)(a), say("%d ", (int)size); CALL("strcpy_s", "wcscpy_s", int, (P, size_t, P), (o, size, a)) NUMBER, ROOM; break; }
    case 17: { FN(given)(a), say("%d %lld ", (int)size, (long long)n); CALL("strncpy_s", "wcsncpy_s", int, (P, size_t, P, size_t), (o, size, a, n)) NUMBER, ROOM; break; }
    case 18: { o[dice(10)] = 0, FN(given)(o), FN(given)(a), say("%d ", (int)size); CALL("strcat_s", "wcscat_s", int, (P, size_t, P), (o, size, a)) NUMBER, ROOM; break; }
    case 19: { o[dice(10)] = 0, FN(given)(o), FN(given)(a), say("%d %lld ", (int)size, (long long)n); CALL("strncat_s", "wcsncat_s", int, (P, size_t, P, size_t), (o, size, a, n)) NUMBER, ROOM; break; }
    case 20: { FN(given)(a); int k = FN(len)(a) + 1; if (dice(2)) { CALL("_strlwr", "_wcslwr", P, (P), (a)) PLACE(a), FN(show)(a, k < 60 ? k : 60); } else { CALL("_strupr", "_wcsupr", P, (P), (a)) PLACE(a), FN(show)(a, k < 60 ? k : 60); } break; }
    case 21: { FN(given)(a); int k = FN(len)(a) + 1; size = dice(3) ? (size_t)k : (size_t)dice(k); say("%d ", (int)size); if (dice(2)) { CALL("_strlwr_s", "_wcslwr_s", int, (P, size_t), (a, size)) NUMBER, FN(show)(a, k < 60 ? k : 60); } else { CALL("_strupr_s", "_wcsupr_s", int, (P, size_t), (a, size)) NUMBER, FN(show)(a, k < 60 ? k : 60); } break; }
    case 22: { FN(given)(a); int k = FN(len)(a) + 1; size = dice(3) ? (size_t)k : (size_t)dice(k); say("%d %x ", (int)size, c); CALL("_strset_s", "_wcsset_s", int, (P, size_t, int), (a, size, c)) NUMBER, FN(show)(a, k < 60 ? k : 60); break; }
    case 23: { FN(given)(a); int k = FN(len)(a) + 1; size = dice(3) ? (size_t)k : (size_t)dice(k); say("%d %x %lld ", (int)size, c, (long long)n); CALL("_strnset_s", "_wcsnset_s", int, (P, size_t, int, size_t), (a, size, c, n)) NUMBER, FN(show)(a, k < 60 ? k : 60); break; }
    case 24: {
        CH *next = NULL, *from = a, *t;
        FN(given)(a), FN(given)(b);
        if (b >= a && b <= a + FN(len)(a)) b = FN(text)(1, 5);
        FN(given)(b);
        int k = FN(len)(a) + 1;
        for (int i = 0; i < 4; i++, from = NULL) {
            CALL("strtok_s", "wcstok_s", P, (P, P, P), (from, b, &next))
            t = v, FN(place)(a, t), FN(place)(a, next);
            if (!v) break;
        }
        FN(show)(a, k < 60 ? k : 60);
        break;
    }
    case 25: {
        static const char *const numbers[] = {"0", "-0", "12", "-12", "+7", "2147483647", "2147483648", "-2147483648", "-2147483649", "4294967295", "4294967296", "9223372036854775807", "9223372036854775808", "-9223372036854775808", "-9223372036854775809",
                                              "18446744073709551615", "18446744073709551616", "99999999999999999999999", "0x", "0x1f", "0X7g", "017", "08", "zz", "-zZ1", " \t\n12", "- 1", "+-1", ""};
        const char *t = numbers[dice(sizeof numbers / sizeof *numbers)];
        CH *s = (CH *)(slots[3 * WIDE] + 8192) - strlen(t) - 1, *end = NULL;
        for (int i = 0; i <= (int)strlen(t); i++) s[i] = t[i];
        FN(given)(s), say("%d ", base);
        int *no = ((int *(__cdecl *)(void))nt("_errno"))();
        *no = 77;
        switch (dice(6)) {
        case 0: { CALL("strtol", "wcstol", LONG, (P, P, int), (s, &end, base)) NUMBER, FN(place)(s, end); break; }
        case 1: { CALL("strtoul", "wcstoul", ULONG, (P, P, int), (s, &end, base)) NUMBER, FN(place)(s, end); break; }
        case 2: { CALL("atoi", "_wtoi", int, (P), (s)) NUMBER; break; }
        case 3: { CALL("_atoi64", "_wtoi64", __int64, (P), (s)) NUMBER; break; }
#if WIDE
        case 4: { CALL("", "_wcstoi64", __int64, (P, P, int), (s, &end, base)) NUMBER, FN(place)(s, end); break; }
        case 5: { CALL("", "_wcstoui64", __int64, (P, P, int), (s, &end, base)) NUMBER, FN(place)(s, end); break; }
#else
        default: { CALL("atol", "", LONG, (P), (s)) NUMBER; break; }
#endif
        }
        say(" errno %d", *no);
        break;
    }
    case 26: {
        static const __int64 values[] = {0, 1, -1, 9, 10, 255, 65535, 2147483647, -2147483647 - 1, 4294967295, 9223372036854775807, -9223372036854775807 - 1, 123456789};
        __int64 x = values[dice(13)];
        // Without a check a text of 64 digits is written; these have the size of the room or of the text.
        say("%lld %d %d ", x, base, (int)size);
        switch (dice(4)) {
        case 0: { CALL("_itoa_s", "_itow_s", int, (int, P, size_t, int), ((int)x, o, size, base)) NUMBER; break; }
        case 1: { CALL("_ultoa_s", "_ultow_s", int, (ULONG, P, size_t, int), ((ULONG)x, o, size, base)) NUMBER; break; }
        case 2: { CALL("_i64toa_s", "_i64tow_s", int, (__int64, P, size_t, int), (x, o, size, base)) NUMBER; break; }
        case 3: { CALL("_ui64toa_s", "_ui64tow_s", int, (__int64, P, size_t, int), (x, o, size, base)) NUMBER; break; }
        }
        ROOM;
        break;
    }
    case 27: {
        __int64 x = ((__int64)dice(30000) << dice(40)) - 5000;
        if (base < 4 || base > 36) base = 10;
        say("%lld %d ", x, base);
        switch (dice(5)) {
        case 0: { CALL("_itoa", "_itow", P, (int, P, int), ((int)x, o, base)) PLACE(o); break; }
        case 1: { CALL("_ltoa", "_ltow", P, (LONG, P, int), ((int)x, o, base)) PLACE(o); break; }
        case 2: { CALL("_ultoa", "_ultow", P, (ULONG, P, int), ((ULONG)x, o, base)) PLACE(o); break; }
        case 3: { CALL("_i64toa", "_i64tow", P, (__int64, P, int), (x, o, base)) PLACE(o); break; }
        case 4: { CALL("_ui64toa", "_ui64tow", P, (__int64, P, int), (x, o, base)) PLACE(o); break; }
        }
        ROOM;
        break;
    }
    case 28: {
        static const CH *const formats[] = {N("%s|", L"%s|"), N("%.3s|", L"%.3s|"), N("%8s|", L"%8s|"), N("%-8.4s|", L"%-8.4s|"), N("%S|", L"%S|"), N("%.3S|", L"%.3S|"), N("%8S|", L"%8S|"), N("%-8.4S|", L"%-8.4S|"), N("%08.2s|", L"%08.2s|"),
                                            N("%hs|", L"%hs|"), N("%ls|", L"%ls|"), N("%.2ls|", L"%.2ls|"), N("%5.2hs|", L"%5.2hs|"), N("%ws|", L"%ws|")};
        const int k = dice(sizeof formats / sizeof *formats);
        static const char wide_ones[2][14] = {{0, 0, 0, 0, 1, 1, 1, 1, 0, 0, 1, 1, 0, 1}, {1, 1, 1, 1, 0, 0, 0, 0, 1, 0, 1, 1, 0, 1}};
        const BOOL w = wide_ones[WIDE][k];
        P arg = w ? (P)text_w(1, 9) : (P)text_n(1, 9);
        FN(given)(formats[k]), w ? given_w(arg) : given_n(arg), say("%d %lld ", (int)size, (long long)n);
        if (dice(2)) { CALL("_snprintf", "_snwprintf", int, (P, size_t, P, ...), (o, size, formats[k], arg)) NUMBER; }
        else { CALL("_snprintf_s", "_snwprintf_s", int, (P, size_t, size_t, P, ...), (o, size, n, formats[k], arg)) NUMBER; }
        ROOM;
        break;
    }
    case 29: {
        static const CH flags[] = N("-+ #0", L"-+ #0"), kinds[] = N("diuxXoc", L"diuxXoc");
        CH f[20], *p = f;
        const int x = dice(2) ? dice(100000) - 500 : dice(3) - 1, width = dice(2) ? dice(14) : -1, precision = dice(2) ? dice(12) : -1;
        *p++ = '%';
        for (int i = dice(3); i > 0; i--) *p++ = flags[dice(5)];
        if (width >= 0) *p++ = '*';
        if (precision >= 0) *p++ = '.', *p++ = '*';
        *p++ = kinds[dice(7)], *p++ = '|', *p = 0;
        FN(given)(f), say("%d %d %d %d ", x, width, precision, (int)size);
        if (width >= 0 && precision >= 0) { CALL("_snprintf", "_snwprintf", int, (P, size_t, P, ...), (o, size, f, width, precision, x)) NUMBER; }
        else if (width >= 0 || precision >= 0) { CALL("_snprintf_s", "_snwprintf_s", int, (P, size_t, size_t, P, ...), (o, size, (size_t)-1, f, width >= 0 ? width : precision, x)) NUMBER; }
        else { CALL("_snprintf", "_snwprintf", int, (P, size_t, P, ...), (o, size, f, x)) NUMBER; }
        ROOM;
        break;
    }
    case 30: {
        // The sizes come after each text; the narrow function without `_s` has none.
        static const CH *const formats[] = {N("%4s%4s", L"%4s%4s"), N("%c%3c", L"%c%3c"), N("%[abAB]%s", L"%[abAB]%s"), N("%[^.,]%*c%s", L"%[^.,]%*c%s"), N("%s %s", L"%s %s"), N("%*s%s", L"%*s%s"), N("%hs%hs", L"%hs%hs"), N("a%s", L"a%s"), N("%[a-c]%[]A-Z]", L"%[a-c]%[]A-Z]")};
        const CH *f = formats[dice(sizeof formats / sizeof *formats)];
        const int s1 = dice(12), s2 = dice(12);
        FN(given)(a), FN(given)(f), say("%d %d %lld ", s1, s2, (long long)n);
        { CALL("_snscanf_s", "_snwscanf_s", int, (P, size_t, P, ...), (a, n, f, o, s1, o + 24, s2)) NUMBER; }
        ROOM;
        break;
    }
    case 31: {
        int k[4] = {dice(4) ? 48 : dice(5), dice(4) ? 48 : dice(5), dice(4) ? 48 : dice(5), dice(4) ? 48 : dice(5)};
        CH part[4][48];
        for (int i = 0; i < 4; i++) for (int j = 0; j < 48; j++) part[i][j] = '.';
        FN(given)(a), say("%d %d %d %d ", k[0], k[1], k[2], k[3]);
        BOOL first = dice(8) != 0;
        CALL("_splitpath_s", "_wsplitpath_s", int, (P, P, size_t, P, size_t, P, size_t, P, size_t), (a, first ? part[0] : NULL, first ? k[0] : 0, part[1], k[1], part[2], k[2], part[3], k[3])) NUMBER;
        for (int i = 0; i < 4; i++) FN(show)(part[i], 24);
        break;
    }
    case 32: {
        CH *d = FN(text)(1, 4);
        FN(given)(d), FN(given)(a), say("%d ", (int)size);
        const int k = dice(4);
        say("%d ", k);
        CALL("_makepath_s", "_wmakepath_s", int, (P, size_t, P, P, P, P), (o, size, k == 0 ? NULL : d, k == 1 ? NULL : a, k == 2 ? NULL : d, k == 3 ? NULL : d)) NUMBER;
        ROOM;
        break;
    }
    }
}
#undef CALL
#undef NUMBER
#undef PLACE
#undef ROOM
#undef CH
#undef FN
#undef N
#undef WIDE
