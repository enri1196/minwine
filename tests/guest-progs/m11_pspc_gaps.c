// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
// link: advapi32
//
// M11, God of War Ragnarök's PS PC SDK start-up (D957, D958): the calls
// scePsPcInitialize made that minwine answered differently from Windows,
// each through its documented contract. Self-checking (D49, oracle = no):
// what D957 and D958 infer is printed as "observe" lines, which never
// fail, for a native run to settle. Functions are looked up with
// GetProcAddress, so a missing export is a FAIL line, not a load error.
// Relations only: no handles, addresses, GUIDs of this machine or pids.
//
//   altered     m11_dlldir_user.dll imports m11_dlldir_dep.dll; both are
//               moved into a directory of their own. LoadLibraryExW of the
//               full path fails with ERROR_MOD_NOT_FOUND (the standard
//               order searches the application directory, not the DLL's);
//               with LOAD_WITH_ALTERED_SEARCH_PATH it loads, and the
//               dependency comes from that directory (Learn, "Dynamic-Link
//               Library Search Order", the alternate search order)
//   sh-secure   _sopen_s with _SH_SECURE opens (Learn: "shared read access,
//               exclusive write access"); a file opened read-only that way
//               can be opened again for reading but not for writing; one
//               opened for writing that way cannot be opened again at all
//               (the split is inferred from Learn's sentence)
//   class-guids SetupDiClassGuidsFromNameA("processor"): with no list,
//               FALSE, ERROR_INSUFFICIENT_BUFFER and a count of 1; with a
//               list, TRUE and GUID_DEVCLASS_PROCESSOR; the W form agrees;
//               an unknown name is TRUE with a count of 0
//   if-table    GetIfTable2Ex(MibIfTableNormal) is NO_ERROR with a table
//               FreeMibTable frees; GetIfTable2 too; a NULL table or an
//               unknown level is ERROR_INVALID_PARAMETER; GetIfEntry2 of a
//               NULL row or a row naming no interface is
//               ERROR_INVALID_PARAMETER
//   machine-guid HKLM\SOFTWARE\Microsoft\Cryptography holds MachineGuid, a
//               REG_SZ of 36 characters in the GUID's form
#include <errno.h>
#include <fcntl.h>
#include <io.h>
#include <share.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <wchar.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void observe(const char *what, long long value, DWORD error) {
    printf("observe %s: %lld %lu\n", what, value, (unsigned long)error);
}

static FARPROC proc_of(const char *dll, const char *name) {
    HMODULE m = LoadLibraryA(dll);
    FARPROC p = m ? GetProcAddress(m, name) : NULL;
    char what[96];
    snprintf(what, sizeof what, "export %s!%s", dll, name);
    check(what, p != NULL);
    return p;
}

#define LOOKUP(type, var, dll, name) type var = (type)(void *)proc_of(dll, name)

static WCHAR app_[MAX_PATH], alt_[MAX_PATH];

static void join(WCHAR *out, const WCHAR *dir, const WCHAR *name) {
    wcscpy(out, dir);
    wcscat(out, name);
}

static int move(const WCHAR *from_dir, const WCHAR *to_dir, const WCHAR *name) {
    WCHAR a[MAX_PATH + 64], b[MAX_PATH + 64];
    join(a, from_dir, name);
    join(b, to_dir, name);
    return MoveFileW(a, b) != 0;
}

/// Whether module `name` is loaded from directory `dir`.
static int loaded_from(const WCHAR *name, const WCHAR *dir) {
    HMODULE h = GetModuleHandleW(name);
    WCHAR got[MAX_PATH + 64];
    DWORD n = h ? GetModuleFileNameW(h, got, MAX_PATH + 64) : 0;
    if (!n || n >= MAX_PATH + 64)
        return 0;
    while (n && got[n - 1] != '\\')
        n--;
    got[n] = 0;
    return _wcsicmp(got, dir) == 0;
}

// ------------------------------------------------------------ altered

static void altered(void) {
    DWORD n = GetModuleFileNameW(NULL, app_, MAX_PATH);
    while (n && app_[n - 1] != '\\')
        n--;
    app_[n] = 0;
    swprintf(alt_, MAX_PATH, L"%lsm11pspc-%lu\\", app_, (unsigned long)GetCurrentProcessId());
    int ready = CreateDirectoryW(alt_, NULL) && move(app_, alt_, L"m11_dlldir_user.dll") &&
                move(app_, alt_, L"m11_dlldir_dep.dll");
    check("altered setup", ready);
    if (!ready)
        return;
    WCHAR path[MAX_PATH + 64];
    join(path, alt_, L"m11_dlldir_user.dll");
    SetLastError(12345);
    HMODULE h = LoadLibraryExW(path, NULL, 0);
    check("altered standard order: dependency not found", !h && GetLastError() == ERROR_MOD_NOT_FOUND);
    if (h)
        FreeLibrary(h);
    h = LoadLibraryExW(path, NULL, LOAD_WITH_ALTERED_SEARCH_PATH);
    check("altered: loads", h != NULL);
    check("altered: dependency from the DLL's directory", h && loaded_from(L"m11_dlldir_dep.dll", alt_));
    if (h)
        FreeLibrary(h);
    check("altered cleanup", move(alt_, app_, L"m11_dlldir_user.dll") && move(alt_, app_, L"m11_dlldir_dep.dll") &&
                                 RemoveDirectoryW(alt_));
}

// ------------------------------------------------------------ sh-secure

static void sh_secure(void) {
    const char *name = "m11_pspc_gaps.tmp";
    int fd = -1, fd2 = -1;
    check("sh-secure create", _sopen_s(&fd, name, _O_CREAT | _O_TRUNC | _O_WRONLY | _O_BINARY, _SH_DENYNO,
                                       _S_IREAD | _S_IWRITE) == 0);
    if (fd >= 0)
        _close(fd);
    fd = -1;
    check("sh-secure read-only open", _sopen_s(&fd, name, _O_RDONLY | _O_BINARY, _SH_SECURE, 0) == 0 && fd >= 0);
    check("sh-secure read-only: another reader", _sopen_s(&fd2, name, _O_RDONLY, _SH_DENYNO, 0) == 0);
    if (fd2 >= 0)
        _close(fd2);
    fd2 = -1;
    check("sh-secure read-only: no writer", _sopen_s(&fd2, name, _O_WRONLY, _SH_DENYNO, 0) == EACCES);
    if (fd2 >= 0)
        _close(fd2);
    if (fd >= 0)
        _close(fd);
    fd = fd2 = -1;
    check("sh-secure read-write open", _sopen_s(&fd, name, _O_RDWR | _O_BINARY, _SH_SECURE, 0) == 0 && fd >= 0);
    check("sh-secure read-write: no reader", _sopen_s(&fd2, name, _O_RDONLY, _SH_DENYNO, 0) == EACCES);
    if (fd2 >= 0)
        _close(fd2);
    if (fd >= 0)
        _close(fd);
    check("sh-secure remove", _unlink(name) == 0);
}

// ------------------------------------------------------------ class-guids

typedef BOOL(WINAPI *guids_a_t)(PCSTR, GUID *, DWORD, PDWORD);
typedef BOOL(WINAPI *guids_w_t)(PCWSTR, GUID *, DWORD, PDWORD);

static const GUID processor_class = {0x50127dc3, 0x0f36, 0x415e, {0xa6, 0xcc, 0x4c, 0xb3, 0xbe, 0x91, 0x0b, 0x65}};

static void class_guids(void) {
    LOOKUP(guids_a_t, a, "setupapi.dll", "SetupDiClassGuidsFromNameA");
    LOOKUP(guids_w_t, w, "setupapi.dll", "SetupDiClassGuidsFromNameW");
    if (!a || !w)
        return;
    DWORD need = 99;
    SetLastError(12345);
    BOOL r = a("processor", NULL, 0, &need);
    DWORD e = GetLastError();
    check("class-guids no list: count 1", need == 1);
    observe("class-guids no list: result", r, e);
    GUID g[2];
    memset(g, 0, sizeof g);
    need = 99;
    check("class-guids processor", a("processor", g, 2, &need) && need == 1 && !memcmp(&g[0], &processor_class, 16));
    memset(g, 0, sizeof g);
    need = 99;
    check("class-guids W Processor", w(L"Processor", g, 2, &need) && need == 1 &&
                                        !memcmp(&g[0], &processor_class, 16));
    need = 99;
    SetLastError(12345);
    r = a("NoSuchClass", g, 2, &need);
    check("class-guids unknown: count 0", need == 0);
    observe("class-guids unknown: result", r, GetLastError());
}

// ------------------------------------------------------------ if-table

typedef DWORD(WINAPI *table_ex_t)(DWORD, void **);
typedef DWORD(WINAPI *table_t)(void **);
typedef DWORD(WINAPI *entry_t)(void *);
typedef void(WINAPI *free_t)(void *);

static void if_table(void) {
    LOOKUP(table_ex_t, table_ex, "iphlpapi.dll", "GetIfTable2Ex");
    LOOKUP(table_t, table, "iphlpapi.dll", "GetIfTable2");
    LOOKUP(entry_t, entry, "iphlpapi.dll", "GetIfEntry2");
    LOOKUP(free_t, free_table, "iphlpapi.dll", "FreeMibTable");
    if (!table_ex || !table || !entry || !free_table)
        return;
    void *t = NULL;
    check("if-table normal", table_ex(0, &t) == NO_ERROR && t != NULL);
    if (t) {
        observe("if-table normal: entries", *(ULONG *)t, 0);
        free_table(t);
    }
    t = NULL;
    check("if-table GetIfTable2", table(&t) == NO_ERROR && t != NULL);
    if (t)
        free_table(t);
    check("if-table NULL", table_ex(0, NULL) == ERROR_INVALID_PARAMETER);
    t = NULL;
    check("if-table level 99", table_ex(99, &t) == ERROR_INVALID_PARAMETER);
    check("if-entry NULL", entry(NULL) == ERROR_INVALID_PARAMETER);
    static unsigned char row[1352];
    memset(row, 0, sizeof row);
    check("if-entry unspecified", entry(row) == ERROR_INVALID_PARAMETER);
    *(ULONG *)(row + 8) = 0x7fffff00;
    observe("if-entry unknown index", entry(row), 0);
}

// ------------------------------------------------------------ machine-guid

static void machine_guid(void) {
    HKEY k;
    char buf[64];
    DWORD type = 0, size = sizeof buf;
    LONG s = RegOpenKeyExA(HKEY_LOCAL_MACHINE, "SOFTWARE\\Microsoft\\Cryptography", 0, KEY_READ | KEY_WOW64_64KEY, &k);
    check("machine-guid key", s == ERROR_SUCCESS);
    if (s != ERROR_SUCCESS)
        return;
    s = RegQueryValueExA(k, "MachineGuid", NULL, &type, (BYTE *)buf, &size);
    RegCloseKey(k);
    int form = s == ERROR_SUCCESS && type == REG_SZ && strlen(buf) == 36;
    for (int i = 0; form && i < 36; i++) {
        if (i == 8 || i == 13 || i == 18 || i == 23)
            form = buf[i] == '-';
        else
            form = (buf[i] >= '0' && buf[i] <= '9') || (buf[i] >= 'a' && buf[i] <= 'f');
    }
    check("machine-guid value", form);
}

int main(void) {
    altered();
    sh_secure();
    class_guids();
    if_table();
    machine_guid();
    printf("m11 pspc gaps: %s\n", fails ? "fail" : "pass");
    return fails;
}
