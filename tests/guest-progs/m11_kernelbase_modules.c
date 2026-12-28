// level: crt
// link: psapi
// cflags: -fms-extensions
//
// M11, D1445: kernelbase's module functions, where a module goes while it is asked
// about, where a name is longer than most and where a pointer is bad. Both widths (the
// 32-bit program, m11_wow64_kernelbase_modules.c, includes this file).
//
// Asked of Windows too:
//   check F-goes      the file name of a module that another thread frees while it is written
//   check F-long      the file name of a module, longer than 1024 characters
//   check F-utf8      the file name of a module in UTF-8, longer in bytes than in units
//   check F-names     names of modules that are too long or not there
//   check F-answers   what the functions say of odd arguments
// minwine's own:
//   check L-modules   what stays allocated when a pointer is bad
// Not met until the runtime's loader is repaired, each in a case of its own:
//   check F-lock      a thread asks for names while another one is in a DllMain: seen on
//                     Windows (B28); here GetProcAddress waits
//   check F-ref       the reference that GetModuleHandleEx takes is the named module's: a
//                     module that is unloading is counted, rarely
#include "edges.h"

#include <psapi.h>

static volatile LONG stop;

static int ends_with(const WCHAR *text, DWORD n, const WCHAR *end) {
    DWORD m = (DWORD)wcslen(end);
    return n >= m && !_wcsicmp(text + n - m, end);
}

// ------------------------------------------------------------ file names

static HMODULE going;
static void frees(void) {
    FreeLibrary(going);
    LoadLibraryW(L"avrt.dll"), LoadLibraryW(L"cabinet.dll"), LoadLibraryW(L"wtsapi32.dll");
}
static void f_goes(void) {
    WCHAR *page = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    going = LoadLibraryW(L"version.dll");
    on_touch((BYTE *)page, frees);
    DWORD n = GetModuleFileNameW(going, page, MAX_PATH), e = GetLastError();
    check(!touched, "F-goes the name is written");
    // It may be gone before its name is read: then there is none.
    if (n && !ends_with(page, n, L"\\version.dll"))
        printf("  %lu characters, ending in %ls\n", n, n > 12 && n < MAX_PATH ? page + n - 12 : L"?");
    check(n ? ends_with(page, n, L"\\version.dll") : e == ERROR_MOD_NOT_FOUND, "F-goes the name of a module that goes");
}

// version.dll at a path of more than 1024 characters: the path.
static WCHAR far_path[4000];
static HMODULE far_module(void) {
    WCHAR system[MAX_PATH];
    wsprintfW(far_path, L"\\\\?\\%s", directory);
    for (int i = 0; i < 6; i++) {
        size_t n = wcslen(far_path);
        far_path[n++] = '\\';
        for (int k = 0; k < 200; k++)
            far_path[n + k] = (WCHAR)('a' + i);
        far_path[n + 200] = 0;
        CreateDirectoryW(far_path, NULL);
    }
    wcscat(far_path, L"\\far.dll");
    GetSystemDirectoryW(system, MAX_PATH);
    wcscat(system, L"\\version.dll");
    check(CopyFileW(system, far_path, FALSE), "a DLL in a deep directory");
    return LoadLibraryExW(far_path, NULL, 0);
}
static void f_long(void) {
    static WCHAR w[4000];
    static char a[4000];
    HMODULE m = far_module();
    DWORD all = (DWORD)wcslen(far_path);
    if (!m)
        printf("observe F-long: LoadLibraryEx: error %lu\n", GetLastError());
    if (!m)
        return;
    SetLastError(777);
    DWORD n = GetModuleFileNameW(m, w, 4000), e = GetLastError();
    printf("observe F-long: the wide name has %ld characters fewer than the path, error %lu\n", (long)(all - n), e);
    check(ends_with(w, n, L"\\far.dll"), "F-long the wide name");
    SetLastError(777);
    DWORD na = GetModuleFileNameA(m, a, 4000);
    e = GetLastError();
    printf("observe F-long: the narrow name: %s, error %lu\n", na == n ? "as long" : "of another length", e);
    check(na == n && !strcmp(a + na - 8, "\\far.dll"), "F-long the narrow name");
}

static void f_utf8_child(void) {
    // Seven characters of three bytes each.
    static const WCHAR name[] = L"\u6f22\u6f22\u6f22\u6f22\u6f22\u6f22\u6f22.dll";
    WCHAR system[MAX_PATH], w[MAX_PATH];
    char a[4 * MAX_PATH], whole[4 * MAX_PATH];
    GetSystemDirectoryW(system, MAX_PATH);
    wcscat(system, L"\\version.dll");
    CopyFileW(system, name, FALSE);
    HMODULE m = LoadLibraryW(name);
    check(m != NULL, "F-utf8 the module");
    DWORD units = GetModuleFileNameW(m, w, MAX_PATH);
    int bytes = WideCharToMultiByte(CP_UTF8, 0, w, -1, whole, sizeof whole, NULL, NULL) - 1;
    for (int size = (int)units - 1; size <= bytes + 2; size++) {
        memset(a, 'x', sizeof a);
        SetLastError(777);
        DWORD n = GetModuleFileNameA(m, a, size), e = GetLastError();
        int is = a[0] == 'x' ? 0 : (int)strlen(a), same = a[0] != 'x' && !strncmp(a, whole, is);
        printf("F-utf8: %d units, %d bytes, room for %d more than units: %ld from size, %s, %d from size, error %lu\n",
               7, bytes - (int)units, size - (int)units, (long)n - size, a[0] == 'x' ? "nothing" : same ? "a part" : "else",
               is - size, e);
        check(same, "F-utf8 the start of the name");
        if (size > bytes)
            check((int)n == bytes && !strcmp(a, whole), "F-utf8 the whole name");
        else
            check((int)n == size && e == ERROR_INSUFFICIENT_BUFFER && is < size, "F-utf8 a cut name");
        // Seven characters of three bytes, then ".dll": none is cut in two.
        int in = is - (bytes - 25);
        check(size > bytes || in < 0 || in > 21 || in % 3 == 0, "F-utf8 whole characters");
    }
}
static void f_utf8(void) { in_utf8("F-utf8-child", "F-utf8 in a UTF-8 process"); }

static void f_names(void) {
    static WCHAR name[70000];
    static char ansi[70000];
    HMODULE m = (HMODULE)5;
    DWORD sizes[] = {300, 32766, 32767, 32768, 40000, 66000};
    char what[100];
    for (int i = 0; i < 6; i++) {
        for (DWORD k = 0; k < sizes[i]; k++)
            name[k] = 'n', ansi[k] = 'n';
        name[sizes[i]] = 0, ansi[sizes[i]] = 0;
#define ASK(call) (sprintf(what, "F-names: %s, %lu", #call, sizes[i]), what)
        SAY(ASK(GetModuleHandleW), GetModuleHandleW(name));
        SAY(ASK(GetModuleHandleA), GetModuleHandleA(ansi));
        SAY(ASK(GetModuleHandleExW), GetModuleHandleExW(0, name, &m));
        SAY(ASK(LoadLibraryW), LoadLibraryW(name));
        SAY(ASK(LoadLibraryA), LoadLibraryA(ansi));
        SAY(ASK(LoadLibraryExW as data), LoadLibraryExW(name, NULL, LOAD_LIBRARY_AS_DATAFILE));
        SAY(ASK(AddDllDirectory), AddDllDirectory(name));
        SAY(ASK(SetDllDirectoryW), SetDllDirectoryW(name));
        for (DWORD k = 1; k < sizes[i]; k += 2)
            name[k] = '\\';
        SAY(ASK(LoadLibraryW of a relative path), LoadLibraryW(name));
        name[0] = 'C', name[1] = ':', name[2] = '\\', name[3] = 'n';
        SAY(ASK(LoadLibraryW of a full path), LoadLibraryW(name));
        SAY(ASK(AddDllDirectory of a full path), AddDllDirectory(name));
    }
    SetDllDirectoryW(NULL);
    SAY("F-names: GetModuleHandleW of nothing", GetModuleHandleW(L""));
    SAY("F-names: GetModuleHandleA of nothing", GetModuleHandleA(""));
    SAY("F-names: GetModuleHandleExW of nothing", GetModuleHandleExW(0, L"", &m));
    SAY("F-names: LoadLibraryW of nothing", LoadLibraryW(L""));
    SAY("F-names: LoadLibraryW of a space", LoadLibraryW(L" "));
    SAY("F-names: LoadLibraryW with a space behind", LoadLibraryW(L"version.dll "));
    // The names of directories, and a data file's name (run B30).
    FAILS(6, LoadLibraryW(L"."));
    FAILS(6, LoadLibraryW(L".."));
    FAILS(5, LoadLibraryW(L". ."));
    FAILS(5, LoadLibraryExW(L". .", NULL, LOAD_LIBRARY_AS_DATAFILE));
    check(LoadLibraryExW(L"version ", NULL, LOAD_LIBRARY_AS_DATAFILE) != NULL, "F-names a data file with a space behind its name");
    FAILS(2, LoadLibraryExW(L"version.", NULL, LOAD_LIBRARY_AS_DATAFILE));
    SAY("F-names: LoadLibraryW with a space before", LoadLibraryW(L" version.dll"));
    SAY("F-names: LoadLibraryW with a dot behind", LoadLibraryW(L"version.dll."));
    SAY("F-names: GetModuleHandleW with a space behind", GetModuleHandleW(L"kernel32.dll "));
    SAY("F-names: GetModuleHandleW of a space", GetModuleHandleW(L" "));
    for (DWORD k = 0; k < 300; k++)
        name[k] = 'n';
    name[0] = 'C', name[1] = ':', name[2] = '\\';
    for (int length = 300; length > 240; length--) {
        name[length] = 0;
        SetLastError(777);
        DLL_DIRECTORY_COOKIE c = AddDllDirectory(name);
        DWORD e = GetLastError();
        if (length == 300 || length < 262)
            printf("F-names: AddDllDirectory of a path of %d: %s, error %lu\n", length, c ? "ok" : "no", e);
    }
    SAY("F-names: LoadLibraryW of NULL", LoadLibraryW(NULL));
    SAY("F-names: LoadLibraryA of NULL", LoadLibraryA(NULL));
    SAY("F-names: LoadLibraryW of a bad place", LoadLibraryW((WCHAR *)nowhere));
    SAY("F-names: GetModuleHandleW of a bad place", GetModuleHandleW((WCHAR *)nowhere));
    SAY("F-names: GetModuleHandleExW without a place", GetModuleHandleExW(0, L"kernel32.dll", NULL));
    SAY("F-names: GetModuleHandleExW with a bad place", GetModuleHandleExW(0, L"kernel32.dll", (HMODULE *)nowhere));
    m = (HMODULE)5;
    SAY("F-names: GetModuleHandleExW with flags 8", GetModuleHandleExW(8, L"kernel32.dll", &m));
    printf("F-names: the handle is then %s\n", !m ? "NULL" : m == (HMODULE)5 ? "as it was" : "another");
    m = (HMODULE)5;
    SAY("F-names: GetModuleHandleExW with flags 3", GetModuleHandleExW(3, L"kernel32.dll", &m));
    printf("F-names: the handle is then %s\n", !m ? "NULL" : m == (HMODULE)5 ? "as it was" : "another");
    m = (HMODULE)5;
    SAY("F-names: GetModuleHandleExW of none", GetModuleHandleExW(0, L"no-such-module", &m));
    printf("F-names: the handle is then %s\n", !m ? "NULL" : m == (HMODULE)5 ? "as it was" : "another");
    SAY("F-names: GetModuleHandleExW of the address NULL", GetModuleHandleExW(4, NULL, &m));
    SAY("F-names: GetModuleHandleExW of the address 5", GetModuleHandleExW(4, (WCHAR *)5, &m));
    SAY("F-names: GetModuleHandleExW of an address in the heap", GetModuleHandleExW(4, (WCHAR *)name, &m));
    SAY("F-names: GetProcAddress of module 5", GetProcAddress((HMODULE)5, "f"));
    SAY("F-names: GetProcAddress of NULL", GetProcAddress(GetModuleHandleW(L"kernel32.dll"), NULL));
    SAY("F-names: GetProcAddress of ordinal 65535", GetProcAddress(GetModuleHandleW(L"kernel32.dll"), (char *)65535));
    SAY("F-names: GetProcAddress of no name", GetProcAddress(GetModuleHandleW(L"kernel32.dll"), ""));
    SAY("F-names: GetProcAddress of a bad place", GetProcAddress(GetModuleHandleW(L"kernel32.dll"), (char *)nowhere));
    SAY("F-names: GetProcAddress of a long name", GetProcAddress(GetModuleHandleW(L"kernel32.dll"), ansi));
    SAY("F-names: FreeLibrary of module 0x10000", FreeLibrary((HMODULE)0x10000));
    SAY("F-names: DisableThreadLibraryCalls of NULL", DisableThreadLibraryCalls(NULL));
    SAY("F-names: DisableThreadLibraryCalls of the program", DisableThreadLibraryCalls(GetModuleHandleW(NULL)));
    SAY("F-names: DisableThreadLibraryCalls of 0x10000", DisableThreadLibraryCalls((HMODULE)0x10000));
    WCHAR w[4] = L"xxx";
    char a[4] = "xxx";
    SAY("F-names: GetModuleFileNameW without room", GetModuleFileNameW(NULL, w, 0));
    SAY("F-names: GetModuleFileNameW without a place", GetModuleFileNameW(NULL, NULL, 0));
    SAY("F-names: GetModuleFileNameW with a NULL place", GetModuleFileNameW(NULL, NULL, 100));
    SAY("F-names: GetModuleFileNameW with a bad place", GetModuleFileNameW(NULL, (WCHAR *)nowhere, 100));
    SAY("F-names: GetModuleFileNameA with a bad place", GetModuleFileNameA(NULL, (char *)nowhere, 100));
    SAY("F-names: GetModuleFileNameW of module 5 with a bad place", GetModuleFileNameW((HMODULE)5, (WCHAR *)nowhere, 100));
    SAY_NUMBER("F-names: GetModuleFileNameW with room for 1", GetModuleFileNameW(NULL, w, 1));
    printf("F-names: the first character is then %u, the second %u\n", w[0], w[1]);
    SAY_NUMBER("F-names: GetModuleFileNameA with room for 1", GetModuleFileNameA(NULL, a, 1));
    printf("F-names: the first character is then %u, the second %u\n", a[0], a[1]);
    SAY("F-names: SetDefaultDllDirectories(0)", SetDefaultDllDirectories(0));
    SAY("F-names: SetDefaultDllDirectories(0x100)", SetDefaultDllDirectories(0x100));
    // RemoveDllDirectory(NULL) faults on Windows with a lock held: the next call waits for ever (run B28).
    SAY("F-names: AddDllDirectory(NULL)", AddDllDirectory(NULL));
    SAY("F-names: AddDllDirectory of nothing", AddDllDirectory(L""));
    SAY("F-names: AddDllDirectory of a missing directory", AddDllDirectory(L"C:\\no-such-directory"));
    SAY("F-names: SetDllDirectoryW of a bad place", SetDllDirectoryW((WCHAR *)nowhere));
    SetDllDirectoryW(L"C:\\Windows");
    // Without a place GetDllDirectoryW faults on Windows, a lock held (run B29).
    SAY_NUMBER("F-names: GetDllDirectoryW without room", GetDllDirectoryW(0, w));
    SAY_NUMBER("F-names: GetDllDirectoryW with room for 3", GetDllDirectoryW(3, w));
    printf("F-names: the first character is then %u, the second %u\n", w[0], w[1]);
    SAY_NUMBER("F-names: GetDllDirectoryA with room for 3", GetDllDirectoryA(3, a));
    printf("F-names: the first character is then %u, the second %u\n", a[0], a[1]);
    SAY_NUMBER("F-names: GetDllDirectoryA without a place", GetDllDirectoryA(100, NULL));
    SAY_NUMBER("F-names: GetDllDirectoryA with a bad place", GetDllDirectoryA(100, (char *)nowhere));
    SAY("F-names: LoadLibraryExW with a file", LoadLibraryExW(L"version.dll", (HANDLE)5, 0));
    SAY("F-names: LoadLibraryExW with flags 0x40000000", LoadLibraryExW(L"version.dll", NULL, 0x40000000));
    SAY("F-names: LoadLibraryExW of a directory", LoadLibraryExW(L"C:\\Windows", NULL, 0));
    SAY("F-names: LoadLibraryExW of a missing full path", LoadLibraryExW(L"C:\\no-such-directory\\x.dll", NULL, 0));
}

// What run B28 said.
static void f_answers(void) {
    static WCHAR name[33000];
    HMODULE k = GetModuleHandleW(L"kernel32.dll"), m = (HMODULE)5;
    wmemset(name, 'n', 32768);
    FAILS(87, SetDllDirectoryW(name));
    name[0] = 'C', name[1] = ':', name[2] = '\\';
    FAILS(206, LoadLibraryW(name));
    FAILS(206, LoadLibraryExW(name, NULL, LOAD_LIBRARY_AS_DATAFILE));
    name[32766] = 0;
    FAILS(206, GetModuleHandleW(name));
    FAILS(206, LoadLibraryW(name));
    FAILS(87, GetModuleHandleExW(8, L"kernel32.dll", &m));
    check(!m, "F-answers no module for unknown flags");
    m = (HMODULE)5;
    FAILS(87, GetModuleHandleExW(3, L"kernel32.dll", &m));
    check(!m, "F-answers no module for flags that exclude each other");
    FAILS(87, GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, NULL, &m));
    FAILS(126, GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, (WCHAR *)5, &m));
    FAILS(87, GetProcAddress(k, NULL));
    FAILS(182, GetProcAddress(k, (char *)65535));
    FAILS(127, GetProcAddress(k, ""));
}

// A thread asks while the loader's lock is held, as it is in a DllMain that waits for a
// thread of its own.
typedef LONG(NTAPI *Lock)(ULONG, ULONG *, ULONG_PTR *);
typedef LONG(NTAPI *Unlock)(ULONG, ULONG_PTR);
static DWORD WINAPI asks_names(void *p) {
    WCHAR w[MAX_PATH];
    char a[MAX_PATH];
    switch ((int)(ULONG_PTR)p) {
    case 0: return GetModuleHandleW(L"kernel32.dll") != NULL;
    case 1: return GetModuleFileNameW(NULL, w, MAX_PATH) != 0;
    case 2: return GetModuleFileNameA(GetModuleHandleW(L"kernel32.dll"), a, MAX_PATH) != 0;
    case 3: return GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "Sleep") != NULL;
    case 4: {
        HMODULE m;
        return GetModuleHandleExW(0, L"kernel32.dll", &m);
    }
    case 5: return GetModuleFileNameExW(GetCurrentProcess(), GetModuleHandleW(L"kernel32.dll"), w, MAX_PATH) != 0;
    case 6: return GetModuleBaseNameA(GetCurrentProcess(), NULL, a, MAX_PATH) != 0;
    default: {
        HMODULE m[300];
        DWORD n;
        return EnumProcessModules(GetCurrentProcess(), m, sizeof m, &n);
    }
    }
}
static struct { int which; HANDLE go, done; } later;
static DWORD WINAPI asks_later(void *p) {
    (void)p;
    WaitForSingleObject(later.go, INFINITE);
    asks_names((void *)(ULONG_PTR)later.which);
    SetEvent(later.done);
    return 0;
}
static void f_lock(void) {
    static const char *const names[] = {"GetModuleHandleW", "GetModuleFileNameW", "GetModuleFileNameA", "GetProcAddress",
                                        "GetModuleHandleExW", "GetModuleFileNameExW", "GetModuleBaseNameA",
                                        "EnumProcessModules"};
    HMODULE ntdll = GetModuleHandleW(L"ntdll.dll");
    Lock lock = (Lock)(void *)GetProcAddress(ntdll, "LdrLockLoaderLock");
    Unlock unlock = (Unlock)(void *)GetProcAddress(ntdll, "LdrUnlockLoaderLock");
    for (int i = 0; i < 8; i++) {
        ULONG state;
        ULONG_PTR cookie;
        // Started before: a new thread waits for the lock itself.
        HANDLE done = CreateEventW(NULL, 0, 0, NULL);
        later.which = i, later.go = CreateEventW(NULL, 0, 0, NULL), later.done = done;
        HANDLE ready = CreateThread(NULL, 0, asks_later, NULL, 0, NULL);
        Sleep(50);
        lock(0, &state, &cookie);
        SetEvent(later.go);
        DWORD r = WaitForSingleObject(done, 1500);
        unlock(0, cookie);
        printf("F-lock: %s: %s\n", names[i], r == WAIT_OBJECT_0 ? "answers" : "waits");
        if (i < 7)
            check(r == WAIT_OBJECT_0, names[i]);
        join(ready);
    }
}
// ------------------------------------------------------------ references

static const WCHAR one[] = L"one.dll", two[] = L"two.dll";
static DWORD WINAPI swaps(void *p) {
    (void)p;
    while (!stop) {
        FreeLibrary(LoadLibraryW(one));
        FreeLibrary(LoadLibraryW(two));
    }
    return 0;
}
static volatile LONG taken, wrong;
static DWORD WINAPI takes(void *p) {
    WCHAR text[MAX_PATH];
    (void)p;
    while (!stop) {
        HMODULE m;
        if (!GetModuleHandleExW(0, one, &m))
            continue;
        // It stays while the reference is held.
        DWORD n = GetModuleFileNameW(m, text, MAX_PATH);
        InterlockedIncrement(&taken);
        if (!ends_with(text, n, one))
            InterlockedIncrement(&wrong);
        FreeLibrary(m);
    }
    return 0;
}
static void f_ref(void) {
    WCHAR system[MAX_PATH];
    HANDLE t[7];
    GetSystemDirectoryW(system, MAX_PATH);
    wcscat(system, L"\\version.dll");
    CopyFileW(system, one, FALSE), CopyFileW(system, two, FALSE);
    for (int i = 0; i < 7; i++)
        t[i] = run(i ? takes : swaps, NULL);
    Sleep(5000);
    stop = 1;
    for (int i = 0; i < 7; i++)
        join(t[i]);
    printf("  %ld references, %ld of another module\n", taken, wrong);
    check(taken > 0 && !wrong, "F-ref the module that is named");
}

// ------------------------------------------------------------ what a bad pointer leaves

static void bad_call(int which) {
    HMODULE k = GetModuleHandleW(L"kernel32.dll");
    WCHAR *wild = (WCHAR *)nowhere;
    char *wild_a = (char *)nowhere;
    switch (which) {
    case 0: GetModuleFileNameA(k, wild_a, 100); break;
    case 1: GetModuleFileNameW(k, wild, 100); break;
    case 2: GetModuleHandleExA(0, "kernel32.dll", (HMODULE *)wild); break;
    case 3: LoadLibraryA(wild_a); break;
    case 4: GetDllDirectoryA(100, wild_a); break;
    case 5: SetDllDirectoryA(wild_a); break;
    }
}
static void l_modules(void) {
    static const char *const names[] = {"GetModuleFileNameA", "GetModuleFileNameW", "GetModuleHandleExA",
                                        "LoadLibraryA", "GetDllDirectoryA", "SetDllDirectoryA"};
    SetDllDirectoryW(L"C:\\Windows");
    for (int i = 0; i < 6; i++)
        leaves("L-modules", names[i], bad_call, i);
}

static const struct part parts[] = {
    {"F-goes", f_goes, ASKED},     {"F-long", f_long, ASKED},
    {"F-utf8", f_utf8, ASKED},     {"F-utf8-child", f_utf8_child, INNER},
    {"F-names", f_names, ASKED},   {"F-answers", f_answers, ASKED},   {"F-lock", f_lock, OPEN},
    {"F-ref", f_ref, OPEN},        {"L-modules", l_modules, OWN},
};
EDGES("m11_kernelbase_modules", parts)
