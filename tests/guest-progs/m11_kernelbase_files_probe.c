// level: crt
// cflags: -fms-extensions
//
// M11, D1444, observation only: what Windows answers where kernelbase's functions for
// files, volumes and the environment had to choose. It prints no names of volumes, no
// sizes of disks and no paths of the machine. Asked together, for one run:
//   expand     ExpandEnvironmentStringsA in the process's code page and in UTF-8
//   variables  names and values longer than a counted string
//   patterns   long patterns below \\?\ and in a long directory
//   temp       GetTempFileName that fails: the error, and what the buffer has
//   move       a move to another volume while the file is open
//   volumes    every volume function with odd names and small buffers
//   devices    DefineDosDevice and QueryDosDevice with odd names and small buffers
//   datafile   LoadLibraryEx's kinds of data file, their tags, sharing and FreeLibrary
//   utf8       names and answers that need more bytes than units
#include "edges.h"
#include <winioctl.h>

static WCHAR big[70000], out[70000];

static const char *error(BOOL ok) {
    static char text[4][20];
    static int i;
    DWORD e = GetLastError();
    char *t = text[i = (i + 1) % 4];
    sprintf(t, ok ? "ok" : "error %lu", e);
    return t;
}

// ------------------------------------------------------------ environment

static void expand_of(const char *what, const char *source) {
    static const DWORD SIZES[] = {0, 1, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 40};
    for (int i = 0; i < 14; i++) {
        char to[41];
        memset(to, 0x23, 40), to[40] = 0;
        SetLastError(777);
        DWORD n = ExpandEnvironmentStringsA(source, SIZES[i] ? to : NULL, SIZES[i]);
        DWORD e = GetLastError();
        printf("expand %s, room %lu: %lu, error %lu, bytes", what, SIZES[i], n, e);
        for (int k = 0; k < 14 && to[k] != '#'; k++)
            printf(" %02X", (BYTE)to[k]);
        printf("\n");
    }
}
static void expand(void) {
    WCHAR w[41];
    SetEnvironmentVariableW(L"EDGES", L"value");
    SetEnvironmentVariableW(L"EURO", L"\x20AC\x20AC");
    expand_of("of ten", "ab%EDGES%cde");
    expand_of("of nothing", "");
    expand_of("of a variable that is not set", "%NOT_SET%");
    expand_of("of two euros", "%EURO%");
    for (DWORD room = 0; room < 14; room++) {
        wmemset(w, '#', 40)[40] = 0;
        SetLastError(777);
        DWORD n = ExpandEnvironmentStringsW(L"ab%EDGES%cde", w, room);
        DWORD e = GetLastError();
        printf("expand W, room %lu: %lu, error %lu, '%ls'\n", room, n, e, w);
    }
    // Longer than a counted string, before it is expanded and after.
    static const int LONG_ONES[] = {32765, 32766, 32767, 32768, 60000};
    for (int i = 0; i < 5; i++) {
        wmemset(big, 'e', 70000);
        big[LONG_ONES[i]] = 0;
        SetLastError(777);
        DWORD n = ExpandEnvironmentStringsW(big, out, 70000);
        DWORD e = GetLastError();
        printf("expand W, a text of %d: %lu, error %lu, %d units written\n", LONG_ONES[i], n, e, n ? (int)wcslen(out) : -1);
        big[30000] = 0;
        SetEnvironmentVariableW(L"BIG", big);
        SetLastError(777);
        wcscpy(big, L"%BIG%%BIG%%BIG%");
        n = ExpandEnvironmentStringsW(big + (i < 2 ? 5 * (2 - i) : 0), out, 70000);
        e = GetLastError();
        if (i < 3)
            printf("expand W, to %d: %lu, error %lu, %d units written\n", 30000 * (i + 1), n, e, n ? (int)wcslen(out) : -1);
        SetEnvironmentVariableW(L"BIG", NULL);
    }
}
static void expand_utf8(void) { in_utf8("expand-child", "expand in UTF-8"); }

static void variables(void) {
    static const int LENGTHS[] = {32765, 32766, 32767, 32768, 40000, 65535, 65536, 65540};
    for (int i = 0; i < 8; i++) {
        int n = LENGTHS[i];
        wmemset(big, 'v', n)[n] = 0;
        SetEnvironmentVariableW(L"EDGES", L"before");
        SetLastError(777);
        BOOL r = SetEnvironmentVariableW(L"EDGES", big);
        printf("variables: a value of %d: %s", n, error(r));
        SetLastError(777);
        DWORD got = GetEnvironmentVariableW(L"EDGES", out, 70000);
        printf("; read %lu, %s; without room %lu", got, error(got != 0), GetEnvironmentVariableW(L"EDGES", NULL, 0));
        printf("; with room for it %lu\n", GetEnvironmentVariableW(L"EDGES", out, n));
        SetEnvironmentVariableW(L"EDGES", NULL);
        SetLastError(777);
        r = SetEnvironmentVariableW(big, L"x");
        printf("variables: a name of %d: %s", n, error(r));
        SetLastError(777);
        got = GetEnvironmentVariableW(big, out, 100);
        printf("; read %lu, %s\n", got, error(got != 0));
        SetEnvironmentVariableW(big, NULL);
    }
    static const WCHAR *const NAMES[] = {L"", L"=", L"=x", L"a=b", L"a="};
    for (int i = 0; i < 5; i++) {
        SetLastError(777);
        printf("variables: the name '%ls': %s\n", NAMES[i], error(SetEnvironmentVariableW(NAMES[i], L"x")));
        SetLastError(777);
        printf("variables: the name '%ls', removed: %s\n", NAMES[i], error(SetEnvironmentVariableW(NAMES[i], NULL)));
    }
    SetLastError(777);
    printf("variables: no name: %s", error(SetEnvironmentVariableW(NULL, L"x")));
    SetLastError(777);
    printf("; read %s\n", error(GetEnvironmentVariableW(NULL, out, 100) != 0));
    SetLastError(777);
    printf("variables: one that is not there, removed: %s\n", error(SetEnvironmentVariableW(L"NOT_SET", NULL)));
    SetEnvironmentVariableW(L"EDGES", L"");
    SetLastError(777);
    DWORD n = GetEnvironmentVariableW(L"EDGES", out, 100);
    printf("variables: an empty one: %lu, error %lu", n, GetLastError());
    n = GetEnvironmentVariableW(L"EDGES", NULL, 0);
    printf("; without room %lu\n", n);
}

// ------------------------------------------------------------ files

static void patterns(void) {
    static WCHAR long_dir[1000], pattern[2000];
    WIN32_FIND_DATAW d;
    swprintf(long_dir, 1000, L"\\\\?\\%ls", directory);
    for (int i = 0; i < 2; i++) {
        size_t n = wcslen(long_dir);
        long_dir[n] = '\\';
        wmemset(long_dir + n + 1, 'd' + i, 150)[150] = 0;
        printf("patterns: a directory of 150 characters more: %s\n", error(CreateDirectoryW(long_dir, NULL)));
    }
    swprintf(pattern, 2000, L"%ls\\needle.txt", long_dir);
    spill(pattern, "x", 1);
    static const int LENGTHS[] = {10, 254, 255, 256, 300, 1200};
    for (int i = 0; i < 6; i++)
        for (int kind = 0; kind < 2; kind++) {
            int base = swprintf(pattern, 2000, L"%ls\\", kind ? long_dir : L"."), n = LENGTHS[i];
            if (!kind)
                base = swprintf(pattern, 2000, L"\\\\?\\%ls\\", directory), spill(L"needle.txt", "x", 1);
            wmemset(pattern + base, '*', n);
            wcscpy(pattern + base + n - 10, L"needle.txt");
            SetLastError(777);
            HANDLE h = FindFirstFileW(pattern, &d);
            printf("patterns: %d characters below \\\\?\\%s: %s\n", n, kind ? ", a long directory" : "",
                   error(h != INVALID_HANDLE_VALUE));
            if (h != INVALID_HANDLE_VALUE)
                FindClose(h);
        }
    swprintf(pattern, 2000, L"%ls\\needle.txt", long_dir);
    DeleteFileW(pattern);
    RemoveDirectoryW(long_dir);
    long_dir[wcslen(long_dir) - 151] = 0;
    RemoveDirectoryW(long_dir);
}

static void temp_of(const char *what, const WCHAR *path, const WCHAR *prefix, UINT unique) {
    WCHAR to[MAX_PATH + 1];
    DWORD code = 0;
    UINT n = 0;
    wmemset(to, '#', MAX_PATH)[MAX_PATH] = 0;
    SetLastError(777);
    FAULT_CODE(code, n = GetTempFileNameW(path, prefix, unique, to));
    DWORD e = GetLastError();
    WCHAR *name = wcsrchr(to, '\\');
    // The number of a file that was made differs from run to run.
    int there = n && is_there(to);
    printf("temp %s: %s, error %lu, exception 0x%lX, the buffer %s", what, n ? unique ? "the number" : "a number" : "0", n ? 0 : e,
           code, to[0] == '#' ? "untouched" : to[0] ? "has a name" : "empty");
    if (unique && name)
        printf(" that ends in %ls", name);
    printf(", %s\n", there ? "a file is there" : "no file");
    if (there && !unique)
        DeleteFileW(to);
}
static void temp(void) {
    static WCHAR path[600];
    spill(L"plain.txt", "x", 1);
    temp_of("of .", L".", L"abcd", 0);
    temp_of("of . and a number", L".", L"abcd", 0x12AB);
    temp_of("of . and a large number", L".", L"ab", 0x5000A);
    temp_of("of . and 0x10000", L".", L"ab", 0x10000);
    temp_of("without a prefix", L".", NULL, 7);
    temp_of("of an empty prefix", L".", L"", 7);
    temp_of("of an empty path", L"", L"ab", 0);
    temp_of("of an empty path and a number", L"", L"ab", 7);
    temp_of("of a missing directory", L".\\missing", L"ab", 0);
    temp_of("of a missing directory of a missing one", L".\\missing\\too", L"ab", 0);
    temp_of("of a missing directory and a number", L".\\missing", L"ab", 7);
    temp_of("of a file", L".\\plain.txt", L"ab", 0);
    temp_of("of a file and a number", L".\\plain.txt", L"ab", 7);
    temp_of("of a bad name", L".\\a|b", L"ab", 0);
    temp_of("of a bad prefix", L".", L"a|b", 0);
    temp_of("of a prefix with a backslash", L".", L"a\\b", 0);
    temp_of("without a path", NULL, L"ab", 7);
    temp_of("of a bad pointer to the prefix", L".", (WCHAR *)nowhere, 7);
    for (int n = 240; n <= 262; n++) {
        char what[40];
        wmemset(path, 'p', n)[n] = 0;
        sprintf(what, "of a path of %d", n);
        temp_of(what, path, L"ab", 7);
    }
}

static void move(void) {
    WCHAR other[40] = L"", self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    for (WCHAR c = 'C'; c <= 'Z' && !other[0]; c++) {
        WCHAR root[] = {c, ':', '\\', 0};
        if (towupper(directory[0]) != c && GetDriveTypeW(root) == DRIVE_FIXED) {
            swprintf(other, 40, L"%c:\\minwine-move-probe.txt", c);
            HANDLE h = CreateFileW(other, GENERIC_WRITE, 7, NULL, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE, NULL);
            if (h == INVALID_HANDLE_VALUE)
                other[0] = 0;
            else
                CloseHandle(h);
        }
    }
    printf("move: a second volume: %s\n", other[0] ? "yes" : "no");
    if (!other[0])
        return;
    static const struct {
        const char *what;
        DWORD access, share, flags;
    } OPEN[] = {
        {"nobody has it", 0, 0, 0},
        {"read, shared with all", GENERIC_READ, 7, 0},
        {"read, shared with readers", GENERIC_READ, FILE_SHARE_READ, 0},
        {"read, shared with readers and writers", GENERIC_READ, 3, 0},
        {"written, shared with all", GENERIC_WRITE, 7, 0},
        {"written, shared with readers and deleters", GENERIC_WRITE, 5, 0},
        {"for deletion, shared with all", DELETE, 7, 0},
        {"for its attributes, shared with none", FILE_READ_ATTRIBUTES, 0, 0},
    };
    for (int i = 0; i < 8; i++)
        for (int kind = 0; kind < 3; kind++) {
            static const DWORD FLAGS[] = {0, MOVEFILE_COPY_ALLOWED, MOVEFILE_COPY_ALLOWED | MOVEFILE_REPLACE_EXISTING};
            spill(L"moved.txt", "moved", 5);
            DeleteFileW(other);
            if (kind == 2)
                spill(other, "older", 5);
            HANDLE h = OPEN[i].access ? CreateFileW(L"moved.txt", OPEN[i].access, OPEN[i].share, NULL, OPEN_EXISTING, 0, NULL) : NULL;
            SetLastError(777);
            BOOL r = MoveFileExW(L"moved.txt", other, FLAGS[kind]);
            printf("move, %s, flags %lu: %s", OPEN[i].what, FLAGS[kind], error(r));
            printf("; the source %s, the target %s", is_there(L"moved.txt") ? "is there" : "is gone",
                   is_there(other) ? "is there" : "is not there");
            if (h)
                CloseHandle(h);
            printf("; when it is closed the source %s\n", is_there(L"moved.txt") ? "is there" : "is gone");
            SetFileAttributesW(L"moved.txt", FILE_ATTRIBUTE_NORMAL);
        }
    // A file that may only be read, and a directory.
    spill(L"moved.txt", "moved", 5);
    DeleteFileW(other);
    SetFileAttributesW(L"moved.txt", FILE_ATTRIBUTE_READONLY);
    printf("move, one that is only for reading: %s", error(MoveFileExW(L"moved.txt", other, MOVEFILE_COPY_ALLOWED)));
    printf("; the source %s, the target %s\n", is_there(L"moved.txt") ? "is there" : "is gone",
           is_there(other) ? "is there" : "is not there");
    SetFileAttributesW(L"moved.txt", FILE_ATTRIBUTE_NORMAL);
    SetFileAttributesW(other, FILE_ATTRIBUTE_NORMAL);
    DeleteFileW(other);
    CreateDirectoryW(L"moved-dir", NULL);
    printf("move, a directory: %s\n", error(MoveFileExW(L"moved-dir", other, MOVEFILE_COPY_ALLOWED)));
    RemoveDirectoryW(L"moved-dir");
}

// ------------------------------------------------------------ volumes

static WCHAR volume[60];

static void drive_types(void) {
    static const WCHAR *const NAMES[] = {L"C:\\", L"C:", L"c:\\", L"C", L"C:\\Windows", L"C:\\Windows\\", L"\\\\?\\C:\\", L"\\\\?\\C:",
                                         L"\\\\.\\C:\\", L"\\", L"/", L"C:/", L"", L"1:\\", L"B:\\", L"\\\\server", L"NUL", L"C:\\missing\\"};
    for (int i = 0; i < 18; i++)
        printf("volumes, GetDriveTypeW '%ls': %u\n", NAMES[i], GetDriveTypeW(NAMES[i]));
    printf("volumes, GetDriveTypeW of nothing: %u, of the volume's name %u\n", GetDriveTypeW(NULL), GetDriveTypeW(volume));
    volume[wcslen(volume) - 1] = 0;
    printf("volumes, GetDriveTypeW of the volume's name without its last \\: %u\n", GetDriveTypeW(volume));
    wcscat(volume, L"\\");
}
static void root_questions(void) {
    static const WCHAR *const NAMES[] = {L"C:\\", L"C:", L"C:\\Windows", L"C:\\Windows\\", L"C:\\missing", L"\\\\?\\C:\\", L"\\\\?\\C:",
                                         L"\\", L".", L"", L"1:\\", L"B:\\", L"C:\\Windows\\win.ini", L"NUL", L"a|b"};
    PROC(HRESULT(WINAPI *)(const WCHAR *, void *), GetDiskSpaceInformationW);
    for (int i = 0; i < 16; i++) {
        const WCHAR *name = i < 15 ? NAMES[i] : NULL;
        ULARGE_INTEGER a, b, c;
        DWORD n = 0, m = 0;
        ULONGLONG info[16];
        WCHAR label[MAX_PATH], text[80];
        swprintf(text, 80, name ? L"'%ls'" : L"no name", name);
        SetLastError(777);
        printf("volumes, %ls: GetDiskFreeSpaceExW %s", text, error(GetDiskFreeSpaceExW(name, &a, &b, &c)));
        SetLastError(777);
        printf(", GetDiskFreeSpaceW %s", error(GetDiskFreeSpaceW(name, &n, &n, &n, &n)));
        SetLastError(777);
        printf(", GetVolumeInformationW %s", error(GetVolumeInformationW(name, label, MAX_PATH, &n, &n, &n, label, MAX_PATH)));
        if (p_GetDiskSpaceInformationW)
            printf(", GetDiskSpaceInformationW 0x%lX", p_GetDiskSpaceInformationW(name, info));
        SetLastError(777);
        printf(", GetVolumeNameForVolumeMountPointW %s", error(GetVolumeNameForVolumeMountPointW(name, label, 60)));
        SetLastError(777);
        printf(", GetVolumePathNamesForVolumeNameW %s\n", error(GetVolumePathNamesForVolumeNameW(name, label, MAX_PATH, &m)));
    }
}
static void small_ones(void) {
    static const DWORD ROOM[] = {0, 1, 2, 3, 4, 5, 10, 48, 49, 50, 51, 60};
    for (int i = 0; i < 12; i++) {
        WCHAR w[61];
        DWORD needs = 777, room = ROOM[i];
#define SMALL(name, call)                                                                                  \
    do {                                                                                                   \
        wmemset(w, '#', 60)[60] = 0;                                                                       \
        SetLastError(777);                                                                                 \
        BOOL r = call;                                                                                     \
        printf("volumes, room %lu, " name ": %s, %s", room, error(r), w[0] == '#' ? "untouched" : w[0] ? "a name" : "empty"); \
    } while (0)
        SMALL("GetVolumePathNameW C:\\Windows", GetVolumePathNameW(L"C:\\Windows", w, room));
        printf("\n");
        SMALL("GetVolumeNameForVolumeMountPointW", GetVolumeNameForVolumeMountPointW(L"C:\\", w, room));
        printf("\n");
        SMALL("GetVolumePathNamesForVolumeNameW", GetVolumePathNamesForVolumeNameW(volume, w, room, &needs));
        printf(", needs %lu\n", needs);
        HANDLE h;
        SMALL("FindFirstVolumeW", (h = FindFirstVolumeW(w, room)) != INVALID_HANDLE_VALUE);
        printf("\n");
        if (h != INVALID_HANDLE_VALUE)
            FindVolumeClose(h);
        h = FindFirstVolumeW(w, 60);
        SMALL("FindNextVolumeW", FindNextVolumeW(h, w, room));
        printf("\n");
        // Whether the one that did not fit is told again.
        int more = 0;
        while (FindNextVolumeW(h, w, 60))
            more++;
        int all = 1;
        FindVolumeClose(h);
        h = FindFirstVolumeW(w, 60);
        while (FindNextVolumeW(h, w, 60))
            all++;
        FindVolumeClose(h);
        printf("volumes, after that one the search tells %d fewer than there are\n", all - 1 - more);
        SMALL("GetLogicalDriveStringsW", GetLogicalDriveStringsW(room, w) != 0);
        printf("\n");
    }
    SetLastError(777);
    printf("volumes, GetVolumePathNamesForVolumeNameW without a length: %s\n",
           error(GetVolumePathNamesForVolumeNameW(volume, out, 60, NULL)));
    SetLastError(777);
    BOOL r = FindNextVolumeW(INVALID_HANDLE_VALUE, out, 60);
    printf("volumes, FindNextVolumeW of no search: %s", error(r));
    SetLastError(777);
    r = FindVolumeClose(INVALID_HANDLE_VALUE);
    printf(", FindVolumeClose: %s\n", error(r));
}
static void path_names(void) {
    static const WCHAR *const NAMES[] = {L"C:\\Windows\\win.ini", L"C:", L"C:\\missing\\too", L"\\", L"", L"1:\\", L"B:\\x", L"\\\\?\\C:\\Windows",
                                         L"\\\\.\\C:\\Windows", L"NUL", L"C:\\Windows\\", L"c:\\windows", L"C:/Windows", L"a|b", L"\\\\server\\share\\x"};
    for (int i = 0; i < 15; i++) {
        SetLastError(777);
        BOOL r = GetVolumePathNameW(NAMES[i], out, MAX_PATH);
        printf("volumes, GetVolumePathNameW '%ls': %s", NAMES[i], error(r));
        if (r && i != 3 && i != 4 && i != 13)
            printf(", '%ls'", out);
        printf("\n");
    }
}
static void volumes(void) {
    printf("volumes: the volume of C:\\: %s\n", error(GetVolumeNameForVolumeMountPointW(L"C:\\", volume, 60)));
    drive_types();
    root_questions();
    small_ones();
    path_names();
}

// ------------------------------------------------------------ device names

static void devices(void) {
    static const DWORD ROOM[] = {0, 1, 5, 6, 7, 8, 14, 15, 16, 20};
    static const struct {
        const WCHAR *name, *target;
        DWORD flags;
    } DEFINE[] = {
        {L"EDGES:", L"C:\\x", 0},          {L"EDGES:", L"D:\\y", 0},          {L"EDGES:", NULL, 0},
        {L"EDGES:", L"C:", 2 | 4},         {L"EDGES:", L"D:\\", 2 | 4},       {L"EDGES:", L"D:\\", 2},
        {L"EDGES:", NULL, 2},              {L"EDGES:", NULL, 2},              {L"EDGES:", L"\\Device\\X", 1},
        {L"edges:", L"\\Device\\Y", 1},    {L"EDGES:", L"\\device\\x", 7},    {L"EDGES:", NULL, 4},
        {L"EDGES:", L"\\Device\\Y", 7},    {L"EDGES", L"C:\\x", 0},           {L"EDGES", NULL, 2},
        {L"ED\\GES", L"C:\\x", 0},         {L"ED\\GES", NULL, 2},             {L"", L"C:\\x", 0},
        {L"EDGES:", L"", 0},               {L"EDGES:", NULL, 2},              {L"EDGES:", L"C:\\x", 0x10},
        {NULL, L"C:\\x", 0},
    };
    for (int i = 0; i < 22; i++) {
        SetLastError(777);
        BOOL r = DefineDosDeviceW(DEFINE[i].flags, DEFINE[i].name, DEFINE[i].target);
        printf("devices, DefineDosDeviceW %lu '%ls' '%ls': %s", DEFINE[i].flags, DEFINE[i].name ? DEFINE[i].name : L"(none)",
               DEFINE[i].target ? DEFINE[i].target : L"(none)", error(r));
        SetLastError(777);
        DWORD n = QueryDosDeviceW(L"EDGES:", out, 1000);
        printf("; then %lu, %s:", n, error(n != 0));
        for (WCHAR *p = out; n && *p; p += wcslen(p) + 1)
            printf(" '%ls'", p);
        printf("\n");
    }
    while (DefineDosDeviceW(DDD_REMOVE_DEFINITION, L"EDGES:", NULL) && QueryDosDeviceW(L"EDGES:", out, 100))
        ;
    DefineDosDeviceW(0, L"EDGES:", L"C:\\x");
    for (int i = 0; i < 10; i++) {
        WCHAR w[41];
        char a[41];
        wmemset(w, '#', 40)[40] = 0;
        SetLastError(777);
        DWORD n = QueryDosDeviceW(L"EDGES:", w, ROOM[i]);
        printf("devices, QueryDosDeviceW, room %lu: %lu, %s, %s", ROOM[i], n, error(n != 0), w[0] == '#' ? "untouched" : "written");
        memset(a, '#', 40);
        SetLastError(777);
        n = QueryDosDeviceA("EDGES:", a, ROOM[i]);
        printf("; A: %lu, %s, %s", n, error(n != 0), a[0] == '#' ? "untouched" : "written");
        wmemset(w, '#', 40)[40] = 0;
        SetLastError(777);
        n = QueryDosDeviceW(NULL, w, ROOM[i]);
        printf("; all: %lu, %s, %s\n", n, error(n != 0), w[0] == '#' ? "untouched" : "written");
    }
    static const WCHAR *const NAMES[] = {L"EDGES:\\", L"edges:", L"", L"C:\\", L"\\\\.\\C:", L"MISSING", L"ED|GES"};
    for (int i = 0; i < 7; i++) {
        SetLastError(777);
        DWORD n = QueryDosDeviceW(NAMES[i], out, 1000);
        printf("devices, QueryDosDeviceW '%ls': %s\n", NAMES[i], error(n != 0));
    }
    SetLastError(777);
    printf("devices, QueryDosDeviceW without a buffer: %s\n", error(QueryDosDeviceW(L"C:", NULL, 0) != 0));
    DefineDosDeviceW(DDD_REMOVE_DEFINITION, L"EDGES:", NULL);
}

// ------------------------------------------------------------ data files

static void datafile(void) {
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    CopyFileW(self, L"data.bin", FALSE);
    spill(L"text.bin", "MZ is no image", 14);
    spill(L"empty.bin", "", 0);
    static const DWORD FLAGS[] = {LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE, LOAD_LIBRARY_AS_IMAGE_RESOURCE,
                                  LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
                                  LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
                                  LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE};
    static const WCHAR *const FILES[] = {L".\\data.bin", L".\\text.bin", L".\\empty.bin", L".\\missing.bin", L".", L""};
    for (int i = 0; i < 6; i++)
        for (int f = 0; f < 6; f++) {
            SetLastError(777);
            HMODULE m = LoadLibraryExW(FILES[f], NULL, FLAGS[i]);
            printf("datafile 0x%lX '%ls': %s", FLAGS[i], FILES[f], error(m != NULL));
            if (m) {
                SetLastError(777);
                HMODULE again = LoadLibraryExW(FILES[f], NULL, FLAGS[i]);
                printf(", tag %d, again %s%s", (int)((ULONG_PTR)m & 3), error(again != NULL), again == m ? " the same" : "");
                static const DWORD ACCESS[] = {GENERIC_READ, GENERIC_WRITE, DELETE};
                for (int a = 0; a < 3; a++) {
                    SetLastError(777);
                    HANDLE h = CreateFileW(FILES[f], ACCESS[a], 7, NULL, OPEN_EXISTING, 0, NULL);
                    printf(", %s %s", a == 0 ? "read" : a == 1 ? "write" : "delete", error(h != INVALID_HANDLE_VALUE));
                    if (h != INVALID_HANDLE_VALUE)
                        CloseHandle(h);
                }
                int frees = 0;
                SetLastError(777);
                while (frees < 5 && FreeLibrary(m))
                    frees++;
                printf(", freed %d times", frees);
                if (frees < 5)
                    printf(" and then %s", error(0));
                if (again && again != m)
                    FreeLibrary(again);
            }
            printf("\n");
        }
    SetLastError(777);
    BOOL r = FreeLibrary((HMODULE)((BYTE *)GetModuleHandleW(NULL) + 1));
    printf("datafile, FreeLibrary of our image as a data file: %s\n", error(r));
    SetLastError(777);
    r = FreeLibrary((HMODULE)(nowhere + 1));
    printf("datafile, of memory that is no module: %s\n", error(r));
    SetLastError(777);
    r = FreeLibrary(NULL);
    printf("datafile, of nothing: %s\n", error(r));
    // One that a writer has open.
    for (int i = 0; i < 6; i++) {
        HANDLE h = CreateFileW(L"data.bin", GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
        SetLastError(777);
        HMODULE m = LoadLibraryExW(L".\\data.bin", NULL, FLAGS[i]);
        printf("datafile 0x%lX of a file with a writer: %s\n", FLAGS[i], error(m != NULL));
        if (m)
            FreeLibrary(m);
        CloseHandle(h);
    }
}

// ------------------------------------------------------------ UTF-8

static void utf8_child(void) {
    static WCHAR name[300];
    static char a[2000];
    printf("utf8: the code page is %u\n", GetACP());
    static const int LENGTHS[] = {85, 86, 87, 88, 100, 200};
    CreateDirectoryW(L"euros", NULL);
    for (int i = 0; i < 6; i++) {
        WIN32_FIND_DATAA d;
        int n = LENGTHS[i];
        wcscpy(name, L"euros\\");
        wmemset(name + 6, 0x20AC, n)[n] = 0;
        spill(name, "x", 1);
        memset(&d, '#', sizeof d);
        SetLastError(777);
        HANDLE h = FindFirstFileA("euros\\*", &d);
        BOOL r = h != INVALID_HANDLE_VALUE;
        printf("utf8, a file name of %d euros: FindFirstFileA %s", n, error(r));
        for (int k = 0; r && k < 4; k++) {
            memset(&d, '#', sizeof d);
            SetLastError(777);
            BOOL next = FindNextFileA(h, &d);
            printf(", next %s", error(next));
            if (next)
                printf(" of %d bytes", (int)strnlen(d.cFileName, MAX_PATH));
        }
        if (r)
            FindClose(h);
        char pattern[20] = "euros\\\xE2\x82\xAC*";
        memset(&d, '#', sizeof d);
        SetLastError(777);
        h = FindFirstFileA(pattern, &d);
        r = h != INVALID_HANDLE_VALUE;
        printf("; found at once: %s, the name %s\n", error(r), d.cFileName[0] == '#' ? "untouched" : d.cFileName[0] ? "written" : "empty");
        if (r)
            FindClose(h);
        // The same as a path and as a current directory.
        static const DWORD ROOM[] = {0, 10, 2000};
        for (int k = 0; k < 3; k++) {
            HANDLE f = CreateFileW(name, 0, 7, NULL, OPEN_EXISTING, 0, NULL);
            DWORD full = GetFinalPathNameByHandleA(f, a, ROOM[k], 0), rest = (DWORD)strlen("\\\\?\\");
            DWORD at = GetCurrentDirectoryA(0, NULL);
            printf("utf8, room %lu: GetFinalPathNameByHandleA %d bytes for the file's part", ROOM[k],
                   full ? (int)(full - rest - (at - 1) - 1) : -1);
            CloseHandle(f);
            WideCharToMultiByte(CP_UTF8, 0, name, -1, (char *)out, 2000, NULL, NULL);
            full = GetFullPathNameA((char *)out, ROOM[k], a, NULL);
            printf(", GetFullPathNameA %d\n", full ? (int)(full - (at - 1) - 1) : -1);
        }
        DeleteFileW(name);
    }
    RemoveDirectoryW(L"euros");
    // Volumes in A: the sizes that are told.
    static const DWORD ROOM[] = {0, 3, 4, 260};
    for (int i = 0; i < 4; i++) {
        SetLastError(777);
        BOOL r = GetVolumePathNameA("C:\\Windows", a, ROOM[i]);
        printf("utf8, GetVolumePathNameA, room %lu: %s", ROOM[i], error(r));
        SetLastError(777);
        DWORD n = GetLogicalDriveStringsA(ROOM[i], a);
        printf("; GetLogicalDriveStringsA %s\n", error(n != 0));
    }
}
static void utf8(void) { in_utf8("utf8-child", "utf8"); }

static const struct part PARTS[] = {
    {"expand", expand, ASKED},     {"expand8", expand_utf8, ASKED}, {"expand-child", expand, INNER}, {"variables", variables, ASKED},
    {"patterns", patterns, ASKED}, {"temp", temp, ASKED},           {"move", move, ASKED},           {"volumes", volumes, ASKED},
    {"devices", devices, ASKED},   {"datafile", datafile, ASKED},   {"utf8", utf8, ASKED},           {"utf8-child", utf8_child, INNER},
};
EDGES("m11_kernelbase_files_probe", PARTS)
