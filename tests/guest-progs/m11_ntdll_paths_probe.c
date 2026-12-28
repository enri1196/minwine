// level: crt
// cflags: -fms-extensions
//
// M11, D1426: more of what Windows does in ntdll's paths and environment: how much
// of an RTL_RELATIVE_NAME_U is written, what a bad pointer for the answer leaves,
// how far a name is read, and calls whose answer lies in their own argument. Prints
// answers, no addresses and no paths.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
typedef struct { STRING16 name; HANDLE directory; void *count; } RelativeName;

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
NT(BOOLEAN, RtlDosPathNameToNtPathName_U, const WCHAR *, STRING16 *, WCHAR **, void *);
NT(LONG, RtlDosPathNameToNtPathName_U_WithStatus, const WCHAR *, STRING16 *, WCHAR **, void *);
NT(BOOLEAN, RtlDosPathNameToRelativeNtPathName_U, const WCHAR *, STRING16 *, WCHAR **, void *);
NT(LONG, RtlDosPathNameToRelativeNtPathName_U_WithStatus, const WCHAR *, STRING16 *, WCHAR **, void *);
NT(void, RtlReleaseRelativeName, void *);
NT(void, RtlFreeUnicodeString, STRING16 *);
NT(ULONG, RtlDetermineDosPathNameType_U, const WCHAR *);
NT(ULONG, RtlGetFullPathName_U, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NT(LONG, RtlGetFullPathName_UstrEx, STRING16 *, STRING16 *, STRING16 *, STRING16 **, SIZE_T *, BOOLEAN *, ULONG *, SIZE_T *);
NT(LONG, RtlQueryEnvironmentVariable, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlExpandEnvironmentStrings_U, void *, STRING16 *, STRING16 *, ULONG *);
NT(LONG, RtlCreateEnvironment, BOOLEAN, void **);
NT(LONG, RtlSetEnvironmentVariable, void **, STRING16 *, STRING16 *);
NT(LONG, RtlCreateProcessParametersEx, void **, STRING16 *, STRING16 *, STRING16 *, STRING16 *, void *, STRING16 *,
   STRING16 *, STRING16 *, STRING16 *, ULONG);
NT(LONG, LdrAddDllDirectory, STRING16 *, void **);
NT(LONG, LdrRemoveDllDirectory, void *);
#define GET(name) name##_t name = (name##_t)nt(#name)

static void set(STRING16 *s, const WCHAR *text) {
    s->Buffer = (WCHAR *)text, s->Length = (USHORT)(2 * wcslen(text)), s->MaximumLength = s->Length + 2;
}

/// A call's answer, or the exception it raises.
#define SEE(what, call)                                                         \
    do {                                                                        \
        volatile ULONG r_ = 0;                                                  \
        GUARD(r_ = (ULONG)(call));                                              \
        if (raised) printf("observe %s: raises %#lx\n", what, raised);          \
        else printf("observe %s: %#lx\n", what, r_);                            \
    } while (0)

// ------------------------------------------------------- the relative name

static const WCHAR *const names[] = {L"C:\\Windows\\win.ini", L"win.ini", L"sub\\win.ini", L"..\\win.ini", L"\\\\.\\NUL", L"", NULL};
static const char *const labels[] = {"absolute", "relative", "below", "above", "device", "empty", "null"};

typedef LONG(NTAPI *Converts)(const WCHAR *, STRING16 *, WCHAR **, void *);

static void relative_names(void) {
    static const char *const functions[] = {"RtlDosPathNameToNtPathName_U_WithStatus", "RtlDosPathNameToRelativeNtPathName_U_WithStatus"};
    GET(RtlReleaseRelativeName); GET(RtlFreeUnicodeString);
    SetCurrentDirectoryW(L"C:\\Windows");
    for (int f = 0; f < 2; f++) {
        Converts convert = (Converts)nt(functions[f]);
        for (size_t i = 0; i < sizeof names / sizeof *names; i++) {
            union { RelativeName r; BYTE bytes[96]; } u;
            STRING16 path;
            WCHAR *part = (WCHAR *)(ULONG_PTR)0x1234;
            memset(&u, 0xCC, sizeof u), memset(&path, 0xCC, sizeof path);
            LONG st = convert(names[i], &path, &part, &u);
            int written = sizeof u;
            while (written && u.bytes[written - 1] == 0xCC) written--;
            printf("observe %s %s: %#lx, writes %d of a structure of %d;", f ? "relative" : "plain", labels[i], st, written, (int)sizeof(RelativeName));
            printf(" path %s, part %s;", path.Length == 0xCCCC ? "untouched" : path.Length ? "set" : "empty",
                   part == (WCHAR *)(ULONG_PTR)0x1234 ? "untouched" : part ? "set" : "null");
            if (written)
                printf(" name %d of %d units%s, directory %s, count %s", u.r.name.Length / 2, st ? 0 : path.Length / 2,
                       !st && u.r.name.Buffer && u.r.name.Buffer >= path.Buffer && u.r.name.Buffer <= path.Buffer + path.Length / 2 ? " in the path" : "",
                       u.r.directory ? "set" : "null", u.r.count ? "set" : "null");
            printf("\n");
            if (!st) {
                if (written && f) RtlReleaseRelativeName(&u);
                RtlFreeUnicodeString(&path);
            }
        }
    }
}

// ------------------------------------------------------- what a bad pointer leaves

static int blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    int n = 0;
    HeapLock(GetProcessHeap());
    while (HeapWalk(GetProcessHeap(), &e)) n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    HeapUnlock(GetProcessHeap());
    return n;
}

/// The regions of private memory: an environment has one of its own.
static int regions(void) {
    MEMORY_BASIC_INFORMATION m;
    int n = 0;
    for (BYTE *at = NULL; VirtualQuery(at, &m, sizeof m); at = (BYTE *)m.BaseAddress + m.RegionSize) n += m.State != MEM_FREE && m.Type == MEM_PRIVATE;
    return n;
}

#define LEAVES(what, call)                                                                              \
    do {                                                                                                \
        for (int i_ = 0; i_ < 8; i_++) GUARD(call);                                                     \
        int b_ = blocks(), r_ = regions();                                                              \
        for (int i_ = 0; i_ < 64; i_++) GUARD(call);                                                    \
        int more_ = blocks() - b_, pages_ = regions() - r_;                                             \
        printf("observe a bad %s: raises %#lx, 64 leave %s%s\n", what, raised, more_ >= 48 ? "blocks" : "no block", \
               pages_ >= 48 ? " and pages" : "");                                                        \
    } while (0)

static void leaves(void) {
    GET(RtlDosPathNameToNtPathName_U_WithStatus); GET(RtlDosPathNameToRelativeNtPathName_U_WithStatus);
    GET(RtlCreateEnvironment); GET(RtlCreateProcessParametersEx); GET(LdrAddDllDirectory); GET(RtlGetFullPathName_UstrEx);
    void *bad = no_page(), *made = NULL;
    STRING16 path, file, bad_text = {8, 16, bad}, small = {0, 4, (WCHAR[2]){0}}, dynamic, *which;
    SIZE_T n;
    BOOLEAN invalid;
    ULONG type;
    set(&path, L"C:\\Windows"), set(&file, L"C:\\Windows\\win.ini");
    LEAVES("RtlDosPathNameToNtPathName_U path", RtlDosPathNameToNtPathName_U_WithStatus(L"C:\\Windows", bad, NULL, NULL));
    LEAVES("RtlDosPathNameToNtPathName_U part", RtlDosPathNameToNtPathName_U_WithStatus(L"C:\\Windows", &dynamic, bad, NULL));
    LEAVES("RtlDosPathNameToNtPathName_U relative", RtlDosPathNameToNtPathName_U_WithStatus(L"C:\\Windows", &dynamic, NULL, bad));
    LEAVES("RtlDosPathNameToRelativeNtPathName_U relative", RtlDosPathNameToRelativeNtPathName_U_WithStatus(L"C:\\Windows", &dynamic, NULL, bad));
    LEAVES("RtlCreateEnvironment out", RtlCreateEnvironment(TRUE, bad));
    LEAVES("RtlCreateProcessParametersEx out", RtlCreateProcessParametersEx(bad, &file, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0));
    LEAVES("RtlCreateProcessParametersEx title", RtlCreateProcessParametersEx(&made, &file, NULL, NULL, NULL, NULL, &bad_text, NULL, NULL, NULL, 0));
    LEAVES("LdrAddDllDirectory cookie", LdrAddDllDirectory(&path, bad));
    LEAVES("RtlGetFullPathName_UstrEx dynamic", RtlGetFullPathName_UstrEx(&file, &small, bad, &which, &n, &invalid, &type, &n));
    LEAVES("RtlGetFullPathName_UstrEx which", RtlGetFullPathName_UstrEx(&file, &small, &dynamic, (STRING16 **)bad, &n, &invalid, &type, &n));
    LEAVES("RtlGetFullPathName_UstrEx part", RtlGetFullPathName_UstrEx(&file, &small, &dynamic, &which, bad, &invalid, &type, &n));
}

// ------------------------------------------------------- how far a name is read

/// `text` without its end, so that the next unit is on a page without access.
static WCHAR *at_the_end(const WCHAR *text) {
    static BYTE *two;
    DWORD old;
    if (!two) two = VirtualAlloc(NULL, 8192, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE), VirtualProtect(two + 4096, 4096, PAGE_NOACCESS, &old);
    WCHAR *at = (WCHAR *)(two + 4096) - wcslen(text);
    memcpy(at, text, 2 * wcslen(text));
    return at;
}

static void reads(void) {
    GET(RtlDetermineDosPathNameType_U); GET(RtlGetFullPathName_U);
    static const WCHAR *const starts[] = {L"a", L"\\", L"\\\\", L"\\\\?", L"\\\\.", L"\\\\?\\", L"\\\\.\\", L"\\\\a", L"C", L"C:", L"C:a", L"C:\\", L"ab"};
    WCHAR out[300];
    for (size_t i = 0; i < sizeof starts / sizeof *starts; i++) {
        char what[80];
        sprintf(what, "type of a name that is only %ls", starts[i]);
        SEE(what, RtlDetermineDosPathNameType_U(at_the_end(starts[i])));
    }
    SEE("full path of a name without an end", RtlGetFullPathName_U(at_the_end(L"C:\\Windows"), sizeof out, out, NULL));
}

// ------------------------------------------------------- the answer in the argument

static void show(const char *what, LONG st, const WCHAR *text, size_t units) {
    printf("observe %s: %#lx \"%.*ls\"\n", what, st, (int)units, text);
}

static void in_place(void) {
    GET(RtlGetFullPathName_U); GET(RtlQueryEnvironmentVariable); GET(RtlExpandEnvironmentStrings_U); GET(RtlSetEnvironmentVariable);
    WCHAR b[128];
    SIZE_T n = 0;
    ULONG un = 0;
    SetCurrentDirectoryW(L"C:\\Windows");
    SetEnvironmentVariableW(L"m11place", L"a longer value");
    wcscpy(b, L"C:\\Windows\\..\\Users\\.");
    ULONG r = RtlGetFullPathName_U(b, sizeof b, b, NULL);
    show("a full path in its name's buffer", r, b, wcslen(b));
    wcscpy(b, L"win.ini");
    r = RtlGetFullPathName_U(b, sizeof b, b, NULL);
    show("a longer one", r, b, wcslen(b));
    wcscpy(b, L"m11place");
    LONG st = RtlQueryEnvironmentVariable(NULL, b, 8, b, 128, &n);
    show("a value in its name's buffer", st, b, n);
    wcscpy(b, L"<%m11place%><%m11place%>");
    STRING16 from, to = {0, sizeof b, b};
    set(&from, b);
    st = RtlExpandEnvironmentStrings_U(NULL, &from, &to, &un);
    b[127] = 0;
    show("an expansion in its source's buffer", st, b, wcslen(b) > 60 ? 60 : wcslen(b));
    // A block of the program's own whose variable is set to a part of itself.
    GET(RtlCreateEnvironment);
    void *block = NULL;
    STRING16 name, value;
    RtlCreateEnvironment(FALSE, &block);
    set(&name, L"m11own"), set(&value, L"0123456789");
    RtlSetEnvironmentVariable(&block, &name, &value);
    value.Buffer = (WCHAR *)block + 7 + 3, value.Length = 10, value.MaximumLength = 10;
    st = RtlSetEnvironmentVariable(&block, &name, &value);
    n = 0;
    RtlQueryEnvironmentVariable(block, L"m11own", 6, b, 128, &n);
    show("a value set from its own block", st, b, n);
}

// ------------------------------------------------------- environments of the program's own

static void environments(void) {
    GET(RtlSetEnvironmentVariable); GET(RtlQueryEnvironmentVariable);
    static const struct { const WCHAR *name, *value; } sets[] = {{L"", L"v"}, {L"=C:", L"C:\\Windows"}, {L"a=b", L"v"}, {L"m11x", L""}, {L"m11x", NULL}, {L"m11none", NULL}};
    static const char *const what[] = {"an empty name", "a name that begins with =", "a name with = in it", "an empty value", "no value", "no value for a name that is not there"};
    for (size_t i = 0; i < sizeof sets / sizeof *sets; i++) {
        STRING16 name, value;
        WCHAR b[64];
        SIZE_T n = 77;
        set(&name, sets[i].name);
        if (sets[i].value) set(&value, sets[i].value);
        LONG st = RtlSetEnvironmentVariable(NULL, &name, sets[i].value ? &value : NULL);
        LONG q = RtlQueryEnvironmentVariable(NULL, sets[i].name, name.Length / 2, b, 64, &n);
        printf("observe setting %s: %#lx, then the query: %#lx, %d units\n", what[i], st, q, (int)n);
    }
    // The length for a buffer that is too small, or none.
    SIZE_T n = 0;
    WCHAR b[8] = L"#######";
    SetEnvironmentVariableW(L"m11long", L"0123456789");
    LONG st = RtlQueryEnvironmentVariable(NULL, L"m11long", 7, b, 5, &n);
    printf("observe a value for a short buffer: %#lx, %d units, the buffer %s\n", st, (int)n, b[0] == L'#' ? "untouched" : "written");
    st = RtlQueryEnvironmentVariable(NULL, L"m11long", 7, NULL, 0, &n);
    printf("observe a value for no buffer: %#lx, %d units\n", st, (int)n);
    WCHAR exact[11] = L"##########";
    st = RtlQueryEnvironmentVariable(NULL, L"m11long", 7, exact, 10, &n);
    printf("observe a value for a buffer without room for its end: %#lx, %d units, \"%.10ls\"\n", st, (int)n, exact);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    relative_names();
    reads();
    in_place();
    environments();
    leaves();
    printf("done failures=%d\n", failures);
    return 0;
}
