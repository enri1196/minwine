// level: crt
// link: version advapi32 user32 shlwapi
// cflags: -fms-extensions
//
// M11, D1446: kernelbase's activation contexts, versions, resources and languages, where
// the program's memory changes while it is read, where names are longer in UTF-8 than in
// units and where a pointer is bad. Both widths (the 32-bit program,
// m11_wow64_kernelbase_resources.c, includes this file).
//
// Asked of Windows too:
//   check X-twice     a manifest that asks for two versions of one private assembly
//   check X-answers   what the activation context functions say of odd arguments
//   check R-strings   the ids of LoadString, and its buffers
//   check R-utf8      names of resources in UTF-8, longer in bytes than in units
//   check R-answers   what the resource functions say of odd arguments
//   check V-answers   what the version functions say of odd arguments
//   check V-utf8      the lengths that VerFindFileA asks for in UTF-8
//   check U-answers   what the functions of languages and MUI strings say of odd arguments
// minwine's own:
//   check R-mui       a registry string that grows while it is read
//   check L-resources what stays allocated or open when a pointer is bad
#include "edges.h"

#include <muiload.h>
#include <shlwapi.h>

#ifdef __i386__
#define ARCH "x86"
#else
#define ARCH "amd64"
#endif

static volatile LONG stop;

// ------------------------------------------------------------ activation contexts

#define ASSEMBLY(name, version) \
    "<assemblyIdentity type=\"win32\" name=\"" name "\" version=\"" version "\" processorArchitecture=\"" ARCH "\"/>"
#define NEEDS(optional, name, version) \
    "<dependency" optional "><dependentAssembly>" ASSEMBLY(name, version) "</dependentAssembly></dependency>"
#define MANIFEST(body) \
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>" \
    "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">" body "</assembly>"
#define CAN_LACK " optional=\"yes\""

static void text_file(const WCHAR *name, const char *text) { spill(name, text, (DWORD)strlen(text)); }
static HANDLE context(const WCHAR *source, const WCHAR *directory_of) {
    ACTCTXW a = {.cbSize = sizeof a, .lpSource = source};
    if (directory_of)
        a.dwFlags = ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID, a.lpAssemblyDirectory = directory_of;
    SetLastError(777);
    return CreateActCtxW(&a);
}
static void say_context(const char *what, HANDLE h) {
    DWORD e = GetLastError();
    printf("observe X: %s: %s, error %lu\n", what, h == INVALID_HANDLE_VALUE ? "none" : "a context", e);
    fflush(stdout);
    if (h != INVALID_HANDLE_VALUE) {
        BYTE info[4000];
        SIZE_T n = 0;
        if (QueryActCtxW(0, h, NULL, ActivationContextDetailedInformation, info, sizeof info, &n))
            printf("observe X: %lu assemblies\n", ((ACTIVATION_CONTEXT_DETAILED_INFORMATION *)info)->ulAssemblyCount);
        ReleaseActCtx(h);
    }
}
static void x_twice(void) {
    text_file(L"dep.manifest", MANIFEST(ASSEMBLY("dep", "1.0.0.0")));
    text_file(L"top.manifest", MANIFEST(ASSEMBLY("top", "1.0.0.0") NEEDS("", "dep", "1.0.0.0")));
    HANDLE h = context(L"top.manifest", NULL);
    check(h != INVALID_HANDLE_VALUE, "X-twice an assembly beside the manifest");
    say_context("dep 1", h);
    // The second is not there: the first must stay.
    text_file(L"both.manifest", MANIFEST(ASSEMBLY("both", "1.0.0.0") NEEDS("", "dep", "1.0.0.0")
                                             NEEDS(CAN_LACK, "dep", "2.0.0.0")));
    say_context("dep 1, dep 2 which is optional", context(L"both.manifest", NULL));
    text_file(L"turned.manifest", MANIFEST(ASSEMBLY("turned", "1.0.0.0") NEEDS(CAN_LACK, "dep", "2.0.0.0")
                                               NEEDS("", "dep", "1.0.0.0")));
    say_context("dep 2 which is optional, dep 1", context(L"turned.manifest", NULL));
    // It asks for another version of itself, whose file would be its own.
    text_file(L"self.manifest", MANIFEST(ASSEMBLY("self", "1.0.0.0") NEEDS(CAN_LACK, "self", "2.0.0.0")));
    say_context("another version of itself which is optional", context(L"self.manifest", NULL));
    text_file(L"need.manifest", MANIFEST(ASSEMBLY("need", "1.0.0.0") NEEDS("", "dep", "2.0.0.0")));
    say_context("dep 2", context(L"need.manifest", NULL));
}

static void x_answers(void) {
    text_file(L"alone.manifest", MANIFEST(ASSEMBLY("alone", "1.0.0.0")));
    ACTCTXW a = {.cbSize = sizeof a, .lpSource = L"alone.manifest"};
#define MADE(what, change)                                    \
    do {                                                      \
        ACTCTXW b = a;                                        \
        DWORD c_ = 0;                                         \
        HANDLE h_ = INVALID_HANDLE_VALUE;                     \
        change;                                               \
        SetLastError(777);                                    \
        FAULT_CODE(c_, h_ = CreateActCtxW(&b));               \
        DWORD e_ = GetLastError();                            \
        if (c_)                                               \
            printf("X-answers %s: exception 0x%lX\n", what, c_); \
        else                                                  \
            printf("X-answers %s: %s, error %lu\n", what, h_ == INVALID_HANDLE_VALUE ? "none" : "made", e_); \
        if (h_ != INVALID_HANDLE_VALUE)                       \
            ReleaseActCtx(h_);                                \
    } while (0)
    MADE("as it is", );
    MADE("size 0", b.cbSize = 0);
    MADE("size 1", b.cbSize = 1);
    MADE("size without the module", b.cbSize = offsetof(ACTCTXW, hModule));
    MADE("size 100", b.cbSize = 100);
    MADE("size without the module, its flag", (b.cbSize = offsetof(ACTCTXW, hModule), b.dwFlags = ACTCTX_FLAG_HMODULE_VALID));
    MADE("flags 0x100", b.dwFlags = 0x100);
    MADE("source \"\"", b.lpSource = L"");
    MADE("source missing", b.lpSource = L"missing.manifest");
    MADE("source nowhere", b.lpSource = (WCHAR *)nowhere);
    MADE("directory NULL", b.dwFlags = ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID);
    MADE("directory \"\"", (b.dwFlags = ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID, b.lpAssemblyDirectory = L""));
    MADE("directory missing", (b.dwFlags = ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID, b.lpAssemblyDirectory = L"C:\\missing"));
    MADE("directory nowhere", (b.dwFlags = ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID, b.lpAssemblyDirectory = (WCHAR *)nowhere));
    MADE("language", (b.dwFlags = ACTCTX_FLAG_LANGID_VALID, b.wLangId = 0x409));
    MADE("architecture 77", (b.dwFlags = ACTCTX_FLAG_PROCESSOR_ARCHITECTURE_VALID, b.wProcessorArchitecture = 77));
    MADE("application name", (b.dwFlags = ACTCTX_FLAG_APPLICATION_NAME_VALID, b.lpApplicationName = L"name"));
    SAY("CreateActCtxW(NULL)", CreateActCtxW(NULL) != INVALID_HANDLE_VALUE);
    SAY("CreateActCtxW(nowhere)", CreateActCtxW((ACTCTXW *)nowhere) != INVALID_HANDLE_VALUE);
    SAY("CreateActCtxA(NULL)", CreateActCtxA(NULL) != INVALID_HANDLE_VALUE);
    ULONG_PTR cookie = 0;
    ACTCTX_SECTION_KEYED_DATA data = {.cbSize = sizeof data};
    HANDLE h = CreateActCtxW(&a);
    SAY("ActivateActCtx(nowhere)", ActivateActCtx(h, (ULONG_PTR *)nowhere));
    SAY("ActivateActCtx(NULL place)", ActivateActCtx(h, NULL));
    SAY("ActivateActCtx(NULL)", ActivateActCtx(NULL, &cookie));
    SAY("DeactivateActCtx", DeactivateActCtx(0, cookie));
    SAY("DeactivateActCtx(flags 2)", DeactivateActCtx(2, cookie));
    SAY("DeactivateActCtx(cookie 0)", DeactivateActCtx(0, 0));
    SAY("GetCurrentActCtx(NULL)", GetCurrentActCtx(NULL));
    SAY("GetCurrentActCtx(nowhere)", GetCurrentActCtx((HANDLE *)nowhere));
    SAY("ZombifyActCtx(NULL)", ZombifyActCtx(NULL));
    SAY("ZombifyActCtx(INVALID)", ZombifyActCtx(INVALID_HANDLE_VALUE));
    SAY("AddRefActCtx(NULL)", (AddRefActCtx(NULL), 1));
    SAY("ReleaseActCtx(INVALID)", (ReleaseActCtx(INVALID_HANDLE_VALUE), 1));
    SAY("FindActCtxSectionStringW(NULL)", FindActCtxSectionStringW(0, NULL, 2, NULL, &data));
    SAY("FindActCtxSectionStringW(NULL data)", FindActCtxSectionStringW(0, NULL, 2, L"x", NULL));
    SAY("FindActCtxSectionStringW(nowhere)", FindActCtxSectionStringW(0, NULL, 2, L"x", (ACTCTX_SECTION_KEYED_DATA *)nowhere));
    SAY("FindActCtxSectionStringW", FindActCtxSectionStringW(0, NULL, 2, L"x", &data));
    SAY("FindActCtxSectionStringA(NULL)", FindActCtxSectionStringA(0, NULL, 2, NULL, &data));
    SAY("FindActCtxSectionStringA(nowhere)", FindActCtxSectionStringA(0, NULL, 2, "x", (ACTCTX_SECTION_KEYED_DATA *)nowhere));
    static WCHAR big[0x8010];
    for (int i = 0; i < 0x800F; i++)
        big[i] = L'k';
    SAY("FindActCtxSectionStringW(0x800F units)", FindActCtxSectionStringW(0, NULL, 2, big, &data));
    big[0x7FFF] = 0;
    SAY("FindActCtxSectionStringW(0x7FFF units)", FindActCtxSectionStringW(0, NULL, 2, big, &data));
    big[0x7FFE] = 0;
    SAY("FindActCtxSectionStringW(0x7FFE units)", FindActCtxSectionStringW(0, NULL, 2, big, &data));
    data.cbSize = 4;
    SAY("FindActCtxSectionStringW(size 4)", FindActCtxSectionStringW(0, NULL, 2, L"x", &data));
    SAY("FindActCtxSectionGuid(NULL)", FindActCtxSectionGuid(0, NULL, 4, NULL, &data));
    BYTE info[2000];
    SIZE_T n = 0;
    SAY("QueryActCtxW(flags 1)", QueryActCtxW(1, h, NULL, 1, info, sizeof info, &n));
    SAY("QueryActCtxW(class 99)", QueryActCtxW(0, h, NULL, 99, info, sizeof info, &n));
    SAY("QueryActCtxW(no room)", QueryActCtxW(0, h, NULL, 1, info, 0, &n));
    printf("X-answers needs something: %d\n", n != 0);
    SAY("QueryActCtxW(no room, no place)", QueryActCtxW(0, h, NULL, 1, info, 0, NULL));
    SAY("QueryActCtxW(nowhere)", QueryActCtxW(0, h, NULL, 1, (void *)nowhere, 2000, &n));
}

// ------------------------------------------------------------ resources

static HMODULE with_resources(const WCHAR *name, const WCHAR *resource) {
    static const WCHAR BLOCK[] = L"\0\0\0\5three\0\2\x20AC\x20AC\0\0\0\0\0\0\0\0\0", LAST[] = L"\0\0\0\4last\0\0\0\0\0\0\0\0\0\0\0";
    WCHAR me[MAX_PATH];
    GetModuleFileNameW(NULL, me, MAX_PATH);
    CopyFileW(me, name, FALSE);
    HANDLE u = BeginUpdateResourceW(name, FALSE);
    UpdateResourceW(u, (LPCWSTR)6, (LPCWSTR)1, 0, (void *)BLOCK, sizeof BLOCK - 2);
    UpdateResourceW(u, (LPCWSTR)6, (LPCWSTR)0x1000, 0, (void *)LAST, sizeof LAST - 2);
    UpdateResourceW(u, resource, (LPCWSTR)7, 0, "data", 4);
    UpdateResourceW(u, resource, resource, 0, "more", 4);
    check(EndUpdateResourceW(u, FALSE), "the resources are made");
    HMODULE m = LoadLibraryExW(name, NULL, LOAD_LIBRARY_AS_DATAFILE);
    check(m != NULL, "the resources are loaded");
    return m;
}
static void r_strings(void) {
    PROC(int WINAPI (*)(HINSTANCE, UINT, WCHAR *, int), LoadStringW);
    PROC(int WINAPI (*)(HINSTANCE, UINT, char *, int), LoadStringA);
    HMODULE m = with_resources(L"strings.exe", L"NAMED");
    WCHAR w[40];
    char a[40];
    static const UINT ids[] = {3, 0x10003, 0xFFFF0003, 0xFFF3, 0x1FFF3};
    for (int i = 0; i < 5; i++) {
        wcscpy(w, L"-");
        SetLastError(777);
        int n = p_LoadStringW(m, ids[i], w, 40);
        check(n == (i < 3 ? 5 : 4) && !wcscmp(w, i < 3 ? L"three" : L"last") && GetLastError() == 777, "R-strings the low 16 bits");
        strcpy(a, "-");
        n = p_LoadStringA(m, ids[i], a, 40);
        printf("observe R-strings: LoadStringA(0x%X): %d \"%s\"\n", ids[i], n, a);
    }
    static const UINT none[] = {0x13, 0x10013, 0xFFFFF003, 4};
    for (int i = 0; i < 4; i++) {
        wcscpy(w, L"-+");
        SetLastError(777);
        int n = p_LoadStringW(m, none[i], w, 40);
        DWORD e = GetLastError();
        printf("observe R-strings: LoadStringW(0x%X): %d, error %lu, units %d %d\n", none[i], n, e, w[0], w[1]);
        check(n == 0 && w[0] == 0, "R-strings no string empties the buffer");
        strcpy(a, "-+");
        SetLastError(777);
        n = p_LoadStringA(m, none[i], a, 40);
        e = GetLastError();
        printf("observe R-strings: LoadStringA(0x%X): %d, error %lu, bytes %d %d\n", none[i], n, e, a[0], a[1]);
    }
    // Windows writes to the end of the memory and faults (runs B29 to B32): it gets a page of
    // its own, not the stack.
    void *page = VirtualAlloc(NULL, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    SAY("LoadStringW(room -1)", p_LoadStringW(m, 3, page, -1));
    SAY("LoadStringA(room -1)", p_LoadStringA(m, 3, page, -1));
    VirtualFree(page, 0, MEM_RELEASE);
    for (int room = 0; room < 7; room++) {
        const WCHAR *in = NULL;
        memset(w, 0x2D, sizeof w), memset(a, 0x2D, sizeof a);
        SetLastError(777);
        int n = room ? p_LoadStringW(m, 3, w, room) : p_LoadStringW(m, 3, (WCHAR *)&in, 0);
        DWORD e = GetLastError();
        printf("observe R-strings: LoadStringW(room %d): %d, error %lu, first %d, in the module %d\n", room, n, e, w[0], in != NULL);
        SetLastError(777);
        n = p_LoadStringA(m, 3, a, room);
        e = GetLastError();
        printf("observe R-strings: LoadStringA(room %d): %d, error %lu, first %d\n", room, n, e, a[0]);
        wcscpy(w, L"-");
        SetLastError(777);
        n = p_LoadStringW(m, 0x13, w, room);
        e = GetLastError();
        printf("observe R-strings: no string (room %d): %d, error %lu, first %d\n", room, n, e, w[0]);
    }
    const WCHAR *empty = NULL;
    int none_there = p_LoadStringW(m, 4, (WCHAR *)&empty, 0);
    printf("observe R-strings: LoadStringW(an empty one, room 0): %d, in the module %d\n", none_there, empty != NULL);
    SAY("LoadStringW(NULL)", p_LoadStringW(m, 3, NULL, 40));
    SAY("LoadStringW(NULL, 0)", p_LoadStringW(m, 3, NULL, 0));
    SAY("LoadStringA(NULL)", p_LoadStringA(m, 3, NULL, 40));
    SAY("LoadStringW(nowhere)", p_LoadStringW(m, 3, (WCHAR *)nowhere, 40));
    SAY("LoadStringW(no such module)", p_LoadStringW((HMODULE)0x12340000, 3, w, 40));
}

#define LONG_NAME L"\x20AC\x20AC\x20AC\x20AC"
#define LONG_NAME_A "\xE2\x82\xAC\xE2\x82\xAC\xE2\x82\xAC\xE2\x82\xAC"
static char seen[200];
static BOOL CALLBACK type_a(HMODULE m, char *type, LONG_PTR p) {
    (void)m, (void)p;
    if ((ULONG_PTR)type >> 16)
        strncat(seen, type, 90);
    return TRUE;
}
static BOOL CALLBACK name_a(HMODULE m, const char *type, char *name, LONG_PTR p) {
    (void)type;
    return type_a(m, name, p);
}
static void r_utf8_child(void) {
    HMODULE m = with_resources(L"names.exe", LONG_NAME);
    SetLastError(777);
    BOOL well = EnumResourceTypesA(m, type_a, 0);
    DWORD e = GetLastError();
    printf("R-utf8 the types: %d, error %lu, %u bytes\n", well, e, (unsigned)strlen(seen));
    check(!strcmp(seen, LONG_NAME_A), "R-utf8 a type");
    seen[0] = 0;
    EnumResourceNamesA(m, LONG_NAME_A, name_a, 0);
    check(!strcmp(seen, LONG_NAME_A), "R-utf8 a name");
    check(FindResourceA(m, LONG_NAME_A, LONG_NAME_A) != NULL, "R-utf8 found by its name");
    // Longer names: the text is three times as long as its units.
    static char text[4000];
    for (int n = 1; n < 1300; n++) {
        strcpy(text + 3 * (n - 1), "\xE2\x82\xAC");
        FindResourceA(m, text, LONG_NAME_A);
    }
    check(HeapValidate(GetProcessHeap(), 0, NULL), "R-utf8 the heap is well");
    PROC(int WINAPI (*)(HINSTANCE, UINT, char *, int), LoadStringA);
    for (int room = 1; room < 9; room++) {
        char a[10] = "---------";
        SetLastError(777);
        int l = p_LoadStringA(m, 5, a, room);
        e = GetLastError();
        printf("observe R-utf8: LoadStringA(two characters of 3 bytes, room %d): %d, error %lu, bytes", room, l, e);
        for (int i = 0; i < 9; i++)
            printf(" %02X", (BYTE)a[i]);
        printf("\n");
    }
}
static void r_utf8(void) { in_utf8("R-utf8-child", "R-utf8"); }

static int calls;
static BOOL CALLBACK found(HMODULE m, WCHAR *type, LONG_PTR p) {
    (void)m, (void)type;
    calls++;
    return p != 1;
}
static BOOL CALLBACK found_name(HMODULE m, const WCHAR *type, WCHAR *name, LONG_PTR p) { return found(m, name ? name : (WCHAR *)type, p); }
static void r_answers(void) {
    HMODULE m = with_resources(L"answers.exe", L"NAMED");
    HRSRC r = FindResourceW(m, L"NAMED", L"NAMED");
    check(r != NULL && SizeofResource(m, r) == 4, "R-answers a resource");
    SAY("FindResourceW(\"#7\")", FindResourceW(m, L"#7", L"named") != NULL);
    SAY("FindResourceW(\"#07\")", FindResourceW(m, L"#07", L"NAMED") != NULL);
    SAY("FindResourceW(\"#\")", FindResourceW(m, L"#", L"NAMED") != NULL);
    SAY("FindResourceW(\"#x\")", FindResourceW(m, L"#x", L"NAMED") != NULL);
    SAY("FindResourceW(\"#7x\")", FindResourceW(m, L"#7x", L"NAMED") != NULL);
    SAY("FindResourceW(\"#65543\")", FindResourceW(m, L"#65543", L"NAMED") != NULL);
    SAY("FindResourceW(\"#0x7\")", FindResourceW(m, L"#0x7", L"NAMED") != NULL);
    SAY("FindResourceW(\"\")", FindResourceW(m, L"", L"NAMED") != NULL);
    SAY("FindResourceW(no such name)", FindResourceW(m, L"OTHER", L"NAMED") != NULL);
    SAY("FindResourceW(no such type)", FindResourceW(m, L"NAMED", L"OTHER") != NULL);
    SAY("FindResourceW(name 0)", FindResourceW(m, NULL, L"NAMED") != NULL);
    SAY("FindResourceW(type 0)", FindResourceW(m, L"NAMED", NULL) != NULL);
    SAY("FindResourceW(nowhere)", FindResourceW(m, (WCHAR *)nowhere, L"NAMED") != NULL);
    SAY("FindResourceA(nowhere)", FindResourceA(m, (char *)nowhere, "NAMED") != NULL);
    SAY("FindResourceExW(language 0x411)", FindResourceExW(m, L"NAMED", L"NAMED", 0x411) != NULL);
    SAY("FindResourceW(no such module)", FindResourceW((HMODULE)0x12340000, L"NAMED", L"NAMED") != NULL);
    SAY("LoadResource(NULL)", LoadResource(m, NULL) != NULL);
    SAY("LoadResource(nowhere)", LoadResource(m, (HRSRC)nowhere) != NULL);
    SAY("SizeofResource(NULL)", SizeofResource(m, NULL));
    SAY("SizeofResource(nowhere)", SizeofResource(m, (HRSRC)nowhere));
    SAY("LockResource(NULL)", LockResource(NULL) != NULL);
    SAY("FreeResource(NULL)", FreeResource(NULL));
#define COUNTED(what, call) (calls = 0, ({ SAY(what, call); }), printf("R-answers %d calls\n", calls))
    COUNTED("EnumResourceTypesW", EnumResourceTypesW(m, found, 0));
    COUNTED("EnumResourceTypesW(stops)", EnumResourceTypesW(m, found, 1));
    COUNTED("EnumResourceTypesW(NULL)", EnumResourceTypesW(m, NULL, 0));
    COUNTED("EnumResourceTypesExW(flags 0x10)", EnumResourceTypesExW(m, found, 0, 0x10, 0));
    COUNTED("EnumResourceTypesExW(flags 1)", EnumResourceTypesExW(m, found, 0, 1, 0));
    COUNTED("EnumResourceTypesExW(flags 2)", EnumResourceTypesExW(m, found, 0, 2, 0));
    COUNTED("EnumResourceTypesExW(flags 3)", EnumResourceTypesExW(m, found, 0, 3, 0));
    COUNTED("EnumResourceTypesExW(flags 4)", EnumResourceTypesExW(m, found, 0, 4, 0));
    COUNTED("EnumResourceTypesExW(flags 9)", EnumResourceTypesExW(m, found, 0, 9, 0));
    COUNTED("EnumResourceNamesW", EnumResourceNamesW(m, L"NAMED", found_name, 0));
    COUNTED("EnumResourceNamesW(no such type)", EnumResourceNamesW(m, L"OTHER", found_name, 0));
    COUNTED("EnumResourceNamesW(\"#6\")", EnumResourceNamesW(m, L"#6", found_name, 0));
    COUNTED("EnumResourceNamesW(\"#\")", EnumResourceNamesW(m, L"#", found_name, 0));
    COUNTED("EnumResourceNamesW(type 0)", EnumResourceNamesW(m, NULL, found_name, 0));
    COUNTED("EnumResourceNamesW(nowhere)", EnumResourceNamesW(m, (WCHAR *)nowhere, found_name, 0));
}

// ------------------------------------------------------------ versions

static BYTE info[1000];
static int filled;
static void even(void) { filled = (filled + 3) & ~3; }
static void add(const void *from, int n) { memcpy(info + filled, from, n), filled += n; }
static int block(WORD value, WORD text, const WCHAR *key) {
    even();
    int at = filled;
    WORD head[3] = {0, value, text};
    add(head, sizeof head);
    add(key, 2 * ((int)wcslen(key) + 1));
    even();
    return at;
}
static void ends(int at) { *(WORD *)(info + at) = (WORD)(filled - at); }
static void string(const WCHAR *key, const WCHAR *value) {
    WORD n = (WORD)(wcslen(value) + 1);
    int at = block(n, 1, key);
    add(value, 2 * n);
    ends(at);
}
// This program with a version block of the test's.
static void versioned(const WCHAR *name) {
    WCHAR me[MAX_PATH];
    GetModuleFileNameW(NULL, me, MAX_PATH);
    CopyFileW(me, name, FALSE);
    VS_FIXEDFILEINFO fixed = {.dwSignature = 0xFEEF04BD, .dwStrucVersion = 0x10000, .dwFileVersionMS = 0x10002};
    int root = block(sizeof fixed, 0, L"VS_VERSION_INFO");
    add(&fixed, sizeof fixed);
    int strings = block(0, 1, L"StringFileInfo"), table = block(0, 1, L"040904B0");
    string(L"Name", L"value");
    string(L"Euro", L"\x20AC\x20AC\x20AC");
    string(L"One", L"\x20AC");
    string(L"None", L"");
    ends(table), ends(strings), ends(root);
    HANDLE u = BeginUpdateResourceW(name, FALSE);
    UpdateResourceW(u, (LPCWSTR)RT_VERSION, (LPCWSTR)1, 0x409, info, filled);
    check(EndUpdateResourceW(u, FALSE), "the version is made");
}
static void say_value(const BYTE *all, const char *path) {
    char *at = NULL;
    UINT n = 99;
    SetLastError(777);
    BOOL ok = VerQueryValueA(all, path, (void **)&at, &n);
    DWORD e = GetLastError();
    printf("observe V-utf8: VerQueryValueA(%s): %d, error %lu, length %u, bytes", path, ok, e, n);
    for (UINT i = 0; ok && i < n && i < 20; i++)
        printf(" %02X", (BYTE)at[i]);
    printf("\n");
}

static void v_answers(void) {
    static BYTE block_[8000];
    versioned(L"versioned.exe");
    DWORD zero = 9, n = GetFileVersionInfoSizeW(L"versioned.exe", &zero);
    printf("V-answers: %lu bytes for a block of %d, the handle %lu\n", n, filled, zero);
    SAY("GetFileVersionInfoSizeW(NULL)", GetFileVersionInfoSizeW(NULL, NULL));
    SAY("GetFileVersionInfoSizeW(\"\")", GetFileVersionInfoSizeW(L"", NULL));
    SAY("GetFileVersionInfoSizeA(NULL)", GetFileVersionInfoSizeA(NULL, NULL));
    SAY("GetFileVersionInfoSizeW(missing)", GetFileVersionInfoSizeW(L"C:\\missing.dll", NULL));
    SAY("GetFileVersionInfoSizeW(nowhere)", GetFileVersionInfoSizeW((WCHAR *)nowhere, NULL));
    SAY("GetFileVersionInfoSizeW(nowhere for the handle)",
        GetFileVersionInfoSizeW(L"versioned.exe", (DWORD *)nowhere));
    PROC(DWORD WINAPI (*)(DWORD, const WCHAR *, DWORD *), GetFileVersionInfoSizeExW);
    SAY("GetFileVersionInfoSizeExW(flags 8)", p_GetFileVersionInfoSizeExW(8, L"versioned.exe", NULL));
    SAY("GetFileVersionInfoW(NULL)", GetFileVersionInfoW(L"versioned.exe", 0, 100, NULL));
    SAY("GetFileVersionInfoW(room 0)", GetFileVersionInfoW(L"versioned.exe", 0, 0, block_));
    SAY("GetFileVersionInfoW(room 1)", GetFileVersionInfoW(L"versioned.exe", 0, 1, block_));
    SAY("GetFileVersionInfoW(nowhere)", GetFileVersionInfoW(L"versioned.exe", 0, 4000, (void *)nowhere));
    SAY("GetFileVersionInfoW", GetFileVersionInfoW(L"versioned.exe", 0, sizeof block_, block_));
    void *at = NULL;
    UINT length = 9;
    SAY("VerQueryValueW", VerQueryValueW(block_, L"\\", &at, &length));
    SAY("GetFileVersionInfoW(room for half)", GetFileVersionInfoW(L"versioned.exe", 0, filled / 2, block_));
    SAY("GetFileVersionInfoW(room for the block)", GetFileVersionInfoW(L"versioned.exe", 0, filled, block_));
    SAY("GetFileVersionInfoA(room for the block)", GetFileVersionInfoA("versioned.exe", 0, filled, block_));
    SAY("VerQueryValueA(from there)", VerQueryValueA(block_, "\\StringFileInfo\\040904B0\\Name", &at, &length));
    GetFileVersionInfoW(L"versioned.exe", 0, sizeof block_, block_);
    SAY("VerQueryValueA(of the wide one)", VerQueryValueA(block_, "\\StringFileInfo\\040904B0\\Name", &at, &length));
    SAY("VerQueryValueW(None)", VerQueryValueW(block_, L"\\StringFileInfo\\040904B0\\None", &at, &length));
    printf("V-answers: the length is then %u\n", length);
    SAY("VerQueryValueW(\"\")", VerQueryValueW(block_, L"", &at, &length));
    SAY("VerQueryValueW(missing)", VerQueryValueW(block_, L"\\missing", &at, &length));
    printf("observe V-answers: then the length is %u\n", length);
    SAY("VerQueryValueW(NULL)", VerQueryValueW(NULL, L"\\", &at, &length));
    SAY("VerQueryValueW(no text)", VerQueryValueW(block_, NULL, &at, &length));
    SAY("VerQueryValueW(no place)", VerQueryValueW(block_, L"\\", NULL, &length));
    SAY("VerQueryValueW(no length)", VerQueryValueW(block_, L"\\", &at, NULL));
    SAY("VerQueryValueW(nowhere)", VerQueryValueW(block_, L"\\", (void **)nowhere, &length));
    SAY("VerQueryValueW(length nowhere)", VerQueryValueW(block_, L"\\", &at, (UINT *)nowhere));
    SAY("VerQueryValueA(nowhere)", VerQueryValueA(block_, "\\", (void **)nowhere, &length));
    WORD empty[4] = {0};
    SAY("VerQueryValueW(an empty block)", VerQueryValueW(empty, L"\\", &at, &length));
    OSVERSIONINFOEXW o = {.dwOSVersionInfoSize = 5};
    SAY("GetVersionExW(size 5)", GetVersionExW((OSVERSIONINFOW *)&o));
    SAY("GetVersionExW(NULL)", GetVersionExW(NULL));
    o.dwOSVersionInfoSize = sizeof o;
    SAY("VerifyVersionInfoW(nothing asked)", VerifyVersionInfoW(&o, 0, 0));
    SAY("VerifyVersionInfoW(no condition)", VerifyVersionInfoW(&o, VER_MAJORVERSION, 0));
    o.dwOSVersionInfoSize = 5;
    SAY("VerifyVersionInfoW(size 5)", VerifyVersionInfoW(&o, VER_MAJORVERSION, VerSetConditionMask(0, VER_MAJORVERSION, VER_GREATER_EQUAL)));
    SAY("GetSystemInfo(nowhere)", (GetSystemInfo((SYSTEM_INFO *)nowhere), 1));
    SAY("GetProductInfo(nowhere)", GetProductInfo(10, 0, 0, 0, (DWORD *)nowhere));
    SAY("GetProductInfo(NULL)", GetProductInfo(10, 0, 0, 0, NULL));
}
// The directory of the program is longer in UTF-8.
static void v_utf8_child(void) {
    WCHAR wide_dir[MAX_PATH];
    char dir[600], cur[600], dest[600];
    wcscpy(wide_dir, directory);
    wcscat(wide_dir, L"\\\x20AC\x20AC\x20AC");
    CreateDirectoryW(wide_dir, NULL);
    WideCharToMultiByte(CP_ACP, 0, wide_dir, -1, dir, sizeof dir, NULL, NULL);
    UINT m = 1, n = 1;
    PROC(DWORD WINAPI (*)(DWORD, const char *, const char *, const char *, char *, UINT *, char *, UINT *), VerFindFileA);
    DWORD r = p_VerFindFileA(0, "a.dll", NULL, dir, cur, &m, dest, &n);
    printf("observe V-utf8: 0x%lX, asks for %d more than the directory and its NUL has\n", r, (int)n - (int)strlen(dir) - 1);
    m = n = 600;
    r = p_VerFindFileA(0, "a.dll", NULL, dir, cur, &m, dest, &n);
    printf("observe V-utf8: 0x%lX, the directory %s\n", r, strcmp(dest, dir) ? "differs" : "is the same");
    check(!strcmp(dest, dir), "V-utf8 the directory");
    versioned(L"versioned.exe");
    static BYTE all[4000];
    check(GetFileVersionInfoA("versioned.exe", 0, sizeof all, all), "V-utf8 a version");
    say_value(all, "\\StringFileInfo\\040904B0\\Name");
    say_value(all, "\\StringFileInfo\\040904B0\\Euro");
    say_value(all, "\\StringFileInfo\\040904B0\\One");
    say_value(all, "\\StringFileInfo\\040904B0\\None");
}
static void v_utf8(void) { in_utf8("V-utf8-child", "V-utf8"); }

// ------------------------------------------------------------ languages and MUI strings

static HKEY key;
static DWORD WINAPI sets(void *p) {
    (void)p;
    static WCHAR longer[1000];
    for (int i = 0; i < 999; i++)
        longer[i] = i < 40 ? L"@strings.exe,-3;"[i % 16 < 16 && i < 16 ? i : 15] : L'c';
    while (!stop) {
        RegSetValueExW(key, L"v", 0, REG_SZ, (BYTE *)L"@strings.exe,-3", 32);
        RegSetValueExW(key, L"v", 0, REG_SZ, (BYTE *)longer, 1900);
    }
    return 0;
}
static void r_mui(void) {
    FreeLibrary(with_resources(L"strings.exe", L"NAMED"));
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\m11-kernelbase-resources", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &key, NULL);
    HANDLE t = run(sets, NULL);
    int n = 0, bad = 0;
    for (DWORD end = GetTickCount() + 3000; GetTickCount() < end; n++) {
        WCHAR text[60] = L"";
        LSTATUS e = RegLoadMUIStringW(key, L"v", text, sizeof text, NULL, 0, directory);
        if (e == ERROR_MORE_DATA)
            bad++;
    }
    stop = 1;
    join(t);
    RegCloseKey(key);
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\m11-kernelbase-resources");
    printf("  %d strings, %d said to be longer than the buffer\n", n, bad);
    check(!bad, "R-mui");
}
static BOOL CALLBACK language(WCHAR *name, LONG_PTR p) {
    printf("observe U-answers: a language of %d units\n", (int)wcslen(name));
    return p != 1;
}
static void u_answers(void) {
    ULONG n = 9, room = 0;
    WCHAR w[200];
    SAY("GetThreadPreferredUILanguages(no count)", GetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, NULL, w, &room));
    SAY("GetThreadPreferredUILanguages(no room)", GetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, &n, NULL, &room));
    room = 1;
    SAY("GetThreadPreferredUILanguages(room 1)", GetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, &n, w, &room));
    room = 200;
    SAY("GetThreadPreferredUILanguages(nowhere)", GetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, &n, (WCHAR *)nowhere, &room));
    SAY("GetUserPreferredUILanguages(nowhere)", GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, (ULONG *)nowhere, w, &room));
    SAY("SetThreadPreferredUILanguages(nowhere)", SetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, (WCHAR *)nowhere, &n));
    SAY("SetThreadPreferredUILanguages(no list)", SetThreadPreferredUILanguages(MUI_LANGUAGE_NAME, NULL, &n));
    SAY("GetUILanguageInfo(no language)", GetUILanguageInfo(MUI_LANGUAGE_NAME, NULL, NULL, &room, &n));
    SAY("EnumUILanguagesW(NULL)", EnumUILanguagesW(NULL, 0, 0));
    SAY("EnumUILanguagesW(stops)", EnumUILanguagesW(language, 0, 1));
    SAY("VerLanguageNameW(NULL)", VerLanguageNameW(0x409, NULL, 10));
    SAY("VerLanguageNameW(nowhere)", VerLanguageNameW(0x409, (WCHAR *)nowhere, 10));
    PROC(HRESULT WINAPI (*)(const WCHAR *, WCHAR *, UINT, void **), SHLoadIndirectString);
    SAY_NUMBER("SHLoadIndirectString(text)", p_SHLoadIndirectString(L"text", w, 200, NULL));
    SAY_NUMBER("SHLoadIndirectString(text, room 3)", p_SHLoadIndirectString(L"text", w, 3, NULL));
    SAY_NUMBER("SHLoadIndirectString(nowhere)", p_SHLoadIndirectString((WCHAR *)nowhere, w, 200, NULL));
    SAY_NUMBER("SHLoadIndirectString(to nowhere)", p_SHLoadIndirectString(L"text", (WCHAR *)nowhere, 200, NULL));
    SAY_NUMBER("SHLoadIndirectString(NULL)", p_SHLoadIndirectString(NULL, w, 200, NULL));
    static WCHAR big[5000];
    for (int i = 0; i < 4999; i++)
        big[i] = L'b';
    static WCHAR out[5000];
    SAY_NUMBER("SHLoadIndirectString(4999 units)", p_SHLoadIndirectString(big, out, 5000, NULL));
    printf("U-answers: %d units\n", (int)wcslen(out));
    out[0] = 0;
    big[4095] = 0;
    SAY_NUMBER("SHLoadIndirectString(4095 units)", p_SHLoadIndirectString(big, out, 5000, NULL));
    printf("U-answers: %d units\n", (int)wcslen(out));
    DWORD size = 0;
    SAY("GetFileMUIInfo(NULL)", GetFileMUIInfo(0, NULL, NULL, &size));
    SAY("GetFileMUIInfo(no size)", GetFileMUIInfo(0, L"C:\\Windows\\System32\\kernel32.dll", NULL, NULL));
    size = 500;
    SAY("GetFileMUIInfo(nowhere)", GetFileMUIInfo(0, L"C:\\Windows\\System32\\kernel32.dll", (FILEMUIINFO *)nowhere, &size));
}

// ------------------------------------------------------------ what stays

static HMODULE loaded;
static BYTE version_block[8000];
// A version block that ends before its length says.
static void *half_block(void) {
    static BYTE *page;
    if (!page) {
        page = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_NOACCESS);
        VirtualAlloc(page, 4096, MEM_COMMIT, PAGE_READWRITE);
        memcpy(page + 4096 - 100, version_block, 100);
    }
    return page + 4096 - 100;
}
static void bad_call(int which) {
    static void *at;
    static const WCHAR *const file = L"versioned.exe";
    ACTCTXA a = {.cbSize = sizeof a, .lpSource = "alone.manifest", .dwFlags = ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID, .lpAssemblyDirectory = (char *)nowhere};
    ACTCTXW w = {.cbSize = sizeof w, .lpSource = L"alone.manifest", .dwFlags = ACTCTX_FLAG_ASSEMBLY_DIRECTORY_VALID, .lpAssemblyDirectory = (WCHAR *)nowhere};
    ACTCTXW s = {.cbSize = sizeof s, .lpSource = (WCHAR *)nowhere};
    UINT n = 100, m = 100;
    WCHAR text[100];
    DWORD size = 500;
    PROC(HRESULT WINAPI (*)(const WCHAR *, WCHAR *, UINT, void **), SHLoadIndirectString);
    PROC(int WINAPI (*)(HINSTANCE, UINT, char *, int), LoadStringA);
    PROC(DWORD WINAPI (*)(DWORD, const char *, const char *, const char *, char *, UINT *, char *, UINT *), VerFindFileA);
    PROC(DWORD WINAPI (*)(DWORD, const WCHAR *, const WCHAR *, const WCHAR *, WCHAR *, UINT *, WCHAR *, UINT *), VerFindFileW);
    switch (which) {
    case 0: CreateActCtxA(&a); break;
    case 1: CreateActCtxW(&w); break;
    case 2: CreateActCtxW(&s); break;
    case 3: FindActCtxSectionStringA(0, NULL, 2, "x", (ACTCTX_SECTION_KEYED_DATA *)nowhere); break;
    case 4: GetFileVersionInfoW(file, 0, 4000, (void *)nowhere); break;
    case 5: GetFileVersionInfoA("versioned.exe", 0, 4000, (void *)nowhere); break;
    case 6: VerQueryValueW(version_block, L"\\", (void **)nowhere, &n); break;
    case 7: VerQueryValueA(version_block, "\\", (void **)nowhere, &n); break;
    case 8: p_VerFindFileW(0, L"a.dll", NULL, L"C:\\", (WCHAR *)nowhere, &n, text, &m); break;
    case 9: p_VerFindFileA(0, "a.dll", NULL, "C:\\", (char *)text, &n, (char *)nowhere, &m); break;
    case 10: FindResourceExA(loaded, "NAMED", (char *)nowhere, 0); break;
    case 11: EnumResourceLanguagesA(loaded, "NAMED", (char *)nowhere, (ENUMRESLANGPROCA)(void *)bad_call, 0); break;
    case 12: p_LoadStringA(loaded, 3, (char *)nowhere, 40); break;
    case 13: p_SHLoadIndirectString(L"@strings.exe,-3", (WCHAR *)nowhere, 40, NULL); break;
    case 14: GetFileMUIInfo(0, file, (FILEMUIINFO *)nowhere, &size); break;
    case 15: VerQueryValueW(half_block(), L"\\", (void **)&at, &n); break;
    case 16: VerLanguageNameW(0x409, (WCHAR *)nowhere, 40); break;
    }
}
static void l_resources(void) {
    static const char *const names[] = {
        "CreateActCtxA", "CreateActCtxW (directory)", "CreateActCtxW (source)", "FindActCtxSectionStringA",
        "GetFileVersionInfoW", "GetFileVersionInfoA", "VerQueryValueW", "VerQueryValueA", "VerFindFileW", "VerFindFileA",
        "FindResourceExA", "EnumResourceLanguagesA", "LoadStringA", "SHLoadIndirectString", "GetFileMUIInfo",
        "VerQueryValueW (the block)", "VerLanguageNameW"};
    text_file(L"alone.manifest", MANIFEST(ASSEMBLY("alone", "1.0.0.0")));
    loaded = with_resources(L"strings.exe", L"NAMED");
    versioned(L"versioned.exe");
    GetFileVersionInfoW(L"versioned.exe", 0, sizeof version_block, version_block);
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++)
        leaves("L-resources", names[i], bad_call, i);
}

static const struct part parts[] = {
    {"X-twice", x_twice, ASKED},         {"X-answers", x_answers, ASKED},   {"R-strings", r_strings, ASKED},
    {"R-utf8", r_utf8, ASKED},           {"R-utf8-child", r_utf8_child, INNER}, {"R-answers", r_answers, ASKED},
    {"V-answers", v_answers, ASKED},     {"V-utf8", v_utf8, ASKED},         {"V-utf8-child", v_utf8_child, INNER},
    {"U-answers", u_answers, ASKED},
    {"R-mui", r_mui, OWN},               {"L-resources", l_resources, OWN},
};
EDGES("m11_kernelbase_resources", parts)
