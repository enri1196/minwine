// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// M11, D1432, observation only: what ntdll's integer texts, memory comparisons, system
// questions, loader calls and the kernel calls that it answers itself do with a bad or
// unusual argument, and what is left of a synchronous NtNotifyChangeKey that an APC ends.
//
// Each part runs in a process of its own. Nothing printed is an address.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
typedef struct { USHORT Length, MaximumLength; const char *Buffer; } STRING8;
typedef struct { ULONG_PTR Status, Information; } IOSB;
#define F(name, ...) ((LONG(NTAPI *)(__VA_ARGS__))nt(#name))
typedef void *P;

static volatile LONG r;
#define SHOW(what, call)                                                                        \
    do {                                                                                        \
        r = 0x7777;                                                                             \
        CAUGHT(r = (call));                                                                     \
        printf("%s: %s %#lx", what, raised ? "raises" : "answers", raised ? raised : (DWORD)r); \
    } while (0)
#define MORE(...) (printf(", " __VA_ARGS__), printf("\n"), fflush(stdout))
#define END (printf("\n"), fflush(stdout))

/// `n` bytes of `from` whose end is the end of what can be read and written.
static BYTE *at_end(const void *from, SIZE_T n) {
    BYTE *p = VirtualAlloc(NULL, 8192, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    memcpy(p + 4096 - n, from, n);
    VirtualProtect(p + 4096, 4096, PAGE_NOACCESS, &old);
    return p + 4096 - n;
}
static void *read_only(void) { return VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READONLY); }

// ------------------------------------------------------- integers as texts

static void dump(const BYTE *b, int n) {
    while (n && b[n - 1] == 0xCC) n--;
    printf("[");
    for (int i = 0; i < n; i++) b[i] > 32 && b[i] < 127 ? printf("%c", b[i]) : printf("<%x>", b[i]);
    printf("]");
}

static void int_to_char(void) {
    static const ULONG values[] = {0, 5, 255, 12345, 0xFFFFFFFF}, bases[] = {0, 2, 8, 10, 16, 7, 1, 32};
    static const LONG lengths[] = {-40, -33, -32, -11, -10, -8, -5, -3, -2, -1, 0, 1, 2, 3, 4, 5, 6, 8, 10, 11, 32, 33, 40};
    for (int v = 0; v < 5; v++)
        for (int b = 0; b < 8; b++) {
            printf("char.%lu.%lu:", values[v], bases[b]);
            for (int l = 0; l < 23; l++) {
                BYTE out[80];
                memset(out, 0xCC, sizeof out);
                LONG s = 0x7777;
                GUARD(s = F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(values[v], bases[b], lengths[l], out));
                printf(" %ld=%lx", lengths[l], raised ? raised : (DWORD)s);
                dump(out, sizeof out);
            }
            END;
        }
    static const ULONGLONG large[] = {0, 77, 0x1234567890ABCDEFull, ~0ull};
    for (int v = 0; v < 4; v++)
        for (int b = 0; b < 8; b++) {
            printf("large.%d.%lu:", v, bases[b]);
            for (int l = 0; l < 23; l++) {
                BYTE out[80];
                memset(out, 0xCC, sizeof out);
                LARGE_INTEGER x = {.QuadPart = large[v]};
                LONG s = 0x7777;
                GUARD(s = F(RtlLargeIntegerToChar, P, ULONG, LONG, P)(&x, bases[b], lengths[l], out));
                printf(" %ld=%lx", lengths[l], raised ? raised : (DWORD)s);
                dump(out, sizeof out);
            }
            LARGE_INTEGER x = {.QuadPart = large[v]};
            BYTE out[80];
            memset(out, 0xCC, sizeof out);
            LONG s = 0x7777;
            GUARD(s = F(RtlLargeIntegerToChar, P, ULONG, LONG, P)(&x, bases[b], 70, out));
            printf(" 70=%lx", raised ? raised : (DWORD)s);
            dump(out, sizeof out);
            END;
        }
    SHOW("char to NULL", F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(5, 10, 10, NULL)); END;
    SHOW("char to NULL without room", F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(12345, 10, 2, NULL)); END;
    SHOW("char to NULL, a bad base", F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(5, 7, 10, NULL)); END;
    SHOW("char to a bad place", F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(5, 10, 10, no_page())); END;
    BYTE *e = at_end("abc", 3);
    SHOW("char at the end, 5 of 3", F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(12345, 10, 40, e)); printf(" "); dump(e, 3); END;
    e = at_end("abcde", 5);
    SHOW("char at the end, 5 of 5, length 6", F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(12345, 10, 6, e)); printf(" "); dump(e, 5); END;
    SHOW("large from NULL", F(RtlLargeIntegerToChar, P, ULONG, LONG, P)(NULL, 10, 10, e)); END;
    SHOW("large from NULL, a bad base", F(RtlLargeIntegerToChar, P, ULONG, LONG, P)(NULL, 7, 10, e)); END;
}

static void int_to_text(void) {
    static const ULONG bases[] = {0, 2, 8, 10, 16, 7};
    static const USHORT rooms[] = {0, 1, 2, 3, 4, 8, 9, 10, 11, 12, 13, 14, 34, 66, 68, 200};
    for (int big = 0; big < 3; big++)
        for (int b = 0; b < 6; b++) {
            printf("%s.%lu:", big == 0 ? "text" : big == 1 ? "text64" : "text64.large", bases[b]);
            for (int m = 0; m < 16; m++) {
                WCHAR out[130];
                memset(out, 0xCC, sizeof out);
                STRING16 s = {0x55, rooms[m], out};
                LONG a = 0x7777;
                GUARD(a = big ? F(RtlInt64ToUnicodeString, ULONGLONG, ULONG, P)(big == 2 ? 0xFEDCBA9876543210ull : 12345, bases[b], &s)
                              : F(RtlIntegerToUnicodeString, ULONG, ULONG, P)(12345, bases[b], &s));
                BYTE low[131];
                for (int i = 0; i < 130; i++) low[i] = (BYTE)out[i];
                printf(" %u=%lx,%x,%x", rooms[m], raised ? raised : (DWORD)a, s.Length, s.MaximumLength);
                dump(low, 130);
            }
            END;
        }
    STRING16 none = {0, 40, NULL}, *bad = no_page();
    SHOW("text to no buffer", F(RtlIntegerToUnicodeString, ULONG, ULONG, P)(5, 10, &none)); MORE("Length %x", none.Length);
    SHOW("text to a bad string", F(RtlIntegerToUnicodeString, ULONG, ULONG, P)(5, 10, bad)); END;
    SHOW("text to a bad string, a bad base", F(RtlIntegerToUnicodeString, ULONG, ULONG, P)(5, 7, bad)); END;
    none = (STRING16){0x55, 40, (P)at_end("ab", 2)};
    SHOW("text at the end, 5 of 1", F(RtlIntegerToUnicodeString, ULONG, ULONG, P)(12345, 10, &none)); MORE("Length %x, first %x", none.Length, none.Buffer[0]);
    none = (STRING16){0x55, 40, (P)at_end("abcdefghij", 10)};
    SHOW("text at the end, 5 of 5", F(RtlIntegerToUnicodeString, ULONG, ULONG, P)(12345, 10, &none)); MORE("Length %x, last %x", none.Length, none.Buffer[4]);
}

static const char *const texts[] = {"", "0", "12345", "+5", "-5", "- 5", "+-5", "--5", " 7", "\t\r\n7", "0x1F", "0X1F", "-0x1F", "0b101", "0B101", "0o17", "0O17",
    "0x", "0b", "017", "12a", "a", "4294967295", "4294967296", "99999999999", "0xFFFFFFFFF", "7 ", "7\x80", "\x80" "7", "\xA0" "7", "\xFF" "7", "0 x1F", " 0x1F", "+0x1F", "z1", "1.5", "0xg", "09"};
#define TEXTS (int)(sizeof texts / sizeof *texts)

static void parse(void) {
    static const ULONG bases[] = {0, 2, 8, 10, 16, 7, 1};
    for (int t = 0; t < TEXTS; t++) {
        printf("parse.%d:", t);
        for (int b = 0; b < 7; b++) {
            ULONG v = 0x7777;
            LONG s = 0x7777;
            GUARD(s = F(RtlCharToInteger, P, ULONG, P)((P)texts[t], bases[b], &v));
            printf(" %lx,%lx", raised ? raised : (DWORD)s, v);
            WCHAR w[32];
            int n = (int)strlen(texts[t]);
            for (int i = 0; i < n; i++) w[i] = (BYTE)texts[t][i];
            w[n] = L'9';
            STRING16 u = {(USHORT)(2 * n), sizeof w, w};
            v = 0x7777, s = 0x7777;
            GUARD(s = F(RtlUnicodeStringToInteger, P, ULONG, P)(&u, bases[b], &v));
            printf("/%lx,%lx", raised ? raised : (DWORD)s, v);
        }
        END;
    }
    ULONG v = 0x7777;
#define CHARS(what, text, base, value) do { v = 0x7777; SHOW(what, F(RtlCharToInteger, P, ULONG, P)(text, base, value)); MORE("%lx", v); } while (0)
    CHARS("chars: 12x at the end", at_end("12x", 3), 10, &v);
    CHARS("chars: 12 at the end, no NUL", at_end("12", 2), 10, &v);
    CHARS("chars: a sign at the end", at_end("-", 1), 10, &v);
    CHARS("chars: blanks at the end", at_end("  ", 2), 10, &v);
    CHARS("chars: 0 at the end, any base", at_end("0", 1), 0, &v);
    CHARS("chars: a bad base at the end", at_end("12", 2), 7, &v);
    CHARS("chars: NULL", NULL, 10, &v);
    CHARS("chars: NULL, a bad base", NULL, 7, &v);
    CHARS("chars: a bad value", "12", 10, no_page());
    CHARS("chars: a NULL value", "12", 10, NULL);
    CHARS("chars: a NULL value, a bad base", "12", 7, NULL);
    CHARS("chars: a read-only value", "12", 10, read_only());
#define UNITS(what, length, buffer, base, value) do { STRING16 u_ = {length, length, (P)(buffer)}; v = 0x7777; SHOW(what, F(RtlUnicodeStringToInteger, P, ULONG, P)(&u_, base, value)); MORE("%lx", v); } while (0)
    UNITS("units: an odd length", 5, L"1234", 10, &v);
    UNITS("units: a length of 1", 1, L"1234", 10, &v);
    UNITS("units: a NUL among them", 8, L"1\0" L"23", 10, &v);
    UNITS("units: 1x at the end of memory, 8 bytes", 8, at_end(L"1x", 4), 10, &v);
    UNITS("units: 12 at the end of memory, 8 bytes", 8, at_end(L"12", 4), 10, &v);
    UNITS("units: a wide digit", 4, L"1\xFF12", 10, &v);
    UNITS("units: U+2003 first", 4, L"\x2003" L"1", 10, &v);
    UNITS("units: U+0131 first", 4, L"\x131" L"1", 10, &v);
    UNITS("units: no buffer", 4, NULL, 10, &v);
    UNITS("units: no buffer, empty", 0, NULL, 10, &v);
    UNITS("units: a bad value", 2, L"1", 10, no_page());
    UNITS("units: a NULL value", 2, L"1", 10, NULL);
    SHOW("units: a NULL string", F(RtlUnicodeStringToInteger, P, ULONG, P)(NULL, 10, &v)); END;
    SHOW("units: a bad string", F(RtlUnicodeStringToInteger, P, ULONG, P)(no_page(), 10, &v)); END;
}

// ------------------------------------------------------- memory

static void memory(void) {
    SIZE_T(NTAPI *cmp)(P, P, SIZE_T) = (P)nt("RtlCompareMemory"), (NTAPI *ulong)(P, SIZE_T, ULONG) = (P)nt("RtlCompareMemoryUlong");
    BOOLEAN(NTAPI *zero)(P, SIZE_T) = (P)nt("RtlIsZeroMemory");
    static BYTE a[64], b[64];
    _Alignas(8) static BYTE z[64];
    SHOW("compare: NULLs, 0 bytes", cmp(NULL, NULL, 0)); END;
    SHOW("compare: NULLs, 1 byte", cmp(NULL, NULL, 1)); END;
    b[20] = 1;
    SHOW("compare: one differs", cmp(a, b, 64)); END;
    SHOW("compare: a difference before the end of memory", cmp(at_end("abcdx", 5), "abcde", 40)); END;
    SHOW("compare: over the end of memory", cmp(at_end("abcde", 5), "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz", 40)); END;
    SHOW("compare: a difference in the last 8, before the end", cmp(at_end("abcdefghijx", 11), "abcdefghijklmnopqrstuvwxyz", 16)); END;
    for (int i = 0; i < 10; i++) { printf("ulong %d: ", i); SHOW("zeroes", ulong(z, i, 0)); END; }
    SHOW("ulong: at 1", ulong(z + 1, 8, 0)); END;
    z[9] = 1;
    SHOW("ulong: one differs", ulong(z, 32, 0)); END;
    SHOW("ulong: NULL, 0 bytes", ulong(NULL, 0, 0)); END;
    SHOW("ulong: NULL, 3 bytes", ulong(NULL, 3, 0)); END;
    SHOW("ulong: a bad place", ulong(no_page(), 8, 0)); END;
    if (!zero) return (void)printf("RtlIsZeroMemory: not there\n");
    SHOW("zero: 9", zero(z, 9)); END;
    SHOW("zero: 10", zero(z, 10)); END;
    SHOW("zero: nothing", zero(z, 0)); END;
    SHOW("zero: NULL, nothing", zero(NULL, 0)); END;
    SHOW("zero: a bad place", zero(no_page(), 8)); END;
    SHOW("zero: a one before the end of memory", zero(at_end("\0\0\1", 3), 64)); END;
    SHOW("zero: over the end of memory", zero(at_end("\0\0\0", 3), 64)); END;
}

// ------------------------------------------------------- the system

static void system_(void) {
    LONG(NTAPI *family)(P, P, P, P) = (P)nt("RtlConvertDeviceFamilyInfoToString");
    for (int i = 0; family && i < 9; i++) {
        WCHAR a[40], b[40];
        memset(a, 0xCC, sizeof a), memset(b, 0xCC, sizeof b);
        ULONG x[9] = {80, 0, 80, 32, 30, 80, 80, 80, 80}, y[9] = {80, 0, 0, 16, 14, 80, 80, 80, 80}, m = x[i], n = y[i];
        P bad = no_page();
        printf("family.%d: ", i);
        SHOW("texts", family(i == 5 ? NULL : &m, i == 6 ? NULL : &n, i == 7 ? bad : a, i == 8 ? bad : b));
        printf(", %lu %lu ", m, n);
        a[39] = b[39] = 0;
        for (int k = 0; k < 39; k++) if (a[k] == 0xCCCC) a[k] = '.';
        for (int k = 0; k < 39; k++) if (b[k] == 0xCCCC) b[k] = '.';
        printf("%ls %ls\n", a, b);
    }
    static const struct { const char *name; } one[] = {{"RtlQueryElevationFlags"}, {"NtGetCurrentProcessorNumberEx"}, {"NtAllocateLocallyUniqueId"},
        {"NtQueryInstallUILanguage"}, {"NtQueryDefaultUILanguage"}, {"NtQuerySystemTime"}, {"RtlQueryPerformanceCounter"}, {"RtlQueryPerformanceFrequency"}, {"RtlGetCurrentProcessorNumberEx"}};
    for (int i = 0; i < 9; i++) {
        LONG(NTAPI *f)(P) = (P)nt(one[i].name);
        if (!f) { printf("%s: not there\n", one[i].name); continue; }
        _Alignas(16) BYTE room[32];
        BYTE *places[] = {NULL, (P)1, (P)4, no_page(), read_only(), room + 1, room + 2, room + 4};
        static const char *const which[] = {"NULL", "1", "4", "no page", "read-only", "at 1", "at 2", "at 4"};
        for (int k = 0; k < 8; k++) {
            memset(room, 0xCC, sizeof room);
            printf("%s, ", one[i].name);
            SHOW(which[k], f(places[k]));
            MORE("%s", k < 5 ? "-" : room[k == 5 ? 1 : k == 6 ? 2 : 4] == 0xCC && room[k == 5 ? 2 : k == 6 ? 3 : 5] == 0xCC ? "not written" : "written");
        }
    }
    ULONG v = 0x7777;
    SHOW("locale to NULL", F(NtQueryDefaultLocale, BOOLEAN, P)(0, NULL)); END;
    SHOW("locale to no page", F(NtQueryDefaultLocale, BOOLEAN, P)(0, no_page())); END;
    SHOW("locale at 1", F(NtQueryDefaultLocale, BOOLEAN, P)(0, (BYTE *)&v + 1)); END;
    SHOW("counter to NULL", F(NtQueryPerformanceCounter, P, P)(NULL, NULL)); END;
    SHOW("counter, a bad frequency", F(NtQueryPerformanceCounter, P, P)((P)(ULONG_PTR[2]){0}, no_page())); END;
    if (nt("RtlGetSessionProperties")) { SHOW("session to NULL", F(RtlGetSessionProperties, ULONG, P)(1, NULL)); END; }
    BOOLEAN(NTAPI *product)(ULONG, ULONG, ULONG, ULONG, P) = (P)nt("RtlGetProductInfo");
    SHOW("product to NULL", product(10, 0, 0, 0, NULL)); END;
    SHOW("product to no page", product(10, 0, 0, 0, no_page())); END;
    v = 0x7777;
    SHOW("product of 5", product(5, 0, 0, 0, &v)); MORE("%lx", v);
    void(NTAPI *info)(P, P, P) = (P)nt("RtlGetDeviceFamilyInfoEnum");
    if (info) { SHOW("device to a bad version", (info(no_page(), &v, NULL), 0)); END; }
    LARGE_INTEGER t = {0};
    ULONG range = 0x7777, seq = 0x7777;
    BYTE seed[8] = {0};
    SHOW("uuids", F(NtAllocateUuids, P, P, P, P)(&t, &range, &seq, seed)); MORE("range %s", range == 0x7777 ? "not written" : "written");
    range = seq = 0x7777;
    SHOW("uuids, a bad time", F(NtAllocateUuids, P, P, P, P)(no_page(), &range, &seq, seed)); MORE("range %s", range == 0x7777 ? "not written" : "written");
    SHOW("uuids, a bad range", F(NtAllocateUuids, P, P, P, P)(&t, NULL, &seq, seed)); END;
    SHOW("uuids, a bad seed", F(NtAllocateUuids, P, P, P, P)(&t, &range, &seq, NULL)); END;
}

static void remote(void) {
    static const char *const names[] = {"RtlEncodeRemotePointer", "RtlDecodeRemotePointer"};
    HANDLE me = GetCurrentProcess(), limited, event_ = event(TRUE), none;
    DuplicateHandle(me, me, me, &limited, PROCESS_QUERY_LIMITED_INFORMATION, FALSE, 0);
    DuplicateHandle(me, me, me, &none, SYNCHRONIZE, FALSE, 0);
    HANDLE handles[] = {me, limited, none, event_, NULL, (HANDLE)0x7770};
    static const char *const which[] = {"own", "limited", "synchronize", "an event", "NULL", "none"};
    for (int i = 0; i < 2; i++) {
        LONG(NTAPI *f)(HANDLE, P, P) = (P)nt(names[i]);
        if (!f) { printf("%s: not there\n", names[i]); continue; }
        P(NTAPI *plain)(P) = (P)nt(i ? "RtlDecodePointer" : "RtlEncodePointer");
        for (int k = 0; k < 6; k++) {
            P out = (P)0x7777;
            printf("%s, ", names[i]);
            SHOW(which[k], f(handles[k], (P)0x1234, &out));
            MORE("%s", out == (P)0x7777 ? "not written" : out == plain((P)0x1234) ? "as the plain one" : out ? "another" : "NULL");
        }
        SHOW("to NULL", f(me, (P)1, NULL)); END;
        SHOW("to no page", f(me, (P)1, no_page())); END;
        SHOW("to NULL, a bad handle", f((HANDLE)0x7770, (P)1, NULL)); END;
    }
    LONG(__cdecl *critical[2])(BOOLEAN, P, BOOLEAN) = {(P)nt("RtlSetProcessIsCritical"), (P)nt("RtlSetThreadIsCritical")};
    for (int i = 0; i < 2; i++) {
        BOOLEAN old = 0x77;
        SHOW("critical, checked", critical[i](FALSE, &old, TRUE)); MORE("%x", old);
        old = 0x77;
        SHOW("critical, to a bad place, checked", critical[i](FALSE, no_page(), TRUE)); END;
        SHOW("critical, to a bad place", critical[i](FALSE, no_page(), FALSE)); END;
    }
}

// ------------------------------------------------------- the loader

static void loader(void) {
    STRING16 dll = {18, 20, L"ntdll.dll"}, no_text = {18, 20, no_page()}, missing = {16, 18, L"rcno.dll"}, empty = {0};
    STRING8 fn = {7, 8, "NtClose"}, no_fn = {7, 8, no_page()}, gone = {4, 5, "rcno"}, nothing = {0};
    P h = (P)0x7777, module = GetModuleHandleA("ntdll.dll");
#define HANDLE_OF(what, name, out) do { h = (P)0x7777; SHOW("handle: " what, F(LdrGetDllHandle, P, P, P, P)(NULL, NULL, name, out)); MORE("%s", h == (P)0x7777 ? "not written" : h ? "a module" : "NULL"); } while (0)
    HANDLE_OF("ntdll", &dll, &h);
    HANDLE_OF("missing", &missing, &h);
    HANDLE_OF("empty", &empty, &h);
    HANDLE_OF("a NULL name", NULL, &h);
    HANDLE_OF("a bad name", no_page(), &h);
    HANDLE_OF("a bad text", &no_text, &h);
    HANDLE_OF("a NULL place", &dll, NULL);
    HANDLE_OF("a bad place", &dll, no_page());
    HANDLE_OF("missing, a bad place", &missing, no_page());
#define ADDRESS_OF(what, m, name, n, out) do { h = (P)0x7777; SHOW("address: " what, F(LdrGetProcedureAddress, P, P, ULONG, P)(m, name, n, out)); MORE("%s", h == (P)0x7777 ? "not written" : h ? "a function" : "NULL"); } while (0)
    ADDRESS_OF("NtClose", module, &fn, 0, &h);
    ADDRESS_OF("missing", module, &gone, 0, &h);
    ADDRESS_OF("an empty name", module, &nothing, 0, &h);
    ADDRESS_OF("an empty name and a number", module, &nothing, 8, &h);
    ADDRESS_OF("neither name nor number", module, NULL, 0, &h);
    ADDRESS_OF("a number too large", module, NULL, 0x7FFFFFFF, &h);
    ADDRESS_OF("a bad name", module, no_page(), 0, &h);
    ADDRESS_OF("a bad text", module, &no_fn, 0, &h);
    ADDRESS_OF("a NULL module", NULL, &fn, 0, &h);
    ADDRESS_OF("a bad module", (P)0x10000, &fn, 0, &h);
    ADDRESS_OF("a NULL place", module, &fn, 0, NULL);
    ADDRESS_OF("a bad place", module, &fn, 0, no_page());
    ADDRESS_OF("missing, a bad place", module, &gone, 0, no_page());
    ULONG d = 0x7777;
    ULONG_PTR c = 0x7777;
#define LOCK_OF(what, flags, disposition, cookie) do { d = 0x7777, c = 0x7777; SHOW("lock: " what, F(LdrLockLoaderLock, ULONG, P, P)(flags, disposition, cookie)); MORE("%lx, cookie %s", d, c == 0x7777 ? "not written" : c ? "there" : "0"); if (c && c != 0x7777) printf("  unlock %#lx\n", F(LdrUnlockLoaderLock, ULONG, ULONG_PTR)(0, c)); } while (0)
    LOCK_OF("0", 0, &d, &c);
    LOCK_OF("2", 2, &d, &c);
    LOCK_OF("2 without a disposition", 2, NULL, &c);
    LOCK_OF("no disposition", 0, NULL, &c);
    LOCK_OF("no cookie", 0, &d, NULL);
    LOCK_OF("flags 4", 4, &d, &c);
    LOCK_OF("flags 3, no cookie", 3, &d, NULL);
    LOCK_OF("flags 1, no cookie", 1, &d, NULL);
    LOCK_OF("a bad disposition", 0, no_page(), &c);
    SHOW("unlock 0", F(LdrUnlockLoaderLock, ULONG, ULONG_PTR)(0, 0)); END;
    SHOW("unlock a wrong cookie", F(LdrUnlockLoaderLock, ULONG, ULONG_PTR)(0, 0x1234)); END;
    SHOW("unlock a wrong cookie, flags 1", F(LdrUnlockLoaderLock, ULONG, ULONG_PTR)(1, 0x1234)); END;
    SHOW("unlock flags 2", F(LdrUnlockLoaderLock, ULONG, ULONG_PTR)(2, 0)); END;
    SHOW("reference a bad module", F(LdrAddRefDll, ULONG, P)(0, (P)0x10000)); END;
    SHOW("reference NULL", F(LdrAddRefDll, ULONG, P)(0, NULL)); END;
    SHOW("reference, flags 8", F(LdrAddRefDll, ULONG, P)(8, module)); END;
    SHOW("no thread calls, a bad module", F(LdrDisableThreadCalloutsForDll, P)((P)0x10000)); END;
    SHOW("unload a bad module", F(LdrUnloadDll, P)((P)0x10000)); END;
    SHOW("unload NULL", F(LdrUnloadDll, P)(NULL)); END;
}

// ------------------------------------------------------- a notification that waits

static HKEY key;
static void set(void) {
    static DWORD n;
    n++;
    RegSetValueExA(key, "v", 0, REG_DWORD, (BYTE *)&n, 4);
}
static DWORD CALLBACK set_later(void *a) { return Sleep((DWORD)(ULONG_PTR)a), set(), 0; }
static int apcs;
static void CALLBACK apc(ULONG_PTR a) { apcs++; }
static void CALLBACK apc_sets(ULONG_PTR a) { apcs++, set(); }
static void CALLBACK apc_raises(ULONG_PTR a) { apcs++, RaiseException(0xE0000001, 0, 0, NULL); }
static DWORD handles(void) { DWORD n = 0; GetProcessHandleCount(GetCurrentProcess(), &n); return n; }
static LONG notify(HANDLE e, IOSB *s, BOOLEAN async) { return F(NtNotifyChangeKey, HANDLE, HANDLE, P, P, P, ULONG, BOOLEAN, P, ULONG, BOOLEAN)(key, e, NULL, NULL, s, 4, 0, NULL, 0, async); }
static void word(const char *what, ULONG_PTR v) { v == (ULONG_PTR)0x7777777777777777ull ? printf(", %s not written", what) : printf(", %s %lx", what, (DWORD)v); }
static void block(const IOSB *s) { word("status", s->Status), word("information", s->Information); }
#define FRESH(s) memset(&s, 0x77, sizeof s)

static void waits(void) {
    RegCreateKeyExA(HKEY_CURRENT_USER, "Software\\minwine-rawcalls", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &key, NULL);
    static IOSB s;
    HANDLE t;
    set();
    FRESH(s);
    t = start(set_later, (P)200);
    SHOW("notify: another thread's change", notify(NULL, &s, FALSE)); block(&s); END;
    ends(t, 5000);
    for (int own = 0; own < 2; own++) {
        HANDLE e = own ? event(TRUE) : NULL;
        FRESH(s), apcs = 0;
        QueueUserAPC(apc, GetCurrentThread(), 0);
        t = start(set_later, (P)1000);
        SHOW(own ? "notify with an event: an APC" : "notify: an APC", notify(e, &s, FALSE)); printf(", %d APCs", apcs); block(&s); END;
        ends(t, 5000), Sleep(200);
        printf("  after a change"); block(&s); if (e) printf(", event %lx", WaitForSingleObject(e, 0)); END;
        FRESH(s);
        t = start(set_later, (P)500);
        SHOW("  the next one", notify(NULL, &s, FALSE)); block(&s); END;
        ends(t, 5000);
    }
    FRESH(s), apcs = 0;
    QueueUserAPC(apc_sets, GetCurrentThread(), 0);
    t = start(set_later, (P)500);
    SHOW("notify: an APC that changes the key", notify(NULL, &s, FALSE)); printf(", %d APCs", apcs); block(&s); END;
    ends(t, 5000);
    FRESH(s);
    t = start(set_later, (P)500);
    SHOW("  the next one", notify(NULL, &s, FALSE)); block(&s); END;
    ends(t, 5000);
    F(NtAlertThread, HANDLE)(GetCurrentThread());
    FRESH(s);
    t = start(set_later, (P)500);
    SHOW("notify: an alert", notify(NULL, &s, FALSE)); block(&s); END;
    ends(t, 5000);
    F(NtTestAlert, void)();
    t = start(set_later, (P)100);
    notify(NULL, &s, FALSE), ends(t, 5000);
    DWORD before = handles();
    for (int i = 0; i < 32; i++) {
        QueueUserAPC(apc_raises, GetCurrentThread(), 0);
        CAUGHT(r = notify(NULL, &s, FALSE));
    }
    before = handles() - before;
    printf("notify: 32 APCs that raise: %s %lx, %s handles left\n", raised ? "raises" : "answers", raised ? raised : (DWORD)r, before < 8 ? "no" : before < 40 ? "32" : "more than 32");
    before = handles();
    for (int i = 0; i < 32; i++) {
        QueueUserAPC(apc, GetCurrentThread(), 0);
        CAUGHT(r = notify(NULL, &s, FALSE));
    }
    before = handles() - before;
    printf("notify: 32 APCs: %s handles left\n", before < 8 ? "no" : before < 40 ? "32" : "more than 32");
    set();
    FRESH(s);
    SHOW("notify: a change came before", notify(NULL, &s, FALSE)); block(&s); END;
    SHOW("notify: a NULL block", notify(NULL, NULL, FALSE)); END;
    SHOW("notify: no page", notify(NULL, no_page(), FALSE)); END;
    SHOW("notify: read-only", notify(NULL, read_only(), FALSE)); END;
    RegCloseKey(key);
    RegDeleteKeyA(HKEY_CURRENT_USER, "Software\\minwine-rawcalls");
}

/// The block's page goes away while the call waits.
static IOSB *lost;
static DWORD CALLBACK lose(void *a) {
    DWORD old;
    Sleep(300);
    VirtualProtect(lost, 4096, PAGE_NOACCESS, &old);
    Sleep(100), set();
    return 0;
}
static void lost_block(void) {
    RegCreateKeyExA(HKEY_CURRENT_USER, "Software\\minwine-rawcalls", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &key, NULL);
    lost = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD before = handles();
    HANDLE t = start(lose, NULL);
    SHOW("notify: the block's page goes", notify(NULL, lost, FALSE)); END;
    ends(t, 5000), CloseHandle(t);
    printf("  %ld handles left\n", (LONG)(handles() - before));
    RegCloseKey(key);
    RegDeleteKeyA(HKEY_CURRENT_USER, "Software\\minwine-rawcalls");
}

int main(int argc, char **argv) {
    static const Part parts[] = {{"char", int_to_char}, {"text", int_to_text}, {"parse", parse}, {"memory", memory}, {"system", system_},
                                 {"remote", remote}, {"loader", loader}, {"waits", waits}, {"lost", lost_block}};
    run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
    return 0;
}
