// level: crt
// link: advapi32 ntdll
//
// M11, D1301, self-checking (D49, oracle = no): the extended attributes of a
// file and a section made larger. The lists are written here by MS-FSCC 2.4.16
// and 2.4.17, the statuses are Learn's (ZwQueryEaFile, ZwSetEaFile) and run
// 51923981536's (D1331). "observe" lines are inferred rules, for a native run.
#include "m11_b_p05.h"

#define E_BUFFER_TOO_SMALL ((ST)0xC0000023)
#define E_NO_EAS ((ST)0xC0000052)
#define S_NO_MORE_EAS ((ST)0x80000012)
#define S_OVERFLOW ((ST)0x80000005)
#define S_EA_NAME ((ST)0x80000013)
#define S_EA_LIST ((ST)0x80000014)
#define E_MISALIGNED ((ST)0x80000002)
#define E_NOT_EXTENDED ((ST)0xC0000087)

typedef struct {
    ULONG next;
    UCHAR flags, name_length;
    USHORT value_length;
    char name[1];
} FULL_EA;

static ULONG buffer[0x200], got[0x200];
static IO_STATUS_BLOCK io;
static WCHAR path[MAX_PATH];

/// Put an entry behind the first `used` bytes of `buffer`, linked to the one at
/// `*last`: the bytes used then.
static ULONG add(ULONG used, ULONG *last, UCHAR flags, const char *name, const char *value) {
    ULONG at = (used + 3) & ~3u;
    FULL_EA *e = (FULL_EA *)((char *)buffer + at);
    if (used) ((FULL_EA *)((char *)buffer + *last))->next = at - *last;
    e->next = 0;
    e->flags = flags;
    e->name_length = (UCHAR)strlen(name);
    e->value_length = (USHORT)strlen(value);
    memcpy(e->name, name, e->name_length + 1);
    memcpy(e->name + e->name_length + 1, value, e->value_length);
    *last = at;
    return at + 8 + e->name_length + 1 + e->value_length;
}

static int is(const FULL_EA *e, UCHAR flags, const char *name, const char *value) {
    return e->flags == flags && e->name_length == strlen(name) && !strcmp(e->name, name) &&
           e->value_length == strlen(value) && !memcmp(e->name + e->name_length + 1, value, e->value_length);
}

static const FULL_EA *second(void) {
    return (const FULL_EA *)((char *)got + got[0]);
}

static HANDLE open_file(DWORD access, DWORD how) {
    return CreateFileW(path, access, 7, NULL, how, 0, NULL);
}

static void attributes(void) {
    FN(ST, NtQueryEaFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG, BOOLEAN, void *, ULONG, ULONG *, BOOLEAN);
    FN(ST, NtSetEaFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG);
    FN(ST, NtQueryInformationFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG, int);
    HANDLE f = open_file(GENERIC_READ | GENERIC_WRITE, CREATE_ALWAYS);
    check("file", f != INVALID_HANDLE_VALUE && NtQueryEaFile && NtSetEaFile);
    ULONG size = 9, last = 0, n = add(0, &last, 0, "Color", "red");
    WANT(NtQueryEaFile(f, &io, got, sizeof got, FALSE, NULL, 0, NULL, FALSE), E_NO_EAS);
    n = add(n, &last, 0x80, "SHAPE", "round");
    WANT(NtSetEaFile(f, &io, buffer, n), OK);
    WANT(NtQueryEaFile(f, &io, got, sizeof got, FALSE, NULL, 0, NULL, FALSE), OK);
    check("both", is((FULL_EA *)got, 0, "COLOR", "red") && is(second(), 0x80, "SHAPE", "round") && !second()->next);
    check("their length", io.Information == got[0] + 8 + 6 + 5);
    WANT(NtQueryEaFile(f, &io, got, sizeof got, FALSE, NULL, 0, NULL, FALSE), S_NO_MORE_EAS);
    WANT(NtQueryInformationFile(f, &io, &size, sizeof size, 7), OK);
    check("FileEaInformation", size == 0x28);

    // One at a time, from another handle; what does not fit.
    HANDLE g = open_file(GENERIC_READ, OPEN_EXISTING);
    WANT(NtQueryEaFile(g, &io, got, sizeof got, TRUE, NULL, 0, NULL, FALSE), OK);
    check("the first", is((FULL_EA *)got, 0, "COLOR", "red") && !got[0]);
    WANT(NtQueryEaFile(g, &io, got, sizeof got, TRUE, NULL, 0, NULL, FALSE), OK);
    check("the second", is((FULL_EA *)got, 0x80, "SHAPE", "round"));
    WANT(NtQueryEaFile(g, &io, got, sizeof got, TRUE, NULL, 0, NULL, TRUE), OK);
    check("the first again", is((FULL_EA *)got, 0, "COLOR", "red"));
    WANT(NtQueryEaFile(g, &io, got, 20, FALSE, NULL, 0, NULL, TRUE), S_OVERFLOW);
    check("only the first", is((FULL_EA *)got, 0, "COLOR", "red") && !got[0]);
    WANT(NtQueryEaFile(g, &io, got, 8, FALSE, NULL, 0, NULL, TRUE), E_BUFFER_TOO_SMALL);
    WANT(NtSetEaFile(g, &io, buffer, n), E_DENIED);
    CloseHandle(g);

    // By name (FILE_GET_EA_INFORMATION: the next offset, the length, the name)
    // and by index.
    ULONG ask[4] = {0};
    memcpy((char *)ask + 4, "\5shape", 7);
    WANT(NtQueryEaFile(f, &io, got, sizeof got, FALSE, ask, 11, NULL, FALSE), OK);
    check("by name", is((FULL_EA *)got, 0x80, "SHAPE", "round"));
    memcpy((char *)ask + 4, "\4none", 6);
    observe("a name the file has not", (ULONG)NtQueryEaFile(f, &io, got, sizeof got, FALSE, ask, 10, NULL, FALSE));
    ULONG index = 2;
    WANT(NtQueryEaFile(f, &io, got, sizeof got, FALSE, NULL, 0, &index, FALSE), OK);
    check("by index", is((FULL_EA *)got, 0x80, "SHAPE", "round"));
    index = 9;
    WANT(NtQueryEaFile(f, &io, got, sizeof got, FALSE, NULL, 0, &index, FALSE), (ST)0xC0000051);

    // An empty value takes one away. Wrong lists change nothing.
    last = 0, n = add(0, &last, 0, "color", "");
    WANT(NtSetEaFile(f, &io, buffer, n), OK);
    WANT(NtQueryEaFile(f, &io, got, sizeof got, FALSE, NULL, 0, NULL, TRUE), OK);
    check("one is left", is((FULL_EA *)got, 0x80, "SHAPE", "round") && !got[0]);
    last = 0, n = add(0, &last, 0, "GOOD", "1"), n = add(n, &last, 0, "B:D", "2");
    WANT(NtSetEaFile(f, &io, buffer, n), S_EA_NAME);
    check("the offset of the bad one", io.Information == last);
    buffer[0] = 0x100;
    WANT(NtSetEaFile(f, &io, buffer, n), S_EA_LIST);
    WANT(NtSetEaFile(f, &io, (char *)buffer + 2, n), E_MISALIGNED);
    WANT(NtSetEaFile(f, &io, NULL, n), (ST)0xC00000E8);
    WANT(NtSetEaFile(STALE_HANDLE, &io, buffer, n), E_HANDLE_);
    CloseHandle(f);
}

/// `NtCreateFile` with a list.
static void made_with(void) {
    FN(ST, NtCreateFile, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, IO_STATUS_BLOCK *, LARGE_INTEGER *, ULONG, ULONG,
       ULONG, ULONG, void *, ULONG);
    FN(ST, NtQueryEaFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG, BOOLEAN, void *, ULONG, ULONG *, BOOLEAN);
    FN(BOOLEAN, RtlDosPathNameToNtPathName_U, const WCHAR *, UNICODE_STRING *, WCHAR **, void *);
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    HANDLE f = NULL;
    ULONG last = 0, n = add(0, &last, 0x80, "MADE", "with");
    DeleteFileW(path);
    check("name", RtlDosPathNameToNtPathName_U(path, &us, NULL, NULL));
    InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, NULL, NULL);
    const ACCESS_MASK access = GENERIC_READ | SYNCHRONIZE;
    WANT(NtCreateFile(&f, access, &oa, &io, NULL, 0x80, 7, 2, 0x20, buffer, n), OK);
    WANT(NtQueryEaFile(f, &io, got, sizeof got, FALSE, NULL, 0, NULL, FALSE), OK);
    check("made with it", is((FULL_EA *)got, 0x80, "MADE", "with"));
    CloseHandle(f);
    // FILE_NO_EA_KNOWLEDGE, for one that is needed; and an overwrite.
    WANT(NtCreateFile(&f, access, &oa, &io, NULL, 0x80, 7, 1, 0x220, NULL, 0), E_DENIED);
    WANT(NtCreateFile(&f, access, &oa, &io, NULL, 0x80, 7, 5, 0x20, NULL, 0), OK);
    WANT(NtQueryEaFile(f, &io, got, sizeof got, FALSE, NULL, 0, NULL, FALSE), E_NO_EAS);
    CloseHandle(f);
    DeleteFileW(path);
    n = add(0, &last, 0, "B*D", "x");
    WANT(NtCreateFile(&f, access, &oa, &io, NULL, 0x80, 7, 2, 0x20, buffer, n), S_EA_NAME);
    check("no file then", GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES);
}

static void section(void) {
    FN(ST, NtExtendSection, HANDLE, LARGE_INTEGER *);
    HANDLE f = open_file(GENERIC_READ | GENERIC_WRITE, CREATE_ALWAYS);
    DWORD n;
    WriteFile(f, "start", 5, &n, NULL);
    FN(ST, NtCreateSection, HANDLE *, ACCESS_MASK, void *, LARGE_INTEGER *, ULONG, ULONG, HANDLE);
    HANDLE m = NULL;
    LARGE_INTEGER size = {.QuadPart = 0x1000};
    WANT(NtCreateSection(&m, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, f), OK);
    size.QuadPart = 0x3000;
    check("a section", m && NtExtendSection);
    char *old = MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0);
    check("no view past it", !MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0x3000));
    WANT(NtExtendSection(m, &size), OK);
    check("its size", size.QuadPart == 0x3000);
    LARGE_INTEGER len;
    check("the file's", GetFileSizeEx(f, &len) && len.QuadPart == 0x3000);
    char *all = MapViewOfFile(m, FILE_MAP_WRITE, 0, 0, 0x3000);
    check("a view of all", all && !memcmp(all, "start", 5));
    MEMORY_BASIC_INFORMATION mbi;
    check("the old view is as it was", VirtualQuery(old, &mbi, sizeof mbi) && mbi.RegionSize == 0x1000);
    if (all) {
        all[0x2FFF] = 'z', old[0] = 'S';
        check("one file", all[0] == 'S');
        UnmapViewOfFile(all);
    }
    UnmapViewOfFile(old);
    size.QuadPart = 1;
    WANT(NtExtendSection(m, &size), OK);
    check("it does not shrink", GetFileSizeEx(f, &len) && len.QuadPart == 0x3000);
    // Not 0x3000 on Windows.
    observe("the size told", size.QuadPart);
    HANDLE weak = NULL;
    DuplicateHandle(GetCurrentProcess(), m, GetCurrentProcess(), &weak, SECTION_QUERY, FALSE, 0);
    WANT(NtExtendSection(weak, &size), E_DENIED);
    CloseHandle(weak);
    CloseHandle(m);
    CloseHandle(f);
    DeleteFileW(path);
    size.QuadPart = 0x1000;
    WANT(NtCreateSection(&m, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL), OK);
    size.QuadPart = 0x2000;
    observe("a section of the pagefile", (ULONG)NtExtendSection(m, &size));
    WANT(NtExtendSection(m, NULL), E_AV);
    CloseHandle(m);
}

int main(void) {
    const char *const names[] = {"QueryEaFile", "SetEaFile", "ExtendSection"};
    twins(names, 3);
    GetTempPathW(MAX_PATH - 20, path);
    wcscat(path, L"p05files.bin");
    attributes();
    made_with();
    section();
    printf("failures: %d\n", fails);
    return fails != 0;
}
