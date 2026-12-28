// level: crt
// cflags: -fms-extensions
//
// M11, D1426 and D1430: what ntdll of Windows answers where minwine's answer was
// inferred: the values and statuses of the heap, environment, path and DLL directory
// functions, the strings of new process parameters, and the results of ntdll's own
// comparisons and `%ls`. Prints answers, no addresses and no paths of the machine.
#include "m11_ntdll_parts.h"
#include <stdarg.h>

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
    } while (0)

// ------------------------------------------------------- heaps

NT(LONG, RtlQueryHeapInformation, HANDLE, ULONG, void *, SIZE_T, SIZE_T *);
NT(LONG, RtlSetHeapInformation, HANDLE, ULONG, void *, SIZE_T);
NT(LONG, RtlEnumProcessHeaps, LONG(NTAPI *)(HANDLE, void *), void *);
NT(LONG, RtlUsageHeap, HANDLE, ULONG, void *);
NT(LONG, RtlWalkHeap, HANDLE, void *);
NT(LONG, RtlZeroHeap, HANDLE, ULONG);
NT(ULONG, RtlCreateTagHeap, HANDLE, ULONG, const WCHAR *, const WCHAR *);

static void heap_information(void) {
    GET(RtlQueryHeapInformation); GET(RtlSetHeapInformation);
    static const struct { const char *what; DWORD flags; SIZE_T size, most; } kinds[] = {
        {"growing", 0, 0, 0}, {"without a lock", HEAP_NO_SERIALIZE, 0, 0}, {"fixed", 0, 0x10000, 0x40000}, {"executable", HEAP_CREATE_ENABLE_EXECUTE, 0, 0},
    };
    for (int i = -1; i < 4; i++) {
        HANDLE h = i < 0 ? GetProcessHeap() : HeapCreate(kinds[i].flags, kinds[i].size, kinds[i].most);
        printf("observe the kind of a heap, %s:", i < 0 ? "the process's" : kinds[i].what);
        ULONG got = 77;
        SIZE_T n = 77;
        LONG s = RtlQueryHeapInformation(h, 0, &got, 4, &n);
        printf(" new %#lx %lu (%d bytes)", s, got, (int)n);
        static const ULONG to[] = {2, 0, 2, 1, 3, 77};
        for (int k = 0; k < 6; k++) {
            ULONG v = to[k];
            s = RtlSetHeapInformation(h, 0, &v, 4), got = 77;
            RtlQueryHeapInformation(h, 0, &got, 4, &n);
            printf("; set to %lu %#lx, is %lu", v, s, got);
        }
        printf("\n");
        if (i >= 0) HeapDestroy(h);
    }
    HANDLE h = HeapCreate(0, 0, 0);
    ULONG v[4] = {2};
    SIZE_T n = 77;
    SEE("a query of the kind with 2 bytes", RtlQueryHeapInformation(h, 0, v, 2, &n)); printf(", length %d\n", (int)n);
    n = 77; SEE("a query of the kind with 8 bytes", RtlQueryHeapInformation(h, 0, v, 8, &n)); printf(", length %d\n", (int)n);
    n = 77; SEE("a query of class 1", RtlQueryHeapInformation(h, 1, v, 4, &n)); printf(", length %d\n", (int)n);
    n = 77; SEE("a query of class 99", RtlQueryHeapInformation(h, 99, v, 4, &n)); printf(", length %d\n", (int)n);
    n = 77; SEE("a query of no heap", RtlQueryHeapInformation(NULL, 0, v, 4, &n)); printf(", length %d\n", (int)n);
    v[0] = 2;
    SEE("the kind set with 2 bytes", RtlSetHeapInformation(h, 0, v, 2)); printf("\n");
    SEE("the kind set with 8 bytes", RtlSetHeapInformation(h, 0, v, 8)); printf("\n");
    SEE("class 1 set for no heap", RtlSetHeapInformation(NULL, 1, NULL, 0)); printf("\n");
    SEE("class 1 set with 4 bytes", RtlSetHeapInformation(h, 1, v, 4)); printf("\n");
    // HEAP_OPTIMIZE_RESOURCES_INFORMATION: version 1, no flags.
    ULONG optimize[2] = {1, 0};
    SEE("class 3 set for all heaps", RtlSetHeapInformation(NULL, 3, optimize, 8)); printf("\n");
    SEE("class 3 set for a heap", RtlSetHeapInformation(h, 3, optimize, 8)); printf("\n");
    SEE("class 99 set", RtlSetHeapInformation(h, 99, v, 4)); printf("\n");
}

static int visits;
static LONG answer;
static LONG NTAPI visit(HANDLE h, void *p) { (void)h, (void)p; visits++; return answer; }

static void heap_enumeration(void) {
    GET(RtlEnumProcessHeaps);
    static const LONG answers[] = {0, 1, 0x103, 0x40000000, (LONG)0x80000005, (LONG)0xC0000001};
    HeapCreate(0, 0, 0), HeapCreate(0, 0, 0);
    for (int i = 0; i < 6; i++) {
        visits = 0, answer = answers[i];
        LONG s = RtlEnumProcessHeaps(visit, NULL);
        printf("observe a routine for %lu heaps that answers %#lx: %#lx after %d calls\n", GetProcessHeaps(0, NULL), answer, s, visits);
    }
}

typedef struct { void *address; SIZE_T size; BYTE overhead, segment; USHORT flags; BYTE rest[64]; } Walk;

static void heap_statuses(void) {
    GET(RtlUsageHeap); GET(RtlWalkHeap); GET(RtlZeroHeap); GET(RtlCreateTagHeap);
    HANDLE h = HeapCreate(0, 0, 0);
    void *p = HeapAlloc(h, 0, 100);
    (void)p;
    struct { ULONG length; ULONG_PTR sums[4]; ULONG reserved[2]; void *lists[4]; BYTE after[64]; } u = {0};
    static const ULONG lengths[] = {0, 8, 0x20, 0x28, 0x30, 0x38, 0x40, 0x48, 0x50, 0x58};
    for (int i = 0; i < 10; i++) {
        memset(&u, 0, sizeof u), u.length = lengths[i];
        LONG s = RtlUsageHeap(h, 0, &u);
        if (s != (LONG)0xC0000004) printf("observe a usage of length %#lx: %#lx, allocated %s, committed %s, reserved %s, most %s\n", lengths[i], s,
                   u.sums[0] ? "some" : "none", u.sums[1] >= u.sums[0] ? "at least that" : "less", u.sums[2] >= u.sums[1] ? "at least that" : "less",
                   u.sums[3] == u.sums[2] ? "the same" : u.sums[3] > u.sums[2] ? "more" : "less");
    }
    Walk w = {0};
    LONG s = RtlWalkHeap(h, &w);
    printf("observe the first entry of a walk: %#lx, flags %#x\n", s, w.flags);
    memset(&w, 0, sizeof w), w.address = &w;
    SEE("a walk from what is no entry", RtlWalkHeap(h, &w)); printf("\n");
    SEE("the free memory of a heap set to 0", RtlZeroHeap(h, 0)); printf("\n");
    SEE("a tag for a heap", RtlCreateTagHeap(h, 0, L"m11!", L"one\0two\0")); printf("\n");
}

/// Each of these in a process of its own: it may end it.
static void heap_none_usage(void) { GET(RtlUsageHeap); ULONG u[32] = {sizeof(void *) == 8 ? 0x50 : 0x2C}; SEE("a usage of no heap", RtlUsageHeap(NULL, 0, u)); printf("\n"); }
static void heap_none_walk(void) { GET(RtlWalkHeap); Walk w = {0}; SEE("a walk of no heap", RtlWalkHeap(NULL, &w)); printf("\n"); }
static void heap_none_zero(void) { GET(RtlZeroHeap); SEE("the free memory of no heap", RtlZeroHeap(NULL, 0)); printf("\n"); }

// ------------------------------------------------------- the environment

NT(LONG, RtlSetEnvironmentVar, void **, const WCHAR *, SIZE_T, const WCHAR *, SIZE_T);
NT(LONG, RtlQueryEnvironmentVariable, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlQueryEnvironmentVariable_U, void *, STRING16 *, STRING16 *);
NT(LONG, RtlExpandEnvironmentStrings, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlExpandEnvironmentStrings_U, void *, STRING16 *, STRING16 *, ULONG *);
NT(LONG, RtlCreateEnvironmentEx, const void *, void **, ULONG);

static void environment_lengths(void) {
    GET(RtlQueryEnvironmentVariable_U); GET(RtlExpandEnvironmentStrings); GET(RtlExpandEnvironmentStrings_U);
    SetEnvironmentVariableW(L"m11v", L"0123456789");
    static const USHORT rooms[] = {0, 4, 18, 19, 20, 21, 22, 24};
    for (int i = 0; i < 8; i++) {
        WCHAR b[16] = L"###############";
        STRING16 name, value = {77, rooms[i], b};
        set(&name, L"m11v");
        LONG s = RtlQueryEnvironmentVariable_U(NULL, &name, &value);
        printf("observe a counted value of 20 bytes for %u: %#lx, length %u, text \"%.15ls\"\n", rooms[i], s, value.Length, b);
    }
    STRING16 none, value = {77, 20, (WCHAR[16]){L"##########"}};
    set(&none, L"m11none");
    LONG s = RtlQueryEnvironmentVariable_U(NULL, &none, &value);
    printf("observe a counted value that is not there: %#lx, length %u, text \"%.10ls\"\n", s, value.Length, value.Buffer);
    static const USHORT sizes[] = {0, 1, 5, 11, 12, 13, 16};
    for (int i = 0; i < 7; i++) {
        WCHAR b[18] = L"################", c[18] = L"################";
        SIZE_T n = 77;
        ULONG un = 77;
        s = RtlExpandEnvironmentStrings(NULL, L"<%m11v%>", 8, sizes[i] ? b : NULL, sizes[i], &n);
        printf("observe an expansion of 12 characters for %u: %#lx, %d, text \"%.16ls\"\n", sizes[i], s, (int)n, b);
        STRING16 from, to = {77, 2 * sizes[i], c};
        set(&from, L"<%m11v%>");
        s = RtlExpandEnvironmentStrings_U(NULL, &from, &to, &un);
        printf("observe the same counted: %#lx, %lu, length %u, text \"%.16ls\"\n", s, un, to.Length, c);
    }
    WCHAR b[40];
    SIZE_T n;
    static const WCHAR *const texts[] = {L"%m11none%", L"%", L"%%", L"%m11v", L"a%%m11v%b", L"%m11v%%m11v%", L"%M11V%", L""};
    for (int i = 0; i < 8; i++) {
        n = 77, wcscpy(b, L"#");
        s = RtlExpandEnvironmentStrings(NULL, texts[i], wcslen(texts[i]), b, 40, &n);
        printf("observe the expansion of \"%ls\": %#lx, %d, \"%.39ls\"\n", texts[i], s, (int)n, b);
    }
}

static void environment_changes(void) {
    GET(RtlSetEnvironmentVar); GET(RtlQueryEnvironmentVariable); GET(RtlCreateEnvironmentEx);
    WCHAR b[16];
    SIZE_T n = 77;
    SEE("a name of no characters", RtlSetEnvironmentVar(NULL, L"x", 0, L"v", 1)); printf("\n");
    SEE("a NULL name", RtlSetEnvironmentVar(NULL, NULL, 0, L"v", 1)); printf("\n");
    SEE("a value with an end in it", RtlSetEnvironmentVar(NULL, L"m11z", 4, L"a\0b", 3));
    LONG s = RtlQueryEnvironmentVariable(NULL, L"m11z", 4, b, 16, &n);
    printf(", the query %#lx, %d characters\n", s, (int)n);
    SEE("a name with an end in it", RtlSetEnvironmentVar(NULL, L"m1\0z", 4, L"a", 1)); printf("\n");
    SetEnvironmentVariableW(L"m11up", L"a"), SetEnvironmentVariableW(L"M11UP", L"b");
    WCHAR *all = GetEnvironmentStringsW();
    for (WCHAR *at = all; *at; at += wcslen(at) + 1) if (!_wcsnicmp(at, L"m11up", 5)) printf("observe a name set again in capitals: \"%ls\"\n", at);
    static const ULONG flags[] = {0, 1, 2, 3, 4, 5, 8};
    for (int i = 0; i < 7; i++) {
        void *e = NULL;
        // The same bytes are an ANSI and, read as UTF-16, another block.
        SEE("an environment made with flags", RtlCreateEnvironmentEx("a=1\0b=2\0\0\0\0\0\0\0", &e, flags[i]));
        printf(" for %lu, %s", flags[i], e ? "made" : "none");
        if (e) {
            int units = 0;
            while (units < 32 && (((WCHAR *)e)[units] || ((WCHAR *)e)[units + 1])) units++;
            printf(", %d units, the first %#x", units, *(WCHAR *)e);
        }
        printf("\n");
    }
}

// ------------------------------------------------------- the DLL directory

NT(LONG, LdrSetDllDirectory, STRING16 *);
NT(LONG, LdrGetDllDirectory, STRING16 *);
NT(LONG, LdrAddDllDirectory, STRING16 *, void **);
NT(LONG, LdrRemoveDllDirectory, void *);
NT(LONG, LdrSetDefaultDllDirectories, ULONG);

static void dll_directory(void) {
    GET(LdrSetDllDirectory); GET(LdrGetDllDirectory); GET(LdrAddDllDirectory); GET(LdrRemoveDllDirectory); GET(LdrSetDefaultDllDirectories);
    static const WCHAR *const to[] = {NULL, L"", L"C:\\Windows", L"sub", L"C:\\Windows\\", L"C:\\Windows;C:\\"};
    for (int i = 0; i < 6; i++) {
        STRING16 dir;
        if (to[i]) set(&dir, to[i]);
        LONG s = LdrSetDllDirectory(to[i] ? &dir : NULL);
        printf("observe the DLL directory \"%ls\": %#lx", to[i] ? to[i] : L"(NULL)", s);
        static const USHORT rooms[] = {0, 2, 20, 21, 22, 60};
        for (int k = 0; k < 6; k++) {
            WCHAR b[32] = L"####";
            STRING16 got = {77, rooms[k], b};
            s = LdrGetDllDirectory(&got);
            printf("; for %u %#lx length %u \"%.*ls\"", rooms[k], s, got.Length, s ? 4 : got.Length / 2, b);
        }
        printf("\n");
    }
    void *cookie = NULL, *again = NULL;
    STRING16 dir;
    static const WCHAR *const add[] = {L"C:\\Windows", L"C:\\Windows", L"C:\\", L"sub", L"\\Windows", L"C:sub", L"C:\\m11-not-there", L"", L"C:\\Windows\\win.ini", L"\\\\?\\C:\\Windows", L"C:/Windows"};
    for (int i = 0; i < 11; i++) {
        set(&dir, add[i]), again = cookie, cookie = NULL;
        SEE("a directory added", LdrAddDllDirectory(&dir, &cookie));
        printf(" for \"%ls\", cookie %s\n", add[i], !cookie ? "none" : cookie == again ? "the same" : "new");
        if (!cookie) cookie = again;
    }
    SEE("one removed", LdrRemoveDllDirectory(cookie)); printf("\n");
    SEE("the same again", LdrRemoveDllDirectory(cookie)); printf("\n");
    SEE("NULL removed", LdrRemoveDllDirectory(NULL)); printf("\n");
    static const ULONG flags[] = {0, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x1800, 0x2000, 8, 0x1008};
    for (int i = 0; i < 10; i++) { SEE("default directories", LdrSetDefaultDllDirectories(flags[i])); printf(" for %#lx\n", flags[i]); }
}

// ------------------------------------------------------- paths

NT(LONG, RtlGetFullPathName_UstrEx, STRING16 *, STRING16 *, STRING16 *, STRING16 **, SIZE_T *, BOOLEAN *, ULONG *, SIZE_T *);
NT(LONG, RtlDosSearchPath_Ustr, ULONG, STRING16 *, STRING16 *, STRING16 *, STRING16 *, STRING16 *, STRING16 **, SIZE_T *, SIZE_T *);
NT(ULONG, RtlDosSearchPath_U, const WCHAR *, const WCHAR *, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NT(LONG, RtlNtPathNameToDosPathName, ULONG, void *, ULONG *, WCHAR **);
NT(LONG, RtlComputePrivatizedDllName_U, STRING16 *, STRING16 *, STRING16 *);
NT(LONG, RtlIsApiSetImplemented, const char *);
NT(ULONG, RtlIsDosDeviceName_U, const WCHAR *);
NT(ULONG, RtlGetCurrentDirectory_U, ULONG, WCHAR *);
NT(ULONG, RtlOsDeploymentState, ULONG);

static void full_paths(void) {
    GET(RtlGetFullPathName_UstrEx);
    SetCurrentDirectoryW(L"C:\\Windows");
    static const WCHAR *const names[] = {L"win.ini", L"C:\\Windows\\", L"C:\\", L"", L" ", L"NUL", L"C:\\a\0b", L"\\\\.\\x"};
    static const USHORT lengths[] = {14, 22, 6, 0, 2, 6, 12, 10};
    for (int i = 0; i < 8; i++)
        for (int room = 0; room < 4; room++) {
            WCHAR b[64] = L"####";
            STRING16 name = {lengths[i], lengths[i], (WCHAR *)names[i]}, fixed = {77, room & 1 ? 120 : 4, b}, dynamic = {77, 78, NULL}, *used = (STRING16 *)b;
            SIZE_T prefix = 77, needs = 77;
            BOOLEAN invalid = 77;
            ULONG type = 77;
            LONG s = RtlGetFullPathName_UstrEx(&name, room < 2 ? &fixed : NULL, room == 1 || room == 2 ? &dynamic : NULL, &used, &prefix, &invalid, &type, &needs);
            printf("observe a full path of \"%ls\" to %s%s: %#lx, used %s, prefix %d, invalid %d, type %lu, needs %d, lengths %u %u\n", names[i],
                   room < 2 ? room ? "a buffer" : "a short buffer" : "no buffer", room == 1 || room == 2 ? " or a new one" : "", s,
                   used == &fixed ? "the buffer" : used == &dynamic ? "the new one" : used ? "untouched" : "none", (int)prefix, invalid, type, (int)needs, fixed.Length, dynamic.Length);
        }
}

static void searches(void) {
    GET(RtlDosSearchPath_Ustr); GET(RtlDosSearchPath_U);
    SetCurrentDirectoryW(L"C:\\Windows");
    static const WCHAR *const names[] = {L"win.ini", L"win", L"C:\\Windows\\win", L"C:\\Windows\\win.ini", L".\\win.ini", L"..\\Windows\\win.ini", L"m11none", L"", L"win.", L"\\Windows\\win.ini", L"system32", L"win.x"};
    static const WCHAR *const paths[] = {L"C:\\;C:\\Windows", L"C:\\", L""};
    for (int p = 0; p < 3; p++)
        for (int i = 0; i < 12; i++) {
            WCHAR b[300] = L"";
            printf("observe a search for \"%ls\" with .ini in \"%ls\":", names[i], paths[p]);
            ULONG n = RtlDosSearchPath_U(paths[p], names[i], L".ini", sizeof b, b, NULL);
            printf(" %lu \"%ls\"; counted", n, b);
            static const ULONG flags[] = {0, 1, 2, 4, 6, 8, 16};
            for (int f = 0; f < 7; f++) {
                STRING16 path, name, extension, fixed = {0, 60, b}, *used = NULL;
                SIZE_T prefix = 77, needs = 77;
                set(&path, paths[p]), set(&name, names[i]), set(&extension, L".ini");
                wcscpy(b, L"");
                LONG s = RtlDosSearchPath_Ustr(flags[f], &path, &name, &extension, &fixed, NULL, &used, &prefix, &needs);
                printf(" %lu: %#lx %d %d \"%.30ls\"", flags[f], s, (int)prefix, (int)needs, b);
            }
            printf("\n");
        }
    STRING16 path, name, extension, small = {0, 4, (WCHAR[4]){0}}, *used;
    SIZE_T prefix = 77, needs = 77;
    set(&path, L"C:\\Windows"), set(&name, L"win.ini"), set(&extension, L"");
    SEE("a found file for a short buffer", RtlDosSearchPath_Ustr(0, &path, &name, NULL, &small, NULL, &used, &prefix, &needs));
    printf(", prefix %d, needs %d\n", (int)prefix, (int)needs);
}

/// RTL_UNICODE_STRING_BUFFER.
typedef struct {
    STRING16 string;
    struct { BYTE *buffer, *fixed; SIZE_T size, fixed_size, reserved; void *reserved_for; } bytes;
    BYTE space[2];
} Buffer;

static void dos_paths(void) {
    GET(RtlNtPathNameToDosPathName);
    static const WCHAR *const names[] = {L"\\??\\C:\\Windows\\win.ini", L"\\??\\UNC\\server\\share\\x", L"C:\\Windows\\win.ini", L"\\\\server\\share\\x", L"\\\\?\\C:\\Windows\\x", L"\\Device\\Null", L"\\\\.\\C:\\x", L"win.ini", L"\\??\\C:", L"\\??\\", L"\\??\\x"};
    for (int i = 0; i < 11; i++)
        for (int part = 0; part < 3; part++) {
            WCHAR b[100];
            wcscpy(b, names[i]);
            Buffer u = {{(USHORT)(2 * wcslen(b)), sizeof b, b}, {(BYTE *)b, (BYTE *)b, sizeof b, sizeof b, 0, NULL}, {0}};
            ULONG d = 77;
            WCHAR *file = part == 2 ? wcsrchr(b, L'\\') + 1 : NULL;
            if (part == 2 && !wcsrchr(b, L'\\')) continue;
            LONG s = 0;
            GUARD(s = RtlNtPathNameToDosPathName(0, &u, &d, part ? &file : NULL));
            printf("observe the DOS form of \"%ls\", %s: raises %#lx %#lx, \"%.*ls\", kind %lu, part \"%ls\"\n", names[i],
                   part ? part == 2 ? "its part" : "a NULL part" : "no part", raised, s, u.string.Length / 2, u.string.Buffer, d,
                   file && file >= b && file < b + 100 ? file : L"(none)");
        }
}

static void other_paths(void) {
    GET(RtlComputePrivatizedDllName_U); GET(RtlIsApiSetImplemented); GET(RtlIsDosDeviceName_U); GET(RtlGetCurrentDirectory_U); GET(RtlOsDeploymentState);
    static const WCHAR *const dlls[] = {L"x.dll", L"x", L"C:\\Windows\\x.dll", L".x", L"x.", L"a.b", L""};
    for (int i = 0; i < 7; i++) {
        STRING16 name, real = {0}, local = {0};
        set(&name, dlls[i]);
        LONG s = RtlComputePrivatizedDllName_U(&name, &real, &local);
        const WCHAR *r = real.Buffer ? wcsrchr(real.Buffer, L'\\') : NULL, *l = local.Buffer ? wcsrchr(local.Buffer, L'\\') : NULL;
        printf("observe the private names of \"%ls\": %#lx, \"%ls\", \"%ls\", room for %d more\n", dlls[i], s, r ? r : L"(none)", l ? l : L"(none)", (real.MaximumLength - real.Length) / 2);
    }
    static const char *const sets[] = {"api-ms-win-core-file-l1-1-0", "api-ms-win-core-file-l1-1-0.dll", "api-ms-win-m11-none-l1-1-0", "ext-ms-win-m11-none-l1-1-0", "kernel32.dll", "", "api-ms-win-core-file-l1-99-0", "ext-ms-win-ntuser-window-l1-1-0"};
    for (int i = 0; i < 8; i++) { SEE("the API set", RtlIsApiSetImplemented(sets[i])); printf(" for \"%s\"\n", sets[i]); }
    static const WCHAR *const devices[] = {L"NUL", L"nul.txt", L"C:\\x\\NUL", L"COM1", L"COM0", L"COM1:", L"LPT9", L"CON", L"CONIN$", L"CONOUT$", L"AUX", L"PRN ", L"\\\\.\\NUL", L"COM\u00b9", L"NUL:"};
    for (int i = 0; i < 15; i++) printf("observe the device in \"%ls\": %#lx\n", i == 13 ? L"COM(superscript 1)" : devices[i], RtlIsDosDeviceName_U(devices[i]));
    SetCurrentDirectoryW(L"C:\\Windows");
    static const ULONG sizes[] = {0, 2, 20, 21, 22, 40};
    for (int i = 0; i < 6; i++) {
        WCHAR b[24] = L"####";
        printf("observe the current directory for %lu bytes: %lu", sizes[i], RtlGetCurrentDirectory_U(sizes[i], b));
        printf(" \"%.23ls\"\n", b);
    }
    static const ULONG flags[] = {0, 1, 2, 0x80000000};
    for (int i = 0; i < 4; i++) printf("observe the deployment state for %#lx: %lu\n", flags[i], RtlOsDeploymentState(flags[i]));
}

// ------------------------------------------------------- process parameters

NT(LONG, RtlCreateProcessParametersEx, BYTE **, STRING16 *, STRING16 *, STRING16 *, STRING16 *, void *, STRING16 *, STRING16 *, STRING16 *, STRING16 *, ULONG);

static void parameters(void) {
    GET(RtlCreateProcessParametersEx);
#ifdef _WIN64
    static const struct { const char *what; int at; } strings[] = {{"directory", 0x38}, {"DLL path", 0x50}, {"image", 0x60}, {"command line", 0x70}, {"title", 0xB0}, {"desktop", 0xC0}, {"shell", 0xD0}, {"runtime data", 0xE0}};
    enum { FLAGS = 8, ENVIRONMENT = 0x80, SIZE = 0x3F0 };
#else
    static const struct { const char *what; int at; } strings[] = {{"directory", 0x24}, {"DLL path", 0x30}, {"image", 0x38}, {"command line", 0x40}, {"title", 0x70}, {"desktop", 0x78}, {"shell", 0x80}, {"runtime data", 0x88}};
    enum { FLAGS = 8, ENVIRONMENT = 0x48, SIZE = 0x290 };
#endif
    SetCurrentDirectoryW(L"C:\\Windows");
    for (int round = 0; round < 4; round++) {
        BYTE *p = NULL;
        STRING16 image, text, wide;
        WCHAR spare[20] = L"ab";
        set(&image, L"C:\\x.exe"), set(&text, L"text"), set(&wide, spare), wide.MaximumLength = sizeof spare;
        BOOL all = round & 1;
        LONG s = RtlCreateProcessParametersEx(&p, &image, all ? &wide : NULL, all ? &text : NULL, all ? &wide : NULL, all ? (void *)L"a=b\0" : NULL, all ? &wide : NULL,
                                              all ? &wide : NULL, all ? &wide : NULL, all ? &wide : NULL, round & 2 ? 1 : 0);
        printf("observe parameters with %s, %s: %#lx, flags %#lx, the size is %s the structure's\n", all ? "all strings" : "the image alone", round & 2 ? "normalized" : "offsets", s,
               p ? *(ULONG *)(p + FLAGS) : 0, !p ? "no" : *(ULONG *)(p + 4) > SIZE ? "more than" : "not");
        if (!p) continue;
        ULONG_PTR base = round & 2 ? (ULONG_PTR)p : 0, last = 0;
        for (int i = 0; i < 8; i++) {
            STRING16 *v = (STRING16 *)(p + strings[i].at);
            ULONG_PTR at = (ULONG_PTR)v->Buffer;
            // The process's own DLL path is the machine's.
            if (i == 1 && !all) { printf("  DLL path %s\n", v->Length ? "some" : "empty"); last = at - base + v->MaximumLength; continue; }
            printf("  %s: %u of %u, %s", strings[i].what, v->Length, v->MaximumLength, !at ? "no buffer" : at - base < last ? "before the last" : "after the last");
            if (at) printf(" by %d, \"%.*ls\"", (int)(at - base - last), v->Length / 2, (WCHAR *)(p + (at - base)));
            printf("\n");
            if (at) last = at - base + v->MaximumLength;
        }
        ULONG_PTR e = *(ULONG_PTR *)(p + ENVIRONMENT);
        printf("  environment %s\n", !e ? "none" : e > (ULONG_PTR)p && e < (ULONG_PTR)p + HeapSize(GetProcessHeap(), 0, p) ? "in the block" : e < 0x100000 ? "an offset" : "elsewhere");
    }
}

// ------------------------------------------------------- the C functions

static void comparisons(void) {
    typedef int(__cdecl *Narrow)(const char *, const char *, size_t);
    typedef int(__cdecl *Wide)(const WCHAR *, const WCHAR *, size_t);
    static const struct { const char *name; BOOL wide; } functions[] = {
        {"strcmp", 0}, {"_stricmp", 0}, {"_strcmpi", 0}, {"strncmp", 0}, {"_strnicmp", 0}, {"memcmp", 0}, {"_memicmp", 0},
        {"wcscmp", 1}, {"_wcsicmp", 1}, {"wcsncmp", 1}, {"_wcsnicmp", 1},
    };
    static const struct { const char *a, *b; size_t n; } texts[] = {
        {"a", "c", 1}, {"c", "a", 1}, {"a", "C", 1}, {"A", "c", 1}, {"abc", "ab", 3}, {"ab", "abc", 3}, {"a\xe9", "a!", 2}, {"a!", "a\xe9", 2}, {"[", "a", 1}, {"_", "A", 1}, {"abcdefghx", "abcdefgha", 9}, {"abc", "xyz", 0}, {"same", "SAME", 4},
    };
    for (size_t f = 0; f < ARRAYSIZE(functions); f++) {
        FARPROC p = nt(functions[f].name);
        printf("observe %s:", functions[f].name);
        if (!p) { printf(" none\n"); continue; }
        for (size_t i = 0; i < ARRAYSIZE(texts); i++) {
            WCHAR a[16], b[16];
            for (int k = 0; k < 16; k++) a[k] = b[k] = 0;
            for (int k = 0; texts[i].a[k]; k++) a[k] = (BYTE)texts[i].a[k];
            for (int k = 0; texts[i].b[k]; k++) b[k] = (BYTE)texts[i].b[k];
            printf(" %d", functions[f].wide ? ((Wide)p)(a, b, texts[i].n) : ((Narrow)p)(texts[i].a, texts[i].b, texts[i].n));
        }
        printf("\n");
    }
    Wide p = (Wide)nt("wcsncmp"), all = (Wide)nt("wcscmp");
    if (p && all) printf("observe wide texts far apart: %d %d %d %d\n", p(L"\xfffe", L"\x1", 1), p(L"\x1", L"\xfffe", 1), all(L"\xfffe", L"\x1", 0), all(L"\x1", L"\xfffe", 0));
}

static void prints(void) {
    typedef int(__cdecl *Print)(char *, size_t, const char *, ...);
    typedef int(__cdecl *PrintWide)(WCHAR *, size_t, const WCHAR *, ...);
    static const struct { const char *format; const WCHAR *text; } narrow[] = {
        {"[%ls]", L"abc"}, {"[%S]", L"abc"}, {"[%6ls]", L"a\xe9z"}, {"[%-6ls]", L"a\xe9z"}, {"[%.2ls]", L"a\xe9z"}, {"[%6.2ls]", L"a\xe9z"},
        {"[%ls]", L"a\x20ac"}, {"[%.2ls]", L"a\x20ac"}, {"[%6ls]", L"a\x20ac"}, {"[%ls]", L"a\x4e00z"}, {"[%.2ls]", L"a\x4e00z"}, {"[%6ls]", L"\xd83d\xde00"}, {"[%.1ls]", L"\xd83d\xde00"}, {"[%ls]", NULL}, {"[%.3ls]", NULL}, {"[%0*ls]", NULL},
    };
    Print print = (Print)nt("_snprintf");
    PrintWide print_wide = (PrintWide)nt("_snwprintf");
    for (int i = 0; i < 15; i++) {
        char b[40] = "";
        int n = print(b, 39, narrow[i].format, narrow[i].text);
        printf("observe print %d %s: %d,", i, narrow[i].format, n);
        for (int k = 0; b[k]; k++) printf(" %02x", (BYTE)b[k]);
        printf("\n");
        WCHAR w[40] = L"", format[16];
        for (int k = 0; k < 16; k++) if (!(format[k] = (BYTE)narrow[i].format[k])) break;
        n = print_wide(w, 39, format, narrow[i].text);
        printf("observe wide print %d: %d,", i, n);
        for (int k = 0; w[k]; k++) printf(" %04x", w[k]);
        printf("\n");
    }
    static const char *const from[] = {"abc", "a\xe9z", "a\x80", "\x81"};
    static const WCHAR *const to[] = {L"[%hs]", L"[%6hs]", L"[%.2hs]", L"[%S]"};
    for (int i = 0; i < 4; i++)
        for (int k = 0; k < 4; k++) {
            WCHAR w[40] = L"";
            int n = print_wide(w, 39, to[k], from[i]);
            printf("observe wide print of bytes %d with %ls: %d,", i, to[k], n);
            for (int j = 0; w[j]; j++) printf(" %04x", w[j]);
            printf("\n");
        }
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"heap-information", heap_information, FALSE},
        {"heap-enumeration", heap_enumeration, FALSE},
        {"heap-statuses", heap_statuses, FALSE},
        {"heap-none-usage", heap_none_usage, FALSE},
        {"heap-none-walk", heap_none_walk, FALSE},
        {"heap-none-zero", heap_none_zero, FALSE},
        {"environment-lengths", environment_lengths, FALSE},
        {"environment-changes", environment_changes, FALSE},
        {"dll-directory", dll_directory, FALSE},
        {"full-paths", full_paths, FALSE},
        {"searches", searches, FALSE},
        {"dos-paths", dos_paths, FALSE},
        {"other-paths", other_paths, FALSE},
        {"parameters", parameters, FALSE},
        {"comparisons", comparisons, FALSE},
        {"prints", prints, FALSE},
    };
    run_parts(parts, ARRAYSIZE(parts), argc, argv);
    return 0;
}
