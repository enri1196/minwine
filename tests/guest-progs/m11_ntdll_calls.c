// level: crt
// link: advapi32
// cflags: -fms-extensions
//
// M11, D1432: ntdll's integer texts and memory comparisons, the kernel calls that it
// answers itself, the loader's calls and a synchronous NtNotifyChangeKey, when a place is
// bad, a text ends with its page or an APC comes. Self-checking: native runs A51
// (52766917395), A52 (52775449568) and A53 (52778085951) show the answers, and A54 and A55 run
// this program (docs/m11-evidence/typed).
//
// Each part runs in a process of its own. `own`: what minwine answers where Windows reads
// on behind the text or the memory, faults, or loses a change.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
typedef struct { USHORT Length, MaximumLength; const char *Buffer; } STRING8;
typedef struct { ULONG_PTR Status, Information; } IOSB;
typedef void *P;
#define F(name, ...) ((LONG(NTAPI *)(__VA_ARGS__))nt(#name))
#define AV ((LONG)0xC0000005)
#define INVALID ((LONG)0xC000000D)
#define SMALL ((LONG)0x80000005)

static volatile LONG r;
/// `call` answers `want`, or raises it.
#define ANSWERS(what, want, call) do { r = 0x7777; CAUGHT(r = (call)); got(what, want, FALSE); } while (0)
#define RAISES(what, want, call) do { r = 0x7777; CAUGHT(r = (call)); got(what, want, TRUE); } while (0)
static void got(const char *what, LONG want, BOOL raises) {
    BOOL ok = (raised != 0) == raises && (raises ? (LONG)raised : r) == want;
    SAY(ok, "%s %#lx", raised ? "raises" : "answers", raised ? raised : (DWORD)r);
    check(ok, what);
}

/// `n` bytes of `from` whose end is the end of what can be read and written.
static BYTE *at_end(const void *from, SIZE_T n) {
    BYTE *p = VirtualAlloc(NULL, 12288, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    memcpy(p + 8192 - n, from, n);
    VirtualProtect(p + 8192, 4096, PAGE_NOACCESS, &old);
    return p + 8192 - n;
}
static void *read_only(void) { return VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READONLY); }

// ------------------------------------------------------- integers as texts

/// The number as RtlIntegerToChar writes it to `length` bytes, the rest of 40 is dots.
static BOOL char_is(ULONG v, ULONG base, LONG length, const char *want) {
    char out[41];
    memset(out, '.', 40), out[40] = 0;
    r = 0x7777;
    CAUGHT(r = F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(v, base, length, out));
    BOOL ok = !raised && r == 0 && !memcmp(out, want, strlen(want) + (length > (LONG)strlen(want))) && out[length < 0 ? -length : length] == '.';
    SAY(ok, "%lu, base %lu, length %ld: %#lx %#lx, %.40s", v, base, length, raised, r, out);
    return ok;
}

static void chars(void) {
    check(char_is(12345, 10, 6, "12345"), "char.nul");
    check(char_is(12345, 10, 5, "12345"), "char.exact-fit");
    check(char_is(12345, 10, -8, "00012345"), "char.zeros");
    check(char_is(12345, 10, -5, "12345"), "char.zeros-exact-fit");
    check(char_is(255, 2, -12, "000011111111"), "char.zeros-base-2");
    check(char_is(0, 16, -3, "000"), "char.zeros-of-0");
    char out[40];
    ANSWERS("char.too-short", SMALL, F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(12345, 10, 4, out));
    ANSWERS("char.bad-place", AV, F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(12345, 10, 8, no_page()));
    ANSWERS("char.null", AV, F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(12345, 10, 8, NULL));
    ANSWERS("char.no-room-for-the-nul", AV, F(RtlIntegerToChar, ULONG, ULONG, LONG, P)(12345, 10, 6, at_end("abcde", 5)));
    ANSWERS("char.bad-base-first", INVALID, F(RtlLargeIntegerToChar, P, ULONG, LONG, P)(no_page(), 7, 8, out));

    ULONG v = 0x7777;
#define CHAR(what, want, value, text, base) do { v = 0x7777; ANSWERS(what, want, F(RtlCharToInteger, P, ULONG, P)(text, base, &v)); check(v == (value), what ".value"); } while (0)
    CHAR("parse.ends-with-the-page", 0, 12, at_end("12x", 3), 10);
    CHAR("parse.bad-base-reads-nothing", INVALID, 0x7777, at_end("12", 2), 7);
    CHAR("parse.negative-chars-are-blanks", 0, 7, "\x80\xFF 7", 10);
    RAISES("parse.no-nul", AV, F(RtlCharToInteger, P, ULONG, P)(at_end("12", 2), 10, &v));
    ANSWERS("parse.bad-place", AV, F(RtlCharToInteger, P, ULONG, P)("12", 10, no_page()));
    ANSWERS("parse.null-place", AV, F(RtlCharToInteger, P, ULONG, P)("12", 10, NULL));
}

static LONG units(USHORT length, const void *text, ULONG base, ULONG *v) {
    STRING16 s = {length, length, (P)text};
    return F(RtlUnicodeStringToInteger, P, ULONG, P)(&s, base, v);
}
static void unicode(void) {
    ULONG v;
#define UNITS(what, want, value, length, text, base) do { v = 0x7777; ANSWERS(what, want, units(length, text, base, &v)); check(v == (value), what ".value"); } while (0)
    UNITS("units.number", 0, 1234, 8, L"1234", 10);
    UNITS("units.odd-length", INVALID, 0, 5, L"1234", 10);
    UNITS("units.empty", INVALID, 0, 0, NULL, 10);
    UNITS("units.bad-base", INVALID, 0, 8, L"1234", 7);
    UNITS("units.ends-with-the-page", 0, 1, 8, at_end(L"1x", 4), 10);
    ANSWERS("units.bad-place", AV, units(2, L"1", 10, no_page()));
    ANSWERS("units.null-place", AV, units(2, L"1", 10, NULL));
    RAISES("units.no-text", AV, units(4, NULL, 10, &v));

    WCHAR out[20];
    LONG(NTAPI *text)(ULONG, ULONG, P) = (P)nt("RtlIntegerToUnicodeString");
    for (int room = 8; room <= 14; room++) {
        STRING16 s = {0x55, (USHORT)room, out};
        memset(out, 0xCC, sizeof out);
        r = text(12345, 10, &s);
        BOOL fits = room >= 12, ok = r == (fits ? 0 : SMALL) && s.Length == (fits ? 10 : 0x55) && s.MaximumLength == room && (fits ? !wcscmp(out, L"12345") : out[0] == 0xCCCC);
        char what[32];
        sprintf(what, "text.room-%d", room);
        SAY(ok, "%#lx, length %#x", r, s.Length);
        check(ok, what);
    }
    STRING16 none = {0x55, 40, NULL};
    ANSWERS("text.no-buffer", SMALL, text(5, 10, &none));
    check(none.Length == 0x55, "text.no-buffer.length");
    RAISES("text.bad-string", AV, text(5, 10, no_page()));
}

// ------------------------------------------------------- memory

static BYTE x[8192], y[8192];
static ULONG next(void) {
    static ULONG n = 1;
    return n = n * 1664525 + 1013904223, n >> 8;
}

/// Against a loop over the bytes, at every kind of place and length, up to the end of the page.
static void memory(void) {
    SIZE_T(NTAPI *compare)(P, P, SIZE_T) = (P)nt("RtlCompareMemory"), (NTAPI *ulong)(P, SIZE_T, ULONG) = (P)nt("RtlCompareMemoryUlong");
    BOOLEAN(NTAPI *zero)(P, SIZE_T) = (P)nt("RtlIsZeroMemory");
    BYTE *a = at_end(x, sizeof x), *b = at_end(y, sizeof y);
    int wrong[3] = {0};
    for (int i = 0; i < 40000; i++) {
        SIZE_T n = next() % (i % 4 ? 100 : 5000), from = i % 8 ? next() % 3000 : sizeof x - n, to = i % 16 ? next() % 3000 : sizeof y - n, same = 0;
        memset(a + from, 0, n), memset(b + to, 0, n);
        if (n && next() % 4) a[from + next() % n] = 1;
        while (same < n && a[from + same] == b[to + same]) same++;
        CAUGHT(wrong[0] += compare(a + from, b + to, n) != same);
        wrong[0] += raised != 0;
        if (zero) {
            CAUGHT(wrong[1] += zero(a + from, n) != (same == n));
            wrong[1] += raised != 0;
        }
        ULONG pattern = i % 2 ? 0 : 0x01020304;
        SIZE_T whole = n / 4 * 4, of = from & ~3u;
        for (SIZE_T k = 0; k < whole; k += 4) *(ULONG *)(a + of + k) = pattern;
        if (whole && next() % 4) a[of + next() % whole] ^= 0x10;
        for (same = 0; same < whole && *(ULONG *)(a + of + same) == pattern;) same += 4;
        CAUGHT(wrong[2] += ulong(a + of, n, pattern) != same);
        wrong[2] += raised != 0;
        memset(a, 0, sizeof x);
    }
    check(!wrong[0], "memory.compare"), check(!wrong[1], "memory.zero"), check(!wrong[2], "memory.ulong");
    RAISES("memory.over-the-end", AV, (LONG)compare(at_end("abcde", 5), "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz", 40));
}

// ------------------------------------------------------- places

static void places(void) {
    // What they answer or raise for no memory, and for an address that is a multiple of 1 only.
    static const struct { const char *name; BOOL raises, status; LONG at_one; } of[] = {
        {"NtAllocateLocallyUniqueId", FALSE, TRUE, 0x80000002}, {"NtQueryInstallUILanguage", FALSE, TRUE, 0}, {"NtQueryDefaultUILanguage", FALSE, TRUE, 0},
        {"NtQuerySystemTime", FALSE, TRUE, 0}, {"NtGetCurrentProcessorNumberEx", FALSE, TRUE, 0},
        {"RtlQueryPerformanceCounter", TRUE, FALSE, 1}, {"RtlQueryPerformanceFrequency", TRUE, FALSE, 1}, {"RtlQueryElevationFlags", TRUE, TRUE, 0},
    };
    P bad[] = {NULL, no_page(), read_only()};
    static const char *const which[] = {"null", "no-page", "read-only"};
    _Alignas(16) BYTE room[32];
    for (int i = 0; i < 8; i++) {
        LONG(NTAPI *f)(P) = (P)nt(of[i].name);
        char what[80];
        for (int k = 0; k < 3; k++) {
            sprintf(what, "place.%s.%s", of[i].name, which[k]);
            r = 0x7777;
            if (of[i].raises) RAISES(what, AV, f(bad[k]));
            else ANSWERS(what, AV, f(bad[k]));
        }
        memset(room, 0xCC, sizeof room), r = 0x7777;
        CAUGHT(r = f(room + 1));
        // A BOOLEAN's other bits are not its.
        LONG v = of[i].status ? r : r & 0xFF;
        BOOL ok = !raised && v == of[i].at_one && (room[1] == 0xCC && room[2] == 0xCC) == (of[i].at_one == (LONG)0x80000002);
        SAY(ok, "%#lx %#lx", raised, v);
        sprintf(what, "place.%s.at-1", of[i].name);
        check(ok, what);
    }
    LARGE_INTEGER when;
    ULONG range, sequence;
    BYTE seed[6];
    for (int i = 0; i < 5; i++) {
        P out[] = {&when, &range, &sequence, seed};
        char what[40];
        when.QuadPart = range = sequence = 0x7777, memset(seed, 0x77, 6);
        if (i < 4) out[i] = no_page();
        CAUGHT(r = F(NtAllocateUuids, P, P, P, P)(out[0], out[1], out[2], out[3]));
        BOOL none = when.QuadPart == 0x7777 && range == 0x7777 && sequence == 0x7777 && !memcmp(seed, "wwwwww", 6);
        sprintf(what, "place.uuids.%d", i);
        SAY(!raised && r == (i < 4 ? AV : 0) && none == (i < 4), "%#lx %#lx, %d", raised, r, none);
        check(!raised && r == (i < 4 ? AV : 0) && none == (i < 4), what);
    }
    LONG(NTAPI *session)(ULONG, P) = (P)nt("RtlGetSessionProperties");
    if (session) ANSWERS("place.session.null", INVALID, session(1, NULL));

    LONG(NTAPI *encode)(HANDLE, P, P) = (P)nt("RtlEncodeRemotePointer");
    RAISES("remote.null", AV, encode(GetCurrentProcess(), (P)1, NULL));
    ANSWERS("remote.a-bad-handle-first", (LONG)0xD0000008, encode((HANDLE)0x7770, (P)1, NULL));
    P to = (P)0x7777;
    ANSWERS("remote.an-event", (LONG)0xD0000024, encode(event(TRUE), (P)1, &to));
    check(to == (P)0x7777, "remote.an-event.place");
    BOOLEAN old = 0x77;
    LONG(__cdecl *critical)(BOOLEAN, P, BOOLEAN) = (P)nt("RtlSetProcessIsCritical");
    ANSWERS("critical.refused", (LONG)0xC0000001, critical(FALSE, &old, TRUE));
    check(old == 0, "critical.refused.old");
}

// ------------------------------------------------------- the loader

static void loader(void) {
    STRING16 dll = {18, 20, L"ntdll.dll"}, no_text = {18, 20, no_page()}, missing = {16, 18, L"rcno.dll"};
    STRING8 fn = {7, 8, "NtClose"}, no_fn = {7, 8, no_page()}, gone = {4, 5, "rcno"};
    P h, module = GetModuleHandleA("ntdll.dll");
    LONG(NTAPI *handle)(P, P, P, P) = (P)nt("LdrGetDllHandle"), (NTAPI *address)(P, P, ULONG, P) = (P)nt("LdrGetProcedureAddress");
#define WITH(what, value) check(h == (P)(value), what)
#define ROOM (h = (P)0x7777, &h)
    ANSWERS("handle.ntdll", 0, handle(NULL, NULL, &dll, ROOM)); WITH("handle.ntdll.is", module);
    ANSWERS("handle.missing", (LONG)0xC0000135, handle(NULL, NULL, &missing, ROOM)); WITH("handle.missing.place", 0x7777);
    RAISES("handle.null-name", AV, handle(NULL, NULL, NULL, ROOM));
    RAISES("handle.bad-name", AV, handle(NULL, NULL, no_page(), ROOM));
    RAISES("handle.bad-text", AV, handle(NULL, NULL, &no_text, ROOM));
    ANSWERS("handle.null-place", INVALID, handle(NULL, NULL, &dll, NULL));
    RAISES("handle.bad-place", AV, handle(NULL, NULL, &dll, no_page()));
    ANSWERS("handle.missing-and-bad-place", (LONG)0xC0000135, handle(NULL, NULL, &missing, no_page()));

    ANSWERS("address.found", 0, address(module, &fn, 0, ROOM)); WITH("address.found.is", nt("NtClose"));
    ANSWERS("address.missing", (LONG)0xC0000139, address(module, &gone, 0, ROOM)); WITH("address.missing.is-null", 0);
    ANSWERS("address.no-name-no-number", INVALID, address(module, NULL, 0, ROOM)); WITH("address.no-name-no-number.is-null", 0);
    ANSWERS("address.big-number", (LONG)0xC0000138, address(module, NULL, 0x7FFFFFFF, ROOM)); WITH("address.big-number.is-null", 0);
    ANSWERS("address.no-module", (LONG)0xC0000135, address(NULL, &fn, 0, ROOM)); WITH("address.no-module.is-null", 0);
    RAISES("address.bad-name", AV, address(module, no_page(), 0, ROOM)); WITH("address.bad-name.place", 0x7777);
    RAISES("address.bad-text", AV, address(module, &no_fn, 0, ROOM)); WITH("address.bad-text.place", 0x7777);
    RAISES("address.null-place", AV, address(module, &fn, 0, NULL));
    RAISES("address.missing-and-bad-place", AV, address(module, &gone, 0, no_page()));

    LONG(NTAPI *lock)(ULONG, P, P) = (P)nt("LdrLockLoaderLock"), (NTAPI *unlock)(ULONG, ULONG_PTR) = (P)nt("LdrUnlockLoaderLock");
    ULONG d;
    ULONG_PTR c;
#define BOTH (d = 0x7777, c = 0x7777)
#define ARE(what, disposition, cookie) check(d == (disposition) && c == (cookie), what)
    ANSWERS("lock.try", 0, (BOTH, lock(2, &d, &c)));
    check(d == 1 && c && c != 0x7777, "lock.try.taken");
    unlock(0, c);
    ANSWERS("lock.try-without-a-disposition", (LONG)0xC00000F0, (BOTH, lock(2, NULL, &c))); ARE("lock.try-without-a-disposition.places", 0x7777, 0);
    ANSWERS("lock.no-cookie", (LONG)0xC00000F1, (BOTH, lock(0, &d, NULL))); ARE("lock.no-cookie.places", 0, 0x7777);
    ANSWERS("lock.bad-flags", (LONG)0xC00000EF, (BOTH, lock(4, &d, &c))); ARE("lock.bad-flags.places", 0, 0);
    RAISES("lock.raises", (LONG)0xC00000F1, (BOTH, lock(1, &d, NULL)));
    RAISES("lock.bad-place", AV, (BOTH, lock(0, no_page(), &c)));
    // Nobody has the lock now: a DLL can start in another thread.
    HANDLE t = start((LPTHREAD_START_ROUTINE)(P)GetModuleHandleA, "kernel32.dll");
    check(ends(t, 5000), "lock.bad-place.is-free");
    RAISES("unlock.raises", (LONG)0xC00000F0, unlock(1, 0x1234));
    ANSWERS("unlock.wrong", (LONG)0xC00000F0, unlock(0, 0x1234));
}

// ------------------------------------------------------- a notification that waits

static HKEY key;
static int apcs;
static IOSB s;
static void set(void) {
    static DWORD n;
    n++;
    RegSetValueExA(key, "v", 0, REG_DWORD, (BYTE *)&n, 4);
}
static DWORD CALLBACK set_later(void *a) { return Sleep(300), set(), 0; }
static void CALLBACK apc(ULONG_PTR a) { apcs++; }
static void CALLBACK apc_raises(ULONG_PTR a) { RaiseException(0xE0000001, 0, 0, NULL); }
static DWORD handles(void) { DWORD n = 0; GetProcessHandleCount(GetCurrentProcess(), &n); return n; }
static DWORD filter = 4;
static P routine;
static LONG notify(HANDLE e, IOSB *b) { return F(NtNotifyChangeKey, HANDLE, HANDLE, P, P, P, ULONG, BOOLEAN, P, ULONG, BOOLEAN)(key, e, routine, NULL, b, filter, 0, NULL, 0, FALSE); }
static void open(void) { RegCreateKeyExA(HKEY_CURRENT_USER, "Software\\minwine-calls", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &key, NULL); }
static void close(void) { RegCloseKey(key), RegDeleteKeyA(HKEY_CURRENT_USER, "Software\\minwine-calls"); }
#define STATUS_IS(what, want) (SAY((LONG)s.Status == (want), "status %#lx", (DWORD)s.Status), check((LONG)s.Status == (want), what))

static void waits(void) {
    HANDLE e = event(TRUE), t;
    open();
    t = start(set_later, NULL);
    ANSWERS("notify.a-change", 0x10C, notify(NULL, &s)); STATUS_IS("notify.a-change.status", 0x10C);
    ends(t, 5000);
    QueueUserAPC(apc, GetCurrentThread(), 0);
    ANSWERS("notify.apc", 0xC0, notify(e, &s)); STATUS_IS("notify.apc.status", 0x103);
    check(apcs == 1, "notify.apc.ran");
    set(), Sleep(300);
    STATUS_IS("notify.apc.nothing-written-later", 0x103);
    check(!ends(e, 0), "notify.apc.event-not-set-later");
    close(), open();
    QueueUserAPC(apc, GetCurrentThread(), 0);
    ANSWERS("notify.apc-again", 0xC0, notify(NULL, &s));
    t = start(set_later, NULL);
    ANSWERS("notify.the-next", 0x10C, notify(e, &s)); STATUS_IS("notify.the-next.status", 0x10C);
    check(!ends(e, 0), "notify.the-next.event-not-set");
    ends(t, 5000);
    close(), open();
    F(NtAlertThread, HANDLE)(GetCurrentThread());
    ANSWERS("notify.alert", 0x101, notify(NULL, &s)); STATUS_IS("notify.alert.status", 0x103);
    ANSWERS("notify.null-block", AV, notify(NULL, NULL));
    ANSWERS("notify.bad-block", AV, notify(NULL, no_page()));
    ANSWERS("notify.read-only-block", AV, notify(NULL, read_only()));
    DWORD before = handles();
    int raises = 0;
    for (int i = 0; i < 32; i++) {
        QueueUserAPC(i % 2 ? apc : apc_raises, GetCurrentThread(), 0);
        CAUGHT(notify(NULL, &s));
        raises += raised == 0xE0000001;
    }
    LONG more = handles() - before;
    SAY(raises == 16 && more < 8, "%d raise, %ld handles more", raises, more);
    check(raises == 16 && more < 8, "notify.leaves-no-handles");
    close();
}

static void child(void) {
    HKEY k;
    if (!RegCreateKeyExA(key, "k", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL)) RegCloseKey(k), RegDeleteKeyA(key, "k");
}
static DWORD CALLBACK child_then_set(void *a) { return Sleep(300), child(), Sleep(500), set(), 0; }
static void NTAPI done(P context, P b, ULONG reserved) { apcs += 100; }
/// How long a call with the status 0x10C takes; -1 for another status.
static LONG takes(HANDLE e) {
    ULONGLONG from = GetTickCount64();
    return notify(e, &s) == 0x10C ? (LONG)(GetTickCount64() - from) : -1;
}
#define TAKES(what, least, most, e) do { LONG ms = takes(e); SAY(ms >= least && ms < most, "%ld ms", ms), check(ms >= least && ms < most, what); } while (0)

/// What of the call's arguments counts, and what a request that was left does to the next.
static void rules(void) {
    HANDLE e = event(TRUE), t;
    open(), SetEvent(e), set();
    t = start(set_later, NULL);
    TAKES("rules.a-change", 200, 5000, e);
    check(ends(e, 0), "rules.the-event-stays-set");
    ends(t, 5000);
    set();
    TAKES("rules.a-change-came-before", 0, 200, NULL);
    t = start(set_later, NULL);
    TAKES("rules.no-event", 200, 5000, (HANDLE)0xDEAC);
    ends(t, 5000), routine = (P)done, apcs = 0;
    set();
    TAKES("rules.with-an-apc", 0, 200, NULL);
    SleepEx(100, TRUE), check(!apcs, "rules.the-apc-is-not-called");
    routine = NULL;
    set(), F(NtAlertThread, HANDLE)(GetCurrentThread());
    ANSWERS("rules.an-alert-before-a-change", 0x101, notify(NULL, &s));
    close(), open(), QueueUserAPC(apc, GetCurrentThread(), 0);
    ANSWERS("rules.left", 0xC0, notify(NULL, &s));
    set();
    TAKES("rules.left-a-change-since", 0, 200, NULL);
    close(), open(), QueueUserAPC(apc, GetCurrentThread(), 0);
    ANSWERS("rules.left-again", 0xC0, notify(NULL, &s));
    filter = 1, t = start(child_then_set, NULL);
    TAKES("rules.the-first-filter-stays", 600, 5000, NULL);
    ends(t, 5000), filter = 4;
    close();
}

/// The block's page goes away while the call waits.
static IOSB *lost;
static DWORD CALLBACK lose(void *a) {
    DWORD old;
    Sleep(300), VirtualProtect(lost, 4096, PAGE_NOACCESS, &old);
    return Sleep(100), set(), 0;
}
static void lost_block(void) {
    open(), lost = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD before = handles();
    HANDLE t = start(lose, NULL);
    ANSWERS("notify.block-goes", AV, notify(NULL, lost));
    ends(t, 5000), CloseHandle(t);
    check(handles() == before, "notify.block-goes.no-handle-left");
    close();
}

// ------------------------------------------------------- minwine's own

static void own(void) {
    ULONG v = 0x7777;
    CHAR("own.empty-text", 0, 0, at_end("", 1), 10);
    SIZE_T(NTAPI *compare)(P, P, SIZE_T) = (P)nt("RtlCompareMemory");
    ANSWERS("own.compare-before-the-end", 4, (LONG)compare(at_end("abcdx", 5), "abcde", 40));
    ANSWERS("own.compare-before-the-end-16", 10, (LONG)compare(at_end("abcdefghijx", 11), "abcdefghijklmnopqrstuvwxyz", 16));
    STRING16 empty = {0};
    HANDLE t;
    P h;
    ANSWERS("own.handle-of-no-name", (LONG)0xC0000135, F(LdrGetDllHandle, P, P, P, P)(NULL, NULL, &empty, &h));
    // The change is not lost with the call that an alert ended.
    open(), t = start(set_later, NULL);
    TAKES("own.a-change", 200, 5000, NULL);
    ends(t, 5000), set(), F(NtAlertThread, HANDLE)(GetCurrentThread());
    ANSWERS("own.an-alert-before-a-change", 0x101, notify(NULL, &s));
    TAKES("own.the-change-is-still-there", 0, 200, NULL);
    close();
}

int main(int argc, char **argv) {
    static const Part parts[] = {{"chars", chars}, {"unicode", unicode}, {"memory", memory}, {"places", places}, {"loader", loader},
                                 {"waits", waits}, {"rules", rules}, {"lost", lost_block}, {"own", own, TRUE}};
    return run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
}
