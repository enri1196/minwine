// level: crt
// cflags: -fms-extensions
//
// M11, D1444: kernelbase's files, searches, copies, pipes and environment where
// threads share a handle, where the program's memory changes while it is read, where
// a pointer is bad, and in a process whose code page is UTF-8. Both widths (the 32-bit
// program, m11_wow64_kernelbase_files.c, includes this file).
//
// Asked of Windows too:
//   check F-next      two threads that read one search: each file comes once
//   check F-long      a pattern longer than 260 characters
//   check C-cancel    a cancelled copy takes away its own file, whatever the
//                     program's text says by then
//   check R-length    a new name goes on to its NUL, whatever its length says
//   check A-paths     what no name, an empty one and one that is no directory give
//   check A-sizes     what is said where a text does not fit, and long texts
//   check A-volumes   which names the functions for volumes and devices take
//   check A-names     what no name and an empty one give, function by function
//   check A-long      variables of more than 32767 characters
//   check N-alias     a bad alias of a private namespace does not stop the next call
//   check E-block     SetEnvironmentStringsW of odd blocks
//   check T-place     a temporary file whose name has no place is not made
//   check F-ends      a folder and a drive whose names end in different ways
//   check U-utf8      in UTF-8: names that need more bytes than units, the file part of
//                     a path, sizes that are needed
//   check U-line      the command line of such a process
//   check X-many      eighty data files at the same time that nobody else may write
// minwine's own:
//   check F-close     one search closed by two threads at the same time
//   check F-gone      a search closed while another thread reads it
//   check F-wild      handles that are no search
//   check T-name      GetTempFileNameW makes the file it was asked for, whatever
//                     another thread writes into the buffer
//   check U-grow      a text that becomes longer in UTF-16 while it is converted, which
//                     spoils the heap of a process of Windows' too (run B25)
//   check V-next      one search for volumes read by two threads
//   check V-close     one closed by two threads at the same time
//   check E-heap      a thread that has the heap locked asks for a variable while
//                     another copies the whole environment
//   check L-files     what stays open or allocated when a pointer is bad
// Fails until minwine's NT layer keeps these attributes (runs C38 and C40):
//   check F-kept      files that are made hidden, for the system or temporary
// Asked of Windows, not compared yet:
//   check F-over      a folder under each disposition, which prints only
#include "edges.h"

typedef BOOL(WINAPI *Next)(HANDLE, void *);

// ------------------------------------------------------------ searches

enum { FILES = 600 };
static HANDLE search;
static volatile LONG seen[FILES], torn, go;

static DWORD WINAPI reads_search(void *p) {
    WIN32_FIND_DATAW d;
    (void)p;
    while (!go)
        YieldProcessor();
    while (FindNextFileW(search, &d)) {
        int n = -1;
        WCHAR again[40];
        swscanf(d.cFileName, L"f%d.", &n);
        if (n >= 0 && n < FILES) {
            swprintf(again, 40, L"f%d.a-name-that-is-long", n);
            InterlockedIncrement(&seen[n]);
            if (wcscmp(again, d.cFileName))
                InterlockedIncrement(&torn);
        } else if (wcscmp(d.cFileName, L".."))
            InterlockedIncrement(&torn);
    }
    if (GetLastError() != ERROR_NO_MORE_FILES)
        InterlockedIncrement(&torn);
    return 0;
}
static void many_files(void) {
    CreateDirectoryW(L"many", NULL);
    for (int i = 0; i < FILES; i++) {
        WCHAR name[60];
        swprintf(name, 60, L"many\\f%d.a-name-that-is-long", i);
        CloseHandle(CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL));
    }
}
static void f_next(void) {
    int twice = 0, none = 0;
    many_files();
    for (int round = 0; round < 60; round++) {
        WIN32_FIND_DATAW d;
        HANDLE t[2];
        memset((void *)seen, 0, sizeof seen);
        go = 0;
        search = FindFirstFileW(L"many\\*", &d);
        for (int i = 0; i < 2; i++)
            t[i] = run(reads_search, NULL);
        go = 1;
        join(t[0]), join(t[1]);
        FindClose(search);
        for (int i = 0; i < FILES; i++)
            twice += seen[i] > 1, none += !seen[i];
    }
    if (twice || none || torn)
        printf("  60 times %d files: %d come twice, %d never, %ld are no name\n", FILES, twice, none, torn);
    check(!twice && !none && !torn, "F-next");
}

static void f_long(void) {
    static WCHAR pattern[1200];
    static const int LENGTHS[] = {200, 255, 256, 260, 261, 300, 1000};
    spill(L"needle.txt", "x", 1);
    for (int i = 0; i < 7; i++)
        for (int kind = 0; kind < 2; kind++) {
            WIN32_FIND_DATAW d = {0};
            int n = LENGTHS[i];
            wmemset(pattern, kind ? '?' : '*', n)[n] = 0;
            if (!kind)
                wcscpy(pattern + n - 10, L"needle.txt");
            SetLastError(777);
            HANDLE h = FindFirstFileW(pattern, &d);
            printf("observe F-long: %d of %s: %s, error %lu\n", n, kind ? "?" : "*", h == INVALID_HANDLE_VALUE ? "none" : "found",
                   h == INVALID_HANDLE_VALUE ? GetLastError() : 0);
            check(kind || h == INVALID_HANDLE_VALUE || !wcscmp(d.cFileName, L"needle.txt"), "F-long, the file");
            if (h != INVALID_HANDLE_VALUE)
                FindClose(h);
        }
}

enum { SEARCHES = 20000 };
static volatile LONG closed_at;
static BYTE closed_by[2][SEARCHES];
static DWORD WINAPI closes(void *p) {
    (void)p;
    for (LONG i = 0; i < SEARCHES; i++) {
        while (go <= i)
            YieldProcessor();
        closed_by[1][i] = FindClose(search) != 0;
        closed_at = i + 1;
    }
    return 0;
}
static void f_close(void) {
    WIN32_FIND_DATAW d;
    int both = 0, neither = 0;
    HANDLE t = run(closes, NULL);
    for (LONG i = 0; i < SEARCHES; i++) {
        search = FindFirstFileW(L"*", &d);
        go = i + 1;
        for (int k = 0; k < i % 64; k++)
            YieldProcessor();
        closed_by[0][i] = FindClose(search) != 0;
        while (closed_at <= i)
            YieldProcessor();
        both += closed_by[0][i] && closed_by[1][i], neither += !closed_by[0][i] && !closed_by[1][i];
    }
    join(t);
    if (both || neither)
        printf("  of %d searches %d are closed twice, %d never\n", SEARCHES, both, neither);
    check(!both && !neither && HeapValidate(GetProcessHeap(), 0, NULL), "F-close");
}

static DWORD WINAPI reads_until_gone(void *p) {
    WIN32_FIND_DATAW d;
    (void)p;
    go = 1;
    while (FindNextFileW(search, &d))
        if (d.cFileName[0] != 'f' && d.cFileName[0] != '.')
            InterlockedIncrement(&torn);
    return GetLastError();
}
static void f_gone(void) {
    WIN32_FIND_DATAW d;
    int odd = 0;
    many_files();
    for (int i = 0; i < 1500; i++) {
        DWORD e;
        go = 0;
        search = FindFirstFileW(L"many\\*", &d);
        HANDLE t = run(reads_until_gone, NULL);
        while (!go)
            YieldProcessor();
        for (int k = 0; k < i % 50 * 40; k++)
            YieldProcessor();
        FindClose(search);
        // What takes the memory that is free now.
        void *block[8];
        for (int k = 0; k < 8; k++)
            block[k] = memset(HeapAlloc(GetProcessHeap(), 0, k & 1 ? 48 : 65536), 'x', k & 1 ? 48 : 65536);
        WaitForSingleObject(t, INFINITE);
        GetExitCodeThread(t, &e);
        CloseHandle(t);
        odd += e != ERROR_INVALID_HANDLE && e != ERROR_NO_MORE_FILES;
        for (int k = 0; k < 8; k++)
            HeapFree(GetProcessHeap(), 0, block[k]);
    }
    if (odd || torn)
        printf("  of 1500 readers %d end with another error, %ld files are no name\n", odd, torn);
    check(!odd && !torn && HeapValidate(GetProcessHeap(), 0, NULL), "F-gone");
}

static void f_wild(void) {
    PROC(Next, FindNextStreamW);
    PROC(BOOL(WINAPI *)(HANDLE, DWORD *, WCHAR *), FindNextFileNameW);
    WIN32_FIND_DATAW d;
    static BYTE room[4096];
    ULONG_PTR wild[] = {8, 0x10000, (ULONG_PTR)nowhere, (ULONG_PTR)nowhere + 1, (ULONG_PTR)room, (ULONG_PTR)GetCurrentProcess()};
    for (int i = 0; i < 6; i++)
        for (int f = 0; f < 4; f++) {
            DWORD code = 0, n = 2000;
            BOOL r = 7;
            HANDLE h = (HANDLE)wild[i];
            SetLastError(777);
            FAULT_CODE(code, r = f == 0   ? FindNextFileW(h, &d)
                                 : f == 1 ? FindClose(h)
                                 : f == 2 ? p_FindNextStreamW(h, room)
                                          : p_FindNextFileNameW(h, &n, (WCHAR *)room));
            if (code || r || GetLastError() != ERROR_INVALID_HANDLE)
                printf("  handle %d, function %d: %d, exception 0x%lX\n", i, f, r, code);
            check(!code && !r && GetLastError() == ERROR_INVALID_HANDLE, "F-wild");
        }
    // A handle of one kind is none of another.
    HANDLE h = FindFirstFileW(L"*", &d);
    check(!p_FindNextStreamW(h, room) && GetLastError() == ERROR_INVALID_HANDLE, "F-wild, a file search read as streams");
    check(FindClose(h) && !FindClose(h) && !FindNextFileW(h, &d), "F-wild, a closed one");
}

// ------------------------------------------------------------ copies and names

static WCHAR *to;
static DWORD CALLBACK cancels(LARGE_INTEGER a, LARGE_INTEGER b, LARGE_INTEGER c, LARGE_INTEGER d, DWORD e, DWORD f, HANDLE g,
                              HANDLE h, void *p) {
    (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, (void)h, (void)p;
    wcscpy(to, L"other.txt");
    return PROGRESS_CANCEL;
}
static void c_cancel(void) {
    WCHAR name[40] = L"copy.txt";
    to = name;
    spill(L"from.txt", "from", 4);
    spill(L"other.txt", "precious", 8);
    SetLastError(777);
    BOOL r = CopyFileExW(L"from.txt", name, cancels, NULL, NULL, 0);
    printf("observe C-cancel: %d, error %lu; the copy is%s there\n", r, GetLastError(), is_there(L"copy.txt") ? "" : " not");
    check(is_there(L"other.txt"), "C-cancel, another file");
    check(!is_there(L"copy.txt"), "C-cancel, the copy");
}

static void r_length(void) {
    BYTE *page = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(page, 4096, MEM_COMMIT, PAGE_READWRITE);
    static const int MORE[] = {0, 2, 200, 4000, -10, -2000};
    // Windows reads as far as a NUL (run B25): without one behind the name, and with.
    for (int i = 0; i < 12; i++) {
        int more = MORE[i % 6], nul = i < 6 ? 2 : 0;
        DWORD code = 0, size = offsetof(FILE_RENAME_INFO, FileName) + 20;
        BOOL r = 0;
        FILE_RENAME_INFO *f = (FILE_RENAME_INFO *)(page + 4096 - size - nul);
        spill(L"name.txt", "x", 1);
        HANDLE h = CreateFileW(L"name.txt", DELETE | SYNCHRONIZE, 7, NULL, OPEN_EXISTING, 0, NULL);
        memset(f, 0, size + nul);
        f->ReplaceIfExists = TRUE;
        f->FileNameLength = 20 + more;
        wmemcpy(f->FileName, L"named1.txt", 10);
        SetLastError(777);
        FAULT_CODE(code, r = SetFileInformationByHandle(h, FileRenameInfo, f, size + nul));
        printf("observe R-length: a name of %d bytes where 20 are%s: %d, error %lu, exception 0x%lX; %s\n", 20 + more,
               nul ? " and a NUL" : "", r, r ? 0 : GetLastError(), code,
               is_there(L"named1.txt") ? "renamed" : is_there(L"name.txt") ? "not renamed" : "gone");
        check(!nul || (r && !code && is_there(L"named1.txt")), "R-length");
        CloseHandle(h);
        DeleteFileW(L"named1.txt");
    }
}

// ------------------------------------------------------------ Windows' answers

static BOOL opens(const WCHAR *name) {
    HANDLE h = CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    return h != INVALID_HANDLE_VALUE && CloseHandle(h);
}
static BOOL finds(const WCHAR *pattern) {
    WIN32_FIND_DATAW d;
    HANDLE h = FindFirstFileW(pattern, &d);
    return h != INVALID_HANDLE_VALUE && FindClose(h);
}
static BOOL flushes(const WCHAR *name, DWORD access) {
    HANDLE h = CreateFileW(name, access, 7, NULL, OPEN_EXISTING, 0, NULL);
    check(h != INVALID_HANDLE_VALUE, "A-paths, a file to flush");
    BOOL r = FlushFileBuffers(h);
    DWORD error = GetLastError();
    CloseHandle(h);
    SetLastError(error);
    return r;
}
static BOOL temp_in(const WCHAR *path, UINT number, WCHAR *out) { return GetTempFileNameW(path, L"ab", number, out) != 0; }

static void a_paths(void) {
    static WCHAR out[300], pattern[700];
    spill(L"a.txt", "a", 1);
    // The C runtime's calls in run C11, which give the error of these.
    FAILS(3, opens(L""));
    FAILS(3, CreateDirectoryW(NULL, NULL));
    FAILS(3, RemoveDirectoryW(NULL));
    FAILS(3, DeleteFileW(NULL));
    FAILS(3, MoveFileExW(NULL, L"b.txt", MOVEFILE_COPY_ALLOWED));
    FAILS(3, MoveFileExW(L"a.txt", NULL, MOVEFILE_COPY_ALLOWED));
    FAILS(126, FreeLibrary(NULL));
    // Windows: 1 (C11, _commit). Ours is the NT layer's answer, and it is a success.
    BOOL flushed = flushes(L"NUL", GENERIC_READ | GENERIC_WRITE);
    printf("observe A-paths: a flush of NUL: %s, error %lu\n", flushed ? "ok" : "fails", flushed ? 0 : GetLastError());
    FAILS(5, flushes(L"a.txt", GENERIC_READ));
    // Run B26.
    FAILS(267, temp_in(L".\\missing", 0, out));
    FAILS(267, temp_in(L".\\missing", 7, out));
    check(!wcscmp(out, L".\\missing"), "A-paths, the directory is in the buffer");
    FAILS(267, temp_in(L".\\a.txt", 7, out));
    check(temp_in(L"", 7, out) && !wcscmp(out, L"\\ab7.tmp"), "A-paths, an empty path");
    check(temp_in(NULL, 7, out) && !wcscmp(out, L"\\ab7.tmp"), "A-paths, no path");
    wmemset(pattern, 'x', 300)[248] = 0;
    wcscpy(out, L"kept");
    FAILS(111, temp_in(pattern, 7, out));
    check(!wcscmp(out, L"kept"), "A-paths, a long one leaves the buffer");
    pattern[247] = 0;
    FAILS(267, temp_in(pattern, 7, out));
    GetFullPathNameW(L".", 300, out, NULL);
    swprintf(pattern, 700, L"\\\\?\\%ls\\", out);
    size_t n = wcslen(pattern);
    wmemset(pattern + n, '*', 255)[255] = 0;
    check(finds(pattern), "A-paths, a pattern of 255");
    wmemset(pattern + n, '*', 256)[256] = 0;
    FAILS(87, finds(pattern));
}

static void a_sizes(void) {
    static WCHAR in[60002], out[60002];
    char narrow[300], narrow2[300];
    // ten bytes and the NUL
    for (DWORD room = 0; room < 14; room++) {
        memset(narrow, '#', sizeof narrow);
        DWORD n = ExpandEnvironmentStringsA("0123456789", narrow, room);
        check(n == (room < 12 ? 12 : 11), "A-sizes, ExpandEnvironmentStringsA");
        // Windows writes a NUL where there is no room at all (run B28).
        check(!room || narrow[0] == (room < 12 ? 0 : '0'), "A-sizes, its buffer");
        if (narrow[room] != '#')
            printf("observe A-sizes: with room %lu the byte behind it is 0x%02X\n", room, (BYTE)narrow[room]);
    }
    wmemset(in, 'x', 60000);
    check(ExpandEnvironmentStringsW(in, out, 60001) == 60001 && !wcscmp(in, out), "A-sizes, ExpandEnvironmentStringsW");
    spill(L"a.txt", "a", 1);
    HANDLE h = CreateFileW(L"a.txt", 0, 7, NULL, OPEN_EXISTING, 0, NULL);
    DWORD n = GetFinalPathNameByHandleW(h, out, 300, 0), w = GetFinalPathNameByHandleW(h, out, 0, 0);
    check(n && w == n + 1, "A-sizes, GetFinalPathNameByHandleW");
    n = GetFinalPathNameByHandleA(h, narrow, 300, 0);
    check(n == strlen(narrow), "A-sizes, GetFinalPathNameByHandleA");
    check(GetFinalPathNameByHandleA(h, narrow2, 0, 0) == n && GetFinalPathNameByHandleA(h, narrow2, n, 0) == n,
          "A-sizes, GetFinalPathNameByHandleA without the NUL");
    check(GetFinalPathNameByHandleA(h, narrow2, n + 1, 0) == n && !strcmp(narrow, narrow2), "A-sizes, the room it takes");
    CloseHandle(h);
}

typedef HRESULT(WINAPI *DiskSpace)(const WCHAR *, void *);
static void a_volumes(void) {
    static WCHAR out[1000];
    ULARGE_INTEGER bytes;
    DWORD n, a, b, c;
    BYTE space[96];
    DiskSpace disk_space = (DiskSpace)(void *)GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), "GetDiskSpaceInformationW");
    if (!disk_space)
        disk_space = (DiskSpace)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "GetDiskSpaceInformationW");
    static const struct {
        const WCHAR *name;
        DWORD ex, units, space;
    } ROWS[] = {{L"C:\\", 0, 0, 0},
                {L"C:", 0, 0, 0},
                {L"C:\\Windows", 0, 0, 0},
                {L".", 0, 0, 0},
                {L"\\", 0, 0, 0},
                {L"C:\\missing", 3, 2, 0xD0000034},
                {L"\\\\?\\C:", 1, 1, 0xD0000010},
                {L"", 3, 3, 0x80070003},
                {L"1:\\", 3, 3, 0xD000003A},
                {L"NUL", 1, 1, 0xD0000010},
                {L"a|b", 123, 123, 0xD0000033}};
    check(disk_space != NULL, "A-volumes, GetDiskSpaceInformationW is there");
    for (int i = 0; i < (int)(sizeof ROWS / sizeof *ROWS); i++) {
        DWORD ex = GetDiskFreeSpaceExW(ROWS[i].name, &bytes, NULL, NULL) ? 0 : GetLastError();
        DWORD units = GetDiskFreeSpaceW(ROWS[i].name, &n, &a, &b, &c) ? 0 : GetLastError();
        DWORD result = disk_space ? (DWORD)disk_space(ROWS[i].name, space) : 0;
        if (ex != ROWS[i].ex || units != ROWS[i].units || result != ROWS[i].space)
            printf("  '%ls': %lu, %lu, 0x%lX\n", ROWS[i].name, ex, units, result);
        check(ex == ROWS[i].ex && units == ROWS[i].units && result == ROWS[i].space, "A-volumes, the space");
    }
    check(GetVolumeNameForVolumeMountPointW(L"\\", out, 60), "A-volumes, the volume's name of \\");
    FAILS(2, GetVolumeNameForVolumeMountPointW(L"1:\\", out, 60));
    FAILS(2, GetVolumeNameForVolumeMountPointW(L"B:\\", out, 60));
    FAILS(4390, GetVolumeNameForVolumeMountPointW(L"C:\\Windows\\", out, 60));
    FAILS(87, GetVolumePathNamesForVolumeNameW(L"C:\\", out, 100, &n));
    FAILS(123, GetVolumePathNamesForVolumeNameW(L"C:", out, 100, &n));
    FAILS(6, QueryDosDeviceW(L"", out, 1000));
    FAILS(6, QueryDosDeviceW(L"C:\\", out, 1000));
    FAILS(161, QueryDosDeviceW(L"\\\\.\\C:", out, 1000));
    FAILS(2, QueryDosDeviceW(L"MISSING", out, 1000));
    FAILS(123, DefineDosDeviceW(0, L"EDGES:", L""));
    FAILS(87, DefineDosDeviceW(0, L"EDGES:", NULL));
    // Run B27.
    static const struct {
        const WCHAR *name, *path;
        DWORD error;
    } PATHS[] = {{L"C:\\Windows\\win.ini", L"C:\\", 0}, {L"c:\\windows", L"c:\\", 0},     {L"\\\\?\\C:\\Windows", L"\\\\?\\C:\\", 0},
                 {L"\\\\.\\C:\\Windows", L"\\\\.\\C:\\", 0}, {L"1:\\", L"", 2},             {L"B:\\x", L"", 2},
                 {L"\\\\server\\share\\x", L"", 123}};
    for (int i = 0; i < 7; i++) {
        BOOL r = GetVolumePathNameW(PATHS[i].name, out, 100);
        DWORD e = r ? 0 : GetLastError();
        if (e != PATHS[i].error || (r && wcscmp(out, PATHS[i].path)))
            printf("  '%ls': error %lu, '%ls'\n", PATHS[i].name, e, out);
        check(e == PATHS[i].error && (!r || !wcscmp(out, PATHS[i].path)), "A-volumes, GetVolumePathNameW");
    }
    wcscpy(out, L"kept");
    FAILS(206, GetVolumeNameForVolumeMountPointW(L"C:\\", out, 10));
    check(!out[0], "A-volumes, a small buffer is empty");
    FAILS(87, GetVolumeNameForVolumeMountPointW(L"C:\\", out, 0));
    SetCurrentDirectoryW(L"C:\\");
    check(GetVolumeInformationW(L"C:", NULL, 0, NULL, NULL, NULL, NULL, 0), "A-volumes, C: in its root");
    SetCurrentDirectoryW(L"C:\\Windows");
    FAILS(123, GetVolumeInformationW(L"C:", NULL, 0, NULL, NULL, NULL, NULL, 0));
    SetCurrentDirectoryW(directory);
}

// Names that are empty or not there (run B27), function by function.
static void a_names(void) {
    static WCHAR out[1000];
    WIN32_FIND_DATAW d;
    DWORD n = 100;
    static const WCHAR *const NAMES[] = {L"", NULL};
    spill(L"there.txt", "x", 1);
    CreateDirectoryW(L"there", NULL);
    for (int i = 0; i < 2; i++) {
        const WCHAR *w = NAMES[i];
        FAILS(3, opens(w));
        FAILS(3, GetFileAttributesW(w) != INVALID_FILE_ATTRIBUTES);
        FAILS(3, SetFileAttributesW(w, FILE_ATTRIBUTE_NORMAL));
        FAILS(3, GetCompressedFileSizeW(w, &n) != INVALID_FILE_SIZE);
        FAILS(3, DeleteFileW(w));
        FAILS(3, CreateDirectoryW(w, NULL));
        FAILS(3, CreateDirectoryExW(w, L"new", NULL));
        FAILS(3, CreateDirectoryExW(L"there", w, NULL));
        FAILS(3, CopyFileW(w, L"new.txt", FALSE));
        FAILS(3, MoveFileExW(w, L"new.txt", 0));
        FAILS(3, FindFirstFileW(w, &d) != INVALID_HANDLE_VALUE);
        FAILS(3, FindFirstFileNameW(w, 0, &n, out) != INVALID_HANDLE_VALUE);
        FAILS(3, FindFirstStreamW(w, FindStreamInfoStandard, out, 0) != INVALID_HANDLE_VALUE);
        FAILS(w ? 3 : 87, CreateSymbolicLinkW(w, L"there.txt", 2));
        FAILS(87, LoadLibraryExW(w, NULL, 0) != NULL);
        FAILS(87, LoadLibraryExW(w, NULL, LOAD_LIBRARY_AS_DATAFILE) != NULL);
    }
    // The DOS devices are there (runs A28 and C35).
    static const WCHAR *const DEVICES[] = {L"nul", L"NUL:", L"con", L"com1", L"C:\\Windows\\nul"};
    for (int i = 0; i < 5; i++) {
        DWORD had = GetFileAttributesW(DEVICES[i]);
        WIN32_FILE_ATTRIBUTE_DATA data = {0};
        check(had != INVALID_FILE_ATTRIBUTES, "A-names a device has attributes");
        SetLastError(777);
        BOOL ex = GetFileAttributesExW(DEVICES[i], GetFileExInfoStandard, &data);
        printf("observe A-names: %ls has 0x%lX; GetFileAttributesExW: %d, error %lu, 0x%lX\n", DEVICES[i], had, ex,
               GetLastError(), data.dwFileAttributes);
    }
    FAILS(123, SetCurrentDirectoryW(L""));
    FAILS(87, SetCurrentDirectoryW(NULL));
    // Kinds of data file.
    FAILS(87, LoadLibraryExW(L".\\there.txt", NULL, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE) != NULL);
    FAILS(5, LoadLibraryExW(L".", NULL, LOAD_LIBRARY_AS_DATAFILE) != NULL);
    spill(L"empty.bin", "", 0);
    FAILS(193, LoadLibraryExW(L".\\empty.bin", NULL, LOAD_LIBRARY_AS_IMAGE_RESOURCE) != NULL);
    HANDLE h = CreateFileW(L"there.txt", GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    FAILS(32, LoadLibraryExW(L".\\there.txt", NULL, LOAD_LIBRARY_AS_DATAFILE) != NULL);
    CloseHandle(h);
}

// Long variables are kept whole.
static void a_long(void) {
    static WCHAR big[70000], out[70000];
    static const int LENGTHS[] = {32766, 32767, 32768, 40000, 65535, 65536, 65540};
    for (int i = 0; i < 7; i++) {
        int n = LENGTHS[i];
        wmemset(big, 'v', n)[n] = 0;
        big[n - 1] = 'z';
        check(SetEnvironmentVariableW(L"EDGES", big), "A-long, a value is set");
        DWORD got = GetEnvironmentVariableW(L"EDGES", out, 70000);
        if ((int)got != n)
            printf("  %d characters are %lu\n", n, got);
        check((int)got == n && !wcscmp(big, out), "A-long, and read");
        check((int)GetEnvironmentVariableW(L"EDGES", out, n) == n + 1, "A-long, the size it needs");
        check(SetEnvironmentVariableW(big, L"x") && GetEnvironmentVariableW(big, out, 10) == 1, "A-long, a name");
        SetEnvironmentVariableW(big, NULL);
    }
    for (int n = 32767; n < 32769; n++) {
        wmemset(big, 'v', n + 2)[n + 2] = 0;
        big[0] = 'E', big[1] = '=', big[n + 3] = 0;
        BOOL r = SetEnvironmentStringsW(big);
        check(r == (n == 32767) && (r || GetLastError() == 87), "A-long, a block with a value of 32767 and of 32768");
        check(GetEnvironmentVariableW(L"E", out, 70000) == 32767, "A-long, what is then set");
    }
}

static WCHAR temp[MAX_PATH];
static volatile LONG stop;
static DWORD WINAPI changes_temp(void *p) {
    (void)p;
    while (!stop)
        for (int i = 0; i < 8; i++)
            if (temp[i] == 'g')
                temp[i] = 'q';
    return 0;
}
static void t_name(void) {
    CreateDirectoryW(L"temp", NULL);
    HANDLE t = run(changes_temp, NULL);
    for (int i = 0; i < 2000; i++)
        GetTempFileNameW(L"temp", L"ggg", 0, temp);
    stop = 1;
    join(t);
    WIN32_FIND_DATAW d;
    int wrong = 0, all = 0;
    HANDLE h = FindFirstFileW(L"temp\\*.tmp", &d);
    if (h != INVALID_HANDLE_VALUE)
        do
            all++, wrong += _wcsnicmp(d.cFileName, L"ggg", 3) != 0;
        while (FindNextFileW(h, &d));
    FindClose(h);
    if (wrong || all != 2000)
        printf("  of %d files %d have another name\n", all, wrong);
    check(!wrong && all == 2000, "T-name");
}

// ------------------------------------------------------------ namespaces

static DWORD WINAPI makes_namespace(void *p) {
    HANDLE b = CreateBoundaryDescriptorW(L"edges", 0);
    HANDLE n = CreatePrivateNamespaceW(NULL, b, p);
    DeleteBoundaryDescriptor(b);
    return n != NULL;
}
static void n_alias(void) {
    DWORD code = 0, made = 0;
    HANDLE b = CreateBoundaryDescriptorW(L"edges1", 0);
    HANDLE n = NULL;
    FAULT_CODE(code, n = CreatePrivateNamespaceW(NULL, b, (WCHAR *)nowhere));
    printf("observe N-alias: a bad alias gives %s, error %lu, exception 0x%lX\n", n ? "a handle" : "none", n ? 0 : GetLastError(), code);
    HANDLE t = run(makes_namespace, L"alias");
    if (WaitForSingleObject(t, 3000) != WAIT_OBJECT_0)
        check(0, "N-alias, the next call never ends");
    GetExitCodeThread(t, &made);
    check(made == 1, "N-alias");
}

// ------------------------------------------------------------ environment

static void block_with(const WCHAR *what, const WCHAR *block) {
    PROC(BOOL(WINAPI *)(const WCHAR *), SetEnvironmentStringsW);
    DWORD code = 0;
    BOOL r = 7;
    WCHAR v[20] = L"";
    LPWCH saved = GetEnvironmentStringsW();
    SetEnvironmentVariableW(L"EDGES", L"before");
    SetLastError(777);
    FAULT_CODE(code, r = p_SetEnvironmentStringsW(block));
    DWORD e = GetLastError();
    GetEnvironmentVariableW(L"EDGES", v, 20);
    LPWCH now = GetEnvironmentStringsW();
    int n = 0;
    for (WCHAR *p = now; *p; p += wcslen(p) + 1)
        n++;
    FreeEnvironmentStringsW(now);
    printf("observe E-block: %ls: %d, error %lu, exception 0x%lX; EDGES is '%ls', %s\n", what, r, r ? 0 : e, code, v,
           n == 0 ? "nothing is there" : n == 1 ? "one entry" : n == 2 ? "two entries" : "many entries");
    p_SetEnvironmentStringsW(saved);
    FreeEnvironmentStringsW(saved);
}
static void e_block(void) {
    static WCHAR big[140000];
    block_with(L"two entries", L"A=1\0EDGES=new\0");
    block_with(L"nothing", L"\0");
    block_with(L"no equals sign", L"A=1\0plain\0EDGES=new\0");
    block_with(L"an empty name", L"=x\0EDGES=new\0");
    block_with(L"a drive's directory", L"=C:=C:\\\0EDGES=new\0");
    block_with(L"a name with an equals sign before it", L"=x=1\0EDGES=new\0");
    block_with(L"one twice", L"EDGES=one\0EDGES=two\0");
    block_with(L"a bad pointer", (WCHAR *)nowhere);
    BYTE *page = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(page, 4096, MEM_COMMIT, PAGE_READWRITE);
    WCHAR *end = (WCHAR *)(page + 4096) - 12;
    wmemcpy(end, L"EDGES=new\0A=", 12);
    block_with(L"an end that is not there", end);
    static const int SIZES[] = {32765, 32766, 32767, 32768, 40000, 65533, 65534, 65535, 65536, 70000};
    for (int i = 0; i < 10; i++)
        for (int kind = 0; kind < 2; kind++) {
            WCHAR what[60];
            wmemset(big, 'n', 140000);
            if (!kind)
                big[1] = '=';
            big[SIZES[i]] = kind ? '=' : 0;
            wcscpy(big + SIZES[i] + kind, kind ? L"v" : L"");
            // Two NULs behind a value, and behind "=v".
            big[SIZES[i] + 1 + 2 * kind] = big[SIZES[i] + 2 + 2 * kind] = 0;
            swprintf(what, 60, L"%ls of %d", kind ? L"a name" : L"a value and all", SIZES[i]);
            block_with(what, big);
        }
    check(1, "E-block");
}

// ------------------------------------------------------------ UTF-8

#define EURO "\xE2\x82\xAC"

static void utf8_child(void) {
    char name[800] = "", got[1000], *part;
    WCHAR wide[300];
    WIN32_FIND_DATAA d;
    check(GetACP() == CP_UTF8, "U-utf8, the code page");
    // A file whose name has 255 characters, and 750 bytes.
    for (int i = 0; i < 245; i++)
        wide[i] = 0x20AC, strcat(name, EURO);
    wcscpy(wide + 245, L".long"), strcat(name, ".long");
    HANDLE h = CreateFileW(wide, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    printf("observe U-utf8: a file with a long name is%s made\n", h == INVALID_HANDLE_VALUE ? " not" : "");
    CloseHandle(h);
    memset(&d, 7, sizeof d);
    SetLastError(777);
    h = FindFirstFileA("*.long", &d);
    printf("observe U-utf8: FindFirstFileA of it: %s, error %lu, the name has %d bytes, the first %02X\n",
           h == INVALID_HANDLE_VALUE ? "none" : "found", h == INVALID_HANDLE_VALUE ? GetLastError() : 0,
           (int)strnlen(d.cFileName, sizeof d.cFileName), (BYTE)d.cFileName[0]);
    if (h != INVALID_HANDLE_VALUE)
        FindClose(h);
    printf("observe U-utf8: GetFileAttributesA of it: %s, error %lu\n",
           GetFileAttributesA(name) == INVALID_FILE_ATTRIBUTES ? "none" : "found", GetLastError());

    // The file part.
    static const char *const PATHS[] = {"C:\\" EURO "\\" EURO "\\b.txt", "C:\\a\\" EURO EURO ".txt", "C:\\" EURO "\\", "C:\\a\\b.txt"};
    static const char *const PARTS[] = {"b.txt", EURO EURO ".txt", NULL, "b.txt"};
    for (int i = 0; i < 4; i++) {
        part = "nothing";
        DWORD n = GetFullPathNameA(PATHS[i], sizeof got, got, &part);
        check(n == strlen(PATHS[i]) && !strcmp(got, PATHS[i]), "U-utf8, GetFullPathNameA");
        check(PARTS[i] ? part && part >= got && part < got + n && !strcmp(part, PARTS[i]) : !part, "U-utf8, its file part");
        n = GetFullPathNameA(PATHS[i], 5, got, &part);
        check(n == strlen(PATHS[i]) + 1, "U-utf8, the size that it needs");
    }
    CreateDirectoryA("s" EURO, NULL);
    spill(L"s\x20AC\\\x20AC.txt", "x", 1);
    part = "nothing";
    DWORD n = SearchPathA("s" EURO, EURO ".txt", NULL, sizeof got, got, &part);
    check(n && n == strlen(got) && part && !strcmp(part, EURO ".txt"), "U-utf8, SearchPathA");

    // Sizes that are needed.
    SetEnvironmentVariableW(L"EUROS", L"\x20AC\x20AC\x20AC");
    n = ExpandEnvironmentStringsA("%EUROS%!", got, sizeof got);
    printf("observe U-utf8: ExpandEnvironmentStringsA gives %lu", n);
    n = ExpandEnvironmentStringsA("%EUROS%!", got, 0);
    printf(", without room %lu", n);
    memset(got, 7, sizeof got);
    SetLastError(777);
    n = ExpandEnvironmentStringsA("%EUROS%!", got, 7);
    printf(", with room for 7 %lu, error %lu, first byte %02X\n", n, GetLastError(), (BYTE)got[0]);
    n = GetEnvironmentVariableA("EUROS", got, 0);
    check(n == 10, "U-utf8, GetEnvironmentVariableA without room");
    n = GetEnvironmentVariableA("EUROS", got, 20);
    check(n == 9 && !strcmp(got, EURO EURO EURO), "U-utf8, GetEnvironmentVariableA");

    // A temporary name longer than MAX_PATH bytes.
    char folder[700] = "", out[1200];
    for (int i = 0; i < 80; i++)
        strcat(folder, EURO);
    CreateDirectoryA(folder, NULL);
    memset(out, 7, sizeof out);
    SetLastError(777);
    n = GetTempFileNameA(folder, "abc", 0, out);
    printf("observe U-utf8: GetTempFileNameA of 240 bytes: %s, error %lu, %d bytes\n", n ? "a number" : "0", n ? 0 : GetLastError(),
           out[0] == 7 ? -1 : (int)strnlen(out, sizeof out));
    strcat(folder, EURO EURO EURO EURO EURO);
    CreateDirectoryA(folder, NULL);
    memset(out, 7, sizeof out);
    SetLastError(777);
    n = GetTempFileNameA(folder, "abc", 0, out);
    printf("observe U-utf8: GetTempFileNameA of 255 bytes: %s, error %lu, %d bytes\n", n ? "a number" : "0", n ? 0 : GetLastError(),
           out[0] == 7 ? -1 : (int)strnlen(out, sizeof out));
    SetCurrentDirectoryA(folder);
    n = GetCurrentDirectoryA(0, NULL);
    DWORD m = GetCurrentDirectoryA(sizeof out, out);
    check(n == m + 1 && m == strlen(out) && !strcmp(out + m - 255, folder), "U-utf8, GetCurrentDirectoryA");
    SetCurrentDirectoryA("..");
}
static void u_utf8(void) { in_utf8("utf8-child", "U-utf8"); }

static void line_child(void) {
    const char *line = GetCommandLineA();
    printf("observe U-utf8: the command line is '%.*s'\n", 40, strstr(line, EURO EURO EURO) ? "right" : line);
    check(strlen(line) == (size_t)WideCharToMultiByte(CP_UTF8, 0, GetCommandLineW(), -1, NULL, 0, NULL, NULL) - 1, "U-utf8, its length");
    check(!!strstr(line, EURO EURO EURO), "U-utf8, GetCommandLineA");
}
static void u_line(void) { in_utf8("line-child \x80\x80\x80 \x80\x80\x80", "U-line"); }

static char *growing;
enum { GROWS = 30000 };
static DWORD WINAPI grows(void *p) {
    (void)p;
    while (!stop) {
        for (int i = 0; i < GROWS; i++)
            growing[i] = EURO[i % 3];
        memset(growing, 'a', GROWS);
    }
    return 0;
}
static void grow_child(void) {
    growing = VirtualAlloc(NULL, GROWS + 1, MEM_COMMIT, PAGE_READWRITE);
    memset(growing, 'a', GROWS);
    HANDLE t = run(grows, NULL);
    for (int i = 0; i < 4000; i++) {
        SetEnvironmentVariableA("GROWS", growing);
        GetFileAttributesA(growing);
    }
    stop = 1;
    join(t);
    check(HeapValidate(GetProcessHeap(), 0, NULL), "U-grow, the heap");
}
static void u_grow(void) { in_utf8("grow-child", "U-grow"); }

// ------------------------------------------------------------ what a bad pointer leaves

// ------------------------------------------------------------ volumes

enum { VOLUMES = 20000 };
static BOOL(WINAPI *of_volumes)(void);
static BYTE got_by[2][VOLUMES];
static BOOL WINAPI next_volume(void) {
    WCHAR name[60] = L"";
    BOOL r = FindNextVolumeW(search, name, 60);
    return r && !wcsncmp(name, L"\\\\?\\Volume{", 11);
}
static BOOL WINAPI close_volumes(void) { return FindVolumeClose(search); }
static DWORD WINAPI does_too(void *p) {
    (void)p;
    for (LONG i = 0; i < VOLUMES; i++) {
        while (go <= i)
            YieldProcessor();
        got_by[1][i] = of_volumes() != 0;
        closed_at = i + 1;
    }
    return 0;
}
// `f` in two threads at once, of a search that has one volume more to tell: how many
// times both succeed, and how many times none does.
static void by_two(BOOL(WINAPI *f)(void), const char *part) {
    WCHAR name[60];
    int both = 0, neither = 0;
    of_volumes = f, go = 0, closed_at = 0;
    HANDLE t = run(does_too, NULL);
    for (LONG i = 0; i < VOLUMES; i++) {
        search = FindFirstVolumeW(name, 60);
        go = i + 1;
        for (int k = 0; k < i % 64; k++)
            YieldProcessor();
        got_by[0][i] = f() != 0;
        while (closed_at <= i)
            YieldProcessor();
        if (f != close_volumes)
            FindVolumeClose(search);
        both += got_by[0][i] && got_by[1][i], neither += !got_by[0][i] && !got_by[1][i];
    }
    join(t);
    if (both || neither)
        printf("  of %d times both have it %d times, neither %d\n", VOLUMES, both, neither);
    check(!both && !neither && HeapValidate(GetProcessHeap(), 0, NULL), part);
}
static void v_next(void) { by_two(next_volume, "V-next"); }
static void v_close(void) { by_two(close_volumes, "V-close"); }

static void x_many(void) {
    static HMODULE m[80];
    WCHAR self[MAX_PATH];
    int none = 0;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    check(CopyFileW(self, L"data.bin", FALSE), "X-many, a file");
    for (int i = 0; i < 80; i++)
        none += !(m[i] = LoadLibraryExW(L".\\data.bin", NULL, LOAD_LIBRARY_AS_DATAFILE_EXCLUSIVE));
    if (none)
        printf("  %d of 80 are not loaded, error %lu\n", none, GetLastError());
    check(!none, "X-many");
    for (int i = 0; i < 79; i++)
        check(!m[i] || FreeLibrary(m[i]), "X-many, freed");
    HANDLE h = CreateFileW(L"data.bin", GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    check(!m[79] || h == INVALID_HANDLE_VALUE, "X-many, not to be written while the last is there");
    if (h != INVALID_HANDLE_VALUE)
        CloseHandle(h);
    if (m[79])
        FreeLibrary(m[79]);
    h = CreateFileW(L"data.bin", GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    check(h != INVALID_HANDLE_VALUE, "X-many, to be written when none is");
    CloseHandle(h);
}

// ------------------------------------------------------------ the heap that is locked

static volatile LONG asks;
static DWORD WINAPI asks_for_the_block(void *p) {
    (void)p;
    while (asks)
        FreeEnvironmentStringsW(GetEnvironmentStringsW());
    return 0;
}
static DWORD WINAPI has_the_heap(void *p) {
    WCHAR value[100];
    (void)p;
    for (int i = 0; i < 300; i++) {
        HeapLock(GetProcessHeap());
        // The other thread comes to where it wants the heap.
        Sleep(1);
        GetEnvironmentVariableW(L"SystemRoot", value, 100);
        HeapUnlock(GetProcessHeap());
    }
    return 0;
}
static void e_heap(void) {
    asks = 1;
    HANDLE block = run(asks_for_the_block, NULL), heap = run(has_the_heap, NULL);
    if (WaitForSingleObject(heap, 15000) != WAIT_OBJECT_0) {
        // Both hang, and the end of the process would with them.
        static const char said[] = "FAIL E-heap two threads wait for each other\n";
        DWORD n;
        WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), said, sizeof said - 1, &n, NULL);
        TerminateProcess(GetCurrentProcess(), 1);
    }
    asks = 0;
    join(block);
    CloseHandle(heap);
}

// ------------------------------------------------------------ bad pointers

static void t_place(void) {
    WIN32_FIND_DATAW d;
    DWORD code = 0;
    FAULT_CODE(code, GetTempFileNameW(L".", L"zzq", 0, NULL));
    check(code == EXCEPTION_ACCESS_VIOLATION, "T-place a temporary file whose name has no place");
    check(FindFirstFileW(L"zzq*.tmp", &d) == INVALID_HANDLE_VALUE, "T-place is not made");
}

static char text_a[] = "l.txt";
static WCHAR text_w[] = L"l.txt";
static HANDLE file, reader, writer_end;
static WCHAR volume[60];

static void bad_argument(int which) {
    static char answer[4096];
    char *bad_a = (char *)nowhere;
    WCHAR *bad_w = (WCHAR *)nowhere;
    LPSECURITY_ATTRIBUTES bad_s = (LPSECURITY_ATTRIBUTES)nowhere;
    DWORD n;
    HANDLE h;
    switch (which) {
    case 0: GetFinalPathNameByHandleW(file, bad_w, 300, 0); break;
    case 1: GetFinalPathNameByHandleA(file, bad_a, 300, 0); break;
    case 2: GetFullPathNameA(text_a, 300, bad_a, NULL); break;
    case 3: GetFullPathNameA(text_a, 300, answer, (char **)nowhere); break;
    case 4: GetTempPathW(300, bad_w); break;
    case 5: GetTempPathA(300, bad_a); break;
    case 6: GetCurrentDirectoryA(300, bad_a); break;
    case 7: SearchPathW(NULL, text_w, NULL, 300, bad_w, NULL); break;
    case 8: SearchPathA(NULL, text_a, NULL, 300, bad_a, NULL); break;
    case 9: CreateHardLinkA(text_a, bad_a, NULL); break;
    case 10: MoveFileExA(text_a, bad_a, 0); break;
    case 11: CopyFileA(text_a, bad_a, 0); break;
    case 12: CreateFileW(text_w, GENERIC_READ, 7, bad_s, OPEN_EXISTING, 0, NULL); break;
    case 13: CreateDirectoryW(L"l.directory", bad_s); break;
    case 14: CreatePipe((HANDLE *)nowhere, &h, NULL, 0); break;
    case 15: CreatePipe(&reader, (HANDLE *)nowhere, NULL, 0); break;
    case 16: PeekNamedPipe(reader, bad_a, 100, NULL, NULL, NULL); break;
    case 17: FindFirstFileW(L"*", (WIN32_FIND_DATAW *)nowhere); break;
    case 18: FindFirstFileA("*", (WIN32_FIND_DATAA *)nowhere); break;
    case 19: FindFirstStreamW(text_w, FindStreamInfoStandard, nowhere, 0); break;
    case 20: FindFirstFileNameW(text_w, 0, (DWORD *)nowhere, bad_w); break;
    case 21: GetTempFileNameA(".", "l", 1, bad_a); break;
    case 22: GetTempFileNameA(".", bad_a, 1, answer); break;
    case 23: GetShortPathNameA(text_a, bad_a, 300); break;
    case 24: GetLongPathNameA(text_a, bad_a, 300); break;
    case 25: ExpandEnvironmentStringsA("%PATH%", bad_a, 3000); break;
    case 26: GetEnvironmentVariableA("PATH", bad_a, 3000); break;
    case 27: SetEnvironmentVariableA("L", bad_a); break;
    case 28: GetVolumeInformationA("C:\\", bad_a, 100, NULL, NULL, NULL, NULL, 0); break;
    case 29: GetVolumeInformationW(L"C:\\", bad_w, 100, NULL, NULL, NULL, NULL, 0); break;
    case 30: QueryDosDeviceW(L"C:", bad_w, 300); break;
    case 31: FindFirstVolumeW(bad_w, 60); break;
    case 32: GetVolumePathNameW(text_w, bad_w, 300); break;
    case 33: CreateNamedPipeW(L"\\\\.\\pipe\\edges-l", PIPE_ACCESS_DUPLEX, 0, 1, 100, 100, 0, bad_s); break;
    case 34: CreateFileMappingW(INVALID_HANDLE_VALUE, bad_s, PAGE_READWRITE, 0, 4096, NULL); break;
    case 35: CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, bad_a); break;
    case 36: GetDiskFreeSpaceExW(L"C:\\", (PULARGE_INTEGER)nowhere, NULL, NULL); break;
    case 37: GetFileAttributesExW(text_w, GetFileExInfoStandard, nowhere); break;
    case 38: CopyFileExW(text_w, L"l2.txt", NULL, NULL, (BOOL *)nowhere, 0); break;
    case 39: CreateSymbolicLinkW(L"l.link", bad_w, 0); break;
    case 40: GetCompressedFileSizeA(text_a, (DWORD *)nowhere); break;
    case 41: ReadFile(file, bad_a, 100, &n, NULL); break;
    case 42: CallNamedPipeW(L"\\\\.\\pipe\\edges-call", answer, 1, answer, 1, (DWORD *)nowhere, 100); break;
    case 43: ReplaceFileW(text_w, bad_w, NULL, 0, NULL, NULL); break;
    case 44: GetFileInformationByHandleEx(file, FileNameInfo, nowhere, 600); break;
    case 45: CreateBoundaryDescriptorA(bad_a, 0); break;
    case 46: MoveFileWithProgressA(bad_a, bad_a, NULL, NULL, 0); break;
    case 47: QueryDosDeviceA("C:", bad_a, 300); break;
    case 48: QueryDosDeviceA(NULL, bad_a, 3000); break;
    case 49: GetVolumePathNameA(text_a, bad_a, 300); break;
    case 50: GetVolumeNameForVolumeMountPointW(L"C:\\", bad_w, 60); break;
    case 51: GetVolumePathNamesForVolumeNameW(volume, bad_w, 300, &n); break;
    case 52: GetVolumePathNamesForVolumeNameW(volume, (WCHAR *)answer, 300, (DWORD *)nowhere); break;
    case 53: GetDiskFreeSpaceExA("C:\\", (PULARGE_INTEGER)nowhere, NULL, NULL); break;
    case 54: GetDiskFreeSpaceA("C:\\", (DWORD *)nowhere, NULL, NULL, NULL); break;
    case 55: GetVolumeInformationA("C:\\", NULL, 0, (DWORD *)nowhere, NULL, NULL, NULL, 0); break;
    case 56: DefineDosDeviceW(0, L"EDGES", bad_w); break;
    case 57: FindFirstStreamW(text_w, FindStreamInfoStandard, NULL, 0); break;
    case 58: SearchPathW(NULL, L"kernel32.dll", NULL, 1000, (WCHAR *)answer, (WCHAR **)nowhere); break;
    }
}
static DWORD WINAPI answers_calls(void *p) {
    char c;
    DWORD n;
    HANDLE h = p;
    while (!stop) {
        ConnectNamedPipe(h, NULL);
        if (ReadFile(h, &c, 1, &n, NULL))
            WriteFile(h, &c, 1, &n, NULL);
        FlushFileBuffers(h);
        DisconnectNamedPipe(h);
    }
    return 0;
}
static void l_files(void) {
    static const char *const NAMES_OF[] = {
        "GetFinalPathNameByHandleW", "GetFinalPathNameByHandleA", "GetFullPathNameA", "GetFullPathNameA, the part", "GetTempPathW",
        "GetTempPathA", "GetCurrentDirectoryA", "SearchPathW", "SearchPathA", "CreateHardLinkA", "MoveFileExA", "CopyFileA",
        "CreateFileW", "CreateDirectoryW", "CreatePipe, the reader", "CreatePipe, the writer", "PeekNamedPipe", "FindFirstFileW",
        "FindFirstFileA", "FindFirstStreamW", "FindFirstFileNameW", "GetTempFileNameA", "GetTempFileNameA, the prefix",
        "GetShortPathNameA", "GetLongPathNameA", "ExpandEnvironmentStringsA", "GetEnvironmentVariableA", "SetEnvironmentVariableA",
        "GetVolumeInformationA", "GetVolumeInformationW", "QueryDosDeviceW", "FindFirstVolumeW", "GetVolumePathNameW",
        "CreateNamedPipeW", "CreateFileMappingW", "CreateFileMappingA", "GetDiskFreeSpaceExW", "GetFileAttributesExW", "CopyFileExW",
        "CreateSymbolicLinkW", "GetCompressedFileSizeA", "ReadFile", "CallNamedPipeW", "ReplaceFileW",
        "GetFileInformationByHandleEx", "CreateBoundaryDescriptorA", "MoveFileWithProgressA", "QueryDosDeviceA",
        "QueryDosDeviceA, all", "GetVolumePathNameA", "GetVolumeNameForVolumeMountPointW",
        "GetVolumePathNamesForVolumeNameW", "GetVolumePathNamesForVolumeNameW, the length", "GetDiskFreeSpaceExA",
        "GetDiskFreeSpaceA", "GetVolumeInformationA, the number", "DefineDosDeviceW",
        "FindFirstStreamW, NULL", "SearchPathW, the file part"};
    GetVolumeNameForVolumeMountPointW(L"C:\\", volume, 60);
    spill(text_w, "text", 4);
    file = CreateFileW(text_w, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    CreatePipe(&reader, &writer_end, NULL, 0);
    HANDLE kept = reader;
    DWORD n;
    WriteFile(writer_end, "text", 4, &n, NULL);
    HANDLE server = CreateNamedPipeW(L"\\\\.\\pipe\\edges-call", PIPE_ACCESS_DUPLEX, PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE, 1, 100,
                                     100, 0, NULL);
    HANDLE t = run(answers_calls, server);
    for (int i = 0; i < (int)(sizeof NAMES_OF / sizeof *NAMES_OF); i++) {
        if (i == 16)
            reader = kept;
        leaves("L-files", NAMES_OF[i], bad_argument, i);
    }
    CloseHandle(t);
}

// ------------------------------------------------------------

// The error of making `name` with the attributes `with`, and those that it has then.
static DWORD made(const WCHAR *name, DWORD how, DWORD with, DWORD *has) {
    SetLastError(0);
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, how, with, NULL);
    DWORD e = h == INVALID_HANDLE_VALUE ? GetLastError() : 0;
    CloseHandle(h);
    *has = GetFileAttributesW(name);
    return e;
}
static void f_kept(void) {
    static const DWORD KINDS[] = {FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_ATTRIBUTE_TEMPORARY, FILE_ATTRIBUTE_READONLY};
    for (int i = 0; i < 4; i++) {
        DWORD kind = KINDS[i], has, e = made(L"kept", CREATE_NEW, kind, &has);
        printf("F-kept: made with 0x%lX: %lu, attributes 0x%lX\n", kind, e, has);
        check(!e && has == (kind | FILE_ATTRIBUTE_ARCHIVE), "F-kept a file keeps what it was made with");
        e = made(L"kept", CREATE_ALWAYS, 0, &has);
        printf("F-kept: made again without: %lu, attributes 0x%lX\n", e, has);
        check(e == (kind == FILE_ATTRIBUTE_TEMPORARY ? 0 : ERROR_ACCESS_DENIED), "F-kept it is not lost by accident");
        e = made(L"kept", CREATE_ALWAYS, kind, &has);
        printf("F-kept: made again with it: %lu, attributes 0x%lX\n", e, has);
        SetFileAttributesW(L"kept", FILE_ATTRIBUTE_NORMAL);
        SetFileAttributesW(L"kept", kind);
        has = GetFileAttributesW(L"kept");
        printf("F-kept: set to it: attributes 0x%lX\n", has);
        check(has == kind, "F-kept what is set is kept");
        SetFileAttributesW(L"kept", FILE_ATTRIBUTE_NORMAL);
        DeleteFileW(L"kept");
    }
    DWORD has;
    CreateDirectoryW(L"there", NULL);
    spill(L"file", "text", 4);
    for (DWORD how = CREATE_NEW; how <= TRUNCATE_EXISTING; how++) {
        DWORD folder = made(L"there\\", how, 0, &has), file = made(L"file\\", how, 0, &has), none = made(L"none\\", how, 0, &has);
        printf("F-kept: with a backslash, disposition %lu: a folder %lu, a file %lu, nothing %lu", how, folder, file, none);
        printf("; for backup %lu,", made(L"there\\", how, FILE_FLAG_BACKUP_SEMANTICS, &has));
        printf(" %lu,", made(L"file\\", how, FILE_FLAG_BACKUP_SEMANTICS, &has));
        printf(" %lu\n", made(L"none\\", how, FILE_FLAG_BACKUP_SEMANTICS, &has));
        // Run B34.
        check(folder == ERROR_PATH_NOT_FOUND && file == ERROR_DIRECTORY, "F-kept a backslash behind what is there");
        check(none == (how == OPEN_EXISTING || how == TRUNCATE_EXISTING ? ERROR_FILE_NOT_FOUND : ERROR_DIRECTORY) && !is_there(L"none"),
              "F-kept no file is made with a backslash");
        RemoveDirectoryW(L"none"), DeleteFileW(L"none");
    }
    DeleteFileW(L"file");
    RemoveDirectoryW(L"there");
}

static void f_ends(void) {
    static const WCHAR *const FOUND[] = {L"\\\\?\\C:", L"\\\\.\\C:", L"\\\\?\\C:\\", L"\\\\.\\C:\\", L"C:", L"C:\\",
                                         L"\\\\?\\Q:", L"\\\\?\\C", L"\\\\?\\nothing", L"\\\\.\\nothing", L"\\\\?\\nul", L"\\\\?\\",
                                         L"\\\\.\\", L"\\\\?\\C:*", L"//?/C:", L"\\??\\C:"};
    for (size_t i = 0; i < sizeof FOUND / sizeof *FOUND; i++) {
        SetLastError(0);
        BOOL found = finds(FOUND[i]);
        // Run B36: the names of folders are not found, and a device's is none.
        BOOL folder = i >= 2 && i <= 5;
        check(!found && GetLastError() == (folder ? ERROR_FILE_NOT_FOUND : ERROR_INVALID_NAME), "F-ends no file of a drive's name");
    }
    // A folder of the test's, and those that a drive's letter stands for. The runner's folder
    // may be on another drive than C:, so the places on C: are named.
    static const WCHAR *const OPENED[] = {
        L"there",     L"there\\",   L"there/",     L"there/\\",  L"there\\/", L"there\\\\", L"there//", L"there\\ ",  L"there\\.",
        L"there/.",   L"there\\. ", L"there ",     L"there/ ",   L"there\\..", L"there\\..\\", L"there/../",
        L".",         L".\\",       L"./",         L"..",        L"..\\",     L"../",       L"C:",      L"C:.",       L"C:.\\",
        L"C:./",      L"C:..",      L"C:..\\",     L"C:\\",      L"C:/",      L"C:\\\\",    L"C:\\.",   L"C:\\..",    L"C:\\ ",
        L"C:\\Windows", L"C:\\Windows\\", L"C:\\Windows/", L"C:/Windows/", L"C:\\Windows\\.", L"C:\\Windows\\..",
        L"\\\\?\\C:\\Windows", L"\\\\?\\C:\\Windows\\", L"\\\\?\\C:\\Windows/", L"\\\\.\\C:\\Windows\\", L"\\\\.\\C:\\Windows/",
        L"\\\\?\\C:\\", L"\\\\.\\C:\\", L"\\", L"/"};
    static const WCHAR *const PLACES[] = {NULL, L"C:\\Windows\\System32", L"C:\\Windows", L"C:\\"};
    WCHAR here[300];
    CreateDirectoryW(L"there", NULL);
    GetCurrentDirectoryW(300, here);
    for (int place = 0; place < 4; place++) {
        if (PLACES[place])
            SetCurrentDirectoryW(PLACES[place]);
        // The names of the test's own folder are asked in it alone.
        for (size_t i = place ? 16 : 0; i < sizeof OPENED / sizeof *OPENED; i++) {
            SetLastError(0);
            BOOL opened = opens(OPENED[i]);
            DWORD e = opened ? 0 : GetLastError();
            // Run B36: the last character that the program wrote decides, and only a backslash.
            DWORD windows = OPENED[i][wcslen(OPENED[i]) - 1] == L'\\' ? ERROR_PATH_NOT_FOUND : ERROR_ACCESS_DENIED;
            if (!wcscmp(OPENED[i], L"\\\\?\\C:\\Windows/"))
                windows = ERROR_INVALID_NAME;
            if (e != windows)
                printf("F-ends: place %d, name %u: %lu, Windows %lu\n", place, (unsigned)i, e, windows);
            check(e == windows, "F-ends a folder is refused as Windows refuses it");
        }
    }
    SetCurrentDirectoryW(here);
    RemoveDirectoryW(L"there");
}

// What run B36 showed and minwine does not do yet: a folder that is there under each disposition
// (Windows: 3 behind a backslash, else 5), and a drive as a device (Windows opens it).
static void f_over(void) {
    CreateDirectoryW(L"there", NULL);
    printf("F-over: a drive as a device: %s\n", opens(L"\\\\?\\C:") ? "ok" : "error");
    static const WCHAR *const MADE[] = {L"there", L"there\\", L"there/", L"there\\."};
    static const char *const HOW[] = {"", "CREATE_NEW", "CREATE_ALWAYS", "OPEN_EXISTING", "OPEN_ALWAYS", "TRUNCATE_EXISTING"};
    for (size_t i = 0; i < 4; i++)
        for (DWORD how = CREATE_NEW; how <= TRUNCATE_EXISTING; how++) {
            SetLastError(0);
            HANDLE h = CreateFileW(MADE[i], GENERIC_READ | GENERIC_WRITE, 0, NULL, how, 0, NULL);
            printf("F-over: CreateFileW(%ls, %s): %s %lu\n", MADE[i], HOW[how], h != INVALID_HANDLE_VALUE ? "ok" : "error", GetLastError());
            if (h != INVALID_HANDLE_VALUE)
                CloseHandle(h);
        }
    RemoveDirectoryW(L"there");
}

static const struct part PARTS[] = {
    {"F-next", f_next, ASKED},   {"F-long", f_long, ASKED},   {"C-cancel", c_cancel, ASKED}, {"R-length", r_length, ASKED},
    {"A-paths", a_paths, ASKED}, {"A-sizes", a_sizes, ASKED}, {"A-volumes", a_volumes, ASKED}, {"A-names", a_names, ASKED}, {"A-long", a_long, ASKED},
    {"N-alias", n_alias, ASKED}, {"E-block", e_block, ASKED}, {"U-utf8", u_utf8, ASKED},     {"U-grow", u_grow, OWN},
    {"F-close", f_close, OWN},   {"F-gone", f_gone, OWN},     {"F-wild", f_wild, OWN},       {"T-name", t_name, OWN},
    {"X-many", x_many, ASKED},   {"V-next", v_next, OWN},     {"V-close", v_close, OWN},
    {"T-place", t_place, ASKED}, {"E-heap", e_heap, OWN},
    {"L-files", l_files, OWN},   {"utf8-child", utf8_child, INNER}, {"grow-child", grow_child, INNER},
    {"U-line", u_line, ASKED},   {"line-child", line_child, INNER}, {"F-kept", f_kept, OPEN},
    {"F-ends", f_ends, ASKED},   {"F-over", f_over, OPEN},
};
EDGES("m11_kernelbase_files", PARTS)
