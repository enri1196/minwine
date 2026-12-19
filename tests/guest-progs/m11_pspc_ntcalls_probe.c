// level: crt
//
// M11 native observation (D986, D987): the PS PC SDK packer (runtime.dll
// in God of War Ragnarok's SDK helpers) makes raw syscalls to four NT
// functions minwine does not export, traced under minwine in runs
// am95..am97 (target/gowr-work): NtReadVirtualMemory on its own image,
// NtGetNextThread(-1, NULL, 0x802, 0, 0, &h),
// NtSetInformationProcess(-1, ProcessInstrumentationCallback = 40, &cb, 8)
// and NtCreateUserProcess on runtime.dll itself (a DLL) with
// ProcessFlags 4, ThreadFlags 0, both accesses 0x2000000, no object
// attributes, normalized RtlCreateProcessParametersEx parameters, a
// 0x58-byte PS_CREATE_INFO in its initial state and one attribute,
// PS_ATTRIBUTE_IMAGE_NAME (0x20005). This probe prints what Windows does
// for each, with the packer's arguments and the bad-argument cases.
//
//   cup.*   NtCreateUserProcess: on a DLL (System32 version.dll, and
//           m11_mapdll_lib.dll beside the probe when present), on an EXE
//           (the probe itself, a child that exits 0x42) and bad
//           arguments. Status, PS_CREATE_INFO.State, which handles come
//           back, the child's exit code after 5 s
//   icb.*   ProcessInstrumentationCallback on the current process: the
//           8-byte and 16-byte forms, whether the callback runs, a wrong
//           length, clearing it, querying it
//   gnt.*   NtGetNextThread on the current process: which thread comes
//           first, the walk and its end, the reverse flag, bad arguments
//   rvm.*   NtReadVirtualMemory on the current process: its own image
//           header, a range running into reserved memory, a reserved
//           address, NULL bytes-read, address 0
//
// Each group runs in a child process of its own; the parent prints each
// child's exit status. Observation only: statuses, flags, comparisons;
// never an address, a handle value or a pid.
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

typedef ULONG_PTR U;

typedef struct {
    U Attribute;
    SIZE_T Size;
    U Value;
    SIZE_T *ReturnLength;
} PS_ATTR;

typedef struct {
    SIZE_T TotalLength;
    PS_ATTR Attributes[1];
} PS_ATTR_LIST;

typedef NTSTATUS(NTAPI *CupFn)(HANDLE *, HANDLE *, ACCESS_MASK, ACCESS_MASK, void *, void *, ULONG, ULONG, void *,
                               void *, void *);
typedef NTSTATUS(NTAPI *ParamsFn)(void **, UNICODE_STRING *, UNICODE_STRING *, UNICODE_STRING *, UNICODE_STRING *,
                                  void *, UNICODE_STRING *, UNICODE_STRING *, UNICODE_STRING *, UNICODE_STRING *,
                                  ULONG);
typedef NTSTATUS(NTAPI *SetInfoFn)(HANDLE, ULONG, void *, ULONG);
typedef NTSTATUS(NTAPI *QueryInfoFn)(HANDLE, ULONG, void *, ULONG, ULONG *);
typedef NTSTATUS(NTAPI *NextThreadFn)(HANDLE, HANDLE, ACCESS_MASK, ULONG, ULONG, HANDLE *);
typedef NTSTATUS(NTAPI *ReadVmFn)(HANDLE, void *, void *, SIZE_T, SIZE_T *);
typedef NTSTATUS(NTAPI *CloseFn)(HANDLE);

static HMODULE ntdll;
static CupFn Cup;
static ParamsFn Params;
static SetInfoFn SetInfo;
static QueryInfoFn QueryInfo;
static NextThreadFn NextThread;
static ReadVmFn ReadVm;
static CloseFn Close;

static void us(UNICODE_STRING *s, const wchar_t *w) {
    s->Buffer = (PWSTR)w;
    s->Length = (USHORT)(wcslen(w) * 2);
    s->MaximumLength = s->Length + 2;
}

// ---------------------------------------------------------------- cup.*

static const char *state_name(ULONG s) {
    static const char *const n[] = {"initial", "fail_on_file_open", "fail_on_section_create", "fail_exe_format",
                                    "fail_machine_mismatch", "fail_exe_name", "success"};
    return s < 7 ? n[s] : "other";
}

// One NtCreateUserProcess call. `variant`: 0 the packer's arguments,
// 1 NULL CreateInfo, 2 CreateInfo.Size 0x50, 3 no image-name attribute,
// 4 denormalized parameters.
static void cup(const char *tag, const wchar_t *nt_path, const wchar_t *cmdline, int variant) {
    UNICODE_STRING image, cmd;
    us(&image, nt_path);
    if (cmdline)
        us(&cmd, cmdline);
    void *pp = NULL;
    NTSTATUS s = Params(&pp, &image, NULL, NULL, cmdline ? &cmd : NULL, NULL, NULL, NULL, NULL, NULL,
                        variant == 4 ? 0 : 1 /* RTL_USER_PROC_PARAMS_NORMALIZED */);
    if (s < 0) {
        printf("%s.params: 0x%08lX\n", tag, (unsigned long)s);
        return;
    }
    __attribute__((aligned(16))) BYTE info[0x58];
    memset(info, 0, sizeof info);
    *(SIZE_T *)info = variant == 2 ? 0x50 : 0x58;
    PS_ATTR_LIST list;
    memset(&list, 0, sizeof list);
    list.TotalLength = variant == 3 ? sizeof(SIZE_T) : sizeof list;
    list.Attributes[0].Attribute = 0x20005; // PS_ATTRIBUTE_IMAGE_NAME
    list.Attributes[0].Size = image.Length;
    list.Attributes[0].Value = (U)image.Buffer;
    HANDLE hp = NULL, ht = NULL;
    s = Cup(&hp, &ht, 0x2000000, 0x2000000, NULL, NULL, 4 /* inherit handles */, 0, pp,
            variant == 1 ? NULL : info, &list);
    printf("%s.status: 0x%08lX\n", tag, (unsigned long)s);
    if (variant != 1) {
        ULONG st = *(ULONG *)(info + 8);
        printf("%s.state: %lu %s\n", tag, (unsigned long)st, state_name(st));
        if (st == 3)
            printf("%s.dll_characteristics: 0x%04X\n", tag, *(USHORT *)(info + 0x10));
        if (st == 6)
            printf("%s.output_flags: 0x%08lX\n", tag, (unsigned long)*(ULONG *)(info + 0x10));
    }
    printf("%s.process_handle: %s\n", tag, hp ? "set" : "null");
    printf("%s.thread_handle: %s\n", tag, ht ? "set" : "null");
    if (hp) {
        DWORD w = WaitForSingleObject(hp, 5000);
        if (w == WAIT_OBJECT_0) {
            DWORD code = 0;
            GetExitCodeProcess(hp, &code);
            printf("%s.child: exited 0x%08lX\n", tag, (unsigned long)code);
        } else {
            printf("%s.child: still running after 5 s\n", tag);
            TerminateProcess(hp, 1);
            WaitForSingleObject(hp, 5000);
        }
        if (ht) {
            DWORD tcode = 0;
            GetExitCodeThread(ht, &tcode);
            printf("%s.thread_exit: 0x%08lX\n", tag, (unsigned long)tcode);
        }
        Close(hp);
    }
    if (ht)
        Close(ht);
}

static wchar_t self_nt[MAX_PATH + 8], self_cmd[MAX_PATH + 32];

static void case_cup_dll_system(void) {
    wchar_t sys[MAX_PATH], path[MAX_PATH + 32];
    GetSystemDirectoryW(sys, MAX_PATH);
    swprintf(path, MAX_PATH + 32, L"\\??\\%ls\\version.dll", sys);
    cup("cup.dll.version", path, NULL, 0);
}

static void case_cup_dll_sibling(void) {
    wchar_t dir[MAX_PATH], path[MAX_PATH + 32];
    GetModuleFileNameW(NULL, dir, MAX_PATH);
    wchar_t *slash = wcsrchr(dir, L'\\');
    if (slash)
        *slash = 0;
    swprintf(path, MAX_PATH + 32, L"%ls\\m11_mapdll_lib.dll", dir);
    if (GetFileAttributesW(path) == INVALID_FILE_ATTRIBUTES) {
        printf("cup.dll.sibling.present: no\n");
        return;
    }
    swprintf(path, MAX_PATH + 32, L"\\??\\%ls\\m11_mapdll_lib.dll", dir);
    cup("cup.dll.sibling", path, NULL, 0);
}

static void case_cup_exe(void) { cup("cup.exe", self_nt, self_cmd, 0); }

static void case_cup_bad(void) {
    wchar_t sys[MAX_PATH], path[MAX_PATH + 32];
    GetSystemDirectoryW(sys, MAX_PATH);
    swprintf(path, MAX_PATH + 32, L"\\??\\%ls\\version.dll", sys);
    cup("cup.bad.null_info", path, NULL, 1);
    cup("cup.bad.info_size", path, NULL, 2);
    cup("cup.bad.no_image_attr", path, NULL, 3);
    cup("cup.bad.denormalized", path, NULL, 4);
    cup("cup.exe.denormalized", self_nt, self_cmd, 4);
}

// ---------------------------------------------------------------- icb.*

// The callback Windows enters on a return to user mode with the return
// address in R10: count the entry and go on there.
__asm__(".intel_syntax noprefix\n"
        ".text\n"
        ".globl icb_callback\n"
        "icb_callback:\n"
        "  push rax\n"
        "  mov rax, qword ptr [rip + icb_count]\n"
        "  lea rax, [rax + 1]\n"
        "  mov qword ptr [rip + icb_count], rax\n"
        "  pop rax\n"
        "  jmp r10\n"
        ".att_syntax\n");
extern void icb_callback(void);
volatile U icb_count;

static U ten_calls(void) {
    U before = icb_count;
    for (int i = 0; i < 10; i++)
        Close(NULL);
    return icb_count - before;
}

static void case_icb(void) {
    void *cb = (void *)icb_callback;
    NTSTATUS s = SetInfo((HANDLE)-1, 40, &cb, sizeof cb);
    printf("icb.set8: 0x%08lX\n", (unsigned long)s);
    U n = ten_calls();
    printf("icb.set8.ran_on_10_calls: %s\n", n >= 10 ? "yes, at least 10" : n ? "some" : "no");
    struct {
        ULONG Version, Reserved;
        void *Callback;
    } info16 = {0, 0, cb};
    s = SetInfo((HANDLE)-1, 40, &info16, sizeof info16);
    printf("icb.set16: 0x%08lX\n", (unsigned long)s);
    n = ten_calls();
    printf("icb.set16.ran_on_10_calls: %s\n", n >= 10 ? "yes, at least 10" : n ? "some" : "no");
    ULONG four = 0;
    s = SetInfo((HANDLE)-1, 40, &four, sizeof four);
    printf("icb.set_len4: 0x%08lX\n", (unsigned long)s);
    BYTE q[16];
    ULONG ret = 0;
    s = QueryInfo((HANDLE)-1, 40, q, 8, &ret);
    printf("icb.query8: 0x%08lX\n", (unsigned long)s);
    s = QueryInfo((HANDLE)-1, 40, q, 16, &ret);
    printf("icb.query16: 0x%08lX\n", (unsigned long)s);
    void *none = NULL;
    s = SetInfo((HANDLE)-1, 40, &none, sizeof none);
    printf("icb.clear8: 0x%08lX\n", (unsigned long)s);
    n = ten_calls();
    printf("icb.after_clear.ran_on_10_calls: %s\n", n >= 10 ? "yes, at least 10" : n ? "some" : "no");
    s = SetInfo((HANDLE)-2 /* current thread */, 40, &cb, sizeof cb);
    printf("icb.thread_handle: 0x%08lX\n", (unsigned long)s);
    s = SetInfo((HANDLE)-1, 40, NULL, 8);
    printf("icb.null_buffer: 0x%08lX\n", (unsigned long)s);
}

// ---------------------------------------------------------------- gnt.*

static DWORD WINAPI parked(void *ev) {
    WaitForSingleObject((HANDLE)ev, INFINITE);
    return 0;
}

static const char *who(HANDLE h, DWORD main_id, DWORD second_id) {
    DWORD id = GetThreadId(h);
    return id == main_id ? "main" : id == second_id ? "second" : id ? "other" : "unknown (no id)";
}

static void walk(const char *tag, ULONG flags, DWORD main_id, DWORD second_id) {
    HANDLE cur = NULL;
    int count = 0, main_at = -1, second_at = -1;
    NTSTATUS s;
    for (;;) {
        HANDLE next = NULL;
        s = NextThread((HANDLE)-1, cur, 0x802, 0, flags, &next);
        if (cur)
            Close(cur);
        if (s < 0 || !next)
            break;
        if (count == 0)
            printf("%s.first: %s\n", tag, who(next, main_id, second_id));
        DWORD id = GetThreadId(next);
        if (id == main_id)
            main_at = count;
        if (id == second_id)
            second_at = count;
        count++;
        cur = next;
        if (count > 256)
            break;
    }
    printf("%s.end: 0x%08lX\n", tag, (unsigned long)s);
    printf("%s.count_at_least_2: %s\n", tag, count >= 2 ? "yes" : "no");
    printf("%s.main_seen: %s\n", tag, main_at >= 0 ? "yes" : "no");
    printf("%s.second_seen: %s\n", tag, second_at >= 0 ? "yes" : "no");
    if (main_at >= 0 && second_at >= 0)
        printf("%s.main_before_second: %s\n", tag, main_at < second_at ? "yes" : "no");
}

static void case_gnt(void) {
    HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL);
    DWORD second_id = 0;
    HANDLE t = CreateThread(NULL, 0, parked, ev, 0, &second_id);
    Sleep(100);
    DWORD main_id = GetCurrentThreadId();
    walk("gnt.forward", 0, main_id, second_id);
    walk("gnt.reverse", 1, main_id, second_id);
    HANDLE h = NULL;
    NTSTATUS s = NextThread((HANDLE)-1, NULL, 0x802, 0, 2, &h);
    printf("gnt.flags2: 0x%08lX\n", (unsigned long)s);
    if (h)
        Close(h);
    h = NULL;
    s = NextThread((HANDLE)-2, NULL, 0x802, 0, 0, &h);
    printf("gnt.thread_as_process: 0x%08lX\n", (unsigned long)s);
    if (h)
        Close(h);
    s = NextThread((HANDLE)-1, NULL, 0x802, 0, 0, NULL);
    printf("gnt.null_out: 0x%08lX\n", (unsigned long)s);
    h = NULL;
    s = NextThread((HANDLE)-1, NULL, 0, 0, 0, &h);
    printf("gnt.access0: 0x%08lX\n", (unsigned long)s);
    printf("gnt.access0.handle: %s\n", h ? "set" : "null");
    if (h)
        Close(h);
    h = NULL;
    s = NextThread((HANDLE)-1, NULL, 0x802, 0x2 /* OBJ_INHERIT */, 0, &h);
    printf("gnt.inherit_attr: 0x%08lX\n", (unsigned long)s);
    if (h)
        Close(h);
    h = NULL;
    s = NextThread((HANDLE)-1, (HANDLE)-2, 0x802, 0, 0, &h);
    printf("gnt.pseudo_thread_as_start: 0x%08lX\n", (unsigned long)s);
    if (h)
        Close(h);
    SetEvent(ev);
    WaitForSingleObject(t, 5000);
}

// ---------------------------------------------------------------- rvm.*

static void case_rvm(void) {
    BYTE *image = (BYTE *)GetModuleHandleW(NULL);
    static BYTE buf[0x3000];
    SIZE_T got = 0x5A5A;
    NTSTATUS s = ReadVm((HANDLE)-1, image, buf, 0x1000, &got);
    printf("rvm.image.status: 0x%08lX\n", (unsigned long)s);
    printf("rvm.image.read_is_4096: %s\n", got == 0x1000 ? "yes" : "no");
    printf("rvm.image.bytes_match: %s\n", !memcmp(buf, image, 0x1000) ? "yes" : "no");

    BYTE *r = (BYTE *)VirtualAlloc(NULL, 0x2000, MEM_RESERVE, PAGE_READWRITE);
    VirtualAlloc(r, 0x1000, MEM_COMMIT, PAGE_READWRITE);
    memset(r, 0x77, 0x1000);
    got = 0x5A5A;
    memset(buf, 0, sizeof buf);
    s = ReadVm((HANDLE)-1, r, buf, 0x2000, &got);
    printf("rvm.into_reserved.status: 0x%08lX\n", (unsigned long)s);
    printf("rvm.into_reserved.read: 0x%llX\n", (unsigned long long)got);
    printf("rvm.into_reserved.first_page_copied: %s\n", buf[0] == 0x77 && buf[0xFFF] == 0x77 ? "yes" : "no");

    got = 0x5A5A;
    s = ReadVm((HANDLE)-1, r + 0x1000, buf, 0x100, &got);
    printf("rvm.reserved.status: 0x%08lX\n", (unsigned long)s);
    printf("rvm.reserved.read: 0x%llX\n", (unsigned long long)got);

    got = 0x5A5A;
    s = ReadVm((HANDLE)-1, r + 0xF00, buf, 0x200, &got);
    printf("rvm.straddle.status: 0x%08lX\n", (unsigned long)s);
    printf("rvm.straddle.read: 0x%llX\n", (unsigned long long)got);

    s = ReadVm((HANDLE)-1, image, buf, 0x100, NULL);
    printf("rvm.null_read_count: 0x%08lX\n", (unsigned long)s);

    got = 0x5A5A;
    s = ReadVm((HANDLE)-1, NULL, buf, 0x100, &got);
    printf("rvm.address0.status: 0x%08lX\n", (unsigned long)s);
    printf("rvm.address0.read: 0x%llX\n", (unsigned long long)got);

    got = 0x5A5A;
    s = ReadVm((HANDLE)-1, image, buf, 0, &got);
    printf("rvm.length0.status: 0x%08lX\n", (unsigned long)s);
    printf("rvm.length0.read: 0x%llX\n", (unsigned long long)got);

    got = 0x5A5A;
    s = ReadVm((HANDLE)-2, image, buf, 0x100, &got);
    printf("rvm.thread_handle: 0x%08lX\n", (unsigned long)s);

    got = 0x5A5A;
    s = ReadVm((HANDLE)-1, image, (void *)(U)0x10, 0x100, &got);
    printf("rvm.bad_destination.status: 0x%08lX\n", (unsigned long)s);
    printf("rvm.bad_destination.read: 0x%llX\n", (unsigned long long)got);
    VirtualFree(r, 0, MEM_RELEASE);
}

// ---------------------------------------------------------------- harness

static const struct {
    const char *name;
    void (*run)(void);
} CASES[] = {
    {"cup.dll.version", case_cup_dll_system},
    {"cup.dll.sibling", case_cup_dll_sibling},
    {"cup.exe", case_cup_exe},
    {"cup.bad", case_cup_bad},
    {"icb", case_icb},
    {"gnt", case_gnt},
    {"rvm", case_rvm},
};

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 1 && !strcmp(argv[1], "child-exit"))
        return 0x42;
    ntdll = GetModuleHandleW(L"ntdll.dll");
    Cup = (CupFn)GetProcAddress(ntdll, "NtCreateUserProcess");
    Params = (ParamsFn)GetProcAddress(ntdll, "RtlCreateProcessParametersEx");
    SetInfo = (SetInfoFn)GetProcAddress(ntdll, "NtSetInformationProcess");
    QueryInfo = (QueryInfoFn)GetProcAddress(ntdll, "NtQueryInformationProcess");
    NextThread = (NextThreadFn)GetProcAddress(ntdll, "NtGetNextThread");
    ReadVm = (ReadVmFn)GetProcAddress(ntdll, "NtReadVirtualMemory");
    Close = (CloseFn)GetProcAddress(ntdll, "NtClose");
    wchar_t self[MAX_PATH];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    swprintf(self_nt, MAX_PATH + 8, L"\\??\\%ls", self);
    swprintf(self_cmd, MAX_PATH + 32, L"\"%ls\" child-exit", self);
    if (argc > 1) {
        for (size_t i = 0; i < sizeof CASES / sizeof CASES[0]; i++) {
            if (!strcmp(argv[1], CASES[i].name)) {
                int need_cup = !strncmp(CASES[i].name, "cup", 3);
                int ok = need_cup ? Cup && Params
                         : CASES[i].name[0] == 'i' ? SetInfo && QueryInfo
                         : CASES[i].name[0] == 'g' ? NextThread != NULL
                                                   : ReadVm != NULL;
                if (!ok || !Close) {
                    printf("%s.exports: missing\n", CASES[i].name);
                    return 1;
                }
                CASES[i].run();
                return 0;
            }
        }
        return 2;
    }
    printf("export.NtCreateUserProcess: %s\n", Cup ? "yes" : "no");
    printf("export.RtlCreateProcessParametersEx: %s\n", Params ? "yes" : "no");
    printf("export.NtSetInformationProcess: %s\n", SetInfo ? "yes" : "no");
    printf("export.NtGetNextThread: %s\n", NextThread ? "yes" : "no");
    printf("export.NtReadVirtualMemory: %s\n", ReadVm ? "yes" : "no");
    char selfa[MAX_PATH];
    GetModuleFileNameA(NULL, selfa, MAX_PATH);
    for (size_t i = 0; i < sizeof CASES / sizeof CASES[0]; i++) {
        char line[MAX_PATH + 64];
        snprintf(line, sizeof line, "\"%s\" %s", selfa, CASES[i].name);
        STARTUPINFOA si = {sizeof si};
        PROCESS_INFORMATION pi;
        if (!CreateProcessA(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
            printf("%s.started: no (error %lu)\n", CASES[i].name, (unsigned long)GetLastError());
            continue;
        }
        DWORD code = 0;
        if (WaitForSingleObject(pi.hProcess, 90000) != WAIT_OBJECT_0) {
            TerminateProcess(pi.hProcess, 1);
            printf("%s.exit: timeout\n", CASES[i].name);
        } else {
            GetExitCodeProcess(pi.hProcess, &code);
            printf("%s.exit: 0x%08lX\n", CASES[i].name, (unsigned long)code);
        }
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
    }
    printf("done\n");
    return 0;
}
