// level: kernel32-only
// link: advapi32 ntdll
// cflags: -ffreestanding -fno-builtin -D_WIN32_WINNT=0x0A00
//
// M11 (D1143): calls whose structures or arguments hold pointers, sizes or
// handles where a 32-bit program's differ from a 64-bit one's.
//
//   list     Toolhelp's process list has this process, and a thread still
//            wakes after a snapshot (the loader lock's cookie)
//   open     OpenProcess and OpenThread by id
//   child    PROC_THREAD_ATTRIBUTE_HANDLE_LIST: a child writes to the one
//            listed pipe and reports what it finds at the other handle
//   values   RegQueryMultipleValuesW
//   image    this program mapped as an image: below the address limit, of
//            this process's own machine
//   random   CryptGenRandom fills the buffer and nothing past it
//   memory   GlobalMemoryStatus against GlobalMemoryStatusEx
//   numa     GetNumaNodeProcessorMaskEx writes the whole GROUP_AFFINITY
//   ideal    SetThreadIdealProcessor and MAXIMUM_PROCESSORS; "observe" lines
//            print what 32-bit code gets past it
//   apc      a user APC with its argument, and one that queues another; in
//            32-bit code one that raises to a frame outside the wait (D252)
//
// Self-checking, from Learn.

#include <windows.h>
#include <tlhelp32.h>
#include <wincrypt.h>
#include "nocrt32.h"

static HANDLE out;
static int fails;

static void put(const char *s) {
    DWORD n;
    WriteFile(out, s, lstrlenA(s), &n, NULL);
}

static void check(const char *name, BOOL ok) {
    put(name);
    put(ok ? ": ok\r\n" : ": FAILED\r\n");
    fails += !ok;
}

static void test_list(void) {
    static PROCESSENTRY32W e;
    DWORD me = GetCurrentProcessId();
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    check("list snapshot", s != INVALID_HANDLE_VALUE);
    WCHAR path[MAX_PATH];
    GetModuleFileNameW(NULL, path, MAX_PATH);
    const WCHAR *name = path + lstrlenW(path);
    while (name > path && name[-1] != L'\\')
        name--;
    BOOL found = FALSE, whole = TRUE;
    DWORD count = 0;
    e.dwSize = sizeof e;
    for (BOOL more = Process32FirstW(s, &e); more; more = Process32NextW(s, &e)) {
        count++;
        whole &= e.dwSize == sizeof e;
        if (e.th32ProcessID == me)
            found = !lstrcmpiW(e.szExeFile, name) && e.cntThreads >= 1;
    }
    CloseHandle(s);
    check("list entries", count >= 1 && whole);
    check("list this process", found);
}

static HANDLE go;
static DWORD worker_id;

static DWORD WINAPI worker(void *arg) {
    worker_id = GetCurrentThreadId();
    WaitForSingleObject(go, INFINITE);
    return (DWORD)(ULONG_PTR)arg;
}

static void test_open(void) {
    go = CreateEventW(NULL, TRUE, FALSE, NULL);
    DWORD id = 0, code = 0;
    HANDLE t = CreateThread(NULL, 0, worker, (void *)77, 0, &id);
    HANDLE same = OpenThread(THREAD_QUERY_INFORMATION | SYNCHRONIZE, FALSE, id);
    check("open thread", same && GetThreadId(same) == id);
    SetEvent(go);
    // After test_list's snapshots: the loader lock must be free.
    check("open thread ends", WaitForSingleObject(same, 10000) == WAIT_OBJECT_0 && worker_id == id);
    check("open exit code", GetExitCodeThread(t, &code) && code == 77);
    CloseHandle(same);
    CloseHandle(t);
    CloseHandle(go);
    HANDLE p = OpenProcess(PROCESS_QUERY_INFORMATION, FALSE, GetCurrentProcessId());
    check("open process", p && GetProcessId(p) == GetCurrentProcessId());
    CloseHandle(p);
    SetLastError(0);
    check("open no thread", !OpenThread(SYNCHRONIZE, FALSE, 3) && GetLastError() == ERROR_INVALID_PARAMETER);
}

// The child: "child <listed> <other>", both in decimal.
static HANDLE number(const WCHAR **p) {
    ULONG_PTR v = 0;
    while (**p == L' ')
        ++*p;
    while (**p >= L'0' && **p <= L'9')
        v = v * 10 + (ULONG_PTR)(*(*p)++ - L'0');
    return (HANDLE)v;
}

static void child(const WCHAR *p) {
    HANDLE listed = number(&p), other = number(&p);
    DWORD n, flags;
    char answer = GetHandleInformation(other, &flags) ? 'b' : 'a';
    ExitProcess(WriteFile(listed, &answer, 1, &n, NULL) && n == 1 ? 5 : 6);
}

static WCHAR *decimal(WCHAR *at, ULONG_PTR v) {
    WCHAR digits[24];
    int n = 0;
    do
        digits[n++] = (WCHAR)(L'0' + v % 10);
    while (v /= 10);
    *at++ = L' ';
    while (n)
        *at++ = digits[--n];
    *at = 0;
    return at;
}

static void test_child(void) {
    SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE};
    HANDLE r, w, other = CreateEventW(&sa, TRUE, FALSE, NULL);
    CreatePipe(&r, &w, &sa, 0);
    SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0);
    static WCHAR line[MAX_PATH + 64];
    line[0] = L'"';
    WCHAR *at = line + 1 + GetModuleFileNameW(NULL, line + 1, MAX_PATH);
    *at++ = L'"';
    lstrcpyW(at, L" child");
    at = decimal(decimal(at + 6, (ULONG_PTR)w), (ULONG_PTR)other);
    static ULONG_PTR room[32];
    LPPROC_THREAD_ATTRIBUTE_LIST attrs = (void *)room;
    SIZE_T size = sizeof room;
    HANDLE list[1] = {w};
    BOOL ok = InitializeProcThreadAttributeList(attrs, 1, 0, &size) &&
              UpdateProcThreadAttribute(attrs, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, list, sizeof list, NULL, NULL);
    check("child attributes", ok);
    static STARTUPINFOEXW si;
    si.StartupInfo.cb = sizeof si;
    si.lpAttributeList = attrs;
    PROCESS_INFORMATION pi;
    ok = CreateProcessW(NULL, line, NULL, NULL, TRUE, EXTENDED_STARTUPINFO_PRESENT, NULL, NULL, &si.StartupInfo, &pi);
    check("child created", ok);
    CloseHandle(w);
    if (!ok)
        return;
    char answer = 0;
    DWORD n = 0, code = 0;
    ReadFile(r, &answer, 1, &n, NULL);
    check("child has only the listed handle", n == 1 && answer == 'a');
    WaitForSingleObject(pi.hProcess, 30000);
    check("child exit code", GetExitCodeProcess(pi.hProcess, &code) && code == 5);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    CloseHandle(other);
    CloseHandle(r);
}

static void test_values(void) {
    static const WCHAR key[] = L"Software\\m11_process_calls";
    HKEY k;
    RegCreateKeyExW(HKEY_CURRENT_USER, key, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &k, NULL);
    DWORD number = 0x01020304, size;
    RegSetValueExW(k, L"text", 0, REG_SZ, (const BYTE *)L"abc", 8);
    RegSetValueExW(k, L"number", 0, REG_DWORD, (const BYTE *)&number, 4);
    static VALENTW v[2];
    static ULONGLONG aligned[8];
    BYTE *data = (BYTE *)aligned;
    v[0].ve_valuename = (LPWSTR)L"text";
    v[1].ve_valuename = (LPWSTR)L"number";
    size = 4;
    LONG small = RegQueryMultipleValuesW(k, v, 2, (LPWSTR)data, &size);
    check("values too small", small == ERROR_MORE_DATA && size == 12);
    size = sizeof aligned;
    LONG all = RegQueryMultipleValuesW(k, v, 2, (LPWSTR)data, &size);
    check("values", all == ERROR_SUCCESS && size == 12);
    check("values text",
          v[0].ve_valuelen == 8 && v[0].ve_type == REG_SZ && !lstrcmpW((const WCHAR *)v[0].ve_valueptr, L"abc"));
    check("values number",
          v[1].ve_valuelen == 4 && v[1].ve_type == REG_DWORD && *(const DWORD *)v[1].ve_valueptr == number);
    RegCloseKey(k);
    RegDeleteKeyW(HKEY_CURRENT_USER, key);
}

NTSYSAPI NTSTATUS NTAPI NtMapViewOfSection(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, DWORD,
                                           ULONG, ULONG);
NTSYSAPI NTSTATUS NTAPI NtUnmapViewOfSection(HANDLE, void *);

static void test_image(void) {
    WCHAR path[MAX_PATH];
    GetModuleFileNameW(NULL, path, MAX_PATH);
    HANDLE f = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    HANDLE m = CreateFileMappingW(f, NULL, PAGE_READONLY | SEC_IMAGE, 0, 0, NULL);
    check("image section", m != NULL);
    void *v = NULL;
    SIZE_T size = 0;
    // The program itself has its base: STATUS_IMAGE_NOT_AT_BASE, and not the
    // mismatch of another machine's image.
    NTSTATUS st = NtMapViewOfSection(m, GetCurrentProcess(), &v, 0, 0, NULL, &size, 1, 0, PAGE_READONLY);
    check("image view", st == (NTSTATUS)0x40000003 && v != NULL && v != (void *)GetModuleHandleW(NULL));
    const IMAGE_DOS_HEADER *dos = v;
    check("image readable", v && dos->e_magic == IMAGE_DOS_SIGNATURE && size >= 0x1000);
    NtUnmapViewOfSection(GetCurrentProcess(), v);
    CloseHandle(m);
    CloseHandle(f);
}

static void test_random(void) {
    static BYTE a[40], b[32];
    for (int i = 0; i < 40; i++)
        a[i] = 0xEE;
    HCRYPTPROV p = 0;
    check("random provider", CryptAcquireContextW(&p, NULL, NULL, PROV_RSA_FULL, CRYPT_VERIFYCONTEXT));
    check("random", CryptGenRandom(p, 32, a) && CryptGenRandom(p, 32, b));
    int same = 0, untouched = 0, past = 0;
    for (int i = 0; i < 32; i++) {
        same += a[i] == b[i];
        untouched += a[i] == 0xEE;
    }
    for (int i = 32; i < 40; i++)
        past += a[i] == 0xEE;
    check("random filled", same < 16 && untouched < 16 && past == 8);
    CryptReleaseContext(p, 0);
}

static void test_memory(void) {
    MEMORYSTATUSEX ex;
    ex.dwLength = sizeof ex;
    GlobalMemoryStatusEx(&ex);
    MEMORYSTATUS s;
    GlobalMemoryStatus(&s);
    check("memory length", s.dwLength == sizeof s);
    ULONGLONG most = (ULONGLONG)(SIZE_T)-1;
    check("memory physical", ex.ullTotalPhys > most ? s.dwTotalPhys >= 0x7FFFFFFF : s.dwTotalPhys == ex.ullTotalPhys ||
                                                                                       s.dwTotalPhys == 0x7FFFFFFF);
    check("memory virtual", s.dwTotalVirtual == (SIZE_T)ex.ullTotalVirtual && s.dwAvailVirtual <= s.dwTotalVirtual);
}

// The written pages of a watched range, as an array of addresses (D1152).
static void test_watch(void) {
    BYTE *p = VirtualAlloc(NULL, 8 * 4096, MEM_RESERVE | MEM_COMMIT | MEM_WRITE_WATCH, PAGE_READWRITE);
    PVOID pages[8] = {0};
    ULONG_PTR n = 8;
    DWORD size = 0;
    if (p)
        p[4096 + 3] = p[5 * 4096] = 1;
    check("GetWriteWatch", p && GetWriteWatch(WRITE_WATCH_FLAG_RESET, p, 8 * 4096, pages, &n, &size) == 0 && n == 2 &&
                               size == 4096 && pages[0] == p + 4096 && pages[1] == p + 5 * 4096 && !pages[2]);
    n = 8;
    check("GetWriteWatch after a reset", p && GetWriteWatch(0, p, 8 * 4096, pages, &n, &size) == 0 && n == 0);
    VirtualFree(p, 0, MEM_RELEASE);
}

static void test_numa(void) {
    struct {
        GROUP_AFFINITY g;
        DWORD past;
    } a;
    BYTE *b = (BYTE *)&a;
    for (unsigned i = 0; i < sizeof a; i++)
        b[i] = 0xEE;
    DWORD_PTR process = 0, system = 0;
    GetProcessAffinityMask(GetCurrentProcess(), &process, &system);
    check("numa mask", GetNumaNodeProcessorMaskEx(0, &a.g) && a.g.Mask == system);
    check("numa rest", !a.g.Group && !a.g.Reserved[0] && !a.g.Reserved[1] && !a.g.Reserved[2] && a.past == 0xEEEEEEEE);
}

static void number_line(const char *name, DWORD v) {
    char line[11] = "0x00000000";
    for (int i = 9; i > 1; i--, v >>= 4)
        line[i] = "0123456789ABCDEF"[v & 15];
    put(name);
    put(": ");
    put(line);
    put("\r\n");
}

// What SetThreadIdealProcessor answers in 32-bit code past MAXIMUM_PROCESSORS,
// which is 32 there and 64 in 64-bit code: native run 51756426351 showed only
// that 33 is no ERROR_INVALID_PARAMETER.
static void observe_ideal(const char *name, DWORD processor) {
    SetLastError(0xDEAD);
    DWORD r = SetThreadIdealProcessor(GetCurrentThread(), processor), error = GetLastError();
    put("observe ideal ");
    put(name);
    put(r == (DWORD)-1 ? " fails" : " answers a processor");
    number_line(", error", error);
}

static void test_ideal(void) {
    HANDLE t = GetCurrentThread();
    check("ideal set", SetThreadIdealProcessor(t, 0) != (DWORD)-1);
    check("ideal asked", SetThreadIdealProcessor(t, MAXIMUM_PROCESSORS) == 0);
    observe_ideal("31", 31);
    observe_ideal("33", 33);
    observe_ideal("63", 63);
    observe_ideal("64", 64);
    observe_ideal("65", 65);
    SetLastError(0);
    if (sizeof(void *) == 8)
        check("ideal bad", SetThreadIdealProcessor(t, MAXIMUM_PROCESSORS + 1) == (DWORD)-1 &&
                               GetLastError() == ERROR_INVALID_PARAMETER);
    SetThreadIdealProcessor(t, 0);
}

static ULONG_PTR apc_seen[3];
static int apc_count;

static void CALLBACK on_apc(ULONG_PTR arg) {
    if (apc_count < 3)
        apc_seen[apc_count++] = arg;
}

static void CALLBACK queue_more(ULONG_PTR arg) {
    on_apc(arg);
    QueueUserAPC(on_apc, GetCurrentThread(), arg + 1);
}

#ifdef __i386__
// An APC that raises, caught by a frame outside the wait: the frame's handler
// unwinds and goes on after the wait, as a compiler's `__except` does.
static DWORD caught_code;

// void unwind_to(void *frame, EXCEPTION_RECORD *record): RtlUnwind, then on
// after the frame's wait. The frame's address stays on the stack: RtlUnwind
// need not keep EBX, ESI, EDI (inferred from the crash in native run
// 51756426351, where the compiler had it in a register).
void __cdecl unwind_to(void *frame, EXCEPTION_RECORD *record) __attribute__((noreturn));
__asm__(".globl _unwind_to\n"
        "_unwind_to:\n"
        "  movl 4(%esp), %eax\n  movl 8(%esp), %ecx\n"
        "  pushl %eax\n"
        "  pushl $0\n  pushl %ecx\n  pushl $1f\n  pushl %eax\n  call *__imp__RtlUnwind@16\n"
        "1: movl (%esp), %esp\n"
        "  jmp _sleep_caught\n");

EXCEPTION_DISPOSITION __cdecl catch_it(EXCEPTION_RECORD *record, void *frame, CONTEXT *context, void *dispatcher) {
    (void)context, (void)dispatcher;
    if (record->ExceptionFlags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND))
        return ExceptionContinueSearch;
    caught_code = record->ExceptionCode;
    unwind_to(frame, record);
}

// BOOL sleep_guarded(void): SleepEx(1000, TRUE); FALSE when an exception
// ended it.
BOOL sleep_guarded(void);
__asm__(".globl _sleep_guarded\n"
        "_sleep_guarded:\n"
        "  pushl %ebp\n  pushl %ebx\n  pushl %esi\n  pushl %edi\n"
        "  pushl $_catch_it\n  pushl %fs:0\n  movl %esp, %fs:0\n"
        "  pushl $1\n  pushl $1000\n  call *__imp__SleepEx@8\n"
        "  movl $1, %eax\n  jmp 1f\n"
        "_sleep_caught:\n"
        "  xorl %eax, %eax\n"
        "1: popl %fs:0\n  addl $4, %esp\n"
        "  popl %edi\n  popl %esi\n  popl %ebx\n  popl %ebp\n  ret\n");

static void CALLBACK raising_apc(ULONG_PTR arg) {
    RaiseException((DWORD)arg, 0, 0, NULL);
}

static void test_apc_raise(void) {
    (void)catch_it;
    apc_count = 0;
    QueueUserAPC(raising_apc, GetCurrentThread(), 0xE0001103);
    QueueUserAPC(on_apc, GetCurrentThread(), 9);
    check("apc raise caught outside the wait", !sleep_guarded() && caught_code == 0xE0001103);
    // The one queued behind it still comes.
    if (apc_count == 0)
        SleepEx(1000, TRUE);
    check("apc after a raise", apc_count == 1 && apc_seen[0] == 9);
    QueueUserAPC(on_apc, GetCurrentThread(), 10);
    check("apc guarded without a raise", sleep_guarded() && apc_count == 2 && apc_seen[1] == 10);
}
#endif

static void test_apc(void) {
    check("apc queued", QueueUserAPC(on_apc, GetCurrentThread(), 0x1234) && apc_count == 0);
    check("apc not alertable", SleepEx(0, FALSE) == 0 && apc_count == 0);
    check("apc runs", SleepEx(1000, TRUE) == WAIT_IO_COMPLETION && apc_count == 1 && apc_seen[0] == 0x1234);
    QueueUserAPC(queue_more, GetCurrentThread(), 7);
    DWORD r = SleepEx(1000, TRUE);
    if (apc_count == 2)
        SleepEx(1000, TRUE);
    check("apc from an apc", r == WAIT_IO_COMPLETION && apc_count == 3 && apc_seen[1] == 7 && apc_seen[2] == 8);
}

void entry(void) {
    out = GetStdHandle(STD_OUTPUT_HANDLE);
    const WCHAR *p = GetCommandLineW();
    for (; *p; p++)
        if (p[0] == L' ' && p[1] == L'c' && p[2] == L'h' && p[3] == L'i' && p[4] == L'l' && p[5] == L'd' && p[6] == L' ')
            child(p + 6);
    test_list();
    test_open();
    test_child();
    test_values();
    test_image();
    test_random();
    test_memory();
    test_watch();
    test_numa();
    test_ideal();
    test_apc();
#ifdef __i386__
    test_apc_raise();
#endif
    put(fails ? "FAILED\r\n" : "all ok\r\n");
    ExitProcess(fails);
}
