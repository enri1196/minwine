// level: kernel32-only
// cflags: -fno-builtin -Wno-parentheses -Wno-misleading-indentation
//
// 256 random calls of each text, number, class, time and sort function of ucrtbase and
// msvcrt, in "C", with code page 932, and in a locale of UTF-8 or 1252 (D1463): two digits
// of a hash of what each call returned and left behind, so that the runtimes of two
// systems can be compared. A block of calls that faults ends with `!`. It judges nothing
// and prints no address.

typedef unsigned long DWORD;
typedef unsigned short WCHAR;
typedef __SIZE_TYPE__ size_t;
typedef __INTPTR_TYPE__ word;
typedef unsigned long long u64;
typedef void *HANDLE;
__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, size_t, void *, void *, DWORD, DWORD *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) char *__stdcall GetCommandLineA(void);
__declspec(dllimport) DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD);
typedef struct {
    DWORD cb;
    void *names[3];
    DWORD numbers[8];
    unsigned short show, reserved;
    void *more, *in, *out, *err;
} STARTUPINFOA;
typedef struct {
    HANDLE process, thread;
    DWORD ids[2];
} PROCESS_INFORMATION;
__declspec(dllimport) int __stdcall CreateProcessA(const char *, char *, void *, void *, int, DWORD, void *,
                                                   const char *, STARTUPINFOA *, PROCESS_INFORMATION *);
__declspec(dllimport) int __stdcall GetExitCodeProcess(HANDLE, DWORD *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitThread(DWORD);
__declspec(dllimport) void *__stdcall AddVectoredExceptionHandler(DWORD, void *);
__declspec(dllimport) HANDLE __stdcall LoadLibraryA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(HANDLE, const char *);
int _fltused = 0;
void *memset(void *p, int c, size_t n) {
    for (volatile char *v = p; n--;)
        *v++ = c;
    return p;
}
void *memcpy(void *p, const void *q, size_t n) {
    volatile char *v = p;
    const char *c = q;
    while (n--)
        *v++ = *c++;
    return p;
}
static char obuf[60000];
static unsigned on;
static void flush(void) {
    DWORD w;
    WriteFile(GetStdHandle((DWORD)-11), obuf, on, &w, 0);
    on = 0;
}
static void out(const char *s) {
    while (*s) {
        if (on > 59000)
            flush();
        obuf[on++] = *s++;
    }
}
static void hex(u64 v, int n) {
    char b[20];
    b[n] = 0;
    while (n--) {
        b[n] = "0123456789abcdef"[v & 15];
        v >>= 4;
    }
    out(b);
}
static u64 seed;
static unsigned rnd(void) {
    seed = seed * 6364136223846793005ull + 1442695040888963407ull;
    unsigned x = (unsigned)(seed >> 33);
    return x ^ (x >> 11);
}
static unsigned upto(unsigned n) { return rnd() % n; }
static u64 h;
/// Whether what is mixed is said, too.
static int showing;
static void mix(const void *p, size_t n) {
    const unsigned char *c = p;
    for (size_t i = 0; i < n; i++) {
        h ^= c[i];
        h *= 1099511628211ull;
    }
    if (!showing)
        return;
    // What a buffer holds behind its last change of byte is said once.
    size_t end = n;
    while (end > 8 && c[end - 1] == c[end - 2])
        end--;
    for (size_t i = 0; i < end && i < 160; i++)
        hex(c[i], 2);
    out(end < n ? ".. " : " ");
}
static void mixv(u64 v) {
    int show = showing;
    showing = 0;
    mix(&v, 8);
    showing = show;
    if (show)
        hex(v, v >> 32 ? 16 : 8), out(" ");
}
/// Say what a call is given.
static void given(const char *what, const void *p, size_t n) {
    if (showing)
        out(what), out("="), mix(p, n), h = 14695981039346656037ull;
}
static HANDLE mod;
static int old;
static int *(__cdecl *errno_)(void);
static void *get(const char *n) { return GetProcAddress(mod, n); }
static void __cdecl ignore(void) {}
#define ROOM 160
static WCHAR B[8][ROOM];
static int used;
static size_t outs[4];
static int nout;
static const char letters[] = "aAbBcCzZ019 _-+.,:\\/%xX\t;=eE";
static unsigned char nb(int round) {
    unsigned r = upto(12);
    if (r == 0)
        return 128 + upto(128);
    if (round == 1 && r < 4)
        return "\x81\x82\x83\x9f\xe0\xfc\x40\x80\xa1\xdf"[upto(10)];
    if (r == 1)
        return 1 + upto(127);
    return letters[upto(sizeof letters - 1)];
}
static WCHAR wb(void) {
    unsigned r = upto(12);
    if (r == 0)
        return 1 + upto(0xFFFE);
    if (r == 1)
        return 0x80 + upto(0x500);
    return letters[upto(sizeof letters - 1)];
}
static void *narrow(int round) {
    char *b = (char *)B[used++];
    for (int i = 0; i < ROOM * 2; i++)
        b[i] = (char)(0x55);
    int n = upto(4) ? upto(24) : upto(3);
    for (int i = 0; i < n; i++)
        b[i] = nb(round);
    b[n] = 0;
    return b;
}
static void *wide(void) {
    WCHAR *b = B[used++];
    for (int i = 0; i < ROOM; i++)
        b[i] = 0x5555;
    int n = upto(4) ? upto(24) : upto(3);
    for (int i = 0; i < n; i++)
        b[i] = wb();
    b[n] = 0;
    return b;
}
static const char *nums[] = {"0",
                             "-1",
                             "42",
                             "0x1F",
                             "077",
                             "2147483647",
                             "2147483648",
                             "-2147483649",
                             "4294967296",
                             "9223372036854775807",
                             "9223372036854775808",
                             "-9223372036854775809",
                             "18446744073709551616",
                             "1e5",
                             "-1.5e-3",
                             ".5",
                             "5.",
                             "1e400",
                             "1e-400",
                             "inf",
                             "nan",
                             "0x1.8p3",
                             "1d3",
                             "+7",
                             "  12abc",
                             "zz",
                             "1_0",
                             "3.14159265358979323846",
                             "4.9e-324",
                             "1.7976931348623157e308",
                             "0.1",
                             "123456789012345678901234567890"};
static void *number(int isw) {
    char *b = (char *)B[used];
    WCHAR *w = B[used++];
    const char *s = nums[upto(sizeof nums / sizeof *nums)];
    int i = 0;
    char t[60];
    int sp = upto(3);
    while (sp--)
        t[i++] = " \t\n"[upto(3)];
    if (!upto(4))
        t[i++] = "+-"[upto(2)];
    while (*s)
        t[i++] = *s++;
    if (!upto(3))
        t[i++] = letters[upto(20)];
    t[i] = 0;
    for (int k = 0; k <= i; k++) {
        if (isw)
            w[k] = (unsigned char)t[k];
    }
    if (!isw)
        for (int k = 0; k <= i; k++)
            b[k] = t[k];
    return b;
}
typedef u64(__cdecl *Fn)(word, word, word, word, word, word, word, word, word, word);
typedef double(__cdecl *FnD)(word, word, word, word);
typedef float(__cdecl *FnF)(word, word, word, word);
static word off(u64 r) {
    word p = (word)r;
    if (!p)
        return -1;
    if (p >= (word)B && p < (word)B + (word)sizeof B)
        return p - (word)B;
    return -2;
}
// s w strings, d D dirty destinations with a string, m M number texts, c char, k wchar, n count, z size enough, Z any
// size, b base, B bad base too, i int, I 64-bit, L NULL locale, p char** out, q size_t* out, 1 one, t a string copy for
// strtok context result: r int, R pointer, l 64 bit, v none, f double, g float, T a text elsewhere, U wide text
// elsewhere, z size_t
static const char *const T[] = {"_stricmp r ss",
                                "_strnicmp r ssn",
                                "_memicmp r ssn",
                                "_stricmp_l r ssL",
                                "_strnicmp_l r ssnL",
                                "_wcsicmp r ww",
                                "_wcsnicmp r wwn",
                                "_wcsicmp_l r wwL",
                                "_wcsnicmp_l r wwnL",
                                "_stricoll r ss",
                                "_strncoll r ssn",
                                "_strnicoll r ssn",
                                "_wcsicoll r ww",
                                "_wcsncoll r wwn",
                                "_wcsnicoll r wwn",
                                "strcoll r ss",
                                "wcscoll r ww",
                                "_strlwr R s",
                                "_strupr R s",
                                "_strlwr_s r sz",
                                "_strupr_s r sz",
                                "_wcslwr R w",
                                "_wcsupr R w",
                                "_wcslwr_s r wz",
                                "_wcsupr_s r wz",
                                "_strlwr_l R sL",
                                "_wcsupr_l R wL",
                                "_strrev R s",
                                "_wcsrev R w",
                                "_strset R sc",
                                "_strnset R scn",
                                "_strset_s r szc",
                                "_strnset_s r szcn",
                                "_wcsset R wk",
                                "_wcsnset R wkn",
                                "_wcsset_s r wzk",
                                "_wcsnset_s r wzkn",
                                "strcpy_s r dZs",
                                "strcat_s r dzs",
                                "strncpy_s r dZsn",
                                "strncat_s r dzsn",
                                "wcscpy_s r DZw",
                                "wcscat_s r Dzw",
                                "wcsncpy_s r DZwn",
                                "wcsncat_s r Dzwn",
                                "strncat R dsn",
                                "strncpy R dsn",
                                "wcsncpy R Dwn",
                                "wcsncat R Dwn",
                                "wcscat R Dw",
                                "strcat R ds",
                                "strcpy R ds",
                                "strchr R sc",
                                "strrchr R sc",
                                "strstr R ss",
                                "strpbrk R ss",
                                "strspn z ss",
                                "strcspn z ss",
                                "strcmp r ss",
                                "strncmp r ssn",
                                "strlen z s",
                                "strnlen z sn",
                                "wcslen z w",
                                "wcsnlen z wn",
                                "wcschr R wk",
                                "wcsrchr R wk",
                                "wcsstr R ww",
                                "wcspbrk R ww",
                                "wcsspn z ww",
                                "wcscspn z ww",
                                "wcscmp r ww",
                                "wcsncmp r wwn",
                                "memchr R scn",
                                "memcmp r ssn",
                                "_memccpy R dscn",
                                "_swab v sdn",
                                "strtok R ss",
                                "strtok_s R ssp",
                                "wcstok_s R wwp",
                                "strxfrm z dsz",
                                "wcsxfrm z Dwz",
                                "_strdup T s",
                                "_wcsdup U w",
                                "strerror T i",
                                "_strerror T s",
                                "_wcserror U i",
                                "__wcserror U w",
                                "strerror_s r dZi",
                                "_strerror_s r dZs",
                                "_wcserror_s r DZi",
                                "__wcserror_s r DZw",
                                "strtol r mpb",
                                "strtoul r mpb",
                                "_strtoi64 l mpb",
                                "_strtoui64 l mpb",
                                "strtoll l mpb",
                                "strtoull l mpb",
                                "wcstol r Mpb",
                                "wcstoul r Mpb",
                                "_wcstoi64 l Mpb",
                                "_wcstoui64 l Mpb",
                                "wcstoll l Mpb",
                                "strtoimax l mpb",
                                "strtol r mpB",
                                "_wcstoi64 l MpB",
                                "atoi r m",
                                "atol r m",
                                "_atoi64 l m",
                                "atoll l m",
                                "_wtoi r M",
                                "_wtol r M",
                                "_wtoi64 l M",
                                "_wtoll l M",
                                "_atoi_l r mL",
                                "_wtoi_l r ML",
                                "atof f m",
                                "_wtof f M",
                                "strtod f mp",
                                "wcstod f Mp",
                                "strtof g mp",
                                "wcstof g Mp",
                                "_atodbl r qm",
                                "_atoflt r qm",
                                "_atoldbl r qm",
                                "_atof_l f mL",
                                "_itoa R idb",
                                "_ltoa R idb",
                                "_ultoa R idb",
                                "_i64toa R Idb",
                                "_ui64toa R Idb",
                                "_itow R iDb",
                                "_ltow R iDb",
                                "_ultow R iDb",
                                "_i64tow R IDb",
                                "_ui64tow R IDb",
                                "_itoa_s r idZB",
                                "_ltoa_s r idZB",
                                "_ultoa_s r idZB",
                                "_i64toa_s r IdZB",
                                "_ui64toa_s r IdZB",
                                "_itow_s r iDZB",
                                "_ltow_s r iDZB",
                                "_ultow_s r iDZB",
                                "_i64tow_s r IDZB",
                                "_ui64tow_s r IDZB",
                                "mbstowcs z Dsn",
                                "wcstombs z dwn",
                                "mbstowcs_s r qDzsn",
                                "wcstombs_s r qdzwn",
                                "mbstowcs_s r qDZsn",
                                "wcstombs_s r qdZwn",
                                "_mbstowcs_l z DsnL",
                                "_wcstombs_l z dwnL",
                                "mbtowc r Dsn",
                                "mblen r sn",
                                "wctomb r dk",
                                "wctomb_s r qdzk",
                                "btowc r c",
                                "wctob r k",
                                "tolower r c",
                                "toupper r c",
                                "_tolower_l r cL",
                                "_toupper_l r cL",
                                "towlower k k",
                                "towupper k k",
                                "_towlower_l k kL",
                                "iswctype r kn",
                                "isalpha r c",
                                "ispunct r c",
                                "isspace r c",
                                "iswalpha r k",
                                "iswpunct r k",
                                "iswspace r k",
                                "iswprint r k",
                                "_isctype_l r cnL",
                                "_mbslen z s",
                                "_mbslen_l z sL",
                                "_mbstrlen z s",
                                "_mbstrnlen z sn",
                                "_mbsnlen z sn",
                                "_mbschr R sc",
                                "_mbsrchr R sc",
                                "_mbscmp r ss",
                                "_mbsicmp r ss",
                                "_mbsncmp r ssn",
                                "_mbsnicmp r ssn",
                                "_mbsnbcmp r ssn",
                                "_mbsnbicmp r ssn",
                                "_mbscoll r ss",
                                "_mbsicoll r ss",
                                "_mbsncoll r ssn",
                                "_mbsnicoll r ssn",
                                "_mbsnbcoll r ssn",
                                "_mbsnbicoll r ssn",
                                "_mbsinc R s",
                                "_mbsninc R sn",
                                "_mbsnextc r s",
                                "_mbsnbcnt z sn",
                                "_mbsnccnt z sn",
                                "_mbspbrk R ss",
                                "_mbsspn z ss",
                                "_mbscspn z ss",
                                "_mbsspnp R ss",
                                "_mbsstr R ss",
                                "_mbstok R ss",
                                "_mbstok_s R ssp",
                                "_mbslwr R s",
                                "_mbsupr R s",
                                "_mbslwr_s r sz",
                                "_mbsupr_s r sz",
                                "_mbsrev R s",
                                "_mbsset R sc",
                                "_mbsnset R scn",
                                "_mbsnbset R scn",
                                "_mbsset_s r szc",
                                "_mbsnset_s r szcn",
                                "_mbsnbset_s r szcn",
                                "_mbscpy_s r dZs",
                                "_mbscat_s r dzs",
                                "_mbsncpy R dsn",
                                "_mbsnbcpy R dsn",
                                "_mbsncat R dsn",
                                "_mbsnbcat R dsn",
                                "_mbsncpy_s r dZsn",
                                "_mbsnbcpy_s r dZsn",
                                "_mbsncat_s r dzsn",
                                "_mbsnbcat_s r dzsn",
                                "_mbsbtype r sn",
                                "_mbclen z s",
                                "_ismbblead r c",
                                "_ismbbtrail r c",
                                "_ismbblead_l r cL",
                                "_ismbslead r sn",
                                "_mbctolower r c",
                                "_mbctoupper r c",
                                "_mbcjistojms r i",
                                "_mbctohira r i",
                                "_mbctokata r i",
                                "_mbbtype r cn",
                                "_mbbtombc r i",
                                "_mbctombb r i",
                                "_scprintf r e",
                                "_scwprintf r E",
                                "_makepath v dssss",
                                "_wmakepath v Dwwww",
                                "_makepath_s r dZssss",
                                "_wmakepath_s r DZwwww",
                                "_rotl r in",
                                "_byteswap_ulong r i",
                                0};
static u64 rnd64(void) {
    u64 v = ((u64)rnd() << 33) ^ ((u64)rnd() << 11) ^ rnd();
    switch (upto(5)) {
    case 0:
        return v & 0xff;
    case 1:
        return (u64) - (long long)(v & 0xffff);
    case 2:
        return v & 0xffffffff;
    case 3:
        return 1ull << upto(64);
    }
    return v;
}

static void one(Fn f, const char *spec, int round) {
    word a[12] = {0};
    int n = 0;
    used = 0;
    nout = 0;
    memset(outs, 0x33, sizeof outs);
    word last = 0;
    u64 big = 0;
    char r = *spec;
    spec += 2;
    for (; *spec; spec++)
        switch (*spec) {
        case 's':
            a[n++] = (word)narrow(round);
            break;
        case 'w':
            a[n++] = (word)wide();
            break;
        case 'd':
            a[n++] = (word)narrow(round);
            break;
        case 'D':
            a[n++] = (word)wide();
            break;
        case 'm':
            a[n++] = (word)number(0);
            break;
        case 'M':
            a[n++] = (word)number(1);
            break;
        case 'c':
            a[n++] = nb(round);
            break;
        case 'k':
            a[n++] = wb();
            break;
        case 'n':
            a[n++] = upto(30);
            break;
        case 'z':
            a[n++] = 70;
            break;
        case 'Z':
            a[n++] = 1 + upto(30);
            break;
        case 'b':
            a[n++] = upto(4) ? (int[]){10, 16, 8, 2}[upto(4)] : 2 + upto(35);
            break;
        case 'B':
            a[n++] = (int)upto(40);
            break;
        case 'i':
            a[n++] = (int)rnd64();
            break;
        case 'I':
            big = rnd64();
            a[n++] = (word)big;
            if (sizeof(word) == 4)
                a[n++] = (word)(big >> 32);
            break;
        case 'L':
            a[n++] = 0;
            break;
        case 'p':
        case 'q':
            a[n++] = (word)&outs[nout++];
            break;
        case 'e':
            a[n++] = (word) "%d %x";
            a[n++] = rnd();
            a[n++] = rnd();
            break;
        case 'E':
            a[n++] = (word)L"%d %x";
            a[n++] = rnd();
            a[n++] = rnd();
            break;
        }
    (void)last;
    if (showing) {
        for (int i = 0; i < n; i++)
            hex((u64)(a[i] >= (word)B && a[i] < (word)B + (word)sizeof B ? (word)0xB0F : a[i]), 16), out(" ");
        for (int i = 0; i < used; i++)
            given("in", B[i], sizeof B[i]);
        out("-> ");
    }
    *errno_() = 0;
    u64 v = 0;
    double d = 0;
    if (r == 'f') {
        d = ((FnD)f)(a[0], a[1], a[2], a[3]);
        memcpy(&v, &d, 8);
    } else if (r == 'g') {
        float g = ((FnF)f)(a[0], a[1], a[2], a[3]);
        unsigned x;
        memcpy(&x, &g, 4);
        v = x;
    } else {
        v = f(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9]);
        switch (r) {
        case 'r':
            v = (unsigned)v;
            break;
        case 'k':
            v = (WCHAR)v;
            break;
        case 'z':
            v = (size_t)v;
            break;
        case 'v':
            v = 0;
            break;
        case 'R':
            v = (u64)off((size_t)v);
            break;
        case 'T': {
            const char *s = (const char *)(size_t)v;
            int k = 0;
            if (s) {
                while (s[k])
                    k++;
                mix(s, k);
            }
            v = !s;
            break;
        }
        case 'U': {
            const WCHAR *s = (const WCHAR *)(size_t)v;
            int k = 0;
            if (s) {
                while (s[k])
                    k++;
                mix(s, 2 * k);
            }
            v = !s;
            break;
        }
        }
    }
    mixv(v);
    mixv(*errno_());
    if (v == 42 && spec[-1] == 'k' && spec[-2] == 'z')
        return;
    for (int i = 0; i < nout; i++) {
        word o = (word)outs[i];
        if (o >= (word)B && o < (word)B + (word)sizeof B)
            o -= (word)B;
        mixv((u64)o);
    }
    for (int i = 0; i < used; i++)
        mix(B[i], sizeof B[i]);
}
// ---------------------------------------------------------------- printf and scanf
static double dbl(void) {
    static const double t[] = {0,    1,     -1,     0.5,  1e10,     1e-10, 123456.789, 9.5,
                               0.05, 1e300, 5e-324, 1e22, 99999.95, 2.5,   1e15};
    union {
        u64 v;
        double d;
    } u;
    if (upto(2))
        return t[upto(15)] * (upto(2) ? 1 : -1);
    if (!upto(8)) {
        u.v = (u64)(0x7ff + (upto(2) << 11)) << 52;
        return u.d;
    }
    u.v = ((u64)rnd() << 33) ^ ((u64)rnd() << 2) ^ rnd();
    if (((u.v >> 52) & 0x7ff) == 0x7ff)
        u.v ^= 1ull << 60;
    return u.d;
}
static char slots[400];
static int sn;
static void slot(const void *p, int n) {
    int k = sizeof(word);
    memset(slots + sn, 0, 8);
    memcpy(slots + sn, p, n);
    sn += (n + k - 1) / k * k;
}
static int fmt(char *f, int isw) {
    int n = 0, c = 1 + upto(4);
    sn = 0;
    while (c--) {
        int lit = upto(4);
        while (lit--)
            f[n++] = "ab ,%"[upto(5)], n += f[n - 1] == '%' ? (f[n] = '%', 1) : 0;
        f[n++] = '%';
        while (!upto(3))
            f[n++] = "-+ #0"[upto(5)];
        int w;
        if (!upto(3)) {
            w = upto(25);
            if (w > 9)
                f[n++] = '0' + w / 10;
            f[n++] = '0' + w % 10;
        } else if (!upto(8)) {
            f[n++] = '*';
            w = (int)upto(30) - 10;
            slot(&w, 4);
        }
        if (!upto(3)) {
            f[n++] = '.';
            w = upto(25);
            if (upto(4)) {
                if (w > 9)
                    f[n++] = '0' + w / 10;
                f[n++] = '0' + w % 10;
            }
        }
        unsigned k = upto(10);
        if (k < 5) {
            int len = upto(8);
            u64 v = rnd64();
            switch (len) {
            case 0:
                f[n++] = 'h';
                slot(&v, 4);
                break;
            case 1:
                f[n++] = 'l';
                slot(&v, 4);
                if (sizeof(word) == 8) {
                    sn -= 8;
                    slot(&v, 8);
                }
                break;
            case 2:
                f[n++] = 'l';
                f[n++] = 'l';
                slot(&v, 8);
                break;
            case 3:
                f[n++] = 'I';
                f[n++] = '6';
                f[n++] = '4';
                slot(&v, 8);
                break;
            case 4:
                f[n++] = 'I';
                f[n++] = '3';
                f[n++] = '2';
                slot(&v, 4);
                break;
            case 5:
                f[n++] = 'I';
                slot(&v, sizeof(word));
                break;
            default:
                slot(&v, 4);
            }
            f[n++] = "diuxXo"[upto(6)];
        } else if (k < 8) {
            double d = dbl();
            slot(&d, 8);
            f[n] = "eEfFgGaA"[upto(8)];
            if (old && f[n] == 'F')
                f[n] = 'f';
            n++;
        } else if (k == 8) {
            int g = upto(4);
            word p;
            if (g == 3)
                p = 0;
            else
                p = (word)((g == 0) == !isw ? narrow(0) : wide());
            if (g == 0)
                f[n++] = 's';
            else if (g == 1)
                f[n++] = 'S';
            else if (g == 2) {
                f[n++] = 'l';
                f[n++] = 's';
                if (isw) {
                } else {
                }
            } else
                f[n++] = 's';
            if (g == 2) {
                used--;
                p = (word)wide();
            }
            slot(&p, sizeof p);
        } else {
            int v = upto(2) ? nb(0) : 'a';
            f[n++] = "cCp"[upto(2)];
            slot(&v, 4);
        }
    }
    f[n] = 0;
    return n;
}
static void prints(int isw) {
    used = 0;
    char f[300];
    WCHAR wf[300];
    int n = fmt(f, isw);
    for (int i = 0; i <= n; i++)
        wf[i] = (unsigned char)f[i];
    static WCHAR o[700];
    memset(o, 0x44, sizeof o);
    size_t size = upto(3) ? 600 : upto(20);
    if (showing) {
        out(f), out(" size "), hex(size, 4), out(" ");
        given("slots", slots, (size_t)sn);
        for (int i = 0; i < used; i++)
            given("text", B[i], sizeof B[i]);
    }
    *errno_() = 0;
    int r;
    if (old) {
        int(__cdecl * p)(void *, size_t, const void *, void *) = get(isw ? "_vsnwprintf" : "_vsnprintf");
        r = p(o, size, isw ? (void *)wf : f, slots);
    } else {
        int(__cdecl * p)(u64, void *, size_t, const void *, void *, void *) =
            get(isw ? "__stdio_common_vswprintf" : "__stdio_common_vsprintf");
        static const u64 opt[] = {0, 1, 2, 4, 0x24, 0x10};
        r = p(opt[upto(6)], o, size, isw ? (void *)wf : f, 0, slots);
    }
    mixv((unsigned)r);
    mixv(*errno_());
    mix(o, sizeof o);
}
static void scans(int isw) {
    char in[200], f[200];
    int n = 0, m = 0, c = 1 + upto(5);
    for (int i = 0; i < c; i++) {
        used = 0;
        char *s = number(0);
        if (upto(4) == 0)
            s = narrow(0);
        while (*s && n < 150)
            in[n++] = *s++;
        if (upto(3))
            in[n++] = " ,\n"[upto(3)];
    }
    in[n] = 0;
    for (int i = 0; i < c; i++) {
        f[m++] = '%';
        if (!upto(8))
            f[m++] = '*';
        int k = upto(10);
        int w = 1 + upto(12);
        int g = k > 6 || !upto(4);
        if (g) {
            if (w > 9)
                f[m++] = '1';
            f[m++] = '0' + w % 10;
        }
        if (k < 5) {
            switch (upto(6)) {
            case 0:
                f[m++] = 'h';
                break;
            case 1:
                f[m++] = 'l';
                break;
            case 2:
                f[m++] = 'l';
                f[m++] = 'l';
                break;
            case 3:
                f[m++] = 'I';
                f[m++] = '6';
                f[m++] = '4';
                break;
            }
            f[m++] = "dixuon"[upto(6)];
        } else if (k < 7) {
            if (upto(2))
                f[m++] = 'l';
            f[m++] = "feg"[upto(3)];
        } else if (k == 7)
            f[m++] = 's';
        else if (k == 8)
            f[m++] = 'c';
        else {
            const char *s = upto(2) ? "[0-9a-f]" : "[^ ,]";
            while (*s)
                f[m++] = *s++;
        }
        if (!upto(3))
            f[m++] = " ,"[upto(2)];
    }
    f[m] = 0;
    static char res[8][64];
    memset(res, 0x22, sizeof res);
    word a[8];
    for (int i = 0; i < 8; i++)
        a[i] = (word)res[i];
    WCHAR wi[200], wf[200];
    for (int i = 0; i <= n; i++)
        wi[i] = (unsigned char)in[i];
    for (int i = 0; i <= m; i++)
        wf[i] = (unsigned char)f[i];
    if (showing)
        given("in", in, (size_t)n + 1), out(f), out(" ");
    *errno_() = 0;
    int r;
    if (old) {
        Fn p = get(isw ? "swscanf" : "sscanf");
        r = (int)p((word)(isw ? (void *)wi : in), (word)(isw ? (void *)wf : f), a[0], a[1], a[2], a[3], a[4], a[5],
                   a[6], a[7]);
    } else {
        int(__cdecl * p)(u64, const void *, size_t, const void *, void *, void *) =
            get(isw ? "__stdio_common_vswscanf" : "__stdio_common_vsscanf");
        r = p(upto(2) ? 2 : 0, isw ? (void *)wi : in, (size_t)-1, isw ? (void *)wf : f, 0, a);
    }
    mixv((unsigned)r);
    mixv(*errno_());
    for (int i = 0; i < 8; i++)
        mix(res[i], 64);
}
// ---------------------------------------------------------------- the rest
static void times(int isw) {
    int t[9];
    for (int i = 0; i < 9; i++)
        t[i] = (int)upto(80) - 10;
    t[5] = (int)upto(160) + upto(2) * 40;
    t[8] = (int)upto(3) - 1;
    if (upto(2)) {
        t[0] = upto(60), t[1] = upto(60), t[2] = upto(24), t[3] = 1 + upto(28), t[4] = upto(12), t[6] = upto(7),
        t[7] = upto(365);
    }
    *errno_() = 0;
    given("tm", t, 36);
    long long(__cdecl * mk)(int *) = get(upto(2) ? "_mktime64" : "_mkgmtime64");
    int u[9];
    memcpy(u, t, 36);
    mixv((u64)mk(u));
    mix(u, 36);
    mixv(*errno_());
    long long v = (long long)(rnd64() % 40000000000ull) - 1000;
    int *(__cdecl * gm)(long long *) = get(upto(2) ? "_gmtime64" : "_localtime64");
    int *p = gm(&v);
    mixv(!p);
    if (p)
        mix(p, 36);
    mixv(*errno_());
    given("time", &v, 8);
    int valid = 1;
    if (t[0] < 0 || t[0] > 59 || t[1] < 0 || t[1] > 59 || t[2] < 0 || t[2] > 23 || t[3] < 1 || t[3] > 31 || t[4] < 0 ||
        t[4] > 11 || t[6] < 0 || t[6] > 6 || t[7] < 0 || t[7] > 365)
        valid = 0;
    if (valid) {
        static WCHAR o[200];
        memset(o, 0x44, sizeof o);
        char f[40];
        WCHAR wf[40];
        int n = 0;
        for (int i = 0; i < 4; i++) {
            f[n++] = '%';
            if (!upto(4))
                f[n++] = '#';
            f[n++] = "aAbBcdHIjmMpSUwWxXyY%"[upto(21)];
            f[n++] = ' ';
        }
        f[n] = 0;
        for (int i = 0; i <= n; i++)
            wf[i] = f[i];
        if (showing)
            out(f);
        size_t(__cdecl * s)(void *, size_t, void *, int *) = get(isw ? "wcsftime" : "strftime");
        mixv(s(o, upto(3) ? 190 : upto(30), isw ? (void *)wf : f, t));
        mixv(*errno_());
        mix(o, sizeof o);
        char *(__cdecl * as)(int *) = get("asctime");
        char *q = as(t);
        if (q)
            mix(q, 26);
    }
}
static int calls;
static int __cdecl cmp(const void *a, const void *b) {
    calls++;
    int x = *(const int *)a >> 3, y = *(const int *)b >> 3;
    return (x > y) - (x < y);
}
static int __cdecl cmp_s(void *c, const void *a, const void *b) { return *(int *)c * cmp(a, b); }
static void sorts(int k) {
    static int v[200];
    int n = upto(150);
    for (int i = 0; i < n; i++)
        v[i] = upto(500);
    calls = 0;
    given("v", v, (size_t)n * 4);
    int c = k ? -1 : 1;
    int width = upto(3) ? 4 : 8;
    if (width == 8)
        n /= 2;
    if (k) {
        void(__cdecl * q)(void *, size_t, size_t, void *, void *) = get("qsort_s");
        if (q)
            q(v, n, width, cmp_s, &c);
    } else {
        void(__cdecl * q)(void *, size_t, size_t, void *) = get("qsort");
        q(v, n, width, cmp);
        int key = upto(500);
        void *(__cdecl * bs)(void *, void *, size_t, size_t, void *) = get("bsearch");
        char *r = bs(&key, v, n, width, cmp);
        mixv(r ? (u64)(r - (char *)v) : ~0ull);
        unsigned m = n < 100 ? n : 100;
        void *(__cdecl * lf)(void *, void *, unsigned *, unsigned, void *) = get(upto(2) ? "_lfind" : "_lsearch");
        r = lf(&key, v, &m, 4, cmp);
        mixv(r ? (u64)(r - (char *)v) : ~0ull);
        mixv(m);
    }
    mixv(calls);
    mix(v, sizeof v);
}
static void splits(int isw) {
    used = 0;
    void *p = isw ? wide() : narrow(0);
    static WCHAR o[4][300];
    memset(o, 0x44, sizeof o);
    *errno_() = 0;
    size_t z[4] = {upto(4) ? 3 : upto(4) + 1, upto(4) ? 256 : upto(8) + 1, upto(4) ? 256 : upto(8) + 1,
                   upto(4) ? 256 : upto(8) + 1};
    int(__cdecl * f)(void *, void *, size_t, void *, size_t, void *, size_t, void *, size_t) =
        get(isw ? "_wsplitpath_s" : "_splitpath_s");
    given("path", p, 2 * ROOM);
    given("sizes", z, sizeof z);
    mixv((unsigned)f(p, o[0], z[0], o[1], z[1], o[2], z[2], o[3], z[3]));
    mixv(*errno_());
    mix(o, sizeof o);
    void(__cdecl * g)(void *, void *, void *, void *, void *) = get(isw ? "_wsplitpath" : "_splitpath");
    g(p, o[0], o[1], o[2], o[3]);
    mix(o, sizeof o);
}
static void part(int k) {
    switch (k) {
    case 0:
    case 1:
        prints(k);
        break;
    case 2:
    case 3:
        scans(k - 2);
        break;
    case 4:
    case 5:
        times(k - 4);
        break;
    case 6:
    case 7:
        sorts(k - 6);
        break;
    default:
        splits(k - 8);
    }
}
static const char *const parts[] = {"printf", "wprintf", "scanf",     "wscanf",     "time", "wtime",
                                    "qsort",  "qsort_s", "splitpath", "wsplitpath", 0};

// ---------------------------------------------------------------- the calls
#define CALLS 256
#define BLOCK 32
#define FUNCTIONS ((int)(sizeof T / sizeof *T) - 1)
#define PARTS ((int)(sizeof parts / sizeof *parts) - 1)
static Fn function;
static const char *spec_of;
static int id, round_of, first, done;
static unsigned char results[CALLS];

static DWORD __stdcall block(void *unused) {
    (void)unused;
    while (done < BLOCK) {
        int i = first + done;
        h = 14695981039346656037ull;
        seed = (u64)id * 1000003u + (u64)round_of * 77777777ull + (unsigned)i * 2654435761ull + 12345;
        rnd(), rnd();
        if (function)
            one(function, spec_of, round_of);
        else
            part(id - 1000);
        results[i] = (unsigned char)(h ^ h >> 32);
        done++;
    }
    return 0;
}

static word __stdcall on_fault(word **info) {
    // Only what the processor or the runtime raises as an error ends the block.
    if ((*(unsigned *)info[0] & 0xC0000000) != 0xC0000000)
        return 0;
    ExitThread(1);
}

static void each(const char *dll, const char *name, Fn f, const char *spec) {
    function = f, spec_of = spec;
    out(dll), out(" "), out(name), out(" "), hex((u64)round_of, 1), out(" ");
    for (first = 0; first < CALLS; first += BLOCK) {
        done = 0;
        HANDLE t = CreateThread(0, 0, (void *)block, 0, 0, 0);
        DWORD waited = WaitForSingleObject(t, 5000);
        CloseHandle(t);
        for (int i = 0; i < done; i++)
            hex(results[first + i], 2);
        if (done < BLOCK)
            out(waited ? "?" : "!");
        out(".");
        // What a fast fail in a later block ends has this much to say.
        flush();
        if (waited)
            break;
    }
    out("\n"), flush();
}

/// Calls to be told in full: the runtime, a function, the round and the call.
static const struct {
    int dll;
    const char *name;
    int round, call;
} told[] = {
#ifdef TOLD
    TOLD
#else
    {0, "", 0, 0},
#endif
};
#define TOLD_CALLS ((int)(sizeof told / sizeof *told))

static int same(const char *a, const char *b) {
    while (*a && *a == *b)
        a++, b++;
    return *a == *b;
}

static void tell(const char *name, Fn f, const char *spec) {
    for (int i = 0; i < TOLD_CALLS; i++) {
        if (told[i].dll != old || told[i].round != round_of || !same(told[i].name, name))
            continue;
        out(old ? "msvcrt " : "ucrtbase "), out(name), out(" "), hex((u64)round_of, 1), out(" ");
        hex((u64)told[i].call, 2), out(": ");
        function = f, spec_of = spec, first = told[i].call - (BLOCK - 1), done = BLOCK - 1, showing = 1;
        HANDLE t = CreateThread(0, 0, (void *)block, 0, 0, 0);
        WaitForSingleObject(t, 5000);
        CloseHandle(t);
        showing = 0;
        out("\n"), flush();
    }
}

/// Whether function or part `k` of a runtime has anything to say.
static int wanted(int d, int k) {
#ifdef TOLD
    const char *text = k < FUNCTIONS ? T[k] : parts[k - FUNCTIONS];
    char name[40];
    int n = 0;
    for (; text[n] && text[n] != ' '; n++)
        name[n] = text[n];
    name[n] = 0;
    for (int i = 0; i < TOLD_CALLS; i++)
        if (told[i].dll == d && same(told[i].name, name))
            return 1;
    return 0;
#else
    (void)d, (void)k;
    return 1;
#endif
}

/// The three rounds of function or part `k` of a runtime.
static void rounds(int d, int k) {
    static const char *const dlls[] = {"ucrtbase.dll", "msvcrt.dll"};
    AddVectoredExceptionHandler(1, (void *)on_fault);
    mod = LoadLibraryA(dlls[d]);
    old = d;
    errno_ = get("_errno");
    void(__cdecl * handler)(void *) = get("_set_invalid_parameter_handler");
    if (handler && !old)
        handler(ignore);
    int(__cdecl * _setmbcp)(int) = get("_setmbcp");
    char *(__cdecl * setlocale)(int, const char *) = get("setlocale");
    int(__cdecl * _putenv)(const char *) = get("_putenv");
    void(__cdecl * _tzset)(void) = get("_tzset");
    _putenv("TZ=EST5EDT");
    _tzset();
    for (round_of = 0; round_of < 3; round_of++) {
        _setmbcp(round_of == 1 ? 932 : 0);
        setlocale(0, round_of == 2 ? old ? ".1252" : ".UTF8" : "C");
        char name[40];
        const char *const text = k < FUNCTIONS ? T[k] : parts[k - FUNCTIONS];
        int n = 0;
        for (; text[n] && text[n] != ' '; n++)
            name[n] = text[n];
        name[n] = 0;
        id = k < FUNCTIONS ? k : 1000 + k - FUNCTIONS;
        Fn f = k < FUNCTIONS ? get(name) : 0;
        if (k < FUNCTIONS && !f)
            return;
#ifndef TOLD
        each(dlls[d], name, f, text + n + 1);
#endif
        tell(name, f, text + n + 1);
    }
}

/// Each function of each runtime in a process of its own, as a fast fail ends one.
void entry(void) {
    const char *line = GetCommandLineA();
    int n = 0;
    while (line[n])
        n++;
    if (n > 5 && line[n - 5] == '=') {
        rounds(line[n - 4] - '0', (line[n - 3] - '0') * 100 + (line[n - 2] - '0') * 10 + line[n - 1] - '0');
        ExitProcess(0);
    }
    for (int i = 0; i < 2 * (FUNCTIONS + PARTS); i++) {
        char self[512], child[600];
        int c = 0, k = i % (FUNCTIONS + PARTS);
        if (!wanted(i / (FUNCTIONS + PARTS), k))
            continue;
        GetModuleFileNameA(0, self, sizeof self);
        child[c++] = '"';
        for (int s = 0; self[s]; s++)
            child[c++] = self[s];
        child[c++] = '"', child[c++] = ' ', child[c++] = '=';
        child[c++] = (char)('0' + i / (FUNCTIONS + PARTS)), child[c++] = (char)('0' + k / 100);
        child[c++] = (char)('0' + k / 10 % 10), child[c++] = (char)('0' + k % 10), child[c] = 0;
        STARTUPINFOA si = {0};
        PROCESS_INFORMATION pi = {0};
        si.cb = sizeof si;
        DWORD code = 1000;
        if (CreateProcessA(self, child, 0, 0, 1, 0, 0, 0, &si, &pi)) {
            WaitForSingleObject(pi.process, 60000);
            GetExitCodeProcess(pi.process, &code);
            CloseHandle(pi.process), CloseHandle(pi.thread);
        }
        if (code) {
            out("\nended "), hex(code, 8), out("\n");
            flush();
        }
    }
    ExitProcess(0);
}
