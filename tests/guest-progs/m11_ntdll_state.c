// level: crt
// cflags: -fms-extensions
//
// M11, D1426, self-checking (D49, oracle = no): the state of the process that
// ntdll keeps (current directory, environment, parameters, heaps) when threads
// change it at once, and when a pointer of the program's faults.
//
// With the argument `own`: what Windows itself does not pass (native runs
// 52263261089 and 52278967522). It writes a variable's value while it holds the
// PEB's lock, and blocks stay when the pointer for them is bad.
#include "m11_ntdll_parts.h"

/// GUARD, for a call whose frames are to be unwound, which 32-bit GUARD does not do.
#ifdef _WIN64
#define CAUGHT(statement) GUARD(statement)
#else
#include "seh32.h"
#define CAUGHT(statement)                                                       \
    do {                                                                        \
        struct frame32 frame_;                                                  \
        if (GUARD32(frame_)) statement;                                         \
        unguard32(&frame_);                                                     \
        raised = frame_.code;                                                   \
    } while (0)
#endif

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;

#define NT(ret, name, ...) typedef ret(NTAPI *name##_t)(__VA_ARGS__)
NT(ULONG, RtlGetFullPathName_U, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NT(ULONG, RtlGetCurrentDirectory_U, ULONG, WCHAR *);
NT(ULONG, RtlTryAcquirePebLock, void);
NT(void, RtlReleasePebLock, void);
NT(LONG, RtlQueryEnvironmentVariable, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlQueryEnvironmentVariable_U, void *, STRING16 *, STRING16 *);
NT(LONG, RtlExpandEnvironmentStrings_U, void *, STRING16 *, STRING16 *, ULONG *);
NT(LONG, RtlCreateProcessParametersEx, void **, STRING16 *, STRING16 *, STRING16 *, STRING16 *, void *, STRING16 *,
   STRING16 *, STRING16 *, STRING16 *, ULONG);
NT(LONG, RtlCreateEnvironment, BOOLEAN, void **);
NT(BOOLEAN, RtlValidateProcessHeaps, void);
NT(LONG, RtlDosPathNameToNtPathName_U_WithStatus, const WCHAR *, STRING16 *, WCHAR **, void *);
NT(ULONG, RtlDetermineDosPathNameType_U, const WCHAR *);
NT(LONG, RtlGetFullPathName_UstrEx, STRING16 *, STRING16 *, STRING16 *, STRING16 **, SIZE_T *, BOOLEAN *, ULONG *, SIZE_T *);
NT(LONG, LdrAddDllDirectory, STRING16 *, void **);
NT(void, RtlFreeUnicodeString, STRING16 *);
#define GET(name) name##_t name = (name##_t)nt(#name)

static void set(STRING16 *s, WCHAR *text) {
    s->Buffer = text, s->Length = (USHORT)(2 * wcslen(text)), s->MaximumLength = s->Length + 2;
}

// ------------------------------------------------------- the current directory

/// Two directories, one with a short and one with a long name, and the paths of
/// the file `x` in them.
static WCHAR dirs[2][MAX_PATH], files[2][MAX_PATH];
static volatile LONG over;

static void make_dirs(void) {
    WCHAR temp[MAX_PATH];
    GetTempPathW(MAX_PATH, temp);
    swprintf(dirs[0], MAX_PATH, L"%lss%lu", temp, GetCurrentProcessId());
    swprintf(dirs[1], MAX_PATH, L"%lsa-directory-with-a-longer-name-and-more-of-it-and-more-of-it-and-more-of-it-%lu", temp, GetCurrentProcessId());
    for (int i = 0; i < 2; i++) {
        CreateDirectoryW(dirs[i], NULL);
        // As the system itself says it.
        SetCurrentDirectoryW(dirs[i]);
        GetCurrentDirectoryW(MAX_PATH, dirs[i]);
        swprintf(files[i], MAX_PATH, L"%ls\\x", dirs[i]);
    }
}

static void remove_dirs(void) {
    SetCurrentDirectoryW(L"C:\\");
    for (int i = 0; i < 2; i++) RemoveDirectoryW(dirs[i]);
}

static DWORD WINAPI moves(void *unused) {
    (void)unused;
    for (int i = 0; !over; i++) SetCurrentDirectoryW(dirs[i & 1]);
    return 0;
}

static void full_path_race(void) {
    GET(RtlGetFullPathName_U);
    int bad = 0, seen[2] = {0};
    size_t first = 0;
    make_dirs();
    HANDLE t = start(moves, NULL);
    DWORD end = GetTickCount() + 4000;
    while (GetTickCount() < end) {
        WCHAR got[MAX_PATH] = L"";
        RtlGetFullPathName_U(L"x", sizeof got, got, NULL);
        int which = !wcscmp(got, files[0]) ? 0 : !wcscmp(got, files[1]) ? 1 : -1;
        if (which >= 0) seen[which]++;
        else if (!bad++) first = wcslen(got);
    }
    over = 1;
    ends(t, 10000);
    remove_dirs();
    SAY(!bad, "%d of %d paths are in neither directory, the first has %zu characters and not %zu or %zu", bad, bad + seen[0] + seen[1], first, wcslen(files[0]), wcslen(files[1]));
    check(!bad, "directory.full-path");
}

/// A load that finds its DLL only in the current directory, which moves between
/// two that both have it.
static void load_race(void) {
    WCHAR from[MAX_PATH], to[2][MAX_PATH];
    int missing = 0, loads = 0;
    make_dirs();
    GetSystemDirectoryW(from, MAX_PATH);
    wcscat(from, L"\\version.dll");
    for (int i = 0; i < 2; i++) {
        swprintf(to[i], MAX_PATH, L"%ls\\m11here.dll", dirs[i]);
        if (!CopyFileW(from, to[i], FALSE)) return check(FALSE, "directory.copy");
    }
    HANDLE t = start(moves, NULL);
    DWORD end = GetTickCount() + 6000;
    while (GetTickCount() < end) {
        HMODULE m = LoadLibraryW(L"m11here.dll");
        loads++;
        if (m) FreeLibrary(m);
        else missing++;
    }
    over = 1;
    ends(t, 10000);
    for (int i = 0; i < 2; i++) DeleteFileW(to[i]);
    remove_dirs();
    SAY(!missing, "%d of %d loads found no DLL", missing, loads);
    check(!missing, "directory.load");
}

// ------------------------------------------------------- the PEB's lock

static DWORD WINAPI tries_lock(void *got) {
    GET(RtlTryAcquirePebLock);
    GET(RtlReleasePebLock);
    if ((*(ULONG *)got = RtlTryAcquirePebLock() & 0xFF)) RtlReleasePebLock();
    return 0;
}

/// Can another thread take the PEB's lock?
static BOOL lock_is_free(void) {
    ULONG got = 0;
    HANDLE t = start(tries_lock, &got);
    ends(t, 10000);
    CloseHandle(t);
    return got;
}

#define AFTER(statement, what)                                                  \
    do {                                                                        \
        CAUGHT(statement);                                                      \
        check(lock_is_free(), what);                                            \
    } while (0)

/// A call whose pointer is bad and whose exception the program answers does not
/// keep the PEB's lock.
static void faults_directory(void) {
    GET(RtlGetCurrentDirectory_U);
    AFTER(RtlGetCurrentDirectory_U(400, no_page()), "fault.current-directory");
}

static WCHAR variable[] = L"m11state";

static void faults_query(void) {
    GET(RtlQueryEnvironmentVariable);
    WCHAR value[8];
    SIZE_T n = 0;
    SetEnvironmentVariableW(variable, L"value");
    AFTER(RtlQueryEnvironmentVariable(NULL, no_page(), 8, value, 8, &n), "fault.query-name");
}

static void faults_query_value(void) {
    GET(RtlQueryEnvironmentVariable);
    SIZE_T n = 0;
    SetEnvironmentVariableW(variable, L"value");
    AFTER(RtlQueryEnvironmentVariable(NULL, variable, 8, no_page(), 8, &n), "fault.query-value");
}

static void faults_query_counted(void) {
    GET(RtlQueryEnvironmentVariable_U);
    STRING16 name, value = {0, 16, no_page()};
    set(&name, variable);
    SetEnvironmentVariableW(variable, L"value");
    AFTER(RtlQueryEnvironmentVariable_U(NULL, &name, &value), "fault.query-counted");
}

static void faults_expand(void) {
    GET(RtlExpandEnvironmentStrings_U);
    STRING16 source;
    WCHAR text[] = L"%m11state%";
    ULONG n;
    set(&source, text);
    AFTER(RtlExpandEnvironmentStrings_U(NULL, &source, no_page(), &n), "fault.expand");
}

static void faults_parameters(void) {
    GET(RtlCreateProcessParametersEx);
    STRING16 image, bad = {200, 200, no_page()};
    void *made;
    WCHAR text[] = L"C:\\x.exe";
    set(&image, text);
    AFTER(RtlCreateProcessParametersEx(&made, &image, NULL, NULL, &bad, NULL, NULL, NULL, NULL, NULL, 0), "fault.parameters");
}

/// The handler of a fault in the program's buffer waits for a thread that wants
/// the state too.
static HANDLE other;
static BOOL other_ended;

static DWORD WINAPI wants_state(void *unused) {
    WCHAR v[64];
    (void)unused;
    GetEnvironmentVariableW(L"SystemRoot", v, 64);
    GetFullPathNameW(L"x", 64, v, NULL);
    GetCurrentDirectoryW(64, v);
    return 0;
}

static void asks_other(void) {
    other = start(wants_state, NULL);
    other_ended = ends(other, 3000);
}

static void handler_directory(void) {
    GET(RtlGetCurrentDirectory_U);
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    arm(p, PAGE_NOACCESS, asks_other);
    RtlGetCurrentDirectory_U(4096, (WCHAR *)p);
    BOOL ok = faults == 1 && other_ended && p[2] == ':';
    SAY(ok, "faults %d the other thread ends %d", faults, other_ended);
    check(ok, "handler.current-directory");
}

static void handler_query(void) {
    GET(RtlQueryEnvironmentVariable);
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    SIZE_T n = 0;
    SetEnvironmentVariableW(variable, L"value");
    arm(p, PAGE_NOACCESS, asks_other);
    LONG s = RtlQueryEnvironmentVariable(NULL, variable, 8, (WCHAR *)p, 2048, &n);
    BOOL ok = faults == 1 && other_ended && !s && n == 5 && !wcscmp((WCHAR *)p, L"value");
    SAY(ok, "faults %d the other thread ends %d status %#lx", faults, other_ended, s);
    check(ok, "handler.query-value");
}

// ------------------------------------------------------- the heap's lock

/// A thread that needs memory waits for the heap that another one holds. It does
/// not hold the state of the process meanwhile: the holder may need that.
static WCHAR long_name[5000];
static HANDLE begun;

static DWORD WINAPI queries_long(void *unused) {
    WCHAR v[8];
    (void)unused;
    SetEvent(begun);
    GetEnvironmentVariableW(long_name, v, 8);
    return 0;
}

static DWORD WINAPI holds_heap(void *unused) {
    (void)unused;
    HeapLock(GetProcessHeap());
    HANDLE t = start(queries_long, NULL);
    WaitForSingleObject(begun, 5000);
    Sleep(300);
    wants_state(NULL);
    HeapUnlock(GetProcessHeap());
    return !ends(t, 10000);
}

static void heap_then_state(void) {
    begun = event(TRUE);
    for (int i = 0; i < 4999; i++) long_name[i] = L'n';
    BOOL ok = ends(start(holds_heap, NULL), 10000);
    SAY(ok, "the thread that holds the heap waits for one that waits for the heap");
    check(ok, "heap.lock-then-state");
}

// ------------------------------------------------------- the heaps

static volatile LONG made;

static DWORD WINAPI makes_heaps(void *unused) {
    (void)unused;
    while (!over) {
        HANDLE h = HeapCreate(0, 0, 0);
        if (h) HeapAlloc(h, 0, 100), HeapDestroy(h), InterlockedIncrement(&made);
    }
    return 0;
}

static void validates_heaps(void) {
    GET(RtlValidateProcessHeaps);
    int bad = 0, n = 0;
    HANDLE t[2];
    for (int i = 0; i < 2; i++) t[i] = start(makes_heaps, NULL);
    DWORD end = GetTickCount() + 4000;
    for (; GetTickCount() < end; n++) bad += !RtlValidateProcessHeaps();
    over = 1;
    WaitForMultipleObjects(2, t, TRUE, 10000);
    BOOL ok = !bad && made > 10;
    SAY(ok, "%d of %d answers are FALSE, %ld heaps made", bad, n, made);
    check(ok, "heaps.validate");
}

static void many_heaps(void) {
    static HANDLE h[300], list[400];
    int missing = 0, unlisted = 0;
    DWORD before = GetProcessHeaps(0, NULL);
    for (int i = 0; i < 300; i++) missing += !(h[i] = HeapCreate(0, 0, 0));
    DWORD n = GetProcessHeaps(400, list);
    for (int i = 0; i < 300; i++) {
        BOOL there = FALSE;
        for (DWORD k = 0; k < n && k < 400; k++) there |= list[k] == h[i];
        unlisted += !there;
    }
    for (int i = 0; i < 300; i++) if (h[i]) HeapDestroy(h[i]);
    BOOL ok = !missing && !unlisted && n == before + 300 && GetProcessHeaps(0, NULL) == before;
    SAY(ok, "%d of 300 not made, %d not listed", missing, unlisted);
    check(ok, "heaps.many");
}

// ------------------------------------------------------- what is written and read

/// An RTL_RELATIVE_NAME_U is written whole and nothing after it.
static void relative_name(void) {
    static const char *const functions[] = {"RtlDosPathNameToNtPathName_U_WithStatus", "RtlDosPathNameToRelativeNtPathName_U_WithStatus"};
    static const WCHAR *const names[] = {L"C:\\Windows\\win.ini", L"win.ini", L""};
    GET(RtlFreeUnicodeString);
    for (int f = 0; f < 2; f++) {
        RtlDosPathNameToNtPathName_U_WithStatus_t convert = (RtlDosPathNameToNtPathName_U_WithStatus_t)nt(functions[f]);
        for (int i = 0; i < 3; i++) {
            BYTE bytes[96];
            STRING16 path = {0};
            WCHAR *part = (WCHAR *)bytes;
            memset(bytes, 0xCC, sizeof bytes);
            LONG s = convert(names[i], &path, &part, bytes);
            int written = sizeof bytes, wanted = i == 2 ? 0 : sizeof(STRING16) + 2 * sizeof(void *);
            while (written && bytes[written - 1] == 0xCC) written--;
            BOOL ok = written == wanted && (i == 2 ? s == (LONG)0xC0000033 && !part && !path.Buffer : !s && part && !wcscmp(part, L"win.ini"));
            SAY(ok, "%s, name %d: %#lx, %d bytes written, not %d", functions[f], i, s, written, wanted);
            check(ok, f ? "path.relative" : "path.plain");
            if (!s) RtlFreeUnicodeString(&path);
        }
    }
}

/// `text` without its end, so that what follows it is on a page without access.
static WCHAR *at_the_end(const WCHAR *text) {
    static BYTE *two;
    DWORD old;
    if (!two) two = VirtualAlloc(NULL, 8192, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE), VirtualProtect(two + 4096, 4096, PAGE_NOACCESS, &old);
    WCHAR *at = (WCHAR *)(two + 4096) - wcslen(text);
    memcpy(at, text, 2 * wcslen(text));
    return at;
}

/// A path's type is known from its first characters, and no more are read.
static void path_type(void) {
    GET(RtlDetermineDosPathNameType_U);
    static const struct { const WCHAR *start; ULONG type; } starts[] = {
        {L"\\\\?\\", 6}, {L"\\\\.\\", 6}, {L"\\\\a", 1}, {L"C:a", 3}, {L"C:\\", 2}, {L"ab", 5}, {L"\\a", 4},
    };
    for (size_t i = 0; i < ARRAYSIZE(starts); i++) {
        ULONG type = 77;
        GUARD(type = RtlDetermineDosPathNameType_U(at_the_end(starts[i].start)));
        SAY(!raised && type == starts[i].type, "%ls: raises %#lx, type %lu", starts[i].start, raised, type);
        check(!raised && type == starts[i].type, "path.type");
    }
}

/// The length that a buffer needs has the end in it, the length of a value not.
static void value_lengths(void) {
    GET(RtlQueryEnvironmentVariable);
    static const struct { SIZE_T room; LONG status; SIZE_T n; } sizes[] = {
        {0, 0xC0000023, 11}, {5, 0xC0000023, 11}, {10, 0xC0000023, 11}, {11, 0, 10}, {12, 0, 10},
    };
    SetEnvironmentVariableW(variable, L"0123456789");
    for (size_t i = 0; i < ARRAYSIZE(sizes); i++) {
        WCHAR b[13] = L"############";
        SIZE_T n = 77;
        LONG s = RtlQueryEnvironmentVariable(NULL, variable, 8, sizes[i].room ? b : NULL, sizes[i].room, &n);
        BOOL ok = s == sizes[i].status && n == sizes[i].n && (s ? !sizes[i].room || !b[0] : !wcscmp(b, L"0123456789"));
        SAY(ok, "room for %d: %#lx, %d units", (int)sizes[i].room, s, (int)n);
        check(ok, "value.length");
    }
}

// ------------------------------------------------------- answers (native run 52290304004)

NT(LONG, RtlEnumProcessHeaps, LONG(NTAPI *)(HANDLE, void *), void *);
NT(LONG, RtlSetEnvironmentVar, void **, const WCHAR *, SIZE_T, const WCHAR *, SIZE_T);
NT(LONG, RtlExpandEnvironmentStrings, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NT(LONG, RtlCreateEnvironmentEx, const void *, void **, ULONG);
NT(LONG, RtlDestroyEnvironment, void *);
NT(ULONG, RtlDosSearchPath_U, const WCHAR *, const WCHAR *, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NT(LONG, RtlDosSearchPath_Ustr, ULONG, STRING16 *, STRING16 *, STRING16 *, STRING16 *, STRING16 *, STRING16 **, SIZE_T *, SIZE_T *);
NT(LONG, RtlNtPathNameToDosPathName, ULONG, void *, ULONG *, WCHAR **);
NT(LONG, RtlIsApiSetImplemented, const char *);
NT(LONG, RtlGetFullPathName_UEx, const WCHAR *, ULONG, WCHAR *, WCHAR **, ULONG *);
NT(LONG, LdrSetDllDirectory, STRING16 *);

/// The kind of heap `h`, and what a set of it to `to` answers.
static BOOL kind_is(HANDLE h, ULONG kind) {
    ULONG got = 77;
    return HeapQueryInformation(h, HeapCompatibilityInformation, &got, sizeof got, NULL) && got == kind;
}
static BOOL sets_kind(HANDLE h, ULONG to) { return HeapSetInformation(h, HeapCompatibilityInformation, &to, sizeof to); }

static LONG NTAPI answers_at(HANDLE h, void *left) {
    (void)h;
    return --*(int *)left ? 0 : (LONG)0x80000005;
}

static void answers_heap(void) {
    ULONG ends = 77;
    check(HeapQueryInformation(NULL, HeapEnableTerminationOnCorruption, &ends, sizeof ends, NULL) == FALSE || ends == 1, "heap.ends-on-corruption");
    HANDLE h = HeapCreate(0, 0, 0), alone = HeapCreate(HEAP_NO_SERIALIZE, 0, 0), fixed = HeapCreate(0, 0, 0x10000);
    check(kind_is(GetProcessHeap(), 2) && kind_is(h, 0) && kind_is(alone, 0) && kind_is(fixed, 0), "heap.kind-new");
    check(sets_kind(h, 2) && kind_is(h, 2) && sets_kind(h, 2), "heap.kind-set");
    check(!sets_kind(h, 0) && !sets_kind(h, 1) && !sets_kind(h, 3) && kind_is(h, 2), "heap.kind-other");
    check(!sets_kind(alone, 2) && !sets_kind(fixed, 2) && kind_is(alone, 0) && kind_is(fixed, 0), "heap.kind-never");
    GET(RtlEnumProcessHeaps);
    int left = 2;
    LONG s = RtlEnumProcessHeaps(answers_at, &left);
    SAY(s == (LONG)0x80000005 && !left, "%#lx with %d left", s, left);
    check(s == (LONG)0x80000005 && !left, "heap.enumeration-ends");
}

static void answers_environment(void) {
    GET(RtlQueryEnvironmentVariable_U); GET(RtlSetEnvironmentVar); GET(RtlExpandEnvironmentStrings);
    GET(RtlExpandEnvironmentStrings_U); GET(RtlCreateEnvironmentEx); GET(RtlDestroyEnvironment);
    SetEnvironmentVariableW(L"m11state", L"0123456789");
    for (USHORT room = 0; room < 26; room++) {
        WCHAR b[14] = L"#############";
        STRING16 name, value = {77, room, b};
        set(&name, variable);
        LONG s = RtlQueryEnvironmentVariable_U(NULL, &name, &value);
        BOOL ok = value.Length == 20 && (room < 22 ? s == (LONG)0xC0000023 && (room < 2 ? b[0] == '#' : !b[0]) : !s && !wcscmp(b, L"0123456789"));
        SAY(ok, "room for %u bytes: %#lx, length %u", room, s, value.Length);
        check(ok, "value.counted");
    }
    STRING16 name, value = {77, 20, (WCHAR[10]){0}};
    set(&name, L"m11none");
    check(RtlQueryEnvironmentVariable_U(NULL, &name, &value) == (LONG)0xC0000100 && !value.Length, "value.none");

    // Nothing of a value that does not fit whole, and nothing after it.
    static const struct { SIZE_T room; const WCHAR *there; } rooms[] = {
        {1, L""}, {2, L"<"}, {5, L"<"}, {11, L"<"}, {12, L"<0123456789"}, {13, L"<0123456789>"},
    };
    for (size_t i = 0; i < ARRAYSIZE(rooms); i++) {
        WCHAR b[16] = L"###############", c[16] = L"###############";
        SIZE_T n = 77;
        ULONG un = 77;
        STRING16 from, to = {77, (USHORT)(2 * rooms[i].room), c};
        LONG wanted = rooms[i].room > 12 ? 0 : (LONG)0xC0000023;
        LONG s = RtlExpandEnvironmentStrings(NULL, L"<%m11state%>", 12, b, rooms[i].room, &n);
        BOOL ok = s == wanted && n == 13 && !wcscmp(b, rooms[i].there);
        set(&from, L"<%m11state%>");
        s = RtlExpandEnvironmentStrings_U(NULL, &from, &to, &un);
        ok = ok && s == wanted && un == 26 && to.Length == (wanted ? 77 : 24) && !wcscmp(c, rooms[i].there);
        SAY(ok, "room for %d: %#lx, \"%ls\", \"%ls\"", (int)rooms[i].room, s, b, c);
        check(ok, "expand.part");
    }

    check(RtlSetEnvironmentVar(NULL, L"m11end", 6, L"a\0b", 3) == (LONG)0xC000000D && !GetEnvironmentVariableW(L"m11end", NULL, 0), "set.end-inside");
    SetEnvironmentVariableW(L"m11up", L"a"), SetEnvironmentVariableW(L"M11UP", L"b");
    WCHAR *all = GetEnvironmentStringsW();
    int kept = 0;
    for (WCHAR *at = all; *at; at += wcslen(at) + 1) kept += !wcscmp(at, L"m11up=b");
    check(kept == 1, "set.name-kept");
    FreeEnvironmentStringsW(all);

    // With a source, and without.
    static const LONG made[][2] = {
        {0, 0}, {0, 0xC0000030}, {0xC00000F1, 0xC00000F1}, {0, 0xC0000030}, {0xC0000030, 0}, {0xC00000F1, 0xC00000F1}, {0xC00000F1, 0xC00000F1}, {0xC00000F1, 0xC00000F1}, {0xC00000F1, 0xC00000F1},
    };
    for (ULONG flags = 0; flags < ARRAYSIZE(made); flags++)
        for (int without = 0; without < 2; without++) {
            void *e = NULL;
            LONG s = RtlCreateEnvironmentEx(without ? NULL : "a=1\0b=2\0\0\0\0\0\0\0", &e, flags);
            SAY(s == made[flags][without], "flags %lu %s: %#lx", flags, without ? "without a source" : "with one", s);
            check(s == made[flags][without] && !e == !!s, "create.flags");
            if (e) RtlDestroyEnvironment(e);
        }
}

static void answers_paths(void) {
    GET(RtlGetFullPathName_UstrEx); GET(RtlDosSearchPath_U); GET(RtlDosSearchPath_Ustr);
    GET(RtlNtPathNameToDosPathName); GET(RtlIsApiSetImplemented);
    SetCurrentDirectoryW(L"C:\\Windows");
    // Windows has the file; a new prefix may not.
    CloseHandle(CreateFileW(L"win.ini", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_ALWAYS, 0, NULL));
    static const struct { const WCHAR *name; LONG status; ULONG type; int needs, prefix; } names[] = {
        {L"win.ini", 0, 5, 36, 11}, {L"C:\\", 0, 2, 6, 0}, {L"NUL", 0, 0, 14, 0}, {L"", 0xC0000033, 0, 0, 0}, {L" ", 0xC0000033, 0, 0, 0},
    };
    for (size_t i = 0; i < ARRAYSIZE(names); i++)
        for (int room = 0; room < 3; room++) {
            // Neither string, a short one, one with room.
            STRING16 name, fixed = {77, room == 2 ? 80 : 4, (WCHAR[40]){0}}, *used;
            SIZE_T prefix = 77, needs = 77;
            BOOLEAN invalid = 77;
            ULONG type = 77;
            set(&name, (WCHAR *)names[i].name);
            LONG s = RtlGetFullPathName_UstrEx(&name, room ? &fixed : NULL, NULL, &used, &prefix, &invalid, &type, &needs);
            BOOL full = !names[i].status, fits = full && room == 2;
            BOOL ok = s == (fits ? 0 : full ? (LONG)0xC0000023 : names[i].status) && prefix == (SIZE_T)(fits ? names[i].prefix : 0) && !invalid &&
                      type == names[i].type && needs == (SIZE_T)(fits || !full ? 0 : names[i].needs + 2 * room);
            SAY(ok, "\"%ls\", string %d: %#lx, prefix %d, invalid %d, type %lu, needs %d", names[i].name, room, s, (int)prefix, invalid, type, (int)needs);
            check(ok, "path.answers");
        }

    // The answer goes to the last argument; a status is given back.
    GET(RtlGetFullPathName_UEx); GET(RtlGetFullPathName_U);
    WCHAR b[40];
    ULONG needs = 77;
    check(!RtlGetFullPathName_UEx(L"win.ini", sizeof b, b, NULL, &needs) && needs == 36, "path.ex");
    check(RtlGetFullPathName_UEx(L" ", sizeof b, b, NULL, &needs) == (LONG)0xC0000033 && !needs, "path.ex-none");
    // A short buffer is no error: the size needed has the end in it, and the text is
    // empty (native run 52300446164).
    b[0] = L'#', needs = 77;
    check(!RtlGetFullPathName_UEx(L"win.ini", 20, b, NULL, &needs) && needs == 38 && !b[0], "path.ex-short");
    b[0] = L'#';
    check(RtlGetFullPathName_U(L"win.ini", 0, NULL, NULL) == 38 && RtlGetFullPathName_U(L"win.ini", 2, b, NULL) == 38 && !b[0], "path.short");
    check(RtlGetFullPathName_U(L"C:", sizeof b, b, NULL) == 20 && !wcscmp(b, L"C:\\Windows"), "path.drive");
    check(RtlGetFullPathName_U(L"C: ", sizeof b, b, NULL) == 22 && !wcscmp(b, L"C:\\Windows\\"), "path.drive-space");

    // A device in a directory that is not there, and a name that is too long.
    GET(RtlDosPathNameToNtPathName_U_WithStatus); GET(RtlFreeUnicodeString);
    static WCHAR many[32767];
    for (int i = 0; i < 32766; i++) many[i] = i % 100 == 99 ? L'\\' : L'a';
    STRING16 name, nt_path = {0}, fixed = {0, sizeof b, b}, *used;
    BOOLEAN invalid = 77;
    ULONG type = 77;
    set(&name, (WCHAR *)L"C:\\m11-not-there\\nul");
    check(RtlGetFullPathName_UstrEx(&name, &fixed, NULL, &used, NULL, &invalid, &type, NULL) == (LONG)0xC0000033 && invalid == 1 && !type, "path.device-nowhere");
    check(RtlDosPathNameToNtPathName_U_WithStatus(name.Buffer, &nt_path, NULL, NULL) == (LONG)0xC0000033, "nt-path.device-nowhere");
    check(!RtlDosPathNameToNtPathName_U_WithStatus(L"C:\\Windows\\nul", &nt_path, NULL, NULL) && nt_path.Length == 14, "nt-path.device");
    RtlFreeUnicodeString(&nt_path);
    // A file will do for its directory.
    check(!RtlDosPathNameToNtPathName_U_WithStatus(L"C:\\Windows\\win.ini\\nul", &nt_path, NULL, NULL) && nt_path.Length == 14, "nt-path.device-in-file");
    RtlFreeUnicodeString(&nt_path);
    name = (STRING16){65532, 65532, many};
    check(RtlGetFullPathName_UstrEx(&name, &fixed, NULL, &used, NULL, &invalid, &type, NULL) == (LONG)0xC0000033 && !invalid && type == 5, "path.too-long");

    // `.\` is the current directory's with 2, else the path's; an empty path is the
    // current directory for one of the functions.
    check(RtlDosSearchPath_U(L"", L"win.ini", NULL, sizeof b, b, NULL) == 36 && !_wcsicmp(b, L"C:\\Windows\\win.ini"), "search.empty-path");
    // An empty part is it for both, but not what comes after the last `;`. A `.`
    // anywhere in the name leaves the extension out of one of them.
    static const struct { const WCHAR *path, *name; ULONG n; LONG status; } finds[] = {
        {L";C:\\", L"win.ini", 36, 0}, {L"C:\\;;C:\\", L"win", 36, 0}, {L";", L"win.ini", 36, 0}, {L"C:\\;", L"win.ini", 0, 0xC000000F},
        {L"", L"win", 36, 0xC000000F}, {L"C:\\Windows", L".\\win", 0, 0}, {L"C:\\Windows", L"win", 36, 0},
    };
    for (size_t i = 0; i < ARRAYSIZE(finds); i++) {
        WCHAR c[40];
        STRING16 path, name, extension, fixed = {0, sizeof c, c}, *used;
        set(&path, (WCHAR *)finds[i].path), set(&name, (WCHAR *)finds[i].name), set(&extension, (WCHAR *)L".ini");
        wcscpy(b, L"##");
        ULONG n = RtlDosSearchPath_U(finds[i].path, finds[i].name, L".ini", sizeof b, b, NULL);
        LONG s = RtlDosSearchPath_Ustr(0, &path, &name, &extension, &fixed, NULL, &used, NULL, NULL);
        // Nothing found leaves the buffer as it was (native run 52300446164).
        BOOL ok = n == finds[i].n && s == finds[i].status && (n || !wcscmp(b, L"##"));
        SAY(ok, "\"%ls\" in \"%ls\": %lu, %#lx, first %#x", finds[i].name, finds[i].path, n, s, b[0]);
        check(ok, "search.parts");
    }
    STRING16 dir, win, two = {0, 4, b}, new = {0};
    set(&dir, (WCHAR *)L"C:\\Windows"), set(&win, (WCHAR *)L"win.ini");
    check(RtlDosSearchPath_Ustr(0, &dir, &win, NULL, &two, &new, NULL, NULL, NULL) == (LONG)0xC000000D && !new.Buffer, "search.which");
    for (ULONG flags = 0; flags < 4; flags += 2) {
        STRING16 path, name, fixed = {0, sizeof b, b}, *used;
        SIZE_T prefix = 77, needs = 77;
        set(&path, L"C:\\"), set(&name, L".\\win.ini");
        LONG s = RtlDosSearchPath_Ustr(flags, &path, &name, NULL, &fixed, NULL, &used, &prefix, &needs);
        BOOL ok = s == (flags ? 0 : (LONG)0xC000000F) && prefix == (flags ? 11u : 0u);
        SAY(ok, "flags %lu: %#lx, prefix %d", flags, s, (int)prefix);
        check(ok, "search.dot");
    }

    // An RTL_UNICODE_STRING_BUFFER.
    struct { STRING16 string; void *bytes[8]; } path = {.string = {8, sizeof b, b}};
    WCHAR *part = b + 4;
    ULONG kind = 77;
    wcscpy(b, L"\\??\\");
    path.bytes[0] = path.bytes[1] = b, path.bytes[2] = path.bytes[3] = (void *)sizeof b;
    check(RtlNtPathNameToDosPathName(0, &path, &kind, &part) == (LONG)0xC000000D && !kind && path.string.Length == 8, "dos-form.nothing");
    wcscpy(b, L"\\??\\C:\\x"), path.string.Length = 16, part = NULL;
    check(!RtlNtPathNameToDosPathName(0, &path, &kind, &part) && kind == 3 && !part && !wcscmp(b, L"C:\\x"), "dos-form.null-part");

    check(!RtlIsApiSetImplemented("api-ms-win-core-file-l1-1-0") && RtlIsApiSetImplemented("api-ms-win-core-file-l1-1-0.dll") == (LONG)0xC000000D, "api-set.dll");
}

/// The directories of the DLL search: which are refused.
static void answers_directories(void) {
    GET(LdrSetDllDirectory); GET(LdrAddDllDirectory);
    static const struct { const WCHAR *name; LONG status; } adds[] = {
        {L"C:\\Windows", 0}, {L"C:/Windows", 0}, {L"\\\\?\\C:\\Windows", 0}, {L"sub", 0xC000000D}, {L"", 0xC000000D},
        {L"\\Windows", 0xC0000034}, {L"C:\\m11-not-there", 0xC0000034},
    };
    for (size_t i = 0; i < ARRAYSIZE(adds); i++) {
        STRING16 dir;
        void *cookie = NULL;
        set(&dir, (WCHAR *)adds[i].name);
        LONG s = LdrAddDllDirectory(&dir, &cookie);
        SAY(s == adds[i].status, "\"%ls\": %#lx", adds[i].name, s);
        check(s == adds[i].status && !cookie == !!s, "directory.add");
    }
    STRING16 dir;
    set(&dir, (WCHAR *)L"C:\\Windows;C:\\");
    check(LdrSetDllDirectory(&dir) == (LONG)0xC000000D && GetDllDirectoryW(0, NULL) == 1, "directory.two");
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

/// 64 calls that raise leave nothing. The first ones may make what stays.
#define LEAVES_NOTHING(what, call)                                                                      \
    do {                                                                                                \
        for (int i_ = 0; i_ < 8; i_++) CAUGHT(call);                                                    \
        int blocks_ = blocks(), regions_ = regions(), raises_ = 0;                                      \
        for (int i_ = 0; i_ < 64; i_++) {                                                               \
            CAUGHT(call);                                                                               \
            raises_ += raised == STATUS_ACCESS_VIOLATION;                                               \
        }                                                                                               \
        blocks_ = blocks() - blocks_, regions_ = regions() - regions_;                                  \
        BOOL ok_ = raises_ == 64 && blocks_ < 48 && regions_ < 48;                                      \
        SAY(ok_, "%d of 64 raise, they leave %d blocks and %d regions", raises_, blocks_, regions_);    \
        check(ok_, "leaves." what);                                                                     \
    } while (0)

static void leaves_part(void) {
    GET(RtlDosPathNameToNtPathName_U_WithStatus); GET(RtlGetFullPathName_UstrEx);
    void *bad = no_page();
    STRING16 file, small = {0, 4, (WCHAR[2]){0}}, dynamic, *which;
    SIZE_T n;
    BOOLEAN invalid;
    ULONG type;
    set(&file, (WCHAR *)L"C:\\Windows\\win.ini");
    LEAVES_NOTHING("nt-path-part", RtlDosPathNameToNtPathName_U_WithStatus(file.Buffer, &dynamic, bad, NULL));
    LEAVES_NOTHING("full-path-which", RtlGetFullPathName_UstrEx(&file, &small, &dynamic, (STRING16 **)bad, &n, &invalid, &type, &n));
    LEAVES_NOTHING("full-path-part", RtlGetFullPathName_UstrEx(&file, &small, &dynamic, &which, bad, &invalid, &type, &n));
    LEAVES_NOTHING("full-path-type", RtlGetFullPathName_UstrEx(&file, &small, &dynamic, &which, &n, &invalid, bad, &n));
}

static void leaves_result(void) {
    GET(RtlDosPathNameToNtPathName_U_WithStatus); GET(RtlCreateEnvironment); GET(RtlCreateProcessParametersEx);
    GET(LdrAddDllDirectory); GET(RtlGetFullPathName_UstrEx);
    void *bad = no_page(), *out = NULL;
    STRING16 path, file, bad_text = {8, 16, bad}, small = {0, 4, (WCHAR[2]){0}}, dynamic, *which;
    SIZE_T n;
    BOOLEAN invalid;
    ULONG type;
    set(&path, (WCHAR *)L"C:\\Windows"), set(&file, (WCHAR *)L"C:\\Windows\\win.ini");
    LEAVES_NOTHING("nt-path", RtlDosPathNameToNtPathName_U_WithStatus(file.Buffer, bad, NULL, NULL));
    LEAVES_NOTHING("nt-path-relative", RtlDosPathNameToNtPathName_U_WithStatus(file.Buffer, &dynamic, NULL, bad));
    LEAVES_NOTHING("environment", RtlCreateEnvironment(TRUE, bad));
    LEAVES_NOTHING("parameters", RtlCreateProcessParametersEx(bad, &file, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0));
    LEAVES_NOTHING("parameters-title", RtlCreateProcessParametersEx(&out, &file, NULL, NULL, NULL, NULL, &bad_text, NULL, NULL, NULL, 0));
    LEAVES_NOTHING("dll-directory", LdrAddDllDirectory(&path, bad));
    LEAVES_NOTHING("full-path", RtlGetFullPathName_UstrEx(&file, &small, bad, &which, &n, &invalid, &type, &n));
}

int main(int argc, char **argv) {
    static const Part parts[] = {
        {"directory-full-path", full_path_race, FALSE},
        {"directory-load", load_race, FALSE},
        {"fault-directory", faults_directory, FALSE},
        {"fault-query-name", faults_query, FALSE},
        {"fault-query-value", faults_query_value, FALSE},
        {"fault-query-counted", faults_query_counted, FALSE},
        {"fault-expand", faults_expand, FALSE},
        {"fault-parameters", faults_parameters, FALSE},
        {"handler-directory", handler_directory, FALSE},
        {"handler-query", handler_query, TRUE},
        {"heap-then-state", heap_then_state, FALSE},
        {"heaps-validate", validates_heaps, FALSE},
        {"heaps-many", many_heaps, FALSE},
        {"relative-name", relative_name, FALSE},
        {"path-type", path_type, FALSE},
        {"value-lengths", value_lengths, FALSE},
        {"answers-heap", answers_heap, FALSE},
        {"answers-environment", answers_environment, FALSE},
        {"answers-paths", answers_paths, FALSE},
        {"answers-directories", answers_directories, FALSE},
        {"leaves-part", leaves_part, FALSE},
        {"leaves-result", leaves_result, TRUE},
    };
    return run_parts(parts, ARRAYSIZE(parts), argc, argv);
}
