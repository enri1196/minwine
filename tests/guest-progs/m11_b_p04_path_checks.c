// level: crt
// link: ntdll
// cflags: -fms-extensions
//
// M11, D1277: paths, environment blocks and process parameters, checked by the
// program itself: Wine has almost none of the functions (D49). phnt has the
// arguments and most rules; the checks marked "inferred" are minwine's.

#include "m11_b_p04.h"
#include <winternl.h>

#define MACHINE_TARGET_HOST 1 // IMAGE_FILE_MACHINE_TARGET_HOST
#define ST_NO_SUCH_FILE 0xC000000Fu
#define ST_VARIABLE_NOT_FOUND 0xC0000100u
#define ST_INVALID_IMAGE_FORMAT 0xC000007Bu

typedef struct {
    WCHAR *Buffer, *StaticBuffer;
    SIZE_T Size, StaticSize, ReservedForAllocatedSize;
    void *ReservedForIMalloc;
} Buffer;
typedef struct {
    Unicode String;
    Buffer ByteBuffer;
    WCHAR MinimumStaticBufferForTerminalNul[1];
} StringBuffer;

NTP(RtlGetFullPathName_UstrEx, const Unicode *, Unicode *, Unicode *, Unicode **, SIZE_T *, BOOLEAN *, ULONG *,
    SIZE_T *);
NT(ULONG) RtlDosSearchPath_U(const WCHAR *, const WCHAR *, const WCHAR *, ULONG, WCHAR *, WCHAR **);
NTP(RtlDosSearchPath_Ustr, ULONG, const Unicode *, const Unicode *, const Unicode *, Unicode *, Unicode *,
    const Unicode **, SIZE_T *, SIZE_T *);
NTP(RtlDosLongPathNameToNtPathName_U_WithStatus, const WCHAR *, Unicode *, WCHAR **, void *);
NTP(RtlDosLongPathNameToRelativeNtPathName_U_WithStatus, const WCHAR *, Unicode *, WCHAR **, void *);
static BOOLEAN(NTAPI *RtlAreLongPathsEnabled)(void);
NTP(RtlGetLengthWithoutLastFullDosOrNtPathElement, ULONG, const Unicode *, ULONG *);
NTP(RtlGetLengthWithoutTrailingPathSeperators, ULONG, const Unicode *, ULONG *);
NTP(RtlNtPathNameToDosPathName, ULONG, StringBuffer *, ULONG *, WCHAR **);
NTP(RtlReplaceSystemDirectoryInPath, Unicode *, USHORT, USHORT, BOOLEAN);
NTP(RtlComputePrivatizedDllName_U, const Unicode *, Unicode *, Unicode *);
NTP(RtlGetImageFileMachines, const WCHAR *, ULONG *);
static BOOLEAN(NTAPI *RtlIsNonEmptyDirectoryReparsePointAllowed)(ULONG);
static void *(NTAPI *RtlAddressInSectionTable)(void *, void *, ULONG);
NTP(RtlSetEnvironmentVar, void **, const WCHAR *, SIZE_T, const WCHAR *, SIZE_T);
NTP(RtlSetEnvironmentStrings, const WCHAR *, SIZE_T);
NTP(RtlCreateEnvironmentEx, void *, void **, ULONG);
NTP(RtlDestroyEnvironment, void *);
NTP(RtlQueryEnvironmentVariable, void *, const WCHAR *, SIZE_T, WCHAR *, SIZE_T, SIZE_T *);
NTP(RtlCreateProcessParametersEx, RTL_USER_PROCESS_PARAMETERS **, const Unicode *, const Unicode *, const Unicode *,
    const Unicode *, void *, const Unicode *, const Unicode *, const Unicode *, const Unicode *, ULONG);
NTP(RtlCreateProcessParametersWithTemplate, RTL_USER_PROCESS_PARAMETERS **, RTL_USER_PROCESS_PARAMETERS *, ULONG);
NTP(RtlDestroyProcessParameters, RTL_USER_PROCESS_PARAMETERS *);

static int same(const Unicode *s, const WCHAR *text) {
    return s->Length == 2 * lstrlenW(text) && !lstrcmpiW(s->Buffer, text);
}

static void imports(void) {
    CHECK(IMPORT(RtlGetFullPathName_UstrEx) && IMPORT(RtlDosSearchPath_Ustr) &&
          IMPORT(RtlDosLongPathNameToNtPathName_U_WithStatus) &&
          IMPORT(RtlDosLongPathNameToRelativeNtPathName_U_WithStatus) && IMPORT(RtlAreLongPathsEnabled) &&
          IMPORT(RtlGetLengthWithoutLastFullDosOrNtPathElement) && IMPORT(RtlGetLengthWithoutTrailingPathSeperators) &&
          IMPORT(RtlNtPathNameToDosPathName) && IMPORT(RtlReplaceSystemDirectoryInPath) &&
          IMPORT(RtlComputePrivatizedDllName_U) && IMPORT(RtlGetImageFileMachines) &&
          IMPORT(RtlIsNonEmptyDirectoryReparsePointAllowed) && IMPORT(RtlAddressInSectionTable) &&
          IMPORT(RtlSetEnvironmentVar) && IMPORT(RtlSetEnvironmentStrings) && IMPORT(RtlCreateEnvironmentEx) &&
          IMPORT(RtlDestroyEnvironment) && IMPORT(RtlQueryEnvironmentVariable) &&
          IMPORT(RtlCreateProcessParametersEx) && IMPORT(RtlCreateProcessParametersWithTemplate) &&
          IMPORT(RtlDestroyProcessParameters));
}

static void full_names(void) {
    WCHAR room[64];
    Unicode name = us(L"C:/dir/./sub/../file.txt"), fixed = {0, sizeof room, room}, dynamic = {0}, *used;
    SIZE_T prefix, required;
    ULONG type;
    BOOLEAN invalid = 7;
    EQUAL(RtlGetFullPathName_UstrEx(&name, &fixed, &dynamic, &used, &prefix, &invalid, &type, &required), 0);
    CHECK(used == &fixed && same(&fixed, L"C:\\dir\\file.txt"));
    CHECK(prefix == 7 && !invalid && type == 2 && !required);
    // `InputPathType` is not optional: Windows crashed without it (run
    // 52106714478, D1416), so what follows is not confirmed there. No file part
    // (inferred).
    name = us(L"C:\\dir\\sub\\");
    EQUAL(RtlGetFullPathName_UstrEx(&name, &fixed, NULL, &used, &prefix, NULL, &type, NULL), 0);
    EQUAL(prefix, 0);
    name = us(L"C:/dir/./sub/../file.txt");
    // Too short: the dynamic string, else an error. For a name that is not in its
    // normal form Windows asks for more than the path needs (native run
    // 52300446164, which failed here with one), so this one is.
    name = us(L"C:\\dir\\file.txt");
    fixed.MaximumLength = 30;
    EQUAL(RtlGetFullPathName_UstrEx(&name, &fixed, &dynamic, &used, NULL, NULL, &type, NULL), 0);
    CHECK(used == &dynamic && same(&dynamic, L"C:\\dir\\file.txt"));
    RtlFreeUnicodeString((UNICODE_STRING *)&dynamic);
    EQUAL(RtlGetFullPathName_UstrEx(&name, &fixed, NULL, &used, NULL, NULL, &type, &required), ST_BUFFER_TOO_SMALL);
    CHECK(!used && required == 32);
}

static void search(const WCHAR *system) {
    WCHAR room[MAX_PATH], want[MAX_PATH];
    Unicode path = us(system), name = us(L"kernel32"), dll = us(L".dll"), dotted = us(L".\\kernel32.dll"),
            fixed = {0, sizeof room, room}, dynamic = {0};
    const Unicode *found;
    SIZE_T prefix, required;
    wsprintfW(want, L"%s\\kernel32.dll", system);
    EQUAL(RtlDosSearchPath_Ustr(0, &path, &name, &dll, &fixed, NULL, &found, &prefix, &required), 0);
    CHECK(found == &fixed && same(&fixed, want) && prefix == (SIZE_T)lstrlenW(system) + 1);
    EQUAL(required, 0);
    EQUAL(RtlDosSearchPath_Ustr(0, &path, &name, &dll, NULL, &dynamic, &found, NULL, NULL), 0);
    CHECK(found == &dynamic && same(&dynamic, want));
    RtlFreeUnicodeString((UNICODE_STRING *)&dynamic);
    WCHAR *dot = want + lstrlenW(want) - 4;
    *dot = 0;
    Unicode bare = us(want);
    EQUAL(RtlDosSearchPath_Ustr(0, &path, &bare, &dll, &fixed, NULL, &found, NULL, NULL), 0);
    CHECK(fixed.Length == bare.Length + 8);
    EQUAL(RtlDosSearchPath_U(system, want, L".dll", sizeof room, room, NULL), 0);
    *dot = '.';
    Unicode full = us(want);
    EQUAL(RtlDosSearchPath_Ustr(4, &path, &full, &dll, &fixed, NULL, &found, NULL, NULL), 0);
    CHECK(same(&fixed, want));
    // Flag 4 gives the default extension to a full name that has one, when no
    // such file is there.
    WCHAR tool[MAX_PATH], made[MAX_PATH];
    GetTempPathW(MAX_PATH, tool);
    lstrcatW(tool, L"p04.tool");
    wsprintfW(made, L"%s.dll", tool);
    HANDLE file = CreateFileW(made, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    CHECK(file != INVALID_HANDLE_VALUE);
    Unicode missing_one = us(tool);
    EQUAL(RtlDosSearchPath_Ustr(0, &path, &missing_one, &dll, &fixed, NULL, &found, NULL, NULL), ST_NO_SUCH_FILE);
    EQUAL(RtlDosSearchPath_Ustr(4, &path, &missing_one, NULL, &fixed, NULL, &found, NULL, NULL), ST_NO_SUCH_FILE);
    EQUAL(RtlDosSearchPath_Ustr(4, &path, &missing_one, &dll, &fixed, NULL, &found, &prefix, NULL), 0);
    CHECK(same(&fixed, made) && made + prefix == wcsrchr(made, L'\\') + 1);
    CloseHandle(file);
    EQUAL(RtlDosSearchPath_Ustr(4, &path, &missing_one, &dll, &fixed, NULL, &found, NULL, NULL), ST_NO_SUCH_FILE);
    EQUAL(RtlDosSearchPath_Ustr(0, &path, &name, NULL, &fixed, NULL, &found, NULL, NULL), ST_NO_SUCH_FILE);
    EQUAL(RtlDosSearchPath_Ustr(0, &path, &dotted, NULL, &fixed, NULL, &found, NULL, NULL), 0);
    EQUAL(RtlDosSearchPath_Ustr(2, &path, &dotted, NULL, &fixed, NULL, &found, NULL, NULL), ST_NO_SUCH_FILE);
    EQUAL(RtlDosSearchPath_Ustr(8, &path, &name, &dll, &fixed, NULL, &found, NULL, NULL), ST_INVALID_PARAMETER);
}

static void nt_names(void) {
    Unicode nt;
    WCHAR *part;
    EQUAL(RtlDosLongPathNameToNtPathName_U_WithStatus(L"C:/a/b.txt", &nt, &part, NULL), 0);
    CHECK(same(&nt, L"\\??\\C:\\a\\b.txt") && !lstrcmpW(part, L"b.txt"));
    RtlFreeUnicodeString((UNICODE_STRING *)&nt);
    EQUAL(RtlDosLongPathNameToRelativeNtPathName_U_WithStatus(L"C:\\a", &nt, &part, NULL), 0);
    CHECK(same(&nt, L"\\??\\C:\\a"));
    RtlFreeUnicodeString((UNICODE_STRING *)&nt);
    CHECK(!RtlAreLongPathsEnabled()); // the program has no longPathAware manifest

    static const struct {
        const WCHAR *nt, *dos, *part;
        ULONG type;
    } cases[] = {
        // The disposition: 3 and 2 converted, 1 and 4 not. Inferred, all of it:
        // Windows refused every call (run 52106714478), for which the file part
        // that came in is blamed below.
        {L"\\??\\C:\\dir\\file", L"C:\\dir\\file", L"file", 3},
        {L"\\??\\UNC\\server\\share\\x", L"\\\\server\\share\\x", L"x", 2},
        {L"\\??\\Volume{9}\\y", L"Volume{9}\\y", L"y", 3},
        {L"\\Device\\Null", L"\\Device\\Null", L"Null", 1},
        {L"plain", L"plain", L"plain", 1},
        {L"E:\\z", L"E:\\z", L"z", 4},
        {L"F:/one/two.c", L"F:/one/two.c", L"two.c", 4},
        {L"\\\\host\\disk\\w", L"\\\\host\\disk\\w", L"w", 4},
        {L"\\\\.\\pipe\\p04", L"\\\\.\\pipe\\p04", L"p04", 4},
        {L"E:z", L"E:z", L"E:z", 1},
        {L"\\z", L"\\z", L"z", 1},
    };
    for (size_t i = 0; i < COUNT(cases); i++) {
        WCHAR room[64];
        ULONG type = 99;
        lstrcpyW(room, cases[i].nt);
        StringBuffer b = {us(room), {room, room, sizeof room, sizeof room, 0, NULL}, {0}};
        part = L"elsewhere";
        EQUAL(RtlNtPathNameToDosPathName(0, &b, &type, &part), ST_INVALID_PARAMETER);
        // Where it is comes in, and goes out; NULL stays NULL (native run 52290304004).
        part = room + lstrlenW(room) - lstrlenW(cases[i].part);
        EQUAL(RtlNtPathNameToDosPathName(0, &b, &type, &part), 0);
        CHECK(same(&b.String, cases[i].dos) && type == cases[i].type && !lstrcmpW(part, cases[i].part));
        EQUAL(RtlNtPathNameToDosPathName(1, &b, &type, &part), ST_INVALID_PARAMETER);
    }
}

static void lengths(void) {
    static const struct {
        const WCHAR *path;
        ULONG trailing, last, status;
    } cases[] = {
        {L"C:\\dir\\file", 11, 7}, {L"C:\\dir\\sub\\/", 10, 7}, {L"\\??\\C:\\dir", 10, 7},
        {L"C:\\dir", 6, 3},        {L"C:\\", 2, 0},            {L"file", 4, 0, ST_INVALID_PARAMETER},
        // A prefix stays, a device's name does not.
        {L"\\\\?\\E:\\", 6, 4},    {L"\\??\\UNC\\s", 9, 8}, {L"\\Dev", 4, 0},
        {L"E:\\a\\\\b", 7, 5},      {L"E:a", 3, 0, ST_INVALID_PARAMETER},
    };
    for (size_t i = 0; i < COUNT(cases); i++) {
        Unicode path = us(cases[i].path);
        ULONG n = 99;
        EQUAL(RtlGetLengthWithoutTrailingPathSeperators(0, &path, &n), 0);
        EQUAL(n, cases[i].trailing);
        EQUAL(RtlGetLengthWithoutLastFullDosOrNtPathElement(0, &path, &n), cases[i].status);
        EQUAL(n, cases[i].last);
    }
    Unicode path = us(L"C:\\dir");
    ULONG n = 99;
    EQUAL(RtlGetLengthWithoutTrailingPathSeperators(1, &path, &n), ST_INVALID_PARAMETER);
    EQUAL(n, 0);
    CHECK(OR_RAISES(RtlGetLengthWithoutLastFullDosOrNtPathElement(0, NULL, &n) == ST_INVALID_PARAMETER));
}

static void images(const WCHAR *windows, const WCHAR *system) {
    WCHAR path[MAX_PATH], want[MAX_PATH], self[MAX_PATH];
    wsprintfW(path, L"%s\\SysWOW64\\x.dll", windows);
    wsprintfW(want, L"%s\\System32\\x.dll", windows);
    Unicode s = us(path);
    // A status, though phnt says a length (run 52106714478).
    EQUAL(RtlReplaceSystemDirectoryInPath(&s, IMAGE_FILE_MACHINE_I386, MACHINE_TARGET_HOST, TRUE), 0);
    CHECK(same(&s, want));
    EQUAL(RtlReplaceSystemDirectoryInPath(&s, IMAGE_FILE_MACHINE_I386, MACHINE_TARGET_HOST, TRUE), 0);
    CHECK(same(&s, want));

    ULONG machines = 0;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    EQUAL(RtlGetImageFileMachines(self, &machines), 0);
#ifdef _WIN64
    EQUAL(machines, 2); // MachineAmd64
#else
    EQUAL(machines, 1); // MachineX86
#endif
    wsprintfW(path, L"%s\\nosuch.dll", system);
    CHECK((LONG)RtlGetImageFileMachines(path, &machines) < 0);

    // The DLL beside the program and the one in <program>.Local.
    Unicode name = us(L"C:\\else\\thing"), real = {0}, local = {0};
    EQUAL(RtlComputePrivatizedDllName_U(&name, &real, &local), 0);
    wsprintfW(want, L"%s.Local\\thing.DLL", self);
    CHECK(same(&local, want));
    WCHAR *slash = self + lstrlenW(self);
    while (slash[-1] != L'\\')
        slash--;
    lstrcpyW(slash, L"thing.DLL");
    CHECK(same(&real, self));
    RtlFreeUnicodeString((UNICODE_STRING *)&real);
    RtlFreeUnicodeString((UNICODE_STRING *)&local);

    // A first dot begins no extension.
    name = us(L".rc"), real = local = (Unicode){0};
    EQUAL(RtlComputePrivatizedDllName_U(&name, &real, &local), 0);
    CHECK(!lstrcmpW(real.Buffer + real.Length / 2 - 7, L".rc.DLL"));
    RtlFreeUnicodeString((UNICODE_STRING *)&real);
    RtlFreeUnicodeString((UNICODE_STRING *)&local);

    CHECK(RtlIsNonEmptyDirectoryReparsePointAllowed(0x9000001A));
    CHECK(RtlIsNonEmptyDirectoryReparsePointAllowed(0x80000018));
    CHECK(!RtlIsNonEmptyDirectoryReparsePointAllowed(IO_REPARSE_TAG_SYMLINK));

    char *base = (char *)GetModuleHandleW(NULL);
    IMAGE_NT_HEADERS *nt = (void *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    IMAGE_SECTION_HEADER *first = IMAGE_FIRST_SECTION(nt);
    CHECK(RtlAddressInSectionTable(nt, base, first->VirtualAddress + 5) == base + first->PointerToRawData + 5);
    IMAGE_SECTION_HEADER *last = first + nt->FileHeader.NumberOfSections - 1;
    CHECK(!RtlAddressInSectionTable(nt, base, last->VirtualAddress + last->SizeOfRawData));
    CHECK(OR_RAISES(!RtlAddressInSectionTable(nt, base, 0)));
}

// The variable `name` of `block` is `want`, or is not there for NULL.
static int is(void *block, const WCHAR *name, const WCHAR *want) {
    WCHAR value[64];
    SIZE_T n;
    ULONG s = RtlQueryEnvironmentVariable(block, name, lstrlenW(name), value, 64, &n);
    return want ? !s && !lstrcmpW(value, want) : s == ST_VARIABLE_NOT_FOUND;
}

static void environments(void) {
    void *block;
    EQUAL(RtlCreateEnvironmentEx(NULL, &block, 4), 0);
    CHECK(!*(WCHAR *)block);
    EQUAL(RtlSetEnvironmentVar(&block, L"p04-name", 3, L"value", 2), 0);
    CHECK(is(block, L"p04", L"va") && is(NULL, L"p04", NULL));
    EQUAL(RtlSetEnvironmentVar(&block, L"P04", 3, L"", 0), 0);
    CHECK(is(block, L"p04", L""));
    EQUAL(RtlSetEnvironmentVar(&block, L"p04", 3, NULL, 0), 0);
    CHECK(is(block, L"p04", NULL));
    EQUAL(RtlSetEnvironmentVar(&block, L"a=b", 3, L"x", 1), ST_INVALID_PARAMETER);
    RtlDestroyEnvironment(block);

    SetEnvironmentVariableW(L"p04", L"process");
    EQUAL(RtlCreateEnvironmentEx(NULL, &block, 0), 0);
    CHECK(is(block, L"p04", L"process"));
    void *copy;
    EQUAL(RtlCreateEnvironmentEx(block, &copy, 0), 0);
    CHECK(is(copy, L"p04", L"process"));
    RtlDestroyEnvironment(copy);
    RtlDestroyEnvironment(block);
    // 0x82 is cp1252's low quotation mark and cp437's e acute.
    EQUAL(RtlCreateEnvironmentEx("a=\x82\0b=2\0", &block, 1), 0);
    CHECK(is(block, L"a", L"\x201A") && is(block, L"b", L"2"));
    RtlDestroyEnvironment(block);
    EQUAL(RtlCreateEnvironmentEx("a=\x82\0b=2\0", &block, 3), 0);
    CHECK(is(block, L"a", L"\xE9") && is(block, L"b", L"2"));
    RtlDestroyEnvironment(block);
    // Native run 52296322397: STATUS_INVALID_PARAMETER_3.
    for (ULONG flags = 2; flags <= 8; flags += 6) EQUAL(RtlCreateEnvironmentEx(NULL, &block, flags), 0xC00000F1);

    static const WCHAR strings[] = L"one=1\0two=2\0";
    // Without its last NUL (run 52106714478), and with it.
    EQUAL(RtlSetEnvironmentStrings(strings, sizeof strings - 2), 0);
    CHECK(is(NULL, L"one", L"1") && is(NULL, L"two", L"2"));
    EQUAL(RtlSetEnvironmentStrings(strings, sizeof strings), 0);
    CHECK(is(NULL, L"one", L"1") && is(NULL, L"two", L"2") && is(NULL, L"p04", NULL));
    WCHAR value[8];
    EQUAL(GetEnvironmentVariableW(L"two", value, 8), 1);
}

static void parameters(void) {
    Unicode image = us(L"C:\\p04.exe"), line = us(L"p04 one two"), title = us(L"title");
    static WCHAR env[] = L"var=here\0";
    RTL_USER_PROCESS_PARAMETERS *offsets, *template, *made;
    EQUAL(RtlCreateProcessParametersEx(&template, &image, NULL, NULL, &line, env, &title, NULL, NULL, NULL, 1), 0);
    EQUAL(RtlCreateProcessParametersEx(&offsets, &image, NULL, NULL, &line, env, &title, NULL, NULL, NULL, 0), 0);
    // Flags says which form comes out. A template with offsets crashed on
    // Windows (run 52106714478).
    {
        EQUAL(RtlCreateProcessParametersWithTemplate(&made, template, 1), 0);
        CHECK(made != template && same((Unicode *)&made->ImagePathName, image.Buffer) &&
              same((Unicode *)&made->CommandLine, line.Buffer));
        CHECK(made->CommandLine.Buffer != template->CommandLine.Buffer);
        RtlDestroyProcessParameters(made);
        EQUAL(RtlCreateProcessParametersWithTemplate(&made, template, 0), 0);
        CHECK((ULONG_PTR)made->CommandLine.Buffer < 0x10000);
        CHECK(!lstrcmpW((WCHAR *)((char *)made + (ULONG_PTR)made->CommandLine.Buffer), line.Buffer));
        RtlDestroyProcessParameters(made);
    }
    RtlDestroyProcessParameters(offsets);
    RtlDestroyProcessParameters(template);
}

int main(void) {
    WCHAR windows[MAX_PATH], system[MAX_PATH];
    GetWindowsDirectoryW(windows, MAX_PATH);
    GetSystemDirectoryW(system, MAX_PATH);
    imports();
    if (failures)
        return checked();
    STEP(full_names());
    STEP(search(system));
    STEP(nt_names());
    STEP(lengths());
    STEP(images(windows, system));
    STEP(parameters());
    STEP(environments());
    return checked();
}
