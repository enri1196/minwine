// level: crt
// cflags: -fms-extensions
// link: shell32 advapi32
//
// M11, D1443: kernel32 where threads share a file, a list or a handle, where the
// program's memory changes while it is read, and where a pointer is bad, in both
// widths (the 32-bit program, m11_wow64_kernel32_edges.c, includes this file).
//
// Asked of Windows too:
//   check P-made      an edit that changes nothing of an INI file that is not there
//                     does not take away the file that another thread makes just then
//   check P-writers   two threads that write different keys of one file: both keys
//                     are there
//   check P-processes the same of two processes
//   check P-reader    a key that nobody changes is found while another one is written
//   check D-picture   a date's picture that changes while the date is written: nothing
//                     behind the buffer is
//   check H-heaps     the heaps of a snapshot while threads make heaps
//   check W-text      a narrow text that changes while it is read is one of the two
//   check Z-short     a compressed file that ends too early: what there is of it is
//                     given before the error
//   check B-damaged   BackupWrite of a damaged security descriptor: Windows' errors
//   check A-utf8      names of atoms and files in a process whose code page is UTF-8
//   check S-ids       a string's id has 16 bits, and one that is not there empties the
//                     buffer
// Asked of Windows too, and not part of `asked`: a case of its own (its name is the
// argument), since minwine's ntdll reads the current directory without its lock and the
// check fails now and then until that is repaired.
//   check R-directory BeginUpdateResource while another thread changes the directory
// minwine's own (the argument `own` runs them, `asked` those above; without an
// argument both run, and what these answer is only told):
//   check C-names     alternate names of the computer that threads add and remove at
//                     the same time (Windows refuses some and loses others, run B19)
//   check U-handle    an update that ends while UpdateResource reads the data, and
//                     another that gets its handle: the other file is not changed
//   check U-both      two threads that change one update: none is refused
//   check Z-again     as U-handle, of an LZ handle while LZRead writes
//   check Z-close     LZClose while LZCopy waits: the file is closed
//   check V-wild      handles that are no search of mounted folders
//   check V-twice     one search closed by two threads at the same time
//   check B-fault     BackupRead goes on after a buffer that was too short, with none
//                     of the memory it gave back
//   check B-stale     a context that was given back is none
//   check G-files     a file that a function opened is closed when its answer cannot
//                     be written
//   check H-views     nor does a snapshot's list stay mapped
//   check L-texts     of several arguments of which one is bad, no copy stays
//
// Self-checking (D49). Each check runs in a process of its own; with its name as the
// argument, only that one. Files are made in the current directory.
#define _CRT_SECURE_NO_WARNINGS
#define _WIN32_WINNT 0x0A00
#include <windows.h>
#include <shellapi.h>
#include <stdio.h>
#include <string.h>
#include <tlhelp32.h>
#include <wchar.h>

#include "fault_code.h"

static int failures;

static void check(int cond, const char *what) {
    DWORD e = GetLastError();
    if (!cond) {
        failures++;
        printf("FAIL %s (error %lu)\n", what, e);
    }
    fflush(stdout);
}

// kernel32's function `name`, of the type `type`.
#define PROC(type, name) \
    __typeof__(type) p_##name = (__typeof__(type))(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), #name)

// Memory that nobody may touch.
static BYTE *nowhere;
static WCHAR directory[MAX_PATH];

static HANDLE run(LPTHREAD_START_ROUTINE f, void *p) { return CreateThread(NULL, 0, f, p, 0, NULL); }
static void join(HANDLE t) {
    check(WaitForSingleObject(t, 20000) == WAIT_OBJECT_0, "a thread ends");
    CloseHandle(t);
}
static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}
static SIZE_T heap_blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    SIZE_T n = 0;
    while (HeapWalk(GetProcessHeap(), &e))
        n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    return n;
}
static void spill(const WCHAR *name, const void *from, DWORD n) {
    DWORD put = 0;
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    check(h != INVALID_HANDLE_VALUE && WriteFile(h, from, n, &put, NULL) && put == n, "a file for the test");
    CloseHandle(h);
}
// `name` in the current directory.
static const WCHAR *path(const WCHAR *name) {
    static WCHAR turn[4][MAX_PATH + 40];
    static LONG at;
    WCHAR *p = turn[InterlockedIncrement(&at) & 3];
    swprintf(p, MAX_PATH + 40, L"%ls\\%ls", directory, name);
    return p;
}

// The first touch of the page `watched` calls `touched`, in the middle of the
// function that reads or writes it, and the function goes on.
static BYTE *watched;
static void (*touched)(void);
static LONG CALLBACK touches(EXCEPTION_POINTERS *p) {
    DWORD old;
    EXCEPTION_RECORD *r = p->ExceptionRecord;
    if (r->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || !touched ||
        (BYTE *)r->ExceptionInformation[1] - watched >= 4096ULL)
        return EXCEPTION_CONTINUE_SEARCH;
    void (*f)(void) = touched;
    touched = NULL;
    f();
    VirtualProtect(watched, 4096, PAGE_READWRITE, &old);
    return EXCEPTION_CONTINUE_EXECUTION;
}
static void on_touch(BYTE *page, void (*f)(void)) {
    static int there;
    DWORD old;
    if (!there++)
        AddVectoredExceptionHandler(1, touches);
    watched = page;
    touched = f;
    VirtualProtect(page, 4096, PAGE_NOACCESS, &old);
}

// ------------------------------------------------------------ INI files

static volatile LONG stop, turns;

static DWORD WINAPI changes_nothing(void *p) {
    while (!stop) {
        WritePrivateProfileStringW(L"none", NULL, NULL, p);
        InterlockedIncrement(&turns);
    }
    return 0;
}

static void p_made(void) {
    WCHAR file[MAX_PATH + 40];
    wcscpy(file, path(L"made.ini"));
    BOOL r = WritePrivateProfileStringW(L"none", NULL, NULL, file);
    DWORD e = GetLastError();
    printf("observe P-made: an edit that changes nothing gives %d, error %lu, and the file is%s there\n", r, r ? 0 : e,
           GetFileAttributesW(file) == INVALID_FILE_ATTRIBUTES ? " not" : "");
    DeleteFileW(file);
    HANDLE t = run(changes_nothing, file);
    int made = 0, lost = 0;
    DWORD end = GetTickCount() + 3000;
    while (GetTickCount() < end && made < 20000) {
        HANDLE h = CreateFileW(file, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
        if (h == INVALID_HANDLE_VALUE)
            continue;
        DWORD n;
        made++;
        WriteFile(h, "[a]\r\nk=v\r\n", 10, &n, NULL);
        CloseHandle(h);
        for (int i = 0; i < 20; i++)
            SwitchToThread();
        lost += GetFileAttributesW(file) == INVALID_FILE_ATTRIBUTES;
        DeleteFileW(file);
    }
    stop = 1;
    join(t);
    printf("observe P-made: %s made\n", made ? "files were" : "no file was");
    if (lost)
        printf("  %d of %d files are gone\n", lost, made);
    check(!lost, "P-made");
}

#define WRITES 150
static int refused;

static void writes(const WCHAR *file, int who) {
    for (int i = 0; i < WRITES; i++) {
        WCHAR key[20];
        swprintf(key, 20, L"k%d_%d", who, i);
        if (!WritePrivateProfileStringW(L"s", key, L"v", file)) {
            if (!refused++)
                printf("  a write is refused, error %lu\n", GetLastError());
            fflush(stdout);
        }
    }
}
static WCHAR ini[MAX_PATH + 40];
static DWORD WINAPI writer(void *who) {
    writes(ini, (int)(INT_PTR)who);
    return 0;
}
static int missing(int writers) {
    int n = 0;
    for (int w = 0; w < writers; w++)
        for (int i = 0; i < WRITES; i++) {
            WCHAR key[20], v[8];
            swprintf(key, 20, L"k%d_%d", w, i);
            GetPrivateProfileStringW(L"s", key, L"?", v, 8, ini);
            n += wcscmp(v, L"v") != 0;
        }
    if (n)
        printf("  %d of %d keys are missing\n", n, writers * WRITES);
    return n;
}
static void p_writers(void) {
    HANDLE t[2];
    wcscpy(ini, path(L"writers.ini"));
    DeleteFileW(ini);
    for (int i = 0; i < 2; i++)
        t[i] = run(writer, (void *)(INT_PTR)i);
    join(t[0]), join(t[1]);
    check(!missing(2) && !refused, "P-writers");
}

static HANDLE start(const char *name) {
    char self[MAX_PATH], line[MAX_PATH + 32];
    GetModuleFileNameA(NULL, self, MAX_PATH);
    sprintf(line, "\"%s\" %s", self, name);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
        return NULL;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}
static void p_child(void) {
    wcscpy(ini, path(L"processes.ini"));
    writes(ini, 1);
    check(!refused, "P-processes, the other one");
}
static void p_processes(void) {
    wcscpy(ini, path(L"processes.ini"));
    DeleteFileW(ini);
    WritePrivateProfileStringW(L"s", L"first", L"v", ini);
    HANDLE p = start("P-child");
    // It is on its way once its first key is there.
    WCHAR v[8] = L"";
    for (int i = 0; i < 2000 && wcscmp(v, L"v"); i++) {
        GetPrivateProfileStringW(L"s", L"k1_0", L"?", v, 8, ini);
        Sleep(1);
    }
    writes(ini, 0);
    DWORD code = 1;
    check(WaitForSingleObject(p, 20000) == WAIT_OBJECT_0 && GetExitCodeProcess(p, &code) && !code, "P-processes, the other");
    check(!missing(2) && !refused, "P-processes");
}

static DWORD WINAPI rewrites(void *p) {
    static WCHAR longest[3000];
    for (int i = 0; i < 2999; i++)
        longest[i] = 'x';
    for (int i = 0; !stop; i++)
        WritePrivateProfileStringW(L"a", L"k", i & 1 ? L"" : longest, p);
    return 0;
}
static void p_reader(void) {
    wcscpy(ini, path(L"reader.ini"));
    DeleteFileW(ini);
    WritePrivateProfileStringW(L"a", L"k", L"", ini);
    WritePrivateProfileStringW(L"z", L"fixed", L"v", ini);
    HANDLE t = run(rewrites, ini);
    int lost = 0, n = 0;
    for (DWORD end = GetTickCount() + 2000; GetTickCount() < end; n++) {
        WCHAR v[8];
        GetPrivateProfileStringW(L"z", L"fixed", L"?", v, 8, ini);
        lost += wcscmp(v, L"v") != 0;
    }
    stop = 1;
    join(t);
    if (lost)
        printf("  %d of %d reads do not find it\n", lost, n);
    check(!lost, "P-reader");
}

// Other holders of the file, whatever they share.
static void p_held(void) {
    static const DWORD SHARES[] = {0, FILE_SHARE_READ, FILE_SHARE_WRITE, 3, 7};
    wcscpy(ini, path(L"held.ini"));
    for (int i = 0; i < 5; i++)
        for (int w = 0; w < 2; w++) {
            WCHAR v[8] = L"";
            DeleteFileW(ini);
            WritePrivateProfileStringW(L"s", L"k", L"v", ini);
            HANDLE h = CreateFileW(ini, w ? GENERIC_WRITE : GENERIC_READ, SHARES[i], NULL, OPEN_EXISTING, 0, NULL);
            DWORD before = GetTickCount();
            BOOL r = WritePrivateProfileStringW(L"s", L"k2", L"v", ini);
            DWORD e = r ? 0 : GetLastError(), took = GetTickCount() - before;
            GetPrivateProfileStringW(L"s", L"k", L"?", v, 8, ini);
            printf("observe P-held: %s, sharing %lu: a write gives %d, error %lu, %s; a read %ls\n",
                   w ? "a writer" : "a reader", SHARES[i], r, e, took > 200 ? "late" : "at once", v);
            CloseHandle(h);
        }
}

// The file's bytes locked by the program: whether the functions wait for them, and
// whether others meet a lock of theirs.
static HANDLE locked;
static DWORD WINAPI unlocks(void *p) {
    OVERLAPPED o = {0};
    (void)p;
    Sleep(400);
    UnlockFileEx(locked, 0, 0xFFFFFFFF, 0xFFFFFFFF, &o);
    return 0;
}
static void p_locked(void) {
    wcscpy(ini, path(L"locked.ini"));
    for (int kind = 0; kind < 2; kind++)
        for (int call = 0; call < 2; call++) {
            WCHAR v[8] = L"";
            OVERLAPPED o = {0};
            DeleteFileW(ini);
            WritePrivateProfileStringW(L"s", L"k", L"v", ini);
            locked = CreateFileW(ini, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
            LockFileEx(locked, kind ? LOCKFILE_EXCLUSIVE_LOCK : 0, 0, 0xFFFFFFFF, 0xFFFFFFFF, &o);
            HANDLE t = run(unlocks, NULL);
            DWORD before = GetTickCount(), n = 1;
            BOOL r = TRUE;
            if (call)
                n = GetPrivateProfileStringW(L"s", L"k", L"?", v, 8, ini);
            else
                r = WritePrivateProfileStringW(L"s", L"k2", L"v", ini);
            DWORD e = r && n ? 0 : GetLastError(), took = GetTickCount() - before;
            printf("observe P-locked: %s lock, %s: %d, error %lu, %s, %ls\n", kind ? "an exclusive" : "a shared",
                   call ? "a read" : "a write", r, e, took > 200 ? "after the lock" : "at once", v);
            join(t);
            CloseHandle(locked);
        }
    // What another reader of the file meets while it is written.
    static char all[8192];
    HANDLE t = run(rewrites, ini);
    int refused_open = 0, refused_read = 0, half = 0;
    DWORD open_error = 0, read_error = 0;
    for (DWORD end = GetTickCount() + 1500; GetTickCount() < end;) {
        DWORD got = 0;
        HANDLE h = CreateFileW(ini, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
        if (h == INVALID_HANDLE_VALUE) {
            refused_open++, open_error = GetLastError();
            continue;
        }
        if (!ReadFile(h, all, sizeof all - 1, &got, NULL))
            refused_read++, read_error = GetLastError();
        else {
            all[got] = 0;
            half += !strstr(all, "k2=v");
        }
        CloseHandle(h);
    }
    stop = 1;
    join(t);
    printf("observe P-locked: another reader is %s (error %lu), its read %s (error %lu), %s\n",
           refused_open ? "refused" : "let in", open_error, refused_read ? "is refused at times" : "always works", read_error,
           half ? "and it finds half a file" : "and never finds half a file");
}

// ------------------------------------------------------------ dates

typedef struct {
    UINT calendar, era, year, month, day, day_of_week, hour, minute, second, tick;
} DATE_AND_TIME;
static WCHAR *picture;
static void longer_picture(void) { wcscpy(picture, L"dddd, dd MMMM yyyy, dddd"); }

static void d_picture(void) {
    PROC(int(WINAPI *)(LPCWSTR, DWORD, DATE_AND_TIME *, LPCWSTR, LPWSTR, int), GetCalendarDateFormatEx);
    DATE_AND_TIME d = {1, 1, 2026, 12, 24, 4, 0, 0, 0, 0};
    BYTE *page = VirtualAlloc(NULL, 4096, MEM_COMMIT, PAGE_READWRITE);
    WCHAR *out = (WCHAR *)page;
    WCHAR text[40] = L"yyyy";
    picture = text;
    memset(page, 0x55, 4096);
    on_touch(page, longer_picture);
    int r = p_GetCalendarDateFormatEx(L"en-US", 0, &d, picture, out, 5);
    int behind = 0;
    for (int i = 5; i < 100; i++)
        behind += out[i] != 0x5555;
    if (behind)
        printf("  %d characters are behind the buffer\n", behind);
    check(!behind, "D-picture");
    check(!r || (out[4] == 0 && !wcscmp(out, L"2026")), "D-picture, the date");
}

// ------------------------------------------------------------ the computer's names

typedef DWORD(WINAPI *AlternateName)(LPCWSTR, ULONG);
typedef DWORD(WINAPI *Names)(int, ULONG, LPWSTR, LPDWORD);
static AlternateName add_name, remove_name;
static DWORD name_error;
#define NAMES 6

static void alternate(WCHAR *to, int who, int i) { swprintf(to, 40, L"edge%d-%d.example.test", who, i); }
static DWORD WINAPI adds(void *who) {
    for (int i = 0; i < NAMES; i++) {
        WCHAR name[40];
        alternate(name, (int)(INT_PTR)who, i);
        DWORD e = add_name(name, 0);
        if (e)
            name_error = e;
    }
    return 0;
}
static DWORD WINAPI removes(void *who) {
    for (int i = 0; i < NAMES; i++) {
        WCHAR name[40];
        alternate(name, (int)(INT_PTR)who, i);
        DWORD e = remove_name(name, 0);
        if (e)
            name_error = e;
    }
    return 0;
}
static int count_names(Names names) {
    static WCHAR all[8192];
    DWORD n = 8192;
    int found = 0;
    DWORD e = names(1, 0, all, &n);
    if (e)
        printf("  the names cannot be listed, error %lu\n", e);
    for (WCHAR *p = all; !e && *p; p += wcslen(p) + 1)
        found += !_wcsnicmp(p, L"edge", 4);
    return found;
}
static void c_names(void) {
    AlternateName a = (AlternateName)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "AddLocalAlternateComputerNameW");
    AlternateName r = (AlternateName)(void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "RemoveLocalAlternateComputerNameW");
    PROC(Names, EnumerateLocalComputerNamesW);
    add_name = a, remove_name = r;
    HANDLE t[4];
    for (int i = 0; i < 4; i++)
        t[i] = run(adds, (void *)(INT_PTR)i);
    for (int i = 0; i < 4; i++)
        join(t[i]);
    int there = count_names(p_EnumerateLocalComputerNamesW);
    printf("observe C-names: the last error of adding is %lu\n", name_error);
    if (there != 4 * NAMES && !name_error)
        printf("  %d of %d names are there\n", there, 4 * NAMES);
    check(name_error || there == 4 * NAMES, "C-names, added");
    name_error = 0;
    for (int i = 0; i < 4; i++)
        t[i] = run(removes, (void *)(INT_PTR)i);
    for (int i = 0; i < 4; i++)
        join(t[i]);
    there = count_names(p_EnumerateLocalComputerNamesW);
    printf("observe C-names: the last error of removing is %lu\n", name_error);
    if (there)
        printf("  %d names are still there\n", there);
    check(!there, "C-names, removed");
    name_error = 0;
    for (int i = 0; i < 4; i++)
        removes((void *)(INT_PTR)i);
}

// ------------------------------------------------------------ snapshots

static DWORD WINAPI makes_heaps(void *p) {
    (void)p;
    while (!stop) {
        HANDLE h[4];
        for (int i = 0; i < 4; i++)
            h[i] = HeapCreate(0, 0, 0);
        for (int i = 0; i < 4; i++)
            HeapDestroy(h[i]);
    }
    return 0;
}
static void h_heaps(void) {
    HANDLE t[3];
    for (int i = 0; i < 3; i++)
        t[i] = run(makes_heaps, NULL);
    int none = 0, no_default = 0, n = 0;
    for (DWORD end = GetTickCount() + 3000; GetTickCount() < end; n++) {
        HEAPLIST32 l = {.dwSize = sizeof l};
        HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPHEAPLIST, 0);
        int found = 0;
        for (BOOL r = Heap32ListFirst(s, &l); r; r = Heap32ListNext(s, &l)) {
            none += !l.th32HeapID;
            found |= (l.dwFlags & HF32_DEFAULT) != 0;
        }
        no_default += !found;
        CloseHandle(s);
    }
    stop = 1;
    for (int i = 0; i < 3; i++)
        join(t[i]);
    if (none || no_default)
        printf("  of %d snapshots, %d without the default heap, %d heaps without a number\n", n, no_default, none);
    check(!none && !no_default, "H-heaps");
}

static int mapped(void) {
    MEMORY_BASIC_INFORMATION m;
    int n = 0;
    for (BYTE *p = NULL; VirtualQuery(p, &m, sizeof m); p = (BYTE *)m.BaseAddress + m.RegionSize) {
        n += m.State != MEM_FREE && m.Type == MEM_MAPPED;
        if ((ULONG_PTR)m.BaseAddress + m.RegionSize < (ULONG_PTR)p)
            break;
    }
    return n;
}
static void h_views(void) {
    // An entry whose size is there and whose rest is not.
    BYTE *two = VirtualAlloc(NULL, 8192, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(two, 4096, MEM_COMMIT, PAGE_READWRITE);
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPALL, 0);
    static const char *const NAMES_OF[] = {"Process32FirstW", "Process32First", "Thread32First",
                                           "Module32FirstW", "Module32First", "Heap32ListFirst"};
    static const DWORD SIZES[] = {sizeof(PROCESSENTRY32W), sizeof(PROCESSENTRY32), sizeof(THREADENTRY32),
                                  sizeof(MODULEENTRY32W), sizeof(MODULEENTRY32), sizeof(HEAPLIST32)};
    for (int f = 0; f < 6; f++) {
        BYTE *at = two + 4096 - sizeof(SIZE_T);
        int before = 0;
        for (int i = 0; i < 60; i++) {
            DWORD code = 0;
            if (i == 10)
                before = mapped();
            *(SIZE_T *)at = SIZES[f];
            switch (f) {
            case 0: FAULT_CODE(code, Process32FirstW(s, (void *)at)); break;
            case 1: FAULT_CODE(code, Process32First(s, (void *)at)); break;
            case 2: FAULT_CODE(code, Thread32First(s, (void *)at)); break;
            case 3: FAULT_CODE(code, Module32FirstW(s, (void *)at)); break;
            case 4: FAULT_CODE(code, Module32First(s, (void *)at)); break;
            case 5: FAULT_CODE(code, Heap32ListFirst(s, (void *)at)); break;
            }
            (void)code;
        }
        int more = mapped() - before;
        if (more > 5) {
            printf("  %s: 50 calls leave %d views\n", NAMES_OF[f], more);
            check(0, "H-views");
        }
    }
    CloseHandle(s);
}

// ------------------------------------------------------------ narrow text

static char changing[32];
static DWORD WINAPI toggles(void *p) {
    (void)p;
    while (!stop) {
        ((volatile char *)changing)[2] = 'C';
        ((volatile char *)changing)[2] = 0;
    }
    return 0;
}
static void w_text(void) {
    PROC(BOOL(WINAPI *)(LPCSTR, LPSTR, DWORD, PBOOL, PBOOL), CheckNameLegalDOS8Dot3A);
    memcpy(changing, "ABCDEFGH", 9);
    HANDLE t = run(toggles, NULL);
    int n = 0, wrong = 0, illegal = 0;
    char bad[16] = "";
    for (DWORD end = GetTickCount() + 3000; GetTickCount() < end; n++) {
        char oem[16] = "";
        BOOL legal = 0, spaces = 0;
        BOOL r = p_CheckNameLegalDOS8Dot3A(changing, oem, 16, &spaces, &legal);
        if (r && !legal)
            illegal++;
        else if (strcmp(oem, "AB") && strcmp(oem, "ABCDEFGH"))
            wrong++, strcpy(bad, oem);
    }
    stop = 1;
    join(t);
    if (wrong || illegal)
        printf("  of %d names, %d are neither (%.8s), %d are refused\n", n, wrong, bad, illegal);
    check(!wrong && !illegal, "W-text");
}

// ------------------------------------------------------------ resource updates

static WCHAR deep[MAX_PATH + 40];
static DWORD WINAPI goes_about(void *p) {
    (void)p;
    while (!stop) {
        SetCurrentDirectoryW(deep);
        SetCurrentDirectoryW(directory);
    }
    return 0;
}
static void r_directory(void) {
    static const WCHAR NAME[] = L"a directory with a long name, longer than the other one";
    WCHAR self[MAX_PATH], other[MAX_PATH + 60];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wcscpy(deep, path(NAME));
    CreateDirectoryW(deep, NULL);
    swprintf(other, MAX_PATH + 60, L"%ls\\r.exe", deep);
    check(CopyFileW(self, path(L"r.exe"), FALSE) && CopyFileW(self, other, FALSE), "R-directory, the files");
    HANDLE t = run(goes_about, NULL);
    int n = 0, wrong = 0;
    DWORD e = 0;
    for (DWORD end = GetTickCount() + 3000; GetTickCount() < end && n < 2000; n++) {
        HANDLE h = BeginUpdateResourceW(L"r.exe", FALSE);
        if (!h)
            wrong++, e = GetLastError();
        else
            EndUpdateResourceW(h, TRUE);
    }
    stop = 1;
    join(t);
    SetCurrentDirectoryW(directory);
    DeleteFileW(other);
    RemoveDirectoryW(deep);
    if (wrong)
        printf("  %d of %d files are not found, error %lu\n", wrong, n, e);
    check(!wrong, "R-directory");
}

static HANDLE update, second;
static void another_update(void) {
    HANDLE other[16] = {0};
    EndUpdateResourceW(update, TRUE);
    for (int i = 0; i < 16 && !second; i++) {
        other[i] = BeginUpdateResourceW(L"b.exe", FALSE);
        if (other[i] == update)
            second = other[i];
    }
    for (int i = 0; i < 16; i++)
        if (other[i] && other[i] != second)
            EndUpdateResourceW(other[i], TRUE);
}
static void u_handle(void) {
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    CopyFileW(self, L"a.exe", FALSE);
    CopyFileW(self, L"b.exe", FALSE);
    BYTE *page = VirtualAlloc(NULL, 4096, MEM_COMMIT, PAGE_READWRITE);
    memset(page, 7, 4096);
    update = BeginUpdateResourceW(L"a.exe", FALSE);
    check(update != NULL, "U-handle, begin");
    on_touch(page, another_update);
    BOOL r = UpdateResourceW(update, (LPCWSTR)RT_RCDATA, (LPCWSTR)777, 0x409, page, 4096);
    printf("observe U-handle: the handle is %s, the update gives %d\n", second ? "used again" : "another", r);
    if (second)
        check(EndUpdateResourceW(second, FALSE), "U-handle, the other's end");
    HMODULE b = LoadLibraryExW(L"b.exe", NULL, LOAD_LIBRARY_AS_DATAFILE);
    check(b != NULL, "U-handle, the other file");
    check(!FindResourceExW(b, (LPCWSTR)RT_RCDATA, (LPCWSTR)777, 0x409), "U-handle, the other file is as it was");
    FreeLibrary(b);
}

// 100 resources of 40,000 bytes, from the number `first` on.
static DWORD WINAPI adds_resources(void *first) {
    static BYTE data[40000];
    int bad = 0;
    for (int i = 0; i < 100; i++)
        bad += !UpdateResourceW(update, (LPCWSTR)RT_RCDATA, MAKEINTRESOURCEW((ULONG_PTR)first + i), 0x409, data, sizeof data);
    return bad;
}
static void u_both(void) {
    WCHAR self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    CopyFileW(self, L"both.exe", FALSE);
    update = BeginUpdateResourceW(L"both.exe", FALSE);
    HANDLE t[2] = {run(adds_resources, (void *)1000), run(adds_resources, (void *)2000)};
    for (int i = 0; i < 2; i++) {
        DWORD bad = 1;
        WaitForSingleObject(t[i], 20000);
        GetExitCodeThread(t[i], &bad);
        check(!bad, "U-both, a thread's updates");
        CloseHandle(t[i]);
    }
    check(EndUpdateResourceW(update, FALSE), "U-both, the end");
    HMODULE b = LoadLibraryExW(L"both.exe", NULL, LOAD_LIBRARY_AS_DATAFILE);
    int there = 0;
    for (int i = 0; i < 200; i++)
        there += FindResourceExW(b, (LPCWSTR)RT_RCDATA, MAKEINTRESOURCEW((i / 100 + 1) * 1000 + i % 100), 0x409) != NULL;
    check(there == 200, "U-both, all resources are there");
    FreeLibrary(b);
}

// ------------------------------------------------------------ LZ files

#define EXPANDED 12000
// A compressed file of `c`s: literals alone.
static HANDLE compressed(const WCHAR *name, char c) {
    static BYTE b[14 + EXPANDED * 9 / 8 + 16];
    static const BYTE HEAD[] = {'S', 'Z', 'D', 'D', 0x88, 0xF0, 0x27, 0x33, 'A', 0};
    DWORD n = 14, size = EXPANDED;
    memcpy(b, HEAD, 10);
    memcpy(b + 10, &size, 4);
    for (int i = 0; i < EXPANDED; i++) {
        if (i % 8 == 0)
            b[n++] = 0xFF;
        b[n++] = c;
    }
    spill(name, b, n);
    return CreateFileW(name, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
}
typedef INT(WINAPI *Init)(INT);
typedef void(WINAPI *Close)(INT);
typedef INT(WINAPI *Read)(INT, LPSTR, INT);
typedef LONG(WINAPI *Copy)(INT, INT);
static INT lz, lz_again;

static void another_lz(void) {
    PROC(Init, LZInit);
    PROC(Close, LZClose);
    p_LZClose(lz);
    lz_again = p_LZInit((INT)(INT_PTR)compressed(L"b.tx_", 'b'));
}
static void z_again(void) {
    PROC(Init, LZInit);
    PROC(Read, LZRead);
    char *out = VirtualAlloc(NULL, 4 * 4096, MEM_COMMIT, PAGE_READWRITE);
    lz = p_LZInit((INT)(INT_PTR)compressed(L"a.tx_", 'a'));
    check(lz >= 0, "Z-again, the handle");
    on_touch((BYTE *)out, another_lz);
    int r = p_LZRead(lz, out, EXPANDED), other = 0;
    printf("observe Z-again: the handle is %s, LZRead gives %d\n", lz == lz_again ? "used again" : "another", r);
    for (int i = 0; i < EXPANDED; i++)
        other += out[i] == 'b';
    if (other)
        printf("  %d characters are of the other file\n", other);
    check(!other, "Z-again");
}

static DWORD WINAPI copies(void *to) {
    PROC(Copy, LZCopy);
    return p_LZCopy(lz, (INT)(INT_PTR)to);
}
static void z_close(void) {
    PROC(Init, LZInit);
    PROC(Close, LZClose);
    HANDLE from, to;
    CreatePipe(&from, &to, NULL, 1024);
    lz = p_LZInit((INT)(INT_PTR)compressed(L"c.tx_", 'c'));
    HANDLE t = run(copies, to);
    DWORD n = 0, all = 0, code = 0;
    char b[4096];
    // The copy waits for a reader of its next block.
    ReadFile(from, b, 1, &all, NULL);
    p_LZClose(lz);
    while (WaitForSingleObject(t, 0) != WAIT_OBJECT_0) {
        if (PeekNamedPipe(from, NULL, 0, NULL, &n, NULL) && n) {
            ReadFile(from, b, sizeof b, &n, NULL);
            all += n;
        } else {
            Sleep(1);
        }
    }
    GetExitCodeThread(t, &code);
    printf("observe Z-close: LZCopy gives %ld\n", (long)code);
    HANDLE h = CreateFileW(L"c.tx_", GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    check(h != INVALID_HANDLE_VALUE, "Z-close, the file is closed");
    CloseHandle(h);
}

static void z_short(void) {
    PROC(Init, LZInit);
    PROC(Read, LZRead);
    PROC(Copy, LZCopy);
    PROC(Close, LZClose);
    typedef LONG(WINAPI * Seek)(INT, LONG, INT);
    PROC(Seek, LZSeek);
    static BYTE raw[14 + 500 * 9];
    static char out[EXPANDED];
    DWORD n = 0;
    HANDLE whole = compressed(L"d.tx_", 'd');
    ReadFile(whole, raw, sizeof raw, &n, NULL);
    CloseHandle(whole);
    spill(L"d.tx_", raw, sizeof raw);
    INT h = p_LZInit((INT)(INT_PTR)CreateFileW(L"d.tx_", GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL));
    int r = p_LZRead(h, out, 8000), given = 0;
    LONG at = p_LZSeek(h, 0, 1);
    while (given < EXPANDED && out[given] == 'd')
        given++;
    printf("observe Z-short: LZRead gives %d and %d characters, the position is %ld\n", r, given, at);
    check(r == -3 && given > 0 && at == given, "Z-short, LZRead");
    HANDLE to = CreateFileW(L"d.txt", GENERIC_READ | GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    LONG copied = p_LZCopy(h, (INT)(INT_PTR)to);
    check(copied == -3 && GetFileSize(to, NULL) == 4000, "Z-short, LZCopy writes what there is");
    CloseHandle(to);
    p_LZClose(h);
}

// ------------------------------------------------------------ strings
static void s_ids(void) {
    typedef int(WINAPI * Load)(HMODULE, UINT, LPWSTR, int);
    PROC(Load, LoadStringBaseW);
    // 16 strings, of which the one of number 3 is not empty.
    static const WCHAR block[22] = {0, 0, 0, 5, 't', 'h', 'r', 'e', 'e'};
    static const UINT ids[] = {3, 0x10003, 0xFFFF0003};
    WCHAR me[MAX_PATH], w[20];
    GetModuleFileNameW(NULL, me, MAX_PATH);
    CopyFileW(me, L"strings.exe", FALSE);
    HANDLE u = BeginUpdateResourceW(L"strings.exe", FALSE);
    UpdateResourceW(u, (LPCWSTR)RT_STRING, MAKEINTRESOURCEW(1), 0, (void *)block, sizeof block);
    check(EndUpdateResourceW(u, FALSE), "S-ids, the strings");
    HMODULE m = LoadLibraryExW(L"strings.exe", NULL, LOAD_LIBRARY_AS_DATAFILE);
    for (int i = 0; i < 3; i++)
        check(p_LoadStringBaseW(m, ids[i], w, 20) == 5 && !wcscmp(w, L"three"), "S-ids, the low 16 bits");
    check(p_LoadStringBaseW(m, 0x13, w, 20) == 0 && GetLastError() == 1814 && !w[0], "S-ids, no such string");
}

// ------------------------------------------------------------ mounted folders

static BOOL is_elevated(void) {
    HANDLE t;
    TOKEN_ELEVATION e = {0};
    DWORD n;
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &t);
    GetTokenInformation(t, TokenElevation, &e, sizeof e, &n);
    CloseHandle(t);
    return e.TokenIsElevated != 0;
}
// Run the check `name` as an administrator: whether this process has to go on
// itself, being one.
static BOOL administrator(const WCHAR *name) {
    if (is_elevated())
        return TRUE;
    WCHAR self[MAX_PATH], line[40];
    char b[4096];
    DWORD code = 1, n = 0;
    GetModuleFileNameW(NULL, self, MAX_PATH);
    swprintf(line, 40, L"%ls out.txt", name);
    SHELLEXECUTEINFOW i = {sizeof i, SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI, NULL, L"runas", self, line, directory,
                           SW_HIDE};
    check(ShellExecuteExW(&i) && i.hProcess, "run as an administrator");
    WaitForSingleObject(i.hProcess, 25000);
    GetExitCodeProcess(i.hProcess, &code);
    HANDLE h = CreateFileW(L"out.txt", GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(h, b, sizeof b, &n, NULL);
    CloseHandle(h);
    printf("%.*s", (int)n, b);
    check(code == 0, "the administrator's part");
    return FALSE;
}

static void v_wild(void) {
    WCHAR name[MAX_PATH];
    BYTE *page = VirtualAlloc(NULL, 4096, MEM_COMMIT, PAGE_READWRITE);
    HANDLE wild[] = {NULL, INVALID_HANDLE_VALUE, (HANDLE)16, nowhere, page, (HANDLE)(ULONG_PTR)&failures};
    for (int i = 0; i < 6; i++) {
        DWORD code = 0;
        BOOL r = TRUE;
        SetLastError(0);
        FAULT_CODE(code, r = FindNextVolumeMountPointW(wild[i], name, MAX_PATH));
        if (code)
            printf("  FindNextVolumeMountPointW of handle %d raises 0x%lX\n", i, code);
        check(!code && !r && GetLastError() == ERROR_INVALID_HANDLE, "V-wild, next");
        code = 0, r = TRUE;
        FAULT_CODE(code, r = FindVolumeMountPointClose(wild[i]));
        if (code)
            printf("  FindVolumeMountPointClose of handle %d raises 0x%lX\n", i, code);
        check(!code && !r && GetLastError() == ERROR_INVALID_HANDLE, "V-wild, close");
    }
}

static HANDLE volatile search;
static volatile LONG round_, ready, closed_;
static DWORD WINAPI closes(void *p) {
    (void)p;
    for (LONG n = 1;; n++) {
        InterlockedIncrement(&ready);
        while (round_ < n)
            YieldProcessor();
        if (!search)
            return 0;
        if (FindVolumeMountPointClose(search))
            InterlockedIncrement(&closed_);
        InterlockedIncrement(&turns);
    }
}
static void v_twice(void) {
    if (!administrator(L"V-twice"))
        return;
    WCHAR mnt[MAX_PATH + 40], volume[60], name[MAX_PATH];
    GetTempPathW(MAX_PATH, mnt);
    wcscat(mnt, L"m11-edges-mnt\\");
    CreateDirectoryW(mnt, NULL);
    GetVolumeNameForVolumeMountPointW(L"C:\\", volume, 60);
    check(SetVolumeMountPointW(mnt, volume), "V-twice, the mounted folder");
    HANDLE t[2] = {run(closes, NULL), run(closes, NULL)};
    int twice = 0, n = 0;
    for (DWORD end = GetTickCount() + 4000; GetTickCount() < end && n < 30000;) {
        HANDLE h = FindFirstVolumeMountPointW(volume, name, MAX_PATH);
        if (h == INVALID_HANDLE_VALUE) {
            check(0, "V-twice, the search");
            break;
        }
        while (ready < 2 * (n + 1))
            YieldProcessor();
        search = h, closed_ = 0, turns = 0;
        InterlockedExchange(&round_, ++n);
        while (turns < 2)
            YieldProcessor();
        twice += closed_ != 1;
    }
    while (ready < 2 * (n + 1))
        YieldProcessor();
    search = NULL;
    InterlockedExchange(&round_, n + 1);
    join(t[0]), join(t[1]);
    DeleteVolumeMountPointW(mnt);
    RemoveDirectoryW(mnt);
    if (twice)
        printf("  %d of %d searches are closed twice\n", twice, n);
    check(!twice && HeapValidate(GetProcessHeap(), 0, NULL), "V-twice");
}

// ------------------------------------------------------------ backups

static void b_fault(void) {
    static BYTE all[65536], got[65536];
    spill(L"f", "the data of the file", 20);
    HANDLE h = CreateFileW(L"f", GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    void *ctx = NULL;
    DWORD n = 0, m = 0;
    while (BackupRead(h, all + m, 4096, &n, FALSE, TRUE, &ctx) && n)
        m += n;
    BackupRead(h, NULL, 0, &n, TRUE, FALSE, &ctx);
    WIN32_STREAM_ID s;
    memcpy(&s, all, 20);
    DWORD size = (DWORD)s.Size.QuadPart;
    check(s.dwStreamId == BACKUP_SECURITY_DATA && size > 20 && m == 20 + size + 20 + 20, "B-fault, the streams");
    ctx = NULL;
    check(BackupRead(h, got, 30, &n, FALSE, TRUE, &ctx) && n == 30, "B-fault, the first part");
    // Room for the rest of the security descriptor, and none for the next header.
    BYTE *two = VirtualAlloc(NULL, 16 * 4096, MEM_RESERVE, PAGE_NOACCESS);
    VirtualAlloc(two, 8 * 4096, MEM_COMMIT, PAGE_READWRITE);
    DWORD rest = size - 10, code = 0;
    FAULT_CODE(code, BackupRead(h, two + 8 * 4096 - rest, rest + 20, &n, FALSE, TRUE, &ctx));
    check(code == EXCEPTION_ACCESS_VIOLATION, "B-fault, the exception");
    // Memory that the function gave back belongs to others now.
    BYTE *others[64];
    for (int i = 0; i < 64; i++) {
        SIZE_T k = i < 32 ? 4096 : size;
        others[i] = HeapAlloc(GetProcessHeap(), 0, k);
        memset(others[i], 0xEE, k);
    }
    memset(got, 0, sizeof got);
    BOOL r = BackupRead(h, got, 20, &n, FALSE, TRUE, &ctx);
    int again = !memcmp(got, all + 30, 20), next = !memcmp(got, all + 20 + size, 20);
    printf("observe B-fault: it gives %d and goes on %s\n", r, again ? "where it was" : next ? "at the next header" : "elsewhere");
    check(!r || again || next, "B-fault, what comes next");
    BackupRead(h, NULL, 0, &n, TRUE, FALSE, &ctx);
    for (int i = 0; i < 64; i++) {
        SIZE_T k = i < 32 ? 4096 : size;
        for (SIZE_T j = 0; j < k; j++)
            if (others[i][j] != 0xEE) {
                check(0, "B-fault, others' memory");
                break;
            }
        HeapFree(GetProcessHeap(), 0, others[i]);
    }
    check(HeapValidate(GetProcessHeap(), 0, NULL), "B-fault, the heap");
    CloseHandle(h);
}

static void b_stale(void) {
    static BYTE got[4096];
    spill(L"f", "the data of the file", 20);
    HANDLE h = CreateFileW(L"f", GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    void *ctx = NULL, *stale;
    DWORD n = 0;
    BackupRead(h, got, 30, &n, FALSE, TRUE, &ctx);
    stale = ctx;
    check(BackupRead(h, NULL, 0, &n, TRUE, FALSE, &ctx), "B-stale, the end");
    DWORD code = 0;
    BOOL r = TRUE;
    FAULT_CODE(code, r = BackupRead(h, got, 30, &n, FALSE, TRUE, &stale));
    check(!code && !r, "B-stale, a context given back");
    BYTE *page = VirtualAlloc(NULL, 4096, MEM_COMMIT, PAGE_READWRITE);
    void *wild[] = {nowhere, page, (void *)16};
    for (int i = 0; i < 3; i++) {
        code = 0, r = TRUE;
        FAULT_CODE(code, r = BackupRead(h, got, 30, &n, FALSE, TRUE, &wild[i]));
        if (code)
            printf("  the wild context %d raises 0x%lX\n", i, code);
        check(!code && !r, "B-stale, a wild context");
    }
    CloseHandle(h);
}

// A file's security descriptor written back, damaged in some way.
static void b_damaged(void) {
    static BYTE all[65536], one[65536];
    spill(L"f", "the data of the file", 20);
    HANDLE h = CreateFileW(L"f", GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    void *ctx = NULL;
    DWORD n = 0, size;
    BackupRead(h, all, 20, &n, FALSE, TRUE, &ctx);
    size = ((WIN32_STREAM_ID *)all)->Size.LowPart;
    BackupRead(h, all + 20, size, &n, FALSE, TRUE, &ctx);
    BackupRead(h, NULL, 0, &n, TRUE, FALSE, &ctx);
    CloseHandle(h);
    static const char *const WAYS[] = {"as it is", "the owner far away",  "the owner at the end", "a long ACL",
                                       "a revision", "ten bytes of it", "many entries", "not relative"};
    for (int i = 0; i < 8; i++) {
        memcpy(one, all, sizeof one);
        SECURITY_DESCRIPTOR_RELATIVE *d = (void *)(one + 20);
        ACL *acl = (ACL *)(one + 20 + d->Dacl);
        DWORD m = size;
        switch (i) {
        case 1: d->Owner = 0x7FFFFF00; break;
        case 2: d->Owner = size; break;
        case 3: acl->AclSize = 0xFFF0; break;
        case 4: d->Revision = 9; break;
        case 5: m = 10; break;
        case 6: acl->AceCount = 5000; break;
        case 7: d->Control &= ~SE_SELF_RELATIVE; break;
        }
        ((WIN32_STREAM_ID *)one)->Size.QuadPart = m;
        h = CreateFileW(L"f", GENERIC_READ | GENERIC_WRITE | WRITE_DAC | WRITE_OWNER, 7, NULL, OPEN_EXISTING,
                        FILE_FLAG_BACKUP_SEMANTICS, NULL);
        ctx = NULL;
        SetLastError(777);
        BOOL r = BackupWrite(h, one, 20 + m, &n, FALSE, TRUE, &ctx);
        DWORD e = GetLastError();
        printf("observe B-damaged, %s: %d, error %lu, %s\n", WAYS[i], r, r ? 0 : e, n == 20 + m ? "all written" : n ? "in part" : "nothing");
        // Windows takes the long ACL: it only says that it is longer (run B23).
        static const DWORD TOLD[] = {0, 998, 1337, 0, 1305, 998, 1336, 998};
        check(r ? !TOLD[i] : e == TOLD[i], "B-damaged");
        BackupWrite(h, NULL, 0, &n, TRUE, FALSE, &ctx);
        CloseHandle(h);
    }
}

// ------------------------------------------------------------ UTF-8

// In a copy of this program whose manifest says that its code page is UTF-8.
static void utf8_child(void) {
    WCHAR name[256], back[256];
    char bytes[3 * 256], got[1000];
    wmemset(name, 0x20AC, 255)[255] = 0;
    for (int i = 0; i < 765; i++)
        bytes[i] = "\xE2\x82\xAC"[i % 3];
    bytes[765] = 0;
    check(GetACP() == CP_UTF8, "A-utf8, the code page");
    ATOM a = GlobalAddAtomW(name), b = GlobalFindAtomA(bytes);
    check(a && a == b, "A-utf8, the same name in bytes");
    UINT n = GlobalGetAtomNameA(a, got, sizeof got);
    check(n == 765 && !strcmp(got, bytes), "A-utf8, GlobalGetAtomNameA");
    a = AddAtomA(bytes);
    check(a && GetAtomNameW(a, back, 256) == 255 && !wcscmp(back, name), "A-utf8, AddAtomA");
    n = GetAtomNameA(a, got, sizeof got);
    check(n == 765 && !strcmp(got, bytes), "A-utf8, GetAtomNameA");
    memset(got, 7, sizeof got);
    a = GlobalFindAtomW(name);
    SetLastError(777);
    n = GlobalGetAtomNameA(a, got, 9);
    DWORD e = GetLastError();
    printf("observe A-utf8: with room for 9 GlobalGetAtomNameA gives %u, error %lu, and %02X %02X %02X %02X at 5 to 8\n", n, e,
           (BYTE)got[5], (BYTE)got[6], (BYTE)got[7], (BYTE)got[8]);
    check(!n && e == ERROR_MORE_DATA && !strcmp(got, "\xE2\x82\xAC\xE2\x82\xAC"), "A-utf8, the whole characters that fit");
    typedef INT(WINAPI * Open)(LPWSTR, OFSTRUCT *, WORD);
    PROC(Open, LZOpenFileW);
    PROC(Read, LZRead);
    PROC(Close, LZClose);
    OFSTRUCT of;
    CloseHandle(compressed(L"\x20AC.tx_", 'u'));
    INT h = p_LZOpenFileW(L"\x20AC.tx_", &of, OF_READ);
    got[0] = 0;
    check(h >= 0 && p_LZRead(h, got, 5) == 5 && got[0] == 'u', "A-utf8, LZOpenFileW");
    p_LZClose(h);
}
static void a_utf8(void) {
    static const char manifest[] =
        "<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\r\n"
        "<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'>"
        "<application xmlns='urn:schemas-microsoft-com:asm.v3'><windowsSettings>"
        "<activeCodePage xmlns='http://schemas.microsoft.com/SMI/2019/WindowsSettings'>UTF-8</activeCodePage>"
        "</windowsSettings></application></assembly>";
    char self[MAX_PATH], line[] = "utf8.exe utf8-child";
    GetModuleFileNameA(NULL, self, MAX_PATH);
    CopyFileA(self, "utf8.exe", FALSE);
    spill(L"utf8.exe.manifest", manifest, sizeof manifest - 1);
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    DWORD code = 1;
    if (CreateProcessA("utf8.exe", line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        WaitForSingleObject(pi.hProcess, 20000);
        GetExitCodeProcess(pi.hProcess, &code);
        CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
    }
    if (code > 100)
        printf("  the UTF-8 process ends with 0x%lX\n", code);
    check(!code, "A-utf8");
}

// ------------------------------------------------------------ what a bad pointer leaves

static void g_files(void) {
    char self[MAX_PATH];
    WCHAR wide[MAX_PATH];
    DWORD old;
    GetModuleFileNameA(NULL, self, MAX_PATH);
    GetModuleFileNameW(NULL, wide, MAX_PATH);
    BYTE *page = VirtualAlloc(NULL, 4096, MEM_COMMIT, PAGE_READWRITE);
    VirtualProtect(page, 4096, PAGE_READONLY, &old);
    static const char *const NAMES_OF[] = {"GetBinaryTypeW", "GetBinaryTypeA", "OpenFile"};
    for (int f = 0; f < 3; f++) {
        DWORD before = 0, code = 0;
        for (int i = 0; i < 60; i++) {
            if (i == 10)
                before = handles();
            switch (f) {
            case 0: FAULT_CODE(code, GetBinaryTypeW(wide, (DWORD *)nowhere)); break;
            case 1: FAULT_CODE(code, GetBinaryTypeA(self, (DWORD *)nowhere)); break;
            case 2: FAULT_CODE(code, OpenFile(self, (OFSTRUCT *)page, OF_READ)); break;
            }
            (void)code;
        }
        int more = (int)(handles() - before);
        if (more > 5) {
            printf("  %s: 50 calls leave %d handles\n", NAMES_OF[f], more);
            check(0, "G-files");
        }
    }
}

static const struct {
    const char *name;
    int which;
} CALLS[] = {
    {"ReplaceFileA", 0}, {"WritePrivateProfileStringA", 1}, {"WritePrivateProfileStringW", 2},
    {"GetPrivateProfileStringA", 3}, {"GetPrivateProfileStringW", 4}, {"GetPrivateProfileStringW, the answer", 5},
    {"GetPrivateProfileIntA", 6}, {"GetPrivateProfileIntW", 7}, {"GetPrivateProfileSectionA", 8},
    {"GetPrivateProfileSectionW", 9}, {"GetPrivateProfileSectionNamesA", 10}, {"WritePrivateProfileSectionA", 11},
    {"WritePrivateProfileSectionW", 12}, {"WritePrivateProfileStructA", 13}, {"WritePrivateProfileStructW", 14},
    {"GetPrivateProfileStructA", 15}, {"GetPrivateProfileStructW", 16}, {"GetNumberFormatA", 17},
    {"GetNumberFormatA, the answer", 18}, {"GetCurrencyFormatA", 19}, {"DefineDosDeviceA", 20},
    {"SetVolumeMountPointA", 21}, {"SetVolumeLabelA", 22}, {"SetNamedPipeAttribute", 23}, {"UpdateResourceA", 24},
    {"UpdateResourceW", 25}, {"UpdateResourceW, the data", 26}, {"LoadModule", 27}, {"CreateJobObjectW", 28},
    {"CreateJobObjectA", 29}, {"CreateMailslotW", 30}, {"CreateMailslotA", 31}, {"FindFirstVolumeA", 32},
    {"CheckNameLegalDOS8Dot3A", 33}, {"BuildCommDCBA", 34}, {"DnsHostnameToComputerNameA", 35},
    {"EnumerateLocalComputerNamesW", 36}, {"EnumerateLocalComputerNamesA", 37}, {"GetVolumeNameForVolumeMountPointA", 38},
    {"GetVolumePathNamesForVolumeNameA", 39}, {"GetCalendarInfoA", 40}, {"GetGeoInfoA", 41},
    {"CreateWaitableTimerExA", 42}, {"CreateFileMappingNumaA", 43}, {"GetStringTypeExA", 44},
};

static char text_a[2000];
static WCHAR text_w[2000];
static HANDLE pipe_end, resources;

static void bad_argument(int which) {
    static char answer[4096], file_a[] = ".\\texts.ini", number[] = "12.5", dot[] = ".";
    static WCHAR file_w[] = L".\\texts.ini";
    static struct {
        void *environment, *line, *show;
        DWORD reserved;
    } parameters;
    char *bad_a = (char *)nowhere;
    WCHAR *bad_w = (WCHAR *)nowhere;
    PROC(DWORD(WINAPI *)(int, ULONG, LPVOID, LPDWORD), EnumerateLocalComputerNamesW);
    PROC(DWORD(WINAPI *)(int, ULONG, LPVOID, LPDWORD), EnumerateLocalComputerNamesA);
    PROC(BOOL(WINAPI *)(HANDLE, int, LPCSTR, PVOID, SIZE_T), SetNamedPipeAttribute);
    PROC(BOOL(WINAPI *)(LPCSTR, LPSTR, DWORD, PBOOL, PBOOL), CheckNameLegalDOS8Dot3A);
    BYTE bytes[8] = {0};
    char volume[60] = "";
    if (which == 39)
        GetVolumeNameForVolumeMountPointA("C:\\", volume, 60);
    BOOL b;
    DWORD n = 4096;
    DCB dcb = {.DCBlength = sizeof dcb};
    (void)dcb;
    switch (which) {
    case 0: ReplaceFileA(text_a, bad_a, NULL, 0, NULL, NULL); break;
    case 1: WritePrivateProfileStringA(text_a, text_a, bad_a, file_a); break;
    case 2: WritePrivateProfileStringW(text_w, text_w, bad_w, file_w); break;
    case 3: GetPrivateProfileStringA(text_a, text_a, bad_a, answer, 10, file_a); break;
    case 4: GetPrivateProfileStringW(text_w, text_w, text_w, (WCHAR *)answer, 10, bad_w); break;
    case 5: GetPrivateProfileStringW(text_w, text_w, text_w, bad_w, 10, file_w); break;
    case 6: GetPrivateProfileIntA(text_a, bad_a, 1, file_a); break;
    case 7: GetPrivateProfileIntW(text_w, bad_w, 1, file_w); break;
    case 8: GetPrivateProfileSectionA(text_a, bad_a, 10, file_a); break;
    case 9: GetPrivateProfileSectionW(text_w, bad_w, 10, file_w); break;
    case 10: GetPrivateProfileSectionNamesA(bad_a, 10, file_a); break;
    case 11: WritePrivateProfileSectionA(text_a, bad_a, file_a); break;
    case 12: WritePrivateProfileSectionW(text_w, bad_w, file_w); break;
    case 13: WritePrivateProfileStructA(text_a, text_a, bad_a, 10, file_a); break;
    case 14: WritePrivateProfileStructW(text_w, text_w, bad_w, 10, file_w); break;
    case 15: GetPrivateProfileStructA(text_a, text_a, answer, 4, bad_a); break;
    case 16: GetPrivateProfileStructW(L"s", L"struct", bad_w, 4, path(L"struct.ini")); break;
    case 17: {
        NUMBERFMTA f = {1, 1, 3, bad_a, dot, 1};
        GetNumberFormatA(0x409, 0, number, &f, answer, 100);
        break;
    }
    case 18: GetNumberFormatA(0x409, 0, number, NULL, bad_a, 100); break;
    case 19: {
        CURRENCYFMTA f = {1, 1, 3, dot, dot, 1, 1, bad_a};
        GetCurrencyFormatA(0x409, 0, number, &f, answer, 100);
        break;
    }
    case 20: DefineDosDeviceA(0, text_a, bad_a); break;
    case 21: SetVolumeMountPointA(text_a, bad_a); break;
    case 22: SetVolumeLabelA(text_a, bad_a); break;
    case 23: p_SetNamedPipeAttribute(pipe_end, 0, text_a, bad_a, 4000); break;
    case 24: UpdateResourceA(resources, text_a, bad_a, 0x409, bytes, 8); break;
    case 25: UpdateResourceW(resources, text_w, bad_w, 0x409, bytes, 8); break;
    case 26: UpdateResourceW(resources, text_w, text_w, 0x409, bad_w, 4000); break;
    case 27: {
        char self[MAX_PATH];
        GetModuleFileNameA(NULL, self, MAX_PATH);
        parameters.line = bytes, bytes[0] = 0;
        parameters.show = bad_a;
        LoadModule(self, &parameters);
        break;
    }
    case 28: CreateJobObjectW((LPSECURITY_ATTRIBUTES)bad_w, text_w); break;
    case 29: CreateJobObjectA((LPSECURITY_ATTRIBUTES)bad_w, text_a); break;
    case 30: CreateMailslotW(L"\\\\.\\mailslot\\edges", 0, 0, (LPSECURITY_ATTRIBUTES)bad_w); break;
    case 31: CreateMailslotA("\\\\.\\mailslot\\edges", 0, 0, (LPSECURITY_ATTRIBUTES)bad_w); break;
    case 32: FindFirstVolumeA(bad_a, 60); break;
    case 33: p_CheckNameLegalDOS8Dot3A("AB", bad_a, 12, &b, &b); break;
    case 34: BuildCommDCBA("baud=9600", (DCB *)nowhere); break;
    case 35: DnsHostnameToComputerNameA("host", answer, (DWORD *)nowhere); break;
    case 36: p_EnumerateLocalComputerNamesW(0, 0, bad_a, &n); break;
    case 37: p_EnumerateLocalComputerNamesA(0, 0, bad_a, &n); break;
    case 38: GetVolumeNameForVolumeMountPointA("C:\\", bad_a, 60); break;
    case 39: GetVolumePathNamesForVolumeNameA(volume, bad_a, 60, &n); break;
    case 40: GetCalendarInfoA(0x409, 1, 2, bad_a, 60, NULL); break;
    case 41: GetGeoInfoA(244, 8, bad_a, 60, 0); break;
    case 42: CreateWaitableTimerExA((LPSECURITY_ATTRIBUTES)bad_w, text_a, 0, TIMER_ALL_ACCESS); break;
    case 43:
        CreateFileMappingNumaA(INVALID_HANDLE_VALUE, (LPSECURITY_ATTRIBUTES)bad_w, PAGE_READWRITE, 0, 4096, "edges", 0);
        break;
    case 44: GetStringTypeExA(0x409, CT_CTYPE1, text_a, 1000, (WORD *)nowhere); break;
    }
}

static void l_texts(void) {
    WCHAR self[MAX_PATH];
    HANDLE other;
    memset(text_a, 'a', 1999);
    for (int i = 0; i < 1999; i++)
        text_w[i] = 'a';
    GetModuleFileNameW(NULL, self, MAX_PATH);
    CopyFileW(self, L"l.exe", FALSE);
    resources = BeginUpdateResourceW(L"l.exe", FALSE);
    CreatePipe(&pipe_end, &other, NULL, 0);
    WritePrivateProfileStringW(text_w, L"k", L"v", path(L"texts.ini"));
    WritePrivateProfileStructW(L"s", L"struct", "abcd", 4, path(L"struct.ini"));
    for (int c = 0; c < (int)(sizeof CALLS / sizeof *CALLS); c++) {
        SIZE_T before = 0;
        DWORD code = 0, open = 0;
        for (int i = 0; i < 110; i++) {
            if (i == 10)
                before = heap_blocks(), open = handles();
            FAULT_CODE(code, bad_argument(CALLS[c].which));
        }
        SIZE_T after = heap_blocks();
        if (!code)
            printf("observe L-texts: %s raises nothing\n", CALLS[c].name);
        if (after > before + 20) {
            printf("  %s: 100 calls leave %u blocks\n", CALLS[c].name, (unsigned)(after - before));
            check(0, "L-texts");
        }
        if (handles() > open + 20) {
            printf("  %s: 100 calls leave %lu handles\n", CALLS[c].name, handles() - open);
            check(0, "L-texts, the handles");
        }
    }
    EndUpdateResourceW(resources, TRUE);
}

// ------------------------------------------------------------ what is only observed

static void o_rest(void) {
    static BYTE data[4096];
    DWORD code = 0;
    BOOL r = 0;
    p_held();
    p_locked();
    fflush(stdout);
    if (sizeof(void *) == 4) {
        SetLastError(0);
        FAULT_CODE(code, r = WritePrivateProfileStructW(L"s", L"k", data, 0x80000000, path(L"size.ini")));
        printf("observe a structure of 2 GB: %d, error %lu, exception 0x%lX\n", r, GetLastError(), code);
    }
    fflush(stdout);
    PROC(HRESULT(WINAPI *)(PCWSTR, PVOID), WerRegisterRuntimeExceptionModule);
    PROC(HRESULT(WINAPI *)(PCWSTR, PVOID), WerUnregisterRuntimeExceptionModule);
    BOOL named = TRUE;
    SetLastError(0);
    FAULT_CODE(code, named = GetBinaryTypeW(NULL, NULL));
    printf("observe GetBinaryTypeW of no name: %d, error %lu, exception 0x%lX\n", named, GetLastError(), code);
    int n = 0;
    HRESULT hr = 0;
    for (; n < 5000 && !hr; n++)
        hr = p_WerRegisterRuntimeExceptionModule(L"C:\\nowhere\\edges.dll", (PVOID)(ULONG_PTR)n);
    printf("observe modules for error reports: %d are taken, then 0x%lX\n", hr ? n - 1 : n, hr);
    hr = p_WerRegisterRuntimeExceptionModule(L"C:\\nowhere\\edges.dll", (PVOID)1);
    printf("observe the same module again: 0x%lX\n", hr);
    if (!p_WerUnregisterRuntimeExceptionModule) {
        printf("observe their end: there is no such function\n");
        return;
    }
    hr = p_WerUnregisterRuntimeExceptionModule(L"C:\\nowhere\\edges.dll", (PVOID)1);
    printf("observe its end: 0x%lX\n", hr);
    hr = p_WerUnregisterRuntimeExceptionModule(L"C:\\nowhere\\edges.dll", (PVOID)100000);
    printf("observe the end of one that is not there: 0x%lX\n", hr);
}

// ------------------------------------------------------------

static const struct {
    const char *name;
    void (*run)(void);
    int own;
} CHECKS[] = {
    {"P-made", p_made, 0},       {"P-writers", p_writers, 0}, {"P-processes", p_processes, 0},
    {"P-reader", p_reader, 0},   {"D-picture", d_picture, 0}, {"C-names", c_names, 1},
    {"H-heaps", h_heaps, 0},     {"W-text", w_text, 0},       {"R-directory", r_directory, 3},
    {"O-rest", o_rest, 0},       {"U-handle", u_handle, 1},   {"Z-again", z_again, 1},
    {"Z-close", z_close, 1},     {"V-wild", v_wild, 1},       {"V-twice", v_twice, 1},
    {"B-fault", b_fault, 1},     {"B-stale", b_stale, 1},     {"G-files", g_files, 1},
    {"H-views", h_views, 1},     {"L-texts", l_texts, 1},     {"P-child", p_child, 2},
    {"Z-short", z_short, 0},     {"S-ids", s_ids, 0},         {"B-damaged", b_damaged, 0},
    {"A-utf8", a_utf8, 0},       {"utf8-child", utf8_child, 2}, {"U-both", u_both, 1},
};

// The check `name` in a process of its own: whether it fails.
static int alone(const char *name) {
    DWORD code = 1;
    HANDLE p = start(name);
    if (!p)
        return 1;
    if (WaitForSingleObject(p, 30000) != WAIT_OBJECT_0) {
        printf("FAIL %s never ends\n", name);
        TerminateProcess(p, 1);
        WaitForSingleObject(p, 5000);
    }
    GetExitCodeProcess(p, &code);
    if (code > 100)
        printf("FAIL %s ends with 0x%lX\n", name, code);
    fflush(stdout);
    CloseHandle(p);
    return code != 0;
}

int main(int argc, char **argv) {
    enum { ALL = sizeof CHECKS / sizeof *CHECKS };
    int group = argc < 2 || !strcmp(argv[1], "asked") ? 0 : !strcmp(argv[1], "own") ? 1 : 2;
    if (group < 2) {
        int bad = 0, n = 0;
        for (int i = 0; i < ALL; i++)
            if (CHECKS[i].own == group || (argc < 2 && CHECKS[i].own == 3))
                bad += alone(CHECKS[i].name), n++;
        printf("m11_kernel32_edges %s %s, %d of %d parts\n", group ? "own" : "asked", bad ? "failed" : "ok", n - bad, n);
        for (int i = 0; argc < 2 && i < ALL; i++)
            if (CHECKS[i].own == 1)
                printf("told: %s %s\n", CHECKS[i].name, alone(CHECKS[i].name) ? "differs" : "holds");
        return bad;
    }
    if (argc > 2)
        freopen(argv[2], "w", stdout);
    nowhere = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    GetCurrentDirectoryW(MAX_PATH, directory);
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    for (int i = 0; i < ALL; i++)
        if (!strcmp(argv[1], CHECKS[i].name))
            CHECKS[i].run();
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), failures);
}
