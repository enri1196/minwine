// level: crt
// cflags: -fms-extensions
//
// M11, D1430: ntdll's texts, atom tables, zones, trees, hash tables and compression with
// bad pointers, with broken links and with a program whose other threads change what
// is read. What Windows does is in runs A46 (52577861071) and A47 (52583589321); the
// argument `own` runs the parts whose rule is minwine's own.
//
// The parts named `break_...` are run by the others, which say how they end.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
typedef struct { USHORT Length, MaximumLength; char *Buffer; } STRING8;
#define F(name, ...) ((LONG(NTAPI *)(__VA_ARGS__))nt(#name))
#define PF(name, ...) ((void *(NTAPI *)(__VA_ARGS__))nt(#name))
typedef void *P;
typedef const WCHAR *T;
#define BAD STATUS_ACCESS_VIOLATION
#define NOT_FOUND ((LONG)0xC0000225)

static HANDLE heap(void) { return GetProcessHeap(); }

/// `n` bytes whose end is the end of what can be read and written.
static BYTE *at_end(SIZE_T n) {
    SIZE_T room = (n + 4095) & ~(SIZE_T)4095;
    BYTE *p = VirtualAlloc(NULL, room + 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(p + room, 4096, PAGE_NOACCESS, &old);
    return p + room - n;
}

/// A page with `n` bytes of `from` at its start, that can be read and not written.
static void *read_only(const void *from, SIZE_T n) {
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    memcpy(p, from, n);
    VirtualProtect(p, 1, PAGE_READONLY, &old);
    return p;
}

/// Is `p` a block in use of the process heap?
static BOOL in_use(void *p) {
    PROCESS_HEAP_ENTRY e = {0};
    BOOL yes = FALSE;
    HeapLock(heap());
    while (HeapWalk(heap(), &e)) yes |= e.lpData == p && (e.wFlags & PROCESS_HEAP_ENTRY_BUSY);
    HeapUnlock(heap());
    return yes;
}

/// The part `break_<name>` in a process of its own: its exit code, 0 if it does not end.
static DWORD broken(const char *name) {
    char path[MAX_PATH], line[MAX_PATH + 60];
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 0;
    GetModuleFileNameA(NULL, path, sizeof path);
    sprintf(line, "\"%s\" part break_%s", path, name);
    if (!CreateProcessA(path, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 0;
    if (ends(pi.hProcess, 30000)) GetExitCodeProcess(pi.hProcess, &code);
    else TerminateProcess(pi.hProcess, 1), ends(pi.hProcess, 10000);
    CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
    return code;
}
static void fails_fast(const char *name) {
    char what[64];
    DWORD code = broken(name);
    SAY(code == 0xC0000409, "exit code %#lx", code);
    sprintf(what, "ends.%s", name), check(code == 0xC0000409, what);
}
/// Run `f` for as long as 2 s, or until it says that something is wrong.
static BOOL never(BOOL (*f)(void)) {
    for (DWORD t = GetTickCount(); GetTickCount() - t < 2000;) if (f()) return FALSE;
    return TRUE;
}

// ------------------------------------------------------- texts

static void copies(void) {
    static WCHAR from[0x8000];
    static const WORD lengths[] = {0xFFFC, 0xFFFD, 0xFFFE, 0xFFFE};
    for (int i = 0; i < 0x8000; i++) from[i] = L'x';
    BOOL length = TRUE, behind = TRUE;
    for (DWORD max = 0xFFFC; max <= 0xFFFF; max++) {
        BYTE *to = HeapAlloc(heap(), 0, 0x10010);
        memset(to, 0xCC, 0x10010);
        STRING16 s = {0xFFFE, 0xFFFE, from}, d = {0, (USHORT)max, (P)to};
        F(RtlCopyUnicodeString, P, P)(&d, &s);
        length &= d.Length == lengths[max - 0xFFFC];
        for (int i = max; i < 0x10010; i++) behind &= to[i] == 0xCC;
    }
    check(length, "copy.length");
    check(behind, "copy.nothing-behind-the-buffer");
}

static void frees(void) {
    static const char *const names[] = {"RtlFreeUnicodeString", "RtlFreeAnsiString", "RtlFreeOemString", "RtlFreeUTF8String"};
    BOOL cleared = TRUE, none = TRUE;
    for (int i = 0; i < 4; i++) {
        void(NTAPI * f)(P) = (P)nt(names[i]);
        STRING16 e = {2, 4, HeapAlloc(heap(), 0, 16)}, z = {2, 4, NULL};
        P block = e.Buffer;
        f(&e), f(&z);
        cleared &= !in_use(block) && (i == 2 || (!e.Length && !e.MaximumLength && !e.Buffer));
        none &= z.Length == 2 && z.MaximumLength == 4;
    }
    check(cleared, "free.block-and-descriptor");
    check(none, "free.without-a-buffer-changes-nothing");
}

/// Windows frees the block that the descriptor goes on to name.
static void frees_own(void) {
    static const char *const names[] = {"RtlFreeUnicodeString", "RtlFreeAnsiString", "RtlFreeUTF8String"};
    BOOL kept = TRUE;
    for (int i = 0; i < 3; i++) {
        STRING16 s = {2, 4, HeapAlloc(heap(), 0, 16)}, *fixed = read_only(&s, sizeof s);
        CAUGHT(((void(NTAPI *)(P))nt(names[i]))(fixed));
        kept &= raised == BAD && in_use(s.Buffer);
    }
    check(kept, "free.fixed-descriptor-keeps-its-block");
}

/// Functions that make a text, from one that cannot be read, and for a place that cannot be
/// written: `X(name, how the descriptor is after a bad text, the call for `d` and `s`)`.
enum { AS_IT_WAS, EMPTY, NO_BUFFER };
#define CONVERT(name, d, s) F(name, P, P, BOOLEAN)(d, s, 1)
#define MAKERS(X)                                                               \
    X("create", AS_IT_WAS, F(RtlCreateUnicodeString, P, P)(D, W))               \
    X("create-from-asciiz", AS_IT_WAS, F(RtlCreateUnicodeStringFromAsciiz, P, P)(D, A)) \
    X("duplicate", AS_IT_WAS, F(RtlDuplicateUnicodeString, ULONG, P, P)(1, S16, D)) \
    X("upcase", EMPTY, CONVERT(RtlUpcaseUnicodeString, D, S16))                 \
    X("downcase", EMPTY, CONVERT(RtlDowncaseUnicodeString, D, S16))             \
    X("ansi-to-unicode", NO_BUFFER, CONVERT(RtlAnsiStringToUnicodeString, D, S8)) \
    X("oem-to-unicode", NO_BUFFER, CONVERT(RtlOemStringToUnicodeString, D, S8)) \
    X("unicode-to-ansi", NO_BUFFER, CONVERT(RtlUnicodeStringToAnsiString, D, S16)) \
    X("unicode-to-oem", NO_BUFFER, CONVERT(RtlUnicodeStringToOemString, D, S16)) \
    X("upcase-to-oem", NO_BUFFER, CONVERT(RtlUpcaseUnicodeStringToOemString, D, S16)) \
    X("utf8-to-unicode", AS_IT_WAS, CONVERT(RtlUTF8StringToUnicodeString, D, S8)) \
    X("unicode-to-utf8", AS_IT_WAS, CONVERT(RtlUnicodeStringToUTF8String, D, S16))
static const STRING16 was = {0x11, 0x12, (P)0x1110};

static void makes(void) {
    WCHAR *W = (WCHAR *)at_end(4);
    char *A = (char *)at_end(2);
    W[0] = W[1] = L'a', A[0] = A[1] = 'a';
    STRING16 d, *D = &d, s16 = {8, 10, W}, *S16 = &s16;
    STRING8 s8 = {4, 5, A}, *S8 = &s8;
#define BAD_TEXT(name, how, call)                                               \
    d = was;                                                                    \
    CAUGHT((void)(call));                                                       \
    {                                                                           \
        BOOL ok = how == AS_IT_WAS ? !memcmp(&d, &was, 4) && d.Buffer == was.Buffer : how == EMPTY ? !d.Length && !d.MaximumLength && !d.Buffer : d.Length == 0x11 && !d.MaximumLength && !d.Buffer; \
        SAY(ok, "Length %x, MaximumLength %x, Buffer %s", d.Length, d.MaximumLength, d.Buffer ? "there" : "NULL"); \
        check(ok, "bad-text." name);                                            \
    }                                                                           \
    LEAVES_NOTHING("bad-text." name, (void)(call));
    MAKERS(BAD_TEXT)
}

static void makes_own(void) {
    P D = read_only(&was, sizeof was);
    P W = L"ab", A = "ab";
    STRING16 s16 = {4, 6, L"ab"}, *S16 = &s16;
    STRING8 s8 = {2, 3, "ab"}, *S8 = &s8;
#define FIXED(name, how, call) LEAVES_NOTHING("fixed-place." name, (void)(call));
    MAKERS(FIXED)
}

static void ansi_char(void) {
    char *none = no_page(), *p = none;
    CAUGHT(F(RtlAnsiCharToUnicodeChar, P)(&p));
    check(raised == BAD && p == none, "ansi-char.bad-byte-does-not-move");
}

/// The text grows between the look at its length and its conversion.
static WCHAR wide_text[8];
static char utf8_text[8];
static void grows(void) { for (int i = 0; i < 4; i++) wide_text[i] = 0x20AC; }
static void grows_too(void) { memcpy(utf8_text, "aaaaaa", 6); }
static void utf8_grows(void) {
    BYTE room[64], *at = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    BOOL kept = TRUE;
    for (int i = 0; i < 4; i++) wide_text[i] = L'a';
    memset(room, 0xCC, sizeof room);
    STRING16 s = {8, 8, wide_text}, *d = (P)at;
    *d = (STRING16){0, 5, (P)room};
    arm(at, PAGE_NOACCESS, grows);
    LONG r = F(RtlUnicodeStringToUTF8String, P, P, BOOLEAN)(d, &s, 0);
    for (int i = 5; i < 64; i++) kept &= room[i] == 0xCC;
    check(kept && d->Length <= 4, "utf8.text-that-grows");
    SAY(kept, "answer %#lx, Length %u", r, d->Length);
    memcpy(utf8_text, "\xE2\x82\xAC\xE2\x82\xAC", 6);
    memset(room, 0xCC, sizeof room);
    STRING8 s8 = {6, 6, utf8_text};
    *d = (STRING16){0, 6, (P)room};
    arm(at, PAGE_NOACCESS, grows_too);
    r = F(RtlUTF8StringToUnicodeString, P, P, BOOLEAN)(d, &s8, 0);
    kept = TRUE;
    for (int i = 6; i < 64; i++) kept &= room[i] == 0xCC;
    check(kept && d->Length <= 4, "unicode.text-that-grows");
    SAY(kept, "answer %#lx, Length %u", r, d->Length);
}

/// Another thread changes a string's length, or a text's end, all the time.
static STRING8 changing = {2, 9, "abcdefgh"};
static STRING16 changing16 = {4, 18, L"abcdefgh"};
static volatile WCHAR changing_text[12] = L"abcdefgh";
static volatile LONG over;
static DWORD WINAPI change(P arg) {
    while (!over) {
        *(volatile USHORT *)&changing.Length ^= 0x2 ^ 0x8, *(volatile USHORT *)&changing16.Length ^= 0x4 ^ 0x10;
        changing_text[4] ^= L'e';
        for (int i = 0; i < 20; i++) YieldProcessor();
    }
    return !arg;
}
static BOOL length_not_written(void) {
    WCHAR to[10];
    memset(to, 0xCC, sizeof to);
    STRING16 d = {0, 20, to};
    if (F(RtlAnsiStringToUnicodeString, P, P, BOOLEAN)(&d, &changing, 0)) return TRUE;
    for (int i = 0; i < d.Length / 2; i++) if (to[i] == 0xCCCC || !to[i]) return TRUE;
    return FALSE;
}
static BOOL length_not_written8(void) {
    char to[10];
    memset(to, 0xCC, sizeof to);
    STRING8 d = {0, 10, to};
    if (F(RtlUnicodeStringToAnsiString, P, P, BOOLEAN)(&d, &changing16, 0)) return TRUE;
    for (int i = 0; i < d.Length; i++) if ((BYTE)to[i] == 0xCC || !to[i]) return TRUE;
    return FALSE;
}
static BOOL no_terminator(void) {
    STRING16 d = {0};
    if (!(BYTE)F(RtlCreateUnicodeString, P, P)(&d, (P)changing_text)) return FALSE;
    BOOL bad = d.Buffer[d.Length / 2] != 0;
    HeapFree(heap(), 0, d.Buffer);
    return bad;
}
static void text_races(void) {
    HANDLE t = start(change, NULL);
    check(never(length_not_written), "race.ansi-to-unicode-one-length");
    check(never(length_not_written8), "race.unicode-to-ansi-one-length");
    check(never(no_terminator), "race.create-has-a-terminator");
    over = 1, ends(t, 5000);
}

/// The text gets shorter when the first unit of its other form is written.
static WCHAR composed[5] = L"abcd";
static void shortens(void) { composed[0] = composed[2] = L'e', composed[1] = composed[3] = 0x301; }
static void normal_form(void) {
    WCHAR *to = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    int n = 16, whole = 0;
    for (int i = 0; i < 16; i++) to[i] = 0xCCCC;
    arm((BYTE *)to, PAGE_NOACCESS, shortens);
    LONG r = F(RtlNormalizeString, ULONG, T, LONG, P, P)(1, composed, 4, to, &n);
    while (whole < 16 && to[whole] != 0xCCCC) whole++;
    SAY(!r && n == whole, "answer %#lx, length %d, written %d", r, n, whole);
    check(!r && n == whole, "normalize.length-is-what-was-written");
}

// ------------------------------------------------------- atom tables

static P make_atoms(void) {
    P t = NULL;
    F(RtlCreateAtomTable, ULONG, P)(0, &t);
    return t;
}
#define ADD(name, a) F(RtlAddAtomToAtomTable, P, P, P)(atoms, name, a)
#define LOOK(name, a) F(RtlLookupAtomInAtomTable, P, P, P)(atoms, name, a)
static P atoms;

static void atom_places(void) {
    P none = no_page();
    USHORT a = 0x77, b = 0;
    WCHAR *open = (WCHAR *)at_end(4);
    open[0] = open[1] = L'a';
    atoms = make_atoms();
    check(ADD(none, &a) == BAD && ADD(open, &a) == BAD && LOOK(none, &a) == BAD && a == 0x77, "atoms.bad-name");
    check(ADD(L"one", none) == BAD && LOOK(L"none", none) == (LONG)0xC0000034, "atoms.bad-place");
    check(!ADD(L"two", &a) && LOOK(L"two", none) == BAD && !LOOK(L"two", &b) && a == b, "atoms.bad-place-of-a-lookup");
    CAUGHT(F(RtlGetIntegerAtom, P, P)(none, &b));
    BOOL ok = raised == BAD;
    CAUGHT(F(RtlGetIntegerAtom, P, P)(L"#12", none));
    check(ok && raised == BAD, "atoms.integer-raises");
#define QUERY(what, answer, wants, u, f, n, l)                                  \
    do {                                                                        \
        ULONG used = 0x77, flags = 0x77, length = 20;                           \
        WCHAR name[10] = L"?????";                                              \
        (void)used, (void)flags, (void)length;                                  \
        LONG r = F(RtlQueryAtomInAtomTable, P, USHORT, P, P, P, P)(atoms, a, u, f, n, l); \
        check(r == (LONG)answer && (wants), "atoms.query." what);               \
    } while (0)
    QUERY("good", 0, used == 1 && !flags && length == 6 && !wcscmp(name, L"two"), &used, &flags, name, &length);
    QUERY("bad-length", BAD, used == 0x77 && flags == 0x77 && !wcscmp(name, L"?????"), &used, &flags, name, none);
    QUERY("bad-usage", BAD, used == 0x77 && flags == 0x77 && length == 20 && !wcscmp(name, L"?????"), none, &flags, name, &length);
    QUERY("bad-flags", BAD, used == 1 && flags == 0x77 && length == 20 && !wcscmp(name, L"?????"), &used, none, name, &length);
    QUERY("bad-name", BAD, used == 1 && !flags && length == 20 && !wcscmp(name, L"?????"), &used, &flags, none, &length);
    check(!F(RtlDeleteAtomFromAtomTable, P, USHORT)(atoms, a) && LOOK(L"two", &b), "atoms.table-goes-on");
}

static void atom_table(void) {
    P zero = NULL, fixed = read_only(&zero, sizeof zero);
    LEAVES_NOTHING("atoms.create.fixed-place", F(RtlCreateAtomTable, ULONG, P)(0, fixed));
    // Windows' table keeps an atom without a reference.
    USHORT a;
    atoms = make_atoms();
    check(ADD(L"one", no_page()) == BAD && LOOK(L"one", &a), "atoms.bad-place-adds-nothing");
}

/// A name that changes while an atom of it is made must not end in a chain where it cannot
/// be found again.
static BOOL atom_lost(void) {
    USHORT a = 0, b;
    changing_text[8] = 0;
    if (ADD((P)changing_text, &a)) return TRUE;
    WCHAR name[20];
    ULONG n = sizeof name;
    if (F(RtlQueryAtomInAtomTable, P, USHORT, P, P, P, P)(atoms, a, NULL, NULL, name, &n)) return TRUE;
    if (LOOK(name, &b) || a != b) return TRUE;
    F(RtlDeleteAtomFromAtomTable, P, USHORT)(atoms, a);
    return !LOOK(name, &b);
}
static void atom_race(void) {
    atoms = make_atoms();
    HANDLE t = start(change, NULL);
    check(never(atom_lost), "race.atom-is-found-again");
    over = 1, ends(t, 5000);
}

/// Threads that are there before the heap is held, and say what they have done: a thread
/// needs the heap to start and to end.
static volatile LONG stage, pinned, asked;
static void wait_for(LONG n) { while (stage < n) Sleep(1); }
/// With the function `name` found, which takes memory too.
#define THREAD(fn, name, n, after, ...)                                         \
    static DWORD WINAPI fn(P arg) {                                             \
        P was_, f = (P)nt(name);                                                \
        (void)was_, wait_for(n);                                                \
        __VA_ARGS__;                                                            \
        after;                                                                  \
        return 0;                                                         \
    }
THREAD(add_new, "RtlAddAtomToAtomTable", 1, (void)0, ((LONG(NTAPI *)(P, P, P))f)(atoms, arg, NULL))
THREAD(map_new, "RtlCompareExchangePointerMapping", 1, (void)0, ((LONG(NTAPI *)(P, P, P, P))f)(arg, arg, NULL, NULL))
THREAD(pin_old, "RtlPinAtomInAtomTable", 2, pinned = 1, ((LONG(NTAPI *)(P, USHORT))f)(atoms, (USHORT)(SIZE_T)arg))
THREAD(ask_old, "RtlQueryPointerMapping", 2, asked = 1, ((LONG(NTAPI *)(P, P))f)(arg, &was_))
/// While a thread waits for the heap, which this one holds, the other's lock is free.
static void heap_under_lock(void) {
    USHORT a;
    HANDLE t[4];
    atoms = make_atoms(), ADD(L"old", &a);
    F(RtlCompareExchangePointerMapping, P, P, P, P)((P)8, (P)8, NULL, NULL);
    t[0] = start(add_new, L"new"), t[1] = start(map_new, (P)16);
    t[2] = start(pin_old, (P)(SIZE_T)a), t[3] = start(ask_old, (P)8);
    Sleep(500);
    HeapLock(heap());
    stage = 1;
    Sleep(200);
    stage = 2;
    for (int i = 0; i < 3000 && !(pinned && asked); i++) Sleep(1);
    check(pinned, "locks.atom-table-without-the-heap");
    check(asked, "locks.mapping-without-the-heap");
    HeapUnlock(heap());
    BOOL all = TRUE;
    P was_;
    for (int i = 0; i < 4; i++) all &= ends(t[i], 10000);
    check(all && !LOOK(L"new", &a) && !F(RtlQueryPointerMapping, P, P)((P)16, &was_), "locks.all-go-on");
}

// ------------------------------------------------------- zones and the mapping

static P lookaside(P *block) {
    P look = NULL;
    F(RtlCreateMemoryBlockLookaside, P, ULONG, SIZE_T, SIZE_T, SIZE_T)(&look, 0, 4096, 16, 64);
    F(RtlAllocateMemoryBlockLookaside, P, SIZE_T, P)(look, 16, block);
    return look;
}
static void zones(void) {
    P b, c, look = lookaside(&b), zone, none = no_page();
    CAUGHT(F(RtlFreeMemoryBlockLookaside, P, P)(look, (BYTE *)none + 64));
    check(raised == BAD, "lookaside.bad-block-raises");
    check(!F(RtlFreeMemoryBlockLookaside, P, P)(look, b) && !F(RtlAllocateMemoryBlockLookaside, P, SIZE_T, P)(look, 16, &c), "lookaside.goes-on");
    // Both in the same process: extended, pinned, let go.
    F(RtlCreateMemoryZone, P, SIZE_T, ULONG)(&zone, 4096, 0);
    BOOL ok = !F(RtlExtendMemoryZone, P, SIZE_T)(zone, 0x4000) && !F(RtlAllocateMemoryZone, P, SIZE_T, P)(zone, 0x3000, &b);
    ok &= !F(RtlLockMemoryZone, P)(zone) && !F(RtlExtendMemoryZone, P, SIZE_T)(zone, 0x1000) && !F(RtlUnlockMemoryZone, P)(zone);
    ok &= !F(RtlExtendMemoryBlockLookaside, P, SIZE_T)(look, 0x2000) && !F(RtlResetMemoryBlockLookaside, P)(look);
    check(ok && !F(RtlDestroyMemoryZone, P)(zone) && !F(RtlDestroyMemoryBlockLookaside, P)(look), "zones.extend-and-pin");
}
static void zones_own(void) {
    P none = no_page();
    LEAVES_NOTHING("zone.create.bad-place", F(RtlCreateMemoryZone, P, SIZE_T, ULONG)(none, 4096, 0));
    LEAVES_NOTHING("lookaside.create.bad-place", F(RtlCreateMemoryBlockLookaside, P, ULONG, SIZE_T, SIZE_T, SIZE_T)(none, 0, 4096, 16, 64));
    P b, look = lookaside(&b), other = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    // The one block of a lookaside, answered to a bad place, is there for the next call.
    int n = 0;
    while (n < 10000 && !F(RtlAllocateMemoryBlockLookaside, P, SIZE_T, P)(look, 16, &b)) n++;
    F(RtlFreeMemoryBlockLookaside, P, P)(look, b);
    CAUGHT(F(RtlAllocateMemoryBlockLookaside, P, SIZE_T, P)(look, 16, none));
    check(raised == BAD && !F(RtlAllocateMemoryBlockLookaside, P, SIZE_T, P)(look, 16, &b), "lookaside.bad-place-loses-no-block");
    check(F(RtlFreeMemoryBlockLookaside, P, P)(look, (BYTE *)other + 64) == STATUS_INVALID_PARAMETER, "lookaside.foreign-block-is-refused");
    check(!F(RtlFreeMemoryBlockLookaside, P, P)(look, b) && F(RtlFreeMemoryBlockLookaside, P, P)(look, b) == STATUS_INVALID_PARAMETER, "lookaside.block-freed-twice-is-refused");
}

#define CX(k, v, c, p) F(RtlCompareExchangePointerMapping, P, P, P, P)(k, v, c, p)
#define ASK(k) F(RtlQueryPointerMapping, P, P)(k, &was_)
static void mapping_remove(void) {
    P none = no_page(), was_ = (P)0x77, key = (P)0x1000;
    BOOL ok = !CX(key, (P)0x20, NULL, &was_) && !was_ && CX(key, (P)0x30, NULL, &was_) == 0x40000000 && was_ == (P)0x20;
    CAUGHT(F(RtlQueryPointerMapping, P, P)(key, none));
    check(ok && raised == BAD && !ASK(key) && was_ == (P)0x30, "mapping.exchange");
    CAUGHT(F(RtlRemovePointerMapping, P, P)(key, none));
    check(raised == BAD && ASK(key) == NOT_FOUND, "mapping.bad-place-removes-the-key");
    CX(key, (P)0x30, NULL, NULL);
    check(!F(RtlRemovePointerMapping, P, P)(key, &was_) && was_ == (P)0x30 && ASK(key), "mapping.remove");
}
/// A bad place in the exchange, after which Windows' mapping answers no more.
static void mapping(void) {
    P none = no_page(), was_, key = (P)0x1000, zero = NULL;
    CAUGHT(CX(key, (P)0x10, none, &was_));
    check(raised == BAD && ASK(key) == NOT_FOUND, "mapping.bad-compare-adds-nothing");
    CAUGHT(CX(key, (P)0x20, &zero, none));
    check(raised == BAD && ASK(key) == NOT_FOUND, "mapping.bad-previous-adds-nothing");
    CX(key, (P)0x30, NULL, NULL);
    CAUGHT(CX(key, (P)0x40, NULL, none));
    check(raised == BAD && !ASK(key) && was_ == (P)0x30, "mapping.bad-previous-changes-nothing");
}

// ------------------------------------------------------- trees

typedef struct SPLAY { struct SPLAY *parent, *left, *right; } SPLAY;
static SPLAY s[4];
/// A right child whose left children go round.
static void break_splay_children(void) {
    s[0] = (SPLAY){&s[0], NULL, &s[1]}, s[1] = (SPLAY){&s[0], &s[2], NULL}, s[2] = (SPLAY){&s[1], &s[1], NULL};
    PF(RtlRealSuccessor, P)(&s[0]);
}
static void break_splay_delete(void) {
    s[0] = (SPLAY){&s[0], &s[1], &s[3]}, s[3] = (SPLAY){&s[0], NULL, NULL};
    s[1] = (SPLAY){&s[0], NULL, &s[2]}, s[2] = (SPLAY){&s[1], NULL, &s[1]};
    PF(RtlDelete, P)(&s[0]);
}

typedef struct __attribute__((aligned(16))) NODE { struct NODE *left, *right; ULONG_PTR parent; } NODE;
typedef struct { NODE *root, *min; } TREE;
static NODE n[16];
static TREE tree;
static BOOL red_black;
static void insert_node(NODE *parent, BOOLEAN right, NODE *node) {
    if (red_black) F(RtlRbInsertNodeEx, P, P, BOOLEAN, P)(&tree, parent, right, node);
    else F(RtlAvlInsertNodeEx, P, P, BOOLEAN, P)(&tree.root, parent, right, node);
}
static void remove_node(NODE *node) {
    if (red_black) F(RtlRbRemoveNode, P, P)(&tree, node);
    else F(RtlAvlRemoveNode, P, P)(&tree.root, node);
}
/// Nodes 1 to 9 in their order, and one that has a parent and two children.
static NODE *grow(void) {
    memset(n, 0, sizeof n), memset(&tree, 0, sizeof tree);
    for (int i = 1; i < 10; i++) {
        NODE *at = tree.root;
        while (at && at->right) at = at->right;
        insert_node(at, 1, &n[i]);
    }
    for (int i = 1; i < 10; i++) if ((n[i].parent & ~(ULONG_PTR)7) && n[i].left && n[i].right) return &n[i];
    return NULL;
}
static void set_parent(NODE *x, NODE *p) { x->parent = (ULONG_PTR)p | (x->parent & 7); }
static void balanced_nodes(void) {
    for (red_black = 0; red_black < 2; red_black++) {
        int left = 0;
        grow();
        for (int i = 1; i < 10; i += 2) remove_node(&n[i]);
        for (NODE *at = tree.root; at; at = at->right) left++;
        for (int i = 2; i < 10; i += 2) remove_node(&n[i]);
        check(left > 0 && !tree.root, red_black ? "rb.all-removed" : "avl.all-removed");
    }
}
#define TREES(name, how)                                                        \
    static void break_rb_##name(void) { red_black = TRUE; NODE *x = grow(), *p = (NODE *)(x->parent & ~(ULONG_PTR)7); (void)p; how; remove_node(x); } \
    static void break_avl_##name(void) { red_black = FALSE; NODE *x = grow(), *p = (NODE *)(x->parent & ~(ULONG_PTR)7); (void)p; how; remove_node(x); }
TREES(stranger, if (p->left == x) p->left = &n[12]; else p->right = &n[12]; set_parent(&n[12], p))
TREES(other, set_parent(x, x == &n[1] ? &n[2] : &n[1]))
TREES(astray, set_parent(x->left, &n[13]))
TREES(own, set_parent(x, x))
TREES(ring, x->right = x->left = x)
/// No parent, and not the root: in no tree, or taken out before.
TREES(orphan, x = &n[12])
TREES(twice, remove_node(x))
TREES(only_twice, x = &n[1]; memset(n, 0, sizeof n); memset(&tree, 0, sizeof tree); insert_node(NULL, 0, x); remove_node(x))

static void broken_nodes(void) {
    static const char *const names[] = {"rb_stranger", "avl_stranger", "rb_other", "avl_other", "rb_astray", "avl_astray", "rb_own", "avl_own", "rb_orphan", "avl_orphan", "rb_twice", "avl_twice", "rb_only_twice", "avl_only_twice"};
    for (int i = 0; i < 14; i++) fails_fast(names[i]);
}

// ------------------------------------------------------- generic tables

typedef struct { ULONG key; BYTE more[12]; } ITEM;
static int allocated;
static ULONG NTAPI compare(P t, P a, P b) {
    (void)t;
    ULONG x = *(ULONG *)a, y = *(ULONG *)b;
    return x < y ? 0 : x > y ? 1 : 2;
}
static P NTAPI take(P t, ULONG bytes) { (void)t; allocated++; return HeapAlloc(heap(), 0, bytes); }
static void NTAPI give_back(P t, P at) { (void)t; allocated--; HeapFree(heap(), 0, at); }
static ULONG_PTR table[32];

static void make_table(BOOL avl) {
    ((void(NTAPI *)(P, P, P, P, P))nt(avl ? "RtlInitializeGenericTableAvl" : "RtlInitializeGenericTable"))(table, compare, take, give_back, NULL);
}
static void tables_own(void) {
    for (int avl = 0; avl < 2; avl++) {
        ITEM a = {5}, *half = (ITEM *)at_end(4);
        P(NTAPI * insert)(P, P, ULONG, P) = (P)nt(avl ? "RtlInsertElementGenericTableAvl" : "RtlInsertElementGenericTable");
        make_table(avl), insert(table, &a, sizeof a, NULL);
        half->key = 7, allocated = 0;
        CAUGHT(insert(table, half, sizeof *half, NULL));
        ULONG left = ((ULONG(NTAPI *)(P))nt(avl ? "RtlNumberGenericTableElementsAvl" : "RtlNumberGenericTableElements"))(table);
        SAY(left == 1 && !allocated, "%lu elements, %d nodes more", left, allocated);
        check(raised == BAD && left == 1 && !allocated, avl ? "avl-table.bad-data-inserts-nothing" : "table.bad-data-inserts-nothing");
    }
}
static LIST_ENTRY *order(void) {
    static LIST_ENTRY other;
    ITEM a = {5}, b = {6};
    make_table(FALSE);
    PF(RtlInsertElementGenericTable, P, P, ULONG, P)(table, &a, sizeof a, NULL);
    PF(RtlInsertElementGenericTable, P, P, ULONG, P)(table, &b, sizeof b, NULL);
    LIST_ENTRY *head = (LIST_ENTRY *)&table[1];
    head->Blink->Flink = &other;
    return head;
}
static void break_table_insert(void) {
    ITEM c = {7};
    order(), PF(RtlInsertElementGenericTable, P, P, ULONG, P)(table, &c, sizeof c, NULL);
}
static void break_table_delete(void) {
    ITEM b = {6};
    order(), F(RtlDeleteElementGenericTable, P, P)(table, &b);
}

// ------------------------------------------------------- hash tables

typedef struct { LIST_ENTRY link; ULONG_PTR signature; } ENTRY;
static ENTRY e[4];
static P hash;
/// Three entries with one signature: in the same chain wherever the program runs.
static void hash_make(void) {
    F(RtlCreateHashTable, P, ULONG, ULONG)(&hash, 0, 0);
    for (int i = 0; i < 3; i++) F(RtlInsertEntryHashTable, P, P, ULONG_PTR, P)(hash, &e[i], 5, NULL);
}
#define REMOVE(entry) F(RtlRemoveEntryHashTable, P, P, P)(hash, entry, NULL)
static void hashes(void) {
    ENTRY it[2];
    int seen = 0;
    hash_make();
    F(RtlInitEnumerationHashTable, P, P)(hash, it);
    for (P x; (x = PF(RtlEnumerateEntryHashTable, P, P)(hash, it)) && seen < 9; seen++) REMOVE(x);
    F(RtlEndEnumerationHashTable, P, P)(hash, it);
    check(seen == 3 && !PF(RtlLookupEntryHashTable, P, ULONG_PTR, P)(hash, 5, NULL), "hash.enumerate-and-remove");
    P astray = no_page();
    LEAVES_NOTHING("hash.create.bad-table", F(RtlCreateHashTable, P, ULONG, ULONG)(&astray, 0, 0));
}
static void hashes_own(void) {
    P zero = NULL, fixed = read_only(&zero, sizeof zero);
    LEAVES_NOTHING("hash.create.fixed-place", F(RtlCreateHashTable, P, ULONG, ULONG)(fixed, 0, 0));
}
static void break_hash_twice(void) { hash_make(), REMOVE(&e[1]), REMOVE(&e[1]); }
static void break_hash_insert(void) { hash_make(), e[2].link.Blink = &e[0].link; F(RtlInsertEntryHashTable, P, P, ULONG_PTR, P)(hash, &e[3], 5, NULL); }
static void break_hash_end(void) {
    ENTRY it[2];
    hash_make(), F(RtlInitEnumerationHashTable, P, P)(hash, it);
    it[0].link.Flink = &e[0].link;
    F(RtlEndEnumerationHashTable, P, P)(hash, it);
}
static void break_hash_ring(void) { hash_make(), e[0].link.Flink = &e[2].link; PF(RtlLookupEntryHashTable, P, ULONG_PTR, P)(hash, 6 << 7 | 5, NULL), PF(RtlLookupEntryHashTable, P, ULONG_PTR, P)(hash, 128 * 8 + 5, NULL); }

static void broken_lists(void) { fails_fast("table_insert"), fails_fast("hash_twice"), fails_fast("hash_insert"), fails_fast("hash_end"); }

// ------------------------------------------------------- prefix tables

typedef struct { USHORT code, length; P next; SPLAY links; STRING8 *prefix; } PREFIX;
static struct { USHORT code, length; P next; } names;
static PREFIX prefix[3];
static STRING8 paths[3] = {{2, 2, "\\a"}, {4, 4, "\\a\\b"}, {2, 2, "\\c"}};
static void prefix_make(void) {
    F(PfxInitialize, P)(&names);
    for (int i = 0; i < 3; i++) F(PfxInsertPrefix, P, P, P)(&names, &paths[i], &prefix[i]);
}
static void break_prefix_ring(void) {
    STRING8 full = {4, 4, "\\x\\y"};
    prefix_make(), prefix[1].next = &prefix[1];
    PF(PfxFindPrefix, P, P)(&names, &full);
}
static void break_prefix_links(void) {
    STRING8 full = {2, 2, "\\b"};
    prefix_make();
    prefix[0].links.right = &prefix[2].links, prefix[0].links.left = &prefix[2].links;
    prefix[2].links.right = &prefix[0].links, prefix[2].links.left = &prefix[0].links;
    PF(PfxFindPrefix, P, P)(&names, &full);
}

/// Links that go round, where Windows never comes back.
static void rings(void) {
    static const char *const names_[] = {"splay_children", "splay_delete", "rb_ring", "avl_ring", "hash_ring", "prefix_ring", "prefix_links", "table_delete"};
    for (int i = 0; i < 8; i++) fails_fast(names_[i]);
}

// ------------------------------------------------------- compression, addresses

static BYTE plain[20000], packed[40000], out[20000];
static void compression(void) {
    for (int i = 0; i < 20000; i++) plain[i] = (BYTE)(i % 251 ^ i / 700);
    BYTE *half = at_end(12000), *half_room = at_end(100);
    memcpy(half, plain, 12000);
#define PACK(f, src, dst, size) F(RtlCompressBuffer, USHORT, P, ULONG, P, ULONG, ULONG, P, P)(f, src, sizeof plain, dst, sizeof packed, 4096, size, room)
    P room = HeapAlloc(heap(), 0, 0x200000);
    ULONG size;
    LEAVES_NOTHING("lznt1.bad-source", PACK(2, half, packed, &size));
    LEAVES_NOTHING("lznt1.bad-room", PACK(2, plain, half_room, &size));
    LEAVES_NOTHING("xpress.bad-source", PACK(3, half, packed, &size));
    LEAVES_NOTHING("xpress.bad-room", PACK(3, plain, half_room, &size));
    LEAVES_NOTHING("huffman.bad-source", PACK(4, half, packed, &size));
    LEAVES_NOTHING("huffman.bad-room", PACK(4, plain, half_room, &size));
    PACK(2, plain, packed, &size);
    BYTE *half_packed = at_end(size / 2);
    memcpy(half_packed, packed, size / 2);
    LEAVES_NOTHING("fragment.bad-source", F(RtlDecompressFragment, USHORT, P, ULONG, P, ULONG, ULONG, P, P)(2, out, 15000, half_packed, size, 100, &size, room));
}

static void addresses(void) {
    P none = no_page();
    DWORD ip = 0x77777777, size = 32;
    T end = NULL;
    CAUGHT(F(RtlIpv4StringToAddressW, T, BOOLEAN, P, P)(L"1.2.3.4", 1, none, &ip));
    BOOL ok = raised == BAD && ip == 0x77777777;
    CAUGHT(F(RtlIpv4StringToAddressW, T, BOOLEAN, P, P)(L"1.2.3.4", 1, &end, none));
    check(ok && raised == BAD && end, "address.end-before-address");
    CAUGHT(F(RtlIpv4AddressToStringExW, P, USHORT, P, P)(&ip, 0, none, &size));
    check(raised == BAD && size == 32, "address.text-before-its-size");
    BYTE six[16];
    DWORD scope = 0x77777777;
    USHORT port = 0x7777;
    CAUGHT(F(RtlIpv6StringToAddressExW, T, P, P, P)(L"[1::2%3]:80", six, none, &port));
    ok = raised == BAD && port == 0x5000;
    CAUGHT(F(RtlIpv6StringToAddressExW, T, P, P, P)(L"[1::2%3]:80", six, &scope, none));
    check(ok && raised == BAD && six[1] == 1 && scope == 0x77777777, "address.port-before-scope");
    CAUGHT(F(RtlIpv6AddressToStringExW, P, ULONG, USHORT, P, P)(six, 0, 0, none, &size));
    check(raised == BAD && size == 5, "address.ipv6-size-before-its-text");
}

#define PART(f) {#f, f, FALSE}
#define OWN(f) {#f, f, TRUE}
/// Run by name only.
#define BREAK(f) {"break_" #f, break_##f, 2}
#define BOTH(f) BREAK(rb_##f), BREAK(avl_##f)
static const Part parts[] = {
    PART(copies), PART(frees), PART(makes), PART(ansi_char), PART(atom_places), PART(zones), PART(mapping_remove), PART(balanced_nodes),
    PART(broken_nodes), PART(hashes), PART(broken_lists), PART(compression), PART(addresses),
    OWN(frees_own), OWN(makes_own), OWN(utf8_grows), OWN(text_races), OWN(normal_form), OWN(atom_table), OWN(atom_race),
    OWN(heap_under_lock), OWN(zones_own), OWN(mapping), OWN(tables_own), OWN(hashes_own), OWN(rings),
    BREAK(splay_children), BREAK(splay_delete), BOTH(stranger), BOTH(other), BOTH(astray), BOTH(own), BOTH(ring), BOTH(orphan), BOTH(twice), BOTH(only_twice),
    BREAK(table_insert), BREAK(table_delete), BREAK(hash_twice), BREAK(hash_insert), BREAK(hash_end), BREAK(hash_ring),
    BREAK(prefix_ring), BREAK(prefix_links),
};

int main(int argc, char **argv) { return run_parts(parts, sizeof parts / sizeof *parts, argc, argv); }
