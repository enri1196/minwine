// level: crt
// cflags: -fms-extensions
//
// M11, D1426: what the first run of m11_ntdll_values_probe (52290304004) left open:
// the calls that ended its process, each in one of its own, and the cases beside the
// ones it asked. Prints answers, no addresses and no paths of the machine.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
#define GET(name) name##_t name = (name##_t)nt(#name)

static void set(STRING16 *s, const WCHAR *text) {
    s->Buffer = (WCHAR *)text, s->Length = (USHORT)(2 * wcslen(text)), s->MaximumLength = s->Length + 2;
}

/// What a call answers, or raises.
#define SEE(what, call)                                                         \
    do {                                                                        \
        volatile ULONG r_ = 0;                                                  \
        GUARD(r_ = (ULONG)(call));                                              \
        if (raised) printf("observe %s: raises %#lx", what, raised);            \
        else printf("observe %s: %#lx", what, r_);                              \
        fflush(stdout);                                                         \
    } while (0)

// ------------------------------------------------------- heaps

NT(LONG, RtlQueryHeapInformation, HANDLE, ULONG, void *, SIZE_T, SIZE_T *);
NT(LONG, RtlEnumProcessHeaps, LONG(NTAPI *)(HANDLE, void *), void *);
NT(LONG, RtlUsageHeap, HANDLE, ULONG, void *);
NT(LONG, RtlWalkHeap, HANDLE, void *);
NT(LONG, RtlZeroHeap, HANDLE, ULONG);
NT(ULONG, RtlCreateTagHeap, HANDLE, ULONG, const WCHAR *, const WCHAR *);
NT(SIZE_T, RtlCompactHeap, HANDLE, ULONG);

static void heap_class_one(void) {
    GET(RtlQueryHeapInformation);
    HANDLE heaps[] = {GetProcessHeap(), HeapCreate(0, 0, 0)};
    for (int i = 0; i < 2; i++) {
        ULONG value = 77;
        SIZE_T n = 77;
        SEE("a query of class 1", RtlQueryHeapInformation(heaps[i], 1, &value, 4, &n));
        printf(", value %lu, length %d\n", value, (int)n);
        HeapSetInformation(heaps[i], HeapEnableTerminationOnCorruption, NULL, 0), value = 77;
        SEE("the same once it is set", RtlQueryHeapInformation(heaps[i], 1, &value, 4, &n));
        printf(", value %lu\n", value);
    }
}

static int calls;
static LONG NTAPI numbered(HANDLE h, void *p) { (void)h; return ++calls == (int)(ULONG_PTR)p ? 0 : calls; }
static LONG NTAPI last_is(HANDLE h, void *p) { (void)h; return ++calls == (int)(ULONG_PTR)p ? 0x103 : 0; }
static LONG NTAPI own_heap(HANDLE h, void *p) { (void)p; return ++calls, h == GetProcessHeap() ? 0x100 : 0x200; }

static void heap_enumeration(void) {
    GET(RtlEnumProcessHeaps);
    for (int i = 0; i < 6; i++) {
        calls = 0; SEE("a routine that answers its number, 0 once", RtlEnumProcessHeaps(numbered, (void *)(ULONG_PTR)i)); printf(" for %d, %d calls\n", i, calls);
        calls = 0; SEE("a routine that answers 0x103 once", RtlEnumProcessHeaps(last_is, (void *)(ULONG_PTR)i)); printf(" for %d, %d calls\n", i, calls);
    }
    calls = 0; SEE("a routine that knows the process's heap", RtlEnumProcessHeaps(own_heap, NULL)); printf(", %d calls\n", calls);
    HeapCreate(0, 0, 0);
    calls = 0; SEE("the same with a heap more", RtlEnumProcessHeaps(own_heap, NULL)); printf(", %d calls\n", calls);
}

static void heap_usage(void) {
    GET(RtlUsageHeap);
    HANDLE h = HeapCreate(0, 0, 0);
    if (!HeapAlloc(h, 0, 100)) return;
    static ULONG_PTR u[64];
    for (ULONG length = 0; length <= 0x80; length += 4) {
        memset(u, 0, sizeof u), *(ULONG *)u = length;
        LONG s = 0;
        GUARD(s = RtlUsageHeap(h, 0, u));
        if (!raised && s == (LONG)0xC0000004) continue;
        printf("observe a usage of length %#lx: raises %#lx, %#lx, set:", length, raised, s);
        for (int i = 1; i < 32; i++) if (u[i]) printf(" %d", i);
        printf("\n");
        fflush(stdout);
    }
}

static HANDLE some_heap(void) {
    HANDLE h = HeapCreate(0, 0, 0);
    return HeapAlloc(h, 0, 100) ? h : NULL;
}

static void heap_walk(void) {
    GET(RtlWalkHeap);
    BYTE w[256] = {0};
    HANDLE h = some_heap();
    for (int i = 0; i < 4; i++) { SEE("an entry of a walk", RtlWalkHeap(h, w)); printf("\n"); }
}
static void heap_walk_bad(void) { GET(RtlWalkHeap); void *w[32] = {w}; SEE("a walk from what is no entry", RtlWalkHeap(some_heap(), w)); printf("\n"); }
static void heap_zero(void) { GET(RtlZeroHeap); SEE("the free memory of a heap set to 0", RtlZeroHeap(some_heap(), 0)); printf("\n"); }
static void heap_tag(void) { GET(RtlCreateTagHeap); SEE("a tag for a heap", RtlCreateTagHeap(some_heap(), 0, L"m11!", L"one\0two\0")); printf("\n"); }
static void heap_compact(void) {
    GET(RtlCompactHeap);
    SIZE_T n = 0;
    GUARD(n = RtlCompactHeap(some_heap(), 0));
    printf("observe the largest free block: raises %#lx, %s\n", raised, n > 4096 ? "more than a page" : n ? "up to a page" : "none");
}

// ------------------------------------------------------- the DLL directory

NT(LONG, LdrSetDllDirectory, STRING16 *);
NT(LONG, LdrGetDllDirectory, STRING16 *);
NT(LONG, LdrAddDllDirectory, STRING16 *, void **);
NT(LONG, LdrRemoveDllDirectory, void *);
NT(LONG, LdrSetDefaultDllDirectories, ULONG);

static void see_directory(void) {
    GET(LdrGetDllDirectory);
    static const USHORT rooms[] = {0, 2, 20, 21, 22, 60};
    for (int k = 0; k < 6; k++) {
        WCHAR b[32] = L"####";
        STRING16 got = {77, rooms[k], b};
        SEE("the DLL directory", LdrGetDllDirectory(&got));
        b[31] = 0;
        printf(" for %u, length %u \"%ls\"\n", rooms[k], got.Length, b);
    }
}
static void directory_first(void) { see_directory(); }
static void directory_null(void) { GET(LdrSetDllDirectory); SEE("a NULL DLL directory", LdrSetDllDirectory(NULL)); printf("\n"); see_directory(); }
static void directory_none(void) {
    GET(LdrSetDllDirectory);
    STRING16 none = {0, 0, NULL};
    SEE("a DLL directory without a buffer", LdrSetDllDirectory(&none)); printf("\n"); see_directory();
}
static void directory_set(void) {
    GET(LdrSetDllDirectory);
    static const WCHAR *const to[] = {L"C:\\Windows", L"sub", L"C:\\Windows\\", L"C:\\Windows;C:\\", L"C:\\m11-not-there", L""};
    for (int i = 0; i < 6; i++) {
        STRING16 dir;
        set(&dir, to[i]);
        SEE("a DLL directory set", LdrSetDllDirectory(&dir)); printf(" to \"%ls\"\n", to[i]);
        see_directory();
    }
    SEE("none by SetDllDirectoryW", SetDllDirectoryW(NULL)); printf("\n"); see_directory();
}
static void directory_add(void) {
    GET(LdrAddDllDirectory); GET(LdrRemoveDllDirectory);
    void *cookie = NULL, *again = NULL;
    static const WCHAR *const add[] = {L"C:\\Windows", L"C:\\Windows", L"C:\\", L"sub", L"\\Windows", L"C:sub", L"C:\\m11-not-there", L"", L"C:\\Windows\\win.ini", L"\\\\?\\C:\\Windows", L"C:/Windows", L"\\\\.\\C:\\Windows", L"C:\\Windows\\..\\Windows"};
    for (int i = 0; i < 13; i++) {
        STRING16 dir;
        set(&dir, add[i]), again = cookie, cookie = NULL;
        SEE("a directory added", LdrAddDllDirectory(&dir, &cookie));
        printf(" for \"%ls\", cookie %s\n", add[i], !cookie ? "none" : cookie == again ? "the same" : "new");
        if (!cookie) cookie = again;
    }
    SEE("one removed", LdrRemoveDllDirectory(cookie)); printf("\n");
}
static void directory_remove_twice(void) {
    GET(LdrAddDllDirectory); GET(LdrRemoveDllDirectory);
    void *cookie = NULL;
    STRING16 dir;
    set(&dir, L"C:\\Windows");
    SEE("a directory added", LdrAddDllDirectory(&dir, &cookie)); printf("\n");
    SEE("it is removed", LdrRemoveDllDirectory(cookie)); printf("\n");
    SEE("it is removed again", LdrRemoveDllDirectory(cookie)); printf("\n");
}
static void directory_remove_null(void) { GET(LdrRemoveDllDirectory); SEE("NULL removed", LdrRemoveDllDirectory(NULL)); printf("\n"); }
static void directory_defaults(void) {
    GET(LdrSetDefaultDllDirectories);
    static const ULONG flags[] = {0, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x1800, 0x2000, 8, 0x1008};
    for (int i = 0; i < 10; i++) { SEE("default directories", LdrSetDefaultDllDirectories(flags[i])); printf(" for %#lx\n", flags[i]); }
}

// ------------------------------------------------------- the environment

NT(LONG, RtlSetEnvironmentVar, void **, const WCHAR *, SIZE_T, const WCHAR *, SIZE_T);
NT(LONG, RtlSetEnvironmentVariable, void **, STRING16 *, STRING16 *);
NT(LONG, RtlExpandEnvironmentStrings, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlCreateEnvironmentEx, const void *, void **, ULONG);

static void see_variable(const WCHAR *name) {
    WCHAR b[32];
    SetLastError(0);
    DWORD n = GetEnvironmentVariableW(name, b, 32), e = GetLastError();
    printf(", then %lu characters, error %lu\n", n, e);
}

static void environment_ends(void) {
    GET(RtlSetEnvironmentVar); GET(RtlSetEnvironmentVariable);
    static const struct { const WCHAR *text; USHORT n; const char *say; } values[] = {
        {L"a\0b", 3, "with an end inside"}, {L"a\0", 2, "with its end counted"}, {L"\0", 1, "of an end alone"}, {L"ab", 2, "without one"}, {L"", 0, "of nothing"},
    };
    for (int i = 0; i < 5; i++) {
        STRING16 name, value = {2 * values[i].n, 2 * values[i].n, (WCHAR *)values[i].text};
        SetEnvironmentVariableW(L"m11c", NULL);
        printf("observe a value %s:\n", values[i].say);
        SEE("it by its characters", RtlSetEnvironmentVar(NULL, L"m11c", 4, values[i].text, values[i].n)); see_variable(L"m11c");
        SetEnvironmentVariableW(L"m11c", NULL), set(&name, L"m11c");
        SEE("it counted", RtlSetEnvironmentVariable(NULL, &name, &value)); see_variable(L"m11c");
        value.Length++, value.MaximumLength++;
        SEE("it with an odd length", RtlSetEnvironmentVariable(NULL, &name, &value)); see_variable(L"m11c");
    }
    STRING16 name = {10, 10, (WCHAR *)L"m11d\0"}, value;
    set(&value, L"x");
    SEE("a counted name with its end", RtlSetEnvironmentVariable(NULL, &name, &value)); see_variable(L"m11d");
    SEE("a name with an = inside", RtlSetEnvironmentVar(NULL, L"m=1", 3, L"x", 1)); printf("\n");
    SEE("a name that is =", RtlSetEnvironmentVar(NULL, L"=", 1, L"x", 1)); printf("\n");
    SEE("a name that starts with =", RtlSetEnvironmentVar(NULL, L"=m11", 4, L"x", 1)); see_variable(L"=m11");
}

static void environment_expansion(void) {
    GET(RtlExpandEnvironmentStrings);
    SetEnvironmentVariableW(L"m11v", L"01234"), SetEnvironmentVariableW(L"m11w", L"w");
    static const WCHAR *const texts[] = {L"ab%m11v%cd", L"%m11v%%m11w%", L"abcdef", L"a%m11none%b", L"a%b"};
    for (int i = 0; i < 5; i++)
        for (int room = 1; room < 14; room++) {
            WCHAR b[16] = L"###############";
            SIZE_T n = 77;
            LONG s = RtlExpandEnvironmentStrings(NULL, texts[i], wcslen(texts[i]), b, room, &n);
            printf("observe \"%ls\" expanded for %d: %#lx, %d, \"%ls\"\n", texts[i], room, s, (int)n, b);
            if (!s) break;
        }
    WCHAR b[16] = L"###############";
    SIZE_T n = 77;
    LONG s = RtlExpandEnvironmentStrings(NULL, L"a\0b", 3, b, 16, &n);
    printf("observe an end inside expanded: %#lx, %d, second %#x, third %#x\n", s, (int)n, b[1], b[2]);
}

static void environment_flags(void) {
    GET(RtlCreateEnvironmentEx);
    for (ULONG flags = 0; flags < 18; flags++)
        for (int with = 0; with < 2; with++) {
            void *e = NULL;
            SEE("an environment made", RtlCreateEnvironmentEx(with ? "a=1\0b=2\0\0\0\0\0\0\0" : NULL, &e, flags));
            printf(" from %s with %lu, %s\n", with ? "a source" : "the process's", flags, !e ? "none" : *(WCHAR *)e ? "made" : "empty");
        }
}

// ------------------------------------------------------- paths

NT(ULONG, RtlGetFullPathName_U, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NT(ULONG, RtlGetFullPathName_UEx, const WCHAR *, ULONG, WCHAR *, WCHAR **, ULONG *);
NT(LONG, RtlGetFullPathName_UstrEx, STRING16 *, STRING16 *, STRING16 *, STRING16 **, SIZE_T *, BOOLEAN *, ULONG *, SIZE_T *);
NT(LONG, RtlDosPathNameToNtPathName_U_WithStatus, const WCHAR *, STRING16 *, WCHAR **, void *);
NT(LONG, RtlDosSearchPath_Ustr, ULONG, STRING16 *, STRING16 *, STRING16 *, STRING16 *, STRING16 *, STRING16 **, SIZE_T *, SIZE_T *);
NT(ULONG, RtlDosSearchPath_U, const WCHAR *, const WCHAR *, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NT(ULONG, RtlIsDosDeviceName_U, const WCHAR *);

static void path_names(void) {
    GET(RtlGetFullPathName_U); GET(RtlGetFullPathName_UEx); GET(RtlGetFullPathName_UstrEx); GET(RtlDosPathNameToNtPathName_U_WithStatus); GET(RtlIsDosDeviceName_U);
    SetCurrentDirectoryW(L"C:\\Windows");
    static const WCHAR *const names[] = {L"", L" ", L"   ", L"\t", L" x", L"x ", L". ", L".", L"..", L"...", L" .", L"C:", L"C: ", L"C:\\ ", L"\\ ", L"\\\\", L"\\\\ ", L"nul", L"nul:",
                                         L"C:\\x\\nul", L"C:nul", L"\\\\.\\nul", L"com1", L"COM\u00b2", L"COM\u00b2.txt", L"C:\\COM\u00b2", L"com1:x", L"C:\\a<b", L"a|b", L"C:\\a\tb", L"con", L"C:\\con"};
    for (int i = 0; i < 32; i++) {
        WCHAR b[64] = L"####", c[64] = L"####", *part = NULL;
        ULONG type = 77, typex = 77;
        for (const WCHAR *at = names[i]; *at; at++) printf(at == names[i] ? "observe the name %04x" : " %04x", *at);
        if (!names[i][0]) printf("observe the empty name");
        ULONG n = RtlGetFullPathName_U(names[i], sizeof b, b, &part);
        printf(": %lu, part at %d", n, part ? (int)(part - b) : -1);
        n = RtlGetFullPathName_UEx(names[i], sizeof c, c, NULL, &typex);
        printf("; ex %lu, type %lu", n, typex);
        STRING16 name, fixed = {77, sizeof c, c}, nt_path = {0}, *used;
        SIZE_T prefix = 77, needs = 77;
        BOOLEAN invalid = 77;
        set(&name, names[i]);
        LONG s = RtlGetFullPathName_UstrEx(&name, &fixed, NULL, &used, &prefix, &invalid, &type, &needs);
        printf("; counted %#lx, length %u, prefix %d, invalid %d, type %lu", s, fixed.Length, (int)prefix, invalid, type);
        s = RtlDosPathNameToNtPathName_U_WithStatus(names[i], &nt_path, NULL, NULL);
        printf("; NT %#lx, length %u; device %#lx", s, nt_path.Length, RtlIsDosDeviceName_U(names[i]));
        SetLastError(0);
        n = GetFullPathNameW(names[i], 64, b, NULL);
        printf("; Win32 %lu, error %lu", n, GetLastError());
        SetLastError(0);
        n = GetFileAttributesW(names[i]);
        printf("; attributes %s, error %lu\n", n == INVALID_FILE_ATTRIBUTES ? "none" : "some", GetLastError());
    }
}

static void path_long(void) {
    GET(RtlGetFullPathName_UstrEx); GET(RtlGetFullPathName_U);
    SetCurrentDirectoryW(L"C:\\Windows");
    static WCHAR text[33000], room[33000];
    static const int units[] = {255, 256, 300, 32740, 32754, 32755, 32756, 32757, 32758, 32766};
    for (int i = 0; i < 10; i++) {
        for (int k = 0; k < units[i]; k++) text[k] = k % 100 == 99 ? L'\\' : L'a';
        text[units[i] - 1] = L'a', text[units[i]] = 0;
        STRING16 name, fixed = {77, 65534, room}, *used;
        SIZE_T prefix = 77, needs = 77;
        BOOLEAN invalid = 77;
        ULONG type = 77;
        set(&name, text), name.MaximumLength = name.Length;
        LONG s = RtlGetFullPathName_UstrEx(&name, &fixed, NULL, &used, &prefix, &invalid, &type, &needs);
        printf("observe a relative name of %d: %#lx, length %u, prefix %d, invalid %d, type %lu, needs %d", units[i], s, fixed.Length, (int)prefix, invalid, type, (int)needs);
        s = RtlGetFullPathName_UstrEx(&name, NULL, NULL, &used, &prefix, &invalid, &type, &needs);
        printf("; without a string %#lx, needs %d; uncounted %lu\n", s, (int)needs, RtlGetFullPathName_U(text, 66000, room, NULL));
    }
}

static void path_searches(void) {
    GET(RtlDosSearchPath_Ustr); GET(RtlDosSearchPath_U);
    SetCurrentDirectoryW(L"C:\\Windows");
    static const WCHAR *const names[] = {L"win.ini", L"win", L".\\win", L"./win.ini", L".", L"..", L".win", L"..\\Windows\\win", L"C:win.ini", L"C:win", L"\\Windows\\win", L"win.ini ", L"sub\\..\\win.ini"};
    static const WCHAR *const paths[] = {L";C:\\", L"C:\\;", L"C:\\;;C:\\m11", L";", L" ", L".", L"\"C:\\Windows\"", L" C:\\Windows", L"C:\\Windows ", L"C:/Windows/", L"C:\\", L""};
    for (int p = 0; p < 12; p++)
        for (int i = 0; i < 13; i++) {
            WCHAR b[300] = L"";
            ULONG n = RtlDosSearchPath_U(paths[p], names[i], L".ini", sizeof b, b, NULL);
            printf("observe a search for \"%ls\" in \"%ls\": %lu \"%ls\"; counted", names[i], paths[p], n, b);
            for (ULONG flags = 0; flags < 8; flags += 2) {
                STRING16 path, name, extension, fixed = {0, 60, b}, *used = NULL;
                SIZE_T prefix = 77, needs = 77;
                set(&path, paths[p]), set(&name, names[i]), set(&extension, L".ini"), b[0] = 0;
                LONG s = RtlDosSearchPath_Ustr(flags, &path, &name, &extension, &fixed, NULL, &used, &prefix, &needs);
                printf(" %lu: %#lx %d %d \"%.30ls\"", flags, s, (int)prefix, (int)needs, b);
            }
            printf("\n");
        }
}

static void path_search_answers(void) {
    GET(RtlDosSearchPath_Ustr); GET(RtlDosSearchPath_U);
    STRING16 path, name, dynamic = {77, 77, NULL}, small = {77, 4, (WCHAR[4]){0}}, *used = &path;
    SIZE_T prefix = 77, needs = 77;
    set(&path, L"C:\\Windows"), set(&name, L"win.ini");
    SEE("a found file without a string", RtlDosSearchPath_Ustr(0, &path, &name, NULL, NULL, NULL, &used, &prefix, &needs));
    printf(", used %s, prefix %d, needs %d\n", used ? "some" : "none", (int)prefix, (int)needs);
    prefix = needs = 77;
    SEE("a found file for a new string", RtlDosSearchPath_Ustr(0, &path, &name, NULL, &small, &dynamic, &used, &prefix, &needs));
    printf(", used %s, prefix %d, needs %d, length %u of %u\n", used == &dynamic ? "the new one" : "another", (int)prefix, (int)needs, dynamic.Length, dynamic.MaximumLength);
    SEE("a found file for a new string without `used`", RtlDosSearchPath_Ustr(0, &path, &name, NULL, &small, &dynamic, NULL, NULL, NULL)); printf("\n");
    SEE("a search without a path", RtlDosSearchPath_Ustr(0, NULL, &name, NULL, &small, NULL, &used, &prefix, &needs)); printf("\n");
    SEE("a search without a name", RtlDosSearchPath_Ustr(0, &path, NULL, NULL, &small, NULL, &used, &prefix, &needs)); printf("\n");
    WCHAR b[4] = L"###", *part = b;
    SEE("a found file for 8 bytes", RtlDosSearchPath_U(L"C:\\Windows", L"win.ini", NULL, 8, b, &part)); printf(", first %#x, part %s\n", b[0], part == b ? "as it was" : part ? "some" : "none");
    part = b;
    SEE("a file that is not there", RtlDosSearchPath_U(L"C:\\Windows", L"m11none", NULL, 8, b, &part)); printf(", first %#x, part %s\n", b[0], part == b ? "as it was" : part ? "some" : "none");
}

/// What a short buffer, a device below a directory and a name that is too long give.
static void path_rest(void) {
    GET(RtlGetFullPathName_U); GET(RtlGetFullPathName_UEx); GET(RtlGetFullPathName_UstrEx); GET(RtlDosPathNameToNtPathName_U_WithStatus);
    SetCurrentDirectoryW(L"C:\\Windows");
    static const ULONG rooms[] = {0, 1, 2, 3, 20, 21, 22, 23, 24, 26};
    for (int with = 0; with < 2; with++)
        for (int i = 0; i < 10; i++) {
            WCHAR b[32] = L"####", *part = b;
            ULONG required = 77;
            LONG s = 77;
            GUARD(s = RtlGetFullPathName_UEx(L"C:\\Windows", rooms[i], with ? b : NULL, &part, &required));
            printf("observe UEx for %lu with %s: raises %#lx, %#lx, required %lu, first %#x, part %s\n", rooms[i], with ? "a buffer" : "none", raised, s, required, b[0], part == b ? "as it was" : part ? "some" : "none");
            fflush(stdout);
            if (!with && rooms[i] > 20) break;
            b[0] = L'#', part = b;
            ULONG n = 77;
            GUARD(n = RtlGetFullPathName_U(L"C:\\Windows", rooms[i], with ? b : NULL, &part));
            printf("observe U for %lu with %s: raises %#lx, %lu, first %#x, part %s\n", rooms[i], with ? "a buffer" : "none", raised, n, b[0], part == b ? "as it was" : part ? "some" : "none");
            fflush(stdout);
        }
    static const WCHAR *const names[] = {L"sub\\nul", L"\\nul", L"\\m11-not-there\\nul", L"C:\\Windows\\win.ini\\nul", L"C:\\Windows\\nul", L"C:\\Windows\\nul.txt", L"C:\\nul", L"C:/x/nul", L"\\\\server\\share\\nul", L".\\nul", L"System32\\nul", L"System32\\conout$"};
    for (int i = 0; i < 12; i++) {
        STRING16 name, fixed = {77, 64, (WCHAR[32]){0}}, *used, nt_path = {0};
        SIZE_T prefix = 77, needs = 77;
        BOOLEAN invalid = 77;
        ULONG type = 77, required = 77;
        WCHAR b[64];
        set(&name, names[i]);
        LONG s = RtlGetFullPathName_UstrEx(&name, &fixed, NULL, &used, &prefix, &invalid, &type, &needs);
        printf("observe \"%ls\": counted %#lx, invalid %d, type %lu", names[i], s, invalid, type);
        s = RtlDosPathNameToNtPathName_U_WithStatus(names[i], &nt_path, NULL, NULL);
        printf("; NT %#lx, length %u", s, nt_path.Length);
        s = RtlGetFullPathName_UEx(names[i], sizeof b, b, NULL, &required);
        printf("; UEx %#lx, %lu\n", s, required);
    }
    static WCHAR text[33000], room[33000];
    static const int units[] = {32740, 32750, 32755, 32757, 32760, 32766, 32767, 32768, 32900};
    for (int i = 0; i < 9; i++) {
        for (int k = 0; k < units[i]; k++) text[k] = k % 100 == 99 ? L'\\' : L'a';
        text[units[i] - 1] = L'a', text[units[i]] = 0;
        for (int full = 0; full < 2; full++) {
            if (full) text[0] = L'C', text[1] = L':', text[2] = L'\\';
            STRING16 nt_path = {0};
            ULONG required = 77;
            LONG s = 77, x = 77;
            GUARD(s = RtlDosPathNameToNtPathName_U_WithStatus(text, &nt_path, NULL, NULL));
            printf("observe a %s name of %d: raises %#lx, NT %#lx, length %u", full ? "full" : "relative", units[i], raised, s, nt_path.Length);
            GUARD(x = RtlGetFullPathName_UEx(text, sizeof room, room, NULL, &required));
            printf("; UEx raises %#lx, %#lx, %lu\n", raised, x, required);
            fflush(stdout);
        }
    }
}

/// A search that has two strings and no place to say which, and one with neither.
static void path_strings(void) {
    GET(RtlGetFullPathName_UstrEx); GET(RtlDosSearchPath_Ustr);
    STRING16 name, path;
    set(&name, L"C:\\Windows\\win.ini");
    for (int which = 0; which < 8; which++) {
        STRING16 small = {77, 4, (WCHAR[4]){0}}, dynamic = {77, 77, NULL}, *used = &name;
        SIZE_T prefix = 77, needs = 77;
        LONG s = 77;
        GUARD(s = RtlGetFullPathName_UstrEx(&name, which & 1 ? &small : NULL, which & 2 ? &dynamic : NULL, which & 4 ? &used : NULL, &prefix, NULL, NULL, &needs));
        printf("observe a full path for %d: raises %#lx, %#lx, prefix %d, needs %d, used %s, made %s\n", which, raised, s, (int)prefix, (int)needs, used == &name ? "as it was" : used == &dynamic ? "the new one" : used ? "the fixed one" : "none", dynamic.Buffer ? "yes" : "no");
        fflush(stdout);
        STRING16 file;
        set(&path, L"C:\\Windows"), set(&file, L"win.ini"), dynamic.Buffer = NULL, used = &name, prefix = needs = 77;
        GUARD(s = RtlDosSearchPath_Ustr(0, &path, &file, NULL, which & 1 ? &small : NULL, which & 2 ? &dynamic : NULL, which & 4 ? &used : NULL, &prefix, &needs));
        printf("observe a found file for %d: raises %#lx, %#lx, prefix %d, needs %d, used %s, made %s\n", which, raised, s, (int)prefix, (int)needs, used == &name ? "as it was" : used == &dynamic ? "the new one" : used ? "the fixed one" : "none", dynamic.Buffer ? "yes" : "no");
        fflush(stdout);
    }
}

/// Directories that are not there, by which part of them is missing.
static void directory_missing(void) {
    GET(LdrAddDllDirectory);
    static const WCHAR *const add[] = {L"C:\\m11-not-there\\sub", L"C:\\Windows\\win.ini\\sub", L"Q:\\", L"Q:\\sub", L"C:\\a<b", L"C:\\ ", L"C:\\Windows ", L"C:\\nul", L"\\\\?\\C:\\m11-not-there", L"\\\\.\\nul", L"C:\\Windows;C:\\"};
    for (int i = 0; i < 11; i++) {
        STRING16 dir;
        void *cookie = NULL;
        set(&dir, add[i]);
        SEE("a directory added", LdrAddDllDirectory(&dir, &cookie));
        printf(" for \"%ls\", cookie %s\n", add[i], cookie ? "some" : "none");
    }
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"heap-class-one", heap_class_one, FALSE},
        {"heap-enumeration", heap_enumeration, FALSE},
        {"heap-usage", heap_usage, FALSE},
        {"heap-walk", heap_walk, FALSE},
        {"heap-walk-bad", heap_walk_bad, FALSE},
        {"heap-zero", heap_zero, FALSE},
        {"heap-tag", heap_tag, FALSE},
        {"heap-compact", heap_compact, FALSE},
        {"directory-first", directory_first, FALSE},
        {"directory-null", directory_null, FALSE},
        {"directory-none", directory_none, FALSE},
        {"directory-set", directory_set, FALSE},
        {"directory-add", directory_add, FALSE},
        {"directory-remove-twice", directory_remove_twice, FALSE},
        {"directory-remove-null", directory_remove_null, FALSE},
        {"directory-defaults", directory_defaults, FALSE},
        {"environment-ends", environment_ends, FALSE},
        {"environment-expansion", environment_expansion, FALSE},
        {"environment-flags", environment_flags, FALSE},
        {"path-names", path_names, FALSE},
        {"path-long", path_long, FALSE},
        {"path-searches", path_searches, FALSE},
        {"path-search-answers", path_search_answers, FALSE},
        {"path-rest", path_rest, FALSE},
        {"path-strings", path_strings, FALSE},
        {"directory-missing", directory_missing, FALSE},
    };
    run_parts(parts, ARRAYSIZE(parts), argc, argv);
    return 0;
}
