// level: kernel32-only
// arch: x86
//
// M11 WoW64 slice 2 (D1128, D1131, D1132): what a 32-bit program sees through
// the 32-bit ntdll, kernelbase and kernel32, checked by the program itself
// against Windows' answers. Native runs 49922160311 and 49924811442 of
// m11_wow64_probe (docs/m11-evidence/wow64/) give the values of the
// families marked "native"; the others are documented Windows behaviour.
// It prints "FAIL <check>" for each check that does not hold and exits with
// the number of failures (the case has `oracle = no`).
//
//   wow      IsWow64Process, IsWow64Process2 (native)
//   sysinfo  GetSystemInfo against GetNativeSystemInfo, the SysWOW64
//            directory functions (native)
//   env      the processor and program-files variables (native)
//   fs       System32 to SysWOW64 redirection, Sysnative, turning it off
//            and back on (native)
//   reg      the registry's 32-bit view, KEY_WOW64_64KEY, the 32-bit
//            ProgramFilesDir (native)
//   seh      a fault, a breakpoint and a raise through a vectored handler,
//            a raise continued by an fs:[0] frame (native: the code and CS)
//   tls      static TLS: the template, per-thread copies, the callbacks
//   thread   a thread's exit code, the default pool's work item and wait,
//            the thread description, a mutant's owner
//   child    a 32-bit child process and its exit code
//   copy     CopyFileExW's progress routine (LARGE_INTEGER arguments)
//
// No address, pid or path is printed.

#include <windows.h>

#ifndef RRF_SUBKEY_WOW6464KEY
#define RRF_SUBKEY_WOW6464KEY 0x00010000
#endif

static int failures;

static void out(const char *s) {
    DWORD n;
    WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), s, lstrlenA(s), &n, 0);
}

static void check(const char *name, BOOL ok) {
    if (!ok) {
        out("FAIL ");
        out(name);
        out("\r\n");
        failures++;
    }
}

// Does `s` end with `tail`, case ignored?
static BOOL ends_with(const WCHAR *s, const WCHAR *tail) {
    int n = lstrlenW(s), m = lstrlenW(tail);
    return n >= m && lstrcmpiW(s + n - m, tail) == 0;
}

// ------------------------------------------------------------ wow, sysinfo

typedef BOOL(WINAPI *IsWow64Process2Fn)(HANDLE, USHORT *, USHORT *);
typedef UINT(WINAPI *GetSystemWow64Directory2WFn)(LPWSTR, UINT, WORD);
typedef UINT(WINAPI *GetSystemWow64Directory2AFn)(LPSTR, UINT, WORD);

static void wow_and_sysinfo(HMODULE k32) {
    BOOL wow = FALSE;
    check("wow.is_wow64_process", IsWow64Process(GetCurrentProcess(), &wow) && wow == TRUE);
    IsWow64Process2Fn p2 = (IsWow64Process2Fn)(void *)GetProcAddress(k32, "IsWow64Process2");
    USHORT pm = 0, nm = 0;
    check("wow.is_wow64_process2", p2 && p2(GetCurrentProcess(), &pm, &nm) && pm == 0x014C && nm == 0x8664);

    SYSTEM_INFO si, ni;
    GetSystemInfo(&si);
    GetNativeSystemInfo(&ni);
    check("sysinfo.get_system_info", si.wProcessorArchitecture == 0 && si.dwProcessorType == 586);
    check("sysinfo.get_native_system_info", ni.wProcessorArchitecture == 9);
    check("sysinfo.processors_equal", si.dwNumberOfProcessors == ni.dwNumberOfProcessors);
    check("sysinfo.granularity", si.dwAllocationGranularity == 0x10000 && si.dwPageSize == 0x1000);

    WCHAR dir[MAX_PATH];
    check("sysinfo.system_wow64_directory",
          GetSystemWow64DirectoryW(dir, MAX_PATH) != 0 && ends_with(dir, L"\\SysWOW64"));
    check("sysinfo.system_directory", GetSystemDirectoryW(dir, MAX_PATH) != 0 && ends_with(dir, L"\\system32"));
    GetSystemWow64Directory2WFn d2 = (GetSystemWow64Directory2WFn)(void *)GetProcAddress(
        GetModuleHandleA("kernelbase.dll"), "GetSystemWow64Directory2W");
    check("sysinfo.system_wow64_directory2_i386",
          d2 && d2(dir, MAX_PATH, IMAGE_FILE_MACHINE_I386) != 0 && ends_with(dir, L"\\SysWOW64"));
    SetLastError(0);
    check("sysinfo.system_wow64_directory2_amd64",
          d2 && d2(dir, MAX_PATH, IMAGE_FILE_MACHINE_AMD64) == 0 && GetLastError() == 160);
    char a[MAX_PATH];
    UINT n = GetSystemWow64DirectoryA(a, MAX_PATH);
    check("sysinfo.system_wow64_directory_a", n > 9 && lstrcmpiA(a + n - 9, "\\SysWOW64") == 0);
    GetSystemWow64Directory2AFn d2a = (GetSystemWow64Directory2AFn)(void *)GetProcAddress(
        GetModuleHandleA("kernelbase.dll"), "GetSystemWow64Directory2A");
    n = d2a ? d2a(a, MAX_PATH, IMAGE_FILE_MACHINE_I386) : 0;
    check("sysinfo.system_wow64_directory2a_i386", n > 9 && lstrcmpiA(a + n - 9, "\\SysWOW64") == 0);
}

// ------------------------------------------------------------ env

static void env(void) {
    WCHAR v[MAX_PATH];
    check("env.PROCESSOR_ARCHITECTURE",
          GetEnvironmentVariableW(L"PROCESSOR_ARCHITECTURE", v, MAX_PATH) && lstrcmpW(v, L"x86") == 0);
    check("env.PROCESSOR_ARCHITEW6432",
          GetEnvironmentVariableW(L"PROCESSOR_ARCHITEW6432", v, MAX_PATH) && lstrcmpW(v, L"AMD64") == 0);
    check("env.ProgramFiles",
          GetEnvironmentVariableW(L"ProgramFiles", v, MAX_PATH) && ends_with(v, L"\\Program Files (x86)"));
    check("env.ProgramFiles(x86)",
          GetEnvironmentVariableW(L"ProgramFiles(x86)", v, MAX_PATH) && ends_with(v, L"\\Program Files (x86)"));
    check("env.ProgramW6432", GetEnvironmentVariableW(L"ProgramW6432", v, MAX_PATH) && ends_with(v, L"\\Program Files"));
    check("env.CommonProgramFiles",
          GetEnvironmentVariableW(L"CommonProgramFiles", v, MAX_PATH) &&
              ends_with(v, L"\\Program Files (x86)\\Common Files"));
}

// ------------------------------------------------------------ fs

// The machine of the PE image at `path`, 0 if it is not one, -1 if it
// does not open.
static int machine_of(const WCHAR *path) {
    HANDLE h = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if (h == INVALID_HANDLE_VALUE) {
        return -1;
    }
    BYTE b[1024];
    DWORD n = 0;
    int m = 0;
    if (ReadFile(h, b, sizeof b, &n, 0) && n >= 0x40) {
        DWORD pe = *(DWORD *)(b + 0x3C);
        if (pe + 6 <= n && b[pe] == 'P' && b[pe + 1] == 'E') {
            m = *(WORD *)(b + pe + 4);
        }
    }
    CloseHandle(h);
    return m;
}

typedef LONG(NTAPI *RtlWow64EnableFsRedirectionFn)(BOOLEAN);

static void fs(void) {
    WCHAR win[MAX_PATH], p[MAX_PATH];
    GetWindowsDirectoryW(win, MAX_PATH);
    lstrcpyW(p, win);
    lstrcatW(p, L"\\System32\\kernel32.dll");
    check("fs.system32_kernel32", machine_of(p) == 0x014C);
    lstrcpyW(p, win);
    lstrcatW(p, L"\\SysWOW64\\kernel32.dll");
    check("fs.syswow64_kernel32", machine_of(p) == 0x014C);
    lstrcpyW(p, win);
    lstrcatW(p, L"\\Sysnative\\kernel32.dll");
    check("fs.sysnative_kernel32", machine_of(p) == 0x8664);
    PVOID old = 0;
    check("fs.disable_redirection", Wow64DisableWow64FsRedirection(&old));
    lstrcpyW(p, win);
    lstrcatW(p, L"\\System32\\kernel32.dll");
    check("fs.disabled_system32_kernel32", machine_of(p) == 0x8664);
    check("fs.revert_redirection", Wow64RevertWow64FsRedirection(old));
    check("fs.reverted_system32_kernel32", machine_of(p) == 0x014C);
    // The older switch, and ntdll's: FALSE turns redirection off.
    check("fs.enable_false", Wow64EnableWow64FsRedirection(FALSE));
    check("fs.enable_false_system32_kernel32", machine_of(p) == 0x8664);
    check("fs.enable_true", Wow64EnableWow64FsRedirection(TRUE));
    check("fs.enable_true_system32_kernel32", machine_of(p) == 0x014C);
    RtlWow64EnableFsRedirectionFn rtl =
        (RtlWow64EnableFsRedirectionFn)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "RtlWow64EnableFsRedirection");
    check("fs.rtl_enable_false", rtl && rtl(FALSE) == 0 && machine_of(p) == 0x8664);
    check("fs.rtl_enable_true", rtl && rtl(TRUE) == 0 && machine_of(p) == 0x014C);
}

// ------------------------------------------------------------ reg

typedef LONG(WINAPI *RegCreateKeyExWFn)(HKEY, LPCWSTR, DWORD, LPWSTR, DWORD, REGSAM, void *, HKEY *, DWORD *);
typedef LONG(WINAPI *RegOpenKeyExWFn)(HKEY, LPCWSTR, DWORD, REGSAM, HKEY *);
typedef LONG(WINAPI *RegDeleteKeyExWFn)(HKEY, LPCWSTR, REGSAM, DWORD);
typedef LONG(WINAPI *RegCloseKeyFn)(HKEY);
typedef LONG(WINAPI *RegGetValueWFn)(HKEY, LPCWSTR, LPCWSTR, DWORD, DWORD *, void *, DWORD *);

static void reg(HMODULE k32) {
    RegCreateKeyExWFn create = (RegCreateKeyExWFn)(void *)GetProcAddress(k32, "RegCreateKeyExW");
    RegOpenKeyExWFn open = (RegOpenKeyExWFn)(void *)GetProcAddress(k32, "RegOpenKeyExW");
    RegDeleteKeyExWFn del = (RegDeleteKeyExWFn)(void *)GetProcAddress(k32, "RegDeleteKeyExW");
    RegCloseKeyFn close = (RegCloseKeyFn)(void *)GetProcAddress(k32, "RegCloseKey");
    RegGetValueWFn get = (RegGetValueWFn)(void *)GetProcAddress(k32, "RegGetValueW");
    if (!create || !open || !del || !close || !get) {
        check("reg.functions", FALSE);
        return;
    }
    const WCHAR *name = L"SOFTWARE\\MinwineWow64Case";
    HKEY k;
    check("reg.hklm_create", create(HKEY_LOCAL_MACHINE, name, 0, 0, 0, KEY_ALL_ACCESS, 0, &k, 0) == 0);
    close(k);
    LONG r = open(HKEY_LOCAL_MACHINE, name, 0, KEY_READ, &k);
    check("reg.hklm_open_default", r == 0);
    if (r == 0) close(k);
    r = open(HKEY_LOCAL_MACHINE, name, 0, KEY_READ | KEY_WOW64_32KEY, &k);
    check("reg.hklm_open_32key", r == 0);
    if (r == 0) close(k);
    check("reg.hklm_open_64key", open(HKEY_LOCAL_MACHINE, name, 0, KEY_READ | KEY_WOW64_64KEY, &k) == 2);
    r = open(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Wow6432Node\\MinwineWow64Case", 0, KEY_READ | KEY_WOW64_64KEY, &k);
    check("reg.hklm_open_wow6432node_64key", r == 0);
    if (r == 0) close(k);
    check("reg.hklm_delete", del(HKEY_LOCAL_MACHINE, name, 0, 0) == 0);

    const WCHAR *name64 = L"SOFTWARE\\MinwineWow64Case64";
    check("reg.hklm_create_64key",
          create(HKEY_LOCAL_MACHINE, name64, 0, 0, 0, KEY_ALL_ACCESS | KEY_WOW64_64KEY, 0, &k, 0) == 0);
    close(k);
    check("reg.hklm64_open_default", open(HKEY_LOCAL_MACHINE, name64, 0, KEY_READ, &k) == 2);
    check("reg.hklm_delete_64key", del(HKEY_LOCAL_MACHINE, name64, KEY_WOW64_64KEY, 0) == 0);

    WCHAR v[MAX_PATH];
    DWORD size = sizeof v;
    check("reg.program_files_dir",
          get(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion", L"ProgramFilesDir", RRF_RT_REG_SZ,
              0, v, &size) == 0 &&
              ends_with(v, L"\\Program Files (x86)"));
    size = sizeof v;
    check("reg.program_files_dir_64key",
          get(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion", L"ProgramFilesDir",
              RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, 0, v, &size) == 0 &&
              ends_with(v, L"\\Program Files"));
}

// ------------------------------------------------------------ seh

static int scratch;
static volatile LONG handled;
static volatile DWORD seen_cs;

static LONG CALLBACK vectored(EXCEPTION_POINTERS *p) {
    DWORD code = p->ExceptionRecord->ExceptionCode;
    seen_cs = p->ContextRecord->SegCs;
    if (code == EXCEPTION_ACCESS_VIOLATION && p->ExceptionRecord->NumberParameters == 2) {
        p->ContextRecord->Eax = (DWORD)(ULONG_PTR)&scratch;
        handled++;
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if (code == EXCEPTION_BREAKPOINT) {
        p->ContextRecord->Eip++;
        handled++;
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    if (code == 0xE0001234) {
        handled++;
        return EXCEPTION_CONTINUE_EXECUTION;
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

struct registration {
    struct registration *next;
    void *handler;
};

static volatile LONG frame_calls;

static EXCEPTION_DISPOSITION __cdecl frame_handler(EXCEPTION_RECORD *r, void *frame, CONTEXT *c, void *dc) {
    (void)frame, (void)dc;
    if (r->ExceptionFlags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND)) {
        return ExceptionContinueSearch;
    }
    if (r->ExceptionCode == 0xE0005678 && c->SegCs == 0x23) {
        frame_calls++;
        return ExceptionContinueExecution;
    }
    return ExceptionContinueSearch;
}

static void seh(void) {
    void *h = AddVectoredExceptionHandler(1, vectored);
    check("seh.add_vectored", h != 0);
    int v;
    __asm__ volatile("xor %%eax, %%eax\n\tmovl (%%eax), %%ecx\n\tmovl %%ecx, %0" : "=r"(v) : : "eax", "ecx", "memory");
    (void)v;
    check("seh.veh_access_violation", handled == 1);
    check("seh.veh_segments", seen_cs == 0x23);
    __asm__ volatile("int3");
    check("seh.veh_breakpoint", handled == 2);
    RaiseException(0xE0001234, 0, 0, 0);
    check("seh.veh_raise", handled == 3);
    check("seh.remove_vectored", RemoveVectoredExceptionHandler(h));

    struct registration reg;
    __asm__ volatile("movl %%fs:0, %0" : "=r"(reg.next));
    check("seh.fs0_nonzero", reg.next != 0);
    reg.handler = (void *)frame_handler;
    __asm__ volatile("movl %0, %%fs:0" : : "r"(&reg) : "memory");
    RaiseException(0xE0005678, 0, 0, 0);
    __asm__ volatile("movl %0, %%fs:0" : : "r"(reg.next) : "memory");
    check("seh.frame", frame_calls == 1);
}

// ------------------------------------------------------------ tls

// The image's TLS directory, which the toolchain's CRT would supply.
ULONG _tls_index = 0;
__attribute__((section(".tls"))) char _tls_start = 0;
__attribute__((section(".tls$ZZZ"))) char _tls_end = 0;
static volatile LONG tls_calls[4];
static void NTAPI tls_callback(PVOID module, DWORD reason, PVOID reserved) {
    (void)module, (void)reserved;
    if (reason < 4) {
        InterlockedIncrement(&tls_calls[reason]);
    }
}
__attribute__((section(".CRT$XLA"))) PIMAGE_TLS_CALLBACK tls_first = 0;
__attribute__((section(".CRT$XLB"))) PIMAGE_TLS_CALLBACK tls_cb = tls_callback;
__attribute__((section(".CRT$XLZ"))) PIMAGE_TLS_CALLBACK tls_last = 0;
const IMAGE_TLS_DIRECTORY _tls_used = {
    (DWORD)&_tls_start, (DWORD)&_tls_end, (DWORD)&_tls_index, (DWORD)(&tls_first + 1), 0, 0,
};

__thread int counter = 42;

static DWORD WINAPI tls_worker(LPVOID p) {
    (void)p;
    int seen = counter;
    counter = 7;
    return (DWORD)(seen * 100 + counter);
}

static void tls(void) {
    check("tls.process_attach_callback", tls_calls[DLL_PROCESS_ATTACH] == 1);
    check("tls.template", counter == 42);
    counter = 9;
    HANDLE t = CreateThread(0, 0, tls_worker, 0, 0, 0);
    DWORD code = 0;
    check("tls.thread", t && WaitForSingleObject(t, 5000) == WAIT_OBJECT_0 && GetExitCodeThread(t, &code));
    CloseHandle(t);
    check("tls.thread_copy", code == 42 * 100 + 7);
    check("tls.main_kept", counter == 9);
    check("tls.thread_callbacks", tls_calls[DLL_THREAD_ATTACH] >= 1 && tls_calls[DLL_THREAD_DETACH] >= 1);
}

// ------------------------------------------------------------ thread

static DWORD WINAPI returns_arg(LPVOID p) { return (DWORD)(ULONG_PTR)p + 1; }

static HANDLE work_done;
static volatile DWORD work_param;
static DWORD WINAPI work_item(LPVOID p) {
    work_param = (DWORD)(ULONG_PTR)p;
    SetEvent(work_done);
    return 0;
}

static volatile LONG wait_calls;
static volatile BOOLEAN wait_fired;
static VOID CALLBACK wait_callback(PVOID p, BOOLEAN fired) {
    (void)p;
    wait_fired = fired;
    InterlockedIncrement(&wait_calls);
    SetEvent(work_done);
}

static volatile DWORD pool_wait_result = 0xFFFFFFFF;
static VOID CALLBACK pool_wait_callback(PTP_CALLBACK_INSTANCE i, PVOID ctx, PTP_WAIT w, TP_WAIT_RESULT r) {
    (void)ctx, (void)w;
    pool_wait_result = r;
    SetEventWhenCallbackReturns(i, work_done);
}

typedef HRESULT(WINAPI *SetDescFn)(HANDLE, PCWSTR);
typedef HRESULT(WINAPI *GetDescFn)(HANDLE, PWSTR *);
typedef LONG(NTAPI *NtQueryMutantFn)(HANDLE, ULONG, PVOID, ULONG, PULONG);

static void thread(HMODULE k32) {
    HANDLE t = CreateThread(0, 0, returns_arg, (LPVOID)41, 0, 0);
    DWORD code = 0;
    check("thread.exit_code",
          t && WaitForSingleObject(t, 5000) == WAIT_OBJECT_0 && GetExitCodeThread(t, &code) && code == 42);
    CloseHandle(t);

    work_done = CreateEventA(0, FALSE, FALSE, 0);
    check("thread.queue_user_work_item", QueueUserWorkItem(work_item, (PVOID)0x55, 0));
    check("thread.work_item_ran", WaitForSingleObject(work_done, 5000) == WAIT_OBJECT_0 && work_param == 0x55);

    HANDLE ev = CreateEventA(0, TRUE, FALSE, 0), w = 0;
    check("thread.register_wait",
          RegisterWaitForSingleObject(&w, ev, wait_callback, 0, INFINITE, WT_EXECUTEONLYONCE));
    SetEvent(ev);
    check("thread.wait_fired",
          WaitForSingleObject(work_done, 5000) == WAIT_OBJECT_0 && wait_calls == 1 && wait_fired == FALSE);
    UnregisterWaitEx(w, INVALID_HANDLE_VALUE);

    ResetEvent(ev);
    PTP_WAIT pw = CreateThreadpoolWait(pool_wait_callback, 0, 0);
    check("thread.pool_wait", pw != 0);
    SetThreadpoolWait(pw, ev, 0);
    SetEvent(ev);
    check("thread.pool_wait_signaled", WaitForSingleObject(work_done, 5000) == WAIT_OBJECT_0 && pool_wait_result == 0);
    WaitForThreadpoolWaitCallbacks(pw, FALSE);
    CloseThreadpoolWait(pw);
    CloseHandle(ev);

    SetDescFn set = (SetDescFn)(void *)GetProcAddress(k32, "SetThreadDescription");
    GetDescFn get = (GetDescFn)(void *)GetProcAddress(k32, "GetThreadDescription");
    PWSTR desc = 0;
    check("thread.set_description", set && SUCCEEDED(set(GetCurrentThread(), L"wow64 worker")));
    check("thread.get_description",
          get && SUCCEEDED(get(GetCurrentThread(), &desc)) && desc && lstrcmpW(desc, L"wow64 worker") == 0);
    LocalFree(desc);

    NtQueryMutantFn qm = (NtQueryMutantFn)(void *)GetProcAddress(GetModuleHandleA("ntdll.dll"), "NtQueryMutant");
    HANDLE m = CreateMutexA(0, TRUE, 0);
    ULONG_PTR owner[2] = {9, 9};
    check("thread.mutant_owner", qm && qm(m, 1, owner, sizeof owner, 0) == 0 &&
                                     owner[0] == GetCurrentProcessId() && owner[1] == GetCurrentThreadId());
    CloseHandle(m);
}

// ------------------------------------------------------------ child

static void child(void) {
    WCHAR exe[MAX_PATH], cmd[MAX_PATH + 16];
    GetModuleFileNameW(0, exe, MAX_PATH);
    lstrcpyW(cmd, L"m11_wow64_kernel32.exe child");
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    BOOL ok = CreateProcessW(exe, cmd, 0, 0, FALSE, 0, 0, 0, &si, &pi);
    check("child.create", ok);
    if (!ok) {
        return;
    }
    DWORD code = 0;
    check("child.exit_code",
          WaitForSingleObject(pi.hProcess, 10000) == WAIT_OBJECT_0 && GetExitCodeProcess(pi.hProcess, &code) &&
              code == 7);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
}

// ------------------------------------------------------------ copy

static volatile LONGLONG progress_total;
static volatile LONG progress_calls;
static DWORD CALLBACK progress(LARGE_INTEGER total, LARGE_INTEGER done, LARGE_INTEGER stream_size,
                               LARGE_INTEGER stream_done, DWORD stream, DWORD reason, HANDLE src, HANDLE dst,
                               LPVOID data) {
    (void)done, (void)stream_size, (void)stream_done, (void)reason, (void)src, (void)dst;
    if (stream == 1 && data == (LPVOID)0x77) {
        progress_total = total.QuadPart;
        progress_calls++;
    }
    return PROGRESS_CONTINUE;
}

static void copy(void) {
    WCHAR dir[MAX_PATH], src[MAX_PATH], dst[MAX_PATH];
    GetTempPathW(MAX_PATH, dir);
    lstrcpyW(src, dir);
    lstrcatW(src, L"wow64-copy-src.bin");
    lstrcpyW(dst, dir);
    lstrcatW(dst, L"wow64-copy-dst.bin");
    HANDLE h = CreateFileW(src, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    static BYTE data[5000];
    DWORD n = 0;
    check("copy.source", h != INVALID_HANDLE_VALUE && WriteFile(h, data, sizeof data, &n, 0) && n == sizeof data);
    CloseHandle(h);
    check("copy.copy_file_ex", CopyFileExW(src, dst, progress, (LPVOID)0x77, 0, 0));
    check("copy.progress", progress_calls >= 1 && progress_total == sizeof data);
    DeleteFileW(src);
    DeleteFileW(dst);
}

void entry(void) {
    LPCWSTR line = GetCommandLineW();
    int n = lstrlenW(line);
    if (n >= 5 && lstrcmpW(line + n - 5, L"child") == 0) {
        ExitProcess(7);
    }
    HMODULE k32 = GetModuleHandleA("kernel32.dll");
    wow_and_sysinfo(k32);
    env();
    fs();
    reg(k32);
    seh();
    tls();
    thread(k32);
    child();
    copy();
    ExitProcess(failures);
}
