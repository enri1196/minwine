// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11, D1110 and D1113: CreateProcess's attributes, WinExec, the mitigation
// policies a process sets on itself, and TerminateJobObject. The program is
// its own children: "exit N" ends with N, "wait" waits to be ended, "ran"
// sets an event, "chain" starts a "last" child, which holds a mutex, and
// waits. Self-checking (D49, oracle = no): Wine refuses or ignores some
// attributes Windows takes. The error numbers are those of Windows Server
// 2025 in run 51620172278 (D1157), and in 32-bit code in run 51756426351
// (D1260); "observe" lines hold what neither it nor
// Microsoft says and never fail. No pids are printed.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>
#include <tlhelp32.h>

#define WOW64 (sizeof(void *) == 4)

static int fails;
static char exe[MAX_PATH];

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void observe(const char *what, long long value, DWORD error) {
    printf("observe %s: %lld %lu\n", what, value, (unsigned long)error);
}

static FARPROC proc_of(const char *name) {
    FARPROC p = GetProcAddress(GetModuleHandleA("kernel32.dll"), name);
    if (!p) {
        printf("export %s: FAIL\n", name);
        fails++;
    }
    return p;
}

#define FN(ret, name, ...)                                                                                             \
    typedef ret(WINAPI *name##_t)(__VA_ARGS__);                                                                        \
    name##_t p##name = (name##_t)(void *)proc_of(#name)
#define REFUSED(call, code) (SetLastError(0), !(call) && GetLastError() == (code))
#define OBSERVE(what, call)                                                                                            \
    do {                                                                                                               \
        SetLastError(0);                                                                                               \
        long long r_ = (long long)(call);                                                                              \
        observe(what, r_, GetLastError());                                                                             \
    } while (0)

struct attribute {
    DWORD_PTR id;
    void *value;
    SIZE_T size;
};

/// Start this program with `args` and the attributes; its process handle,
/// or NULL with the error.
static HANDLE start(const char *args, const struct attribute *a, int n, BOOL inherit) {
    char line[MAX_PATH + 64], list[512];
    STARTUPINFOEXA si;
    PROCESS_INFORMATION pi;
    SIZE_T size = sizeof list;
    memset(&si, 0, sizeof si);
    si.StartupInfo.cb = sizeof si;
    si.lpAttributeList = (void *)list;
    snprintf(line, sizeof line, "\"%s\" %s", exe, args);
    if (!InitializeProcThreadAttributeList(si.lpAttributeList, n ? n : 1, 0, &size))
        return NULL;
    for (int i = 0; i < n; i++)
        if (!UpdateProcThreadAttribute(si.lpAttributeList, 0, a[i].id, a[i].value, a[i].size, NULL, NULL))
            return NULL;
    BOOL ok = CreateProcessA(NULL, line, NULL, NULL, inherit, EXTENDED_STARTUPINFO_PRESENT, NULL, NULL,
                             &si.StartupInfo, &pi);
    DWORD e = GetLastError();
    DeleteProcThreadAttributeList(si.lpAttributeList);
    SetLastError(e);
    if (!ok)
        return NULL;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}

/// The exit code once the process ends, 0xFFFF0000 if it does not.
static DWORD finish(HANDLE p) {
    DWORD code = 0xFFFF0000;
    if (p && WaitForSingleObject(p, 20000) == WAIT_OBJECT_0)
        GetExitCodeProcess(p, &code);
    if (p)
        CloseHandle(p);
    return code;
}

static DWORD parent_of(DWORD pid) {
    HANDLE s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    PROCESSENTRY32 e;
    DWORD parent = 0;
    e.dwSize = sizeof e;
    for (BOOL ok = Process32First(s, &e); ok; ok = Process32Next(s, &e))
        if (e.th32ProcessID == pid)
            parent = e.th32ParentProcessID;
    CloseHandle(s);
    return parent;
}

/// Start with one accepted attribute: the child runs.
static void taken(const char *what, DWORD_PTR id, void *value, SIZE_T size) {
    struct attribute a = {id, value, size};
    check(what, finish(start("exit 7", &a, 1, FALSE)) == 7);
}

/// An attribute the update takes and the start refuses with `code`.
static void refused(const char *what, DWORD_PTR id, void *value, SIZE_T size, DWORD code) {
    struct attribute a = {id, value, size};
    check(what, start("exit 7", &a, 1, FALSE) == NULL && GetLastError() == code);
}

static void attributes(void) {
    // What launchers and Chromium pass.
    DWORD64 policy[2] = {1, 0};
    taken("attr-mitigation", PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, policy, 8);
    taken("attr-mitigation-2", PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, policy, 16);
    DWORD one = 1;
    taken("attr-child-policy", PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, &one, 4);
    taken("attr-desktop-app", 0x20012, &one, 4);
    WORD machine = sizeof(void *) == 8 ? 0x8664 : 0x014C, node = 0;
    taken("attr-machine", 0x20019, &machine, 2);
    taken("attr-node", PROC_THREAD_ATTRIBUTE_PREFERRED_NODE, &node, 2);
    GROUP_AFFINITY group;
    memset(&group, 0, sizeof group);
    group.Mask = 1;
    taken("attr-group", PROC_THREAD_ATTRIBUTE_GROUP_AFFINITY, &group, sizeof group);
    PROCESSOR_NUMBER ideal = {0, 0, 0};
    taken("attr-ideal", PROC_THREAD_ATTRIBUTE_IDEAL_PROCESSOR, &ideal, sizeof ideal);

    char list[256];
    SIZE_T size = sizeof list;
    LPPROC_THREAD_ATTRIBUTE_LIST l = (void *)list;
    InitializeProcThreadAttributeList(l, 2, 0, &size);
    HANDLE self = GetCurrentProcess();
    check("attr-bad-size", REFUSED(UpdateProcThreadAttribute(l, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &self,
                                                             sizeof self / 2, NULL, NULL),
                                   ERROR_BAD_LENGTH));
    check("attr-unknown", REFUSED(UpdateProcThreadAttribute(l, 0, 0x203FF, &self, 8, NULL, NULL), ERROR_NOT_SUPPORTED));
    check("attr-flags", !UpdateProcThreadAttribute(l, 1, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &self, 8, NULL, NULL));
    UpdateProcThreadAttribute(l, 0, PROC_THREAD_ATTRIBUTE_PREFERRED_NODE, &node, 2, NULL, NULL);
    OBSERVE("attr-twice", UpdateProcThreadAttribute(l, 0, PROC_THREAD_ATTRIBUTE_PREFERRED_NODE, &node, 2, NULL, NULL));
    machine = 0x1234;
    struct attribute a = {0x20019, &machine, 2};
    check("attr-machine-unknown", start("exit 7", &a, 1, FALSE) == NULL && GetLastError() == ERROR_EXE_MACHINE_TYPE_MISMATCH);
    machine = sizeof(void *) == 8 ? 0x014C : 0x8664;
    check("attr-machine-other-width",
          start("exit 7", &a, 1, FALSE) == NULL && GetLastError() == ERROR_EXE_MACHINE_TYPE_MISMATCH);
    // Run 51620172278: one more than the list has room for, and values out
    // of range, which the update takes and the start refuses.
    InitializeProcThreadAttributeList(l, 1, 0, &size);
    UpdateProcThreadAttribute(l, 0, PROC_THREAD_ATTRIBUTE_PREFERRED_NODE, &node, 2, NULL, NULL);
    check("attr-past-count", REFUSED(UpdateProcThreadAttribute(l, 0, PROC_THREAD_ATTRIBUTE_PREFERRED_NODE, &node, 2, NULL,
                                                               NULL),
                                     ERROR_GEN_FAILURE));
    // Full comes before the size (run 51756426351).
    check("attr-past-count-bad-size",
          REFUSED(UpdateProcThreadAttribute(l, 0, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &self, sizeof self / 2, NULL, NULL),
                  ERROR_GEN_FAILURE));
    DWORD64 xstate = 0;
    InitializeProcThreadAttributeList(l, 1, 0, &size);
    check("attr-xstate", // PROC_THREAD_ATTRIBUTE_ENABLE_OPTIONAL_XSTATE_FEATURES
          WOW64 ? REFUSED(UpdateProcThreadAttribute(l, 0, 0x3001B, &xstate, 8, NULL, NULL), ERROR_NOT_SUPPORTED)
                : UpdateProcThreadAttribute(l, 0, 0x3001B, &xstate, 8, NULL, NULL));
    node = 4000;
    refused("attr-node-4000", PROC_THREAD_ATTRIBUTE_PREFERRED_NODE, &node, 2, ERROR_INVALID_PARAMETER);
    group.Group = 99;
    refused("attr-group-99", PROC_THREAD_ATTRIBUTE_GROUP_AFFINITY, &group, sizeof group, ERROR_INVALID_PARAMETER);
    ideal.Number = 255;
    refused("attr-ideal-255", PROC_THREAD_ATTRIBUTE_IDEAL_PROCESSOR, &ideal, sizeof ideal, ERROR_INVALID_PARAMETER);
    policy[0] = ~0ull;
    refused("attr-mitigation-all-bits", PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, policy, 8, ERROR_INVALID_PARAMETER);
    HANDLE none = NULL, event = CreateEventA(NULL, FALSE, FALSE, NULL);
    refused("attr-job-null", 0x2000D, &none, sizeof none, ERROR_INVALID_HANDLE);
    refused("attr-job-event", 0x2000D, &event, sizeof event, ERROR_INVALID_HANDLE);
    CloseHandle(event);
}

static void parents(void) {
    // A child of this program becomes the new process's parent.
    HANDLE mid = start("wait", NULL, 0, FALSE);
    struct attribute a = {PROC_THREAD_ATTRIBUTE_PARENT_PROCESS, &mid, sizeof mid};
    HANDLE p = start("wait", &a, 1, FALSE);
    check("parent-started", p != NULL);
    check("parent-is-the-one-given", p && parent_of(GetProcessId(p)) == GetProcessId(mid));
    if (p) {
        TerminateProcess(p, 0);
        finish(p);
    }
    HANDLE weak = OpenProcess(PROCESS_QUERY_INFORMATION, FALSE, GetProcessId(mid));
    a.value = &weak;
    check("parent-access", start("exit 7", &a, 1, FALSE) == NULL && GetLastError() == ERROR_ACCESS_DENIED);
    CloseHandle(weak);
    TerminateProcess(mid, 0);
    finish(mid);
    HANDLE self = GetCurrentProcess();
    a.value = &self;
    // A pseudo handle in 32-bit code is no handle here.
    check("parent-self", WOW64 ? start("exit 9", &a, 1, FALSE) == NULL && GetLastError() == ERROR_INVALID_HANDLE
                               : finish(start("exit 9", &a, 1, FALSE)) == 9);
    HANDLE none = NULL;
    a.value = &none;
    check("parent-null", start("exit 7", &a, 1, FALSE) == NULL && GetLastError() == ERROR_INVALID_HANDLE);
}

static void jobs(void) {
    FN(BOOL, TerminateJobObject, HANDLE, UINT);
    if (!pTerminateJobObject)
        return;
    HANDLE job = CreateJobObjectA(NULL, NULL), other = CreateJobObjectA(NULL, NULL);
    struct attribute a = {0x2000D, &job, sizeof job}; // PROC_THREAD_ATTRIBUTE_JOB_LIST
    HANDLE listed = start("wait", &a, 1, FALSE);
    HANDLE assigned = start("wait", NULL, 0, FALSE), outside = start("wait", NULL, 0, FALSE);
    check("job-assign", AssignProcessToJobObject(job, assigned));
    BOOL in = 7, out = 7, wrong = 7;
    check("job-list", listed && IsProcessInJob(listed, job, &in) && in && IsProcessInJob(listed, other, &wrong) &&
                          !wrong && IsProcessInJob(outside, job, &out) && !out);
    HANDLE weak = NULL;
    DuplicateHandle(GetCurrentProcess(), job, GetCurrentProcess(), &weak, JOB_OBJECT_QUERY, FALSE, 0);
    check("job-terminate-access", REFUSED(pTerminateJobObject(weak, 1), ERROR_ACCESS_DENIED));
    CloseHandle(weak);
    check("job-terminate-event-handle",
          REFUSED(pTerminateJobObject(CreateEventA(NULL, TRUE, FALSE, NULL), 1), ERROR_INVALID_HANDLE));
    check("job-terminate", pTerminateJobObject(job, 0x4321));
    check("job-codes", finish(listed) == 0x4321 && finish(assigned) == 0x4321);
    check("job-outsider-lives", WaitForSingleObject(outside, 300) == WAIT_TIMEOUT);
    check("job-terminate-empty", pTerminateJobObject(job, 1));
    // The children of a job's process are in the job.
    HANDLE ready = CreateEventA(NULL, TRUE, FALSE, "Local\\m11-k32-create-ready");
    HANDLE chain = start("chain", NULL, 0, FALSE);
    check("job-chain-assign", AssignProcessToJobObject(other, chain));
    HANDLE go = CreateEventA(NULL, TRUE, FALSE, "Local\\m11-k32-create-go");
    SetEvent(go);
    check("job-chain-ready", WaitForSingleObject(ready, 20000) == WAIT_OBJECT_0);
    HANDLE last = OpenMutexA(SYNCHRONIZE, FALSE, "Local\\m11-k32-create-last");
    check("job-chain-child-runs", last && WaitForSingleObject(last, 0) == WAIT_TIMEOUT);
    pTerminateJobObject(other, 5);
    check("job-chain-ends", finish(chain) == 5);
    check("job-chain-child-ends", last && WaitForSingleObject(last, 20000) == WAIT_ABANDONED);
    TerminateProcess(outside, 0);
    finish(outside);
    CloseHandle(job);
    CloseHandle(other);

    FN(BOOL, CreateJobSet, ULONG, void *, ULONG);
    FN(void, FreeMemoryJobObject, void *);
    FN(DWORD, QueryIoRateControlInformationJobObject, HANDLE, PCWSTR, void **, ULONG *);
    FN(DWORD, SetIoRateControlInformationJobObject, HANDLE, void *);
    if (!pCreateJobSet || !pFreeMemoryJobObject || !pQueryIoRateControlInformationJobObject ||
        !pSetIoRateControlInformationJobObject)
        return;
    void *blocks = NULL;
    ULONG count = 0;
    char zero[64] = {0};
    // A control that is off is set and stays off (run 51620172278); Learn
    // calls both functions unsupported since Windows 10 version 1607.
    job = CreateJobObjectA(NULL, NULL);
    check("io-rate-query", REFUSED(pQueryIoRateControlInformationJobObject(job, NULL, &blocks, &count),
                                   ERROR_BAD_LENGTH));
    check("io-rate-set", pSetIoRateControlInformationJobObject(job, zero));
    // One that is on is taken too, and the job still has none to report.
    struct {
        LONG64 MaxIops, MaxBandwidth, ReservationIops;
        PCWSTR VolumeName;
        ULONG BaseIoSize, ControlFlags;
    } control = {1000, 0, 0, NULL, 4096, 1};
    check("io-rate-enable", pSetIoRateControlInformationJobObject(job, &control));
    check("io-rate-query-enabled", REFUSED(pQueryIoRateControlInformationJobObject(job, NULL, &blocks, &count),
                                           ERROR_BAD_LENGTH));
    CloseHandle(job);
    check("job-set-none", REFUSED(pCreateJobSet(0, NULL, 0), ERROR_NOT_SUPPORTED));
    pFreeMemoryJobObject(HeapAlloc(GetProcessHeap(), 0, 8));
}

static void mitigations(void) {
    FN(BOOL, SetProcessMitigationPolicy, int, void *, SIZE_T);
    FN(BOOL, GetProcessMitigationPolicy, HANDLE, int, void *, SIZE_T);
    if (!pSetProcessMitigationPolicy || !pGetProcessMitigationPolicy)
        return;
    // The policies Chromium sets on itself (process_mitigations.cc). Address
    // randomization cannot be changed once the process runs, nor can DEP of
    // a 64-bit one; the rest is accepted (run 51620172278).
    DWORD aslr = 0xA, strict = 3, points = 1, fonts = 1, load = 5, flags = 0, dep[2] = {1, 1};
    check("policy-aslr", REFUSED(pSetProcessMitigationPolicy(1, &aslr, 4), ERROR_ACCESS_DENIED));
    check("policy-dep", REFUSED(pSetProcessMitigationPolicy(0, dep, sizeof dep),
                                WOW64 ? ERROR_ACCESS_DENIED : ERROR_NOT_SUPPORTED));
    check("policy-strict-handles", pSetProcessMitigationPolicy(3, &strict, 4));
    check("policy-extension-points", pSetProcessMitigationPolicy(6, &points, 4));
    check("policy-fonts", pSetProcessMitigationPolicy(9, &fonts, 4));
    check("policy-image-load", pSetProcessMitigationPolicy(10, &load, 4));
    check("policy-query", pGetProcessMitigationPolicy(GetCurrentProcess(), 9, &flags, 4));
    // 1 on Windows; 0 in minwine, which does not enforce it (D1110).
    observe("policy-fonts-reported", flags, 0);
    DWORD64 mask[2];
    check("policy-options-mask", REFUSED(pSetProcessMitigationPolicy(5, mask, 16), ERROR_INVALID_PARAMETER));
    DWORD reserved = 0x80;
    check("policy-reserved-bits", REFUSED(pSetProcessMitigationPolicy(9, &reserved, 4), ERROR_INVALID_PARAMETER));
    check("policy-shadow-stack", REFUSED(pSetProcessMitigationPolicy(15, &fonts, 4), ERROR_ACCESS_DENIED));
    check("policy-size", REFUSED(pSetProcessMitigationPolicy(9, &fonts, 8), ERROR_INVALID_PARAMETER));
    check("policy-unknown", REFUSED(pSetProcessMitigationPolicy(100, &fonts, 4), ERROR_INVALID_PARAMETER));
}

static void win_exec(void) {
    FN(UINT, WinExec, LPCSTR, UINT);
    if (!pWinExec)
        return;
    HANDLE ran = CreateEventA(NULL, TRUE, FALSE, "Local\\m11-k32-create-ran");
    char line[MAX_PATH + 16];
    snprintf(line, sizeof line, "\"%s\" ran", exe);
    check("winexec", pWinExec(line, SW_HIDE) > 31);
    check("winexec-ran", WaitForSingleObject(ran, 20000) == WAIT_OBJECT_0);
    check("winexec-missing", pWinExec("m11-k32-no-such-program.exe", SW_HIDE) == ERROR_FILE_NOT_FOUND);
    check("winexec-missing-directory", pWinExec("C:\\nowhere\\none.exe", SW_HIDE) == ERROR_FILE_NOT_FOUND);
    check("winexec-empty", REFUSED(pWinExec("", SW_HIDE), ERROR_INVALID_PARAMETER));
    char bad[MAX_PATH + 32];
    GetTempPathA(MAX_PATH, bad);
    strcat(bad, "m11_k32_create.exe");
    HANDLE f = CreateFileA(bad, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    DWORD n;
    WriteFile(f, "not a program", 13, &n, NULL);
    CloseHandle(f);
    snprintf(line, sizeof line, "\"%s\"", bad);
    check("winexec-not-a-program", REFUSED(pWinExec(line, SW_HIDE), ERROR_EXE_MACHINE_TYPE_MISMATCH));
    DeleteFileA(bad);
}

static int child(int argc, char **argv) {
    (void)argc;
    if (!strcmp(argv[1], "exit"))
        return atoi(argv[2]);
    if (!strcmp(argv[1], "ran")) {
        HANDLE e = OpenEventA(EVENT_MODIFY_STATE, FALSE, "Local\\m11-k32-create-ran");
        return !SetEvent(e);
    }
    if (!strcmp(argv[1], "last")) {
        CreateMutexA(NULL, TRUE, "Local\\m11-k32-create-last");
        SetEvent(OpenEventA(EVENT_MODIFY_STATE, FALSE, "Local\\m11-k32-create-ready"));
    }
    if (!strcmp(argv[1], "chain")) {
        // Started before it is in the job; its child after.
        HANDLE go = CreateEventA(NULL, TRUE, FALSE, "Local\\m11-k32-create-go");
        WaitForSingleObject(go, 20000);
        start("last", NULL, 0, FALSE);
    }
    // Nobody waits longer: a failed run leaves nothing behind.
    Sleep(60000);
    return 99;
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    GetModuleFileNameA(NULL, exe, sizeof exe);
    if (argc > 1)
        return child(argc, argv);
    attributes();
    parents();
    jobs();
    win_exec();
    mitigations();
    printf("fails: %d\n", fails);
    return fails != 0;
}
