// level: crt
//
// M11, D978: keyed events checked against native run 50316184658 of
// m11_keyedevent_probe (Windows 26100,
// docs/m11-evidence/keyedevent/run-50316184658/). Each line makes the call
// the probe's `ke.*` line of the same name makes and compares the status
// with the one Windows returned: the order of the argument checks (the
// key's low bit, then the timeout pointer, then the handle), the NULL
// handle (the system keyed event), the object's type name, create's flags
// and handle pointer, timeouts with no partner, a release that wakes a
// waiter, a release that timed out leaving nothing behind, the access each
// call needs, and NtOpenKeyedEvent of the system keyed event's name.
//
// Self-checking: prints "<name>: <status> ok" or "... FAIL (Windows
// <status>)" and exits with the number of failures. Prints no address,
// handle or pointer value.
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef LONG NTSTATUS_;
typedef struct {
    USHORT Length, MaximumLength;
    PWSTR Buffer;
} USTR;
typedef struct {
    ULONG Length;
    HANDLE RootDirectory;
    USTR *ObjectName;
    ULONG Attributes;
    PVOID SecurityDescriptor, SecurityQualityOfService;
} OA;

static NTSTATUS_(NTAPI *pCreate)(HANDLE *, ACCESS_MASK, OA *, ULONG);
static NTSTATUS_(NTAPI *pOpen)(HANDLE *, ACCESS_MASK, OA *);
static NTSTATUS_(NTAPI *pWait)(HANDLE, PVOID, BOOLEAN, LARGE_INTEGER *);
static NTSTATUS_(NTAPI *pRelease)(HANDLE, PVOID, BOOLEAN, LARGE_INTEGER *);
static NTSTATUS_(NTAPI *pQueryObject)(HANDLE, ULONG, PVOID, ULONG, ULONG *);

#define CUR ((HANDLE)(LONG_PTR)-1)
#define BAD_HANDLE ((HANDLE)(LONG_PTR)0x1234)
#define BAD_PTR ((LARGE_INTEGER *)(LONG_PTR)-10000)

static LARGE_INTEGER zero;
static LARGE_INTEGER short_wait = {.QuadPart = -10 * 1000 * 50}; // 50 ms
static int failures;

static void check(const char *name, NTSTATUS_ got, unsigned long windows) {
    int ok = (unsigned long)got == windows;
    if (ok)
        printf("%s: 0x%08lX ok\n", name, (unsigned long)got);
    else
        printf("%s: 0x%08lX FAIL (Windows 0x%08lX)\n", name, (unsigned long)got, windows);
    failures += !ok;
}

static HANDLE ke;
static volatile LONG waiter_status = 0x7FFFFFFF;

static DWORD WINAPI waiter(void *key) {
    LARGE_INTEGER t = {.QuadPart = -10 * 1000 * 5000}; // 5 s
    waiter_status = pWait(ke, key, FALSE, &t);
    return 0;
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    *(FARPROC *)&pCreate = GetProcAddress(nt, "NtCreateKeyedEvent");
    *(FARPROC *)&pOpen = GetProcAddress(nt, "NtOpenKeyedEvent");
    *(FARPROC *)&pWait = GetProcAddress(nt, "NtWaitForKeyedEvent");
    *(FARPROC *)&pRelease = GetProcAddress(nt, "NtReleaseKeyedEvent");
    *(FARPROC *)&pQueryObject = GetProcAddress(nt, "NtQueryObject");
    if (!pCreate || !pOpen || !pWait || !pRelease || !pQueryObject) {
        printf("exports.keyed_events: missing\n");
        return 100;
    }
    printf("exports.keyed_events: yes\n");
    // The packer's three calls, then each argument on its own.
    check("ke.wait.cur.key0.zero", pWait(CUR, (PVOID)0, FALSE, &zero), 0xC0000024);
    check("ke.wait.cur.key1.null", pWait(CUR, (PVOID)1, FALSE, NULL), 0xC00000EF);
    check("ke.wait.cur.key0.badtimeout", pWait(CUR, (PVOID)0, FALSE, BAD_PTR), 0xC0000005);
    check("ke.wait.cur.key1.badtimeout", pWait(CUR, (PVOID)1, FALSE, BAD_PTR), 0xC00000EF);
    check("ke.wait.cur.key2.zero", pWait(CUR, (PVOID)2, FALSE, &zero), 0xC0000024);
    check("ke.wait.cur.key1.zero", pWait(CUR, (PVOID)1, FALSE, &zero), 0xC00000EF);
    check("ke.wait.bad.key0.zero", pWait(BAD_HANDLE, (PVOID)0, FALSE, &zero), 0xC0000008);
    check("ke.wait.bad.key1.zero", pWait(BAD_HANDLE, (PVOID)1, FALSE, &zero), 0xC00000EF);
    check("ke.wait.bad.key0.badtimeout", pWait(BAD_HANDLE, (PVOID)0, FALSE, BAD_PTR), 0xC0000005);
    HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL);
    check("ke.wait.event.key0.zero", pWait(ev, (PVOID)0, FALSE, &zero), 0xC0000024);
    check("ke.release.event.key0.zero", pRelease(ev, (PVOID)0, FALSE, &zero), 0xC0000024);
    CloseHandle(ev);
    check("ke.wait.null.key0.zero", pWait(NULL, (PVOID)0, FALSE, &zero), 0x102);
    check("ke.wait.null.key1.zero", pWait(NULL, (PVOID)1, FALSE, &zero), 0xC00000EF);
    check("ke.release.null.key0.zero", pRelease(NULL, (PVOID)0, FALSE, &zero), 0x102);
    check("ke.release.cur.key0.zero", pRelease(CUR, (PVOID)0, FALSE, &zero), 0xC0000024);
    check("ke.release.cur.key1.zero", pRelease(CUR, (PVOID)1, FALSE, &zero), 0xC00000EF);
    check("ke.release.cur.key0.badtimeout", pRelease(CUR, (PVOID)0, FALSE, BAD_PTR), 0xC0000005);

    // A keyed event of the program's own.
    check("ke.create", pCreate(&ke, 0x1F0003, NULL, 0), 0);
    BYTE buf[512];
    ULONG len = 0;
    NTSTATUS_ s = pQueryObject(ke, 2, buf, sizeof buf, &len); // ObjectTypeInformation
    USTR *u = (USTR *)buf;
    int type_ok = s >= 0 && u->Length == 20 && !memcmp(u->Buffer, L"KeyedEvent", 20);
    printf("ke.create.type: %s\n", type_ok ? "KeyedEvent ok" : "FAIL (Windows KeyedEvent)");
    failures += !type_ok;
    HANDLE h = NULL;
    check("ke.create.flags1", pCreate(&h, 0x1F0003, NULL, 1), 0xC00000F2);
    if (h)
        CloseHandle(h);
    check("ke.create.nullhandle", pCreate(NULL, 0x1F0003, NULL, 0), 0xC0000005);
    check("ke.wait.own.key0.zero", pWait(ke, (PVOID)0, FALSE, &zero), 0x102);
    check("ke.wait.own.key0.short", pWait(ke, (PVOID)0, FALSE, &short_wait), 0x102);
    check("ke.wait.own.key1.zero", pWait(ke, (PVOID)1, FALSE, &zero), 0xC00000EF);
    check("ke.wait.own.key0.badtimeout", pWait(ke, (PVOID)0, FALSE, BAD_PTR), 0xC0000005);
    check("ke.release.own.key0.zero", pRelease(ke, (PVOID)0, FALSE, &zero), 0x102);
    check("ke.release.own.key0.short", pRelease(ke, (PVOID)0, FALSE, &short_wait), 0x102);
    check("ke.release.own.key1.zero", pRelease(ke, (PVOID)1, FALSE, &zero), 0xC00000EF);

    // A waiter in another thread, then a release with the same key.
    HANDLE t = CreateThread(NULL, 0, waiter, (PVOID)0x40, 0, NULL);
    Sleep(300);
    check("ke.release.own.waited", pRelease(ke, (PVOID)0x40, FALSE, NULL), 0);
    WaitForSingleObject(t, 10000);
    check("ke.waiter.status", waiter_status, 0);
    CloseHandle(t);
    // A release first, which times out; a wait second finds nothing.
    t = CreateThread(NULL, 0, waiter, (PVOID)0x80, CREATE_SUSPENDED, NULL);
    waiter_status = 0x7FFFFFFF;
    LARGE_INTEGER rel = {.QuadPart = -10 * 1000 * 300}; // 300 ms
    check("ke.release.own.nowaiter.short", pRelease(ke, (PVOID)0x80, FALSE, &rel), 0x102);
    ResumeThread(t);
    WaitForSingleObject(t, 10000);
    check("ke.waiter.after_timed_out_release", waiter_status, 0x102);
    CloseHandle(t);

    // Access: KEYEDEVENT_WAIT (1) cannot release, KEYEDEVENT_WAKE (2)
    // cannot wait.
    HANDLE hw = NULL, hr = NULL;
    DuplicateHandle(GetCurrentProcess(), ke, GetCurrentProcess(), &hw, 1, FALSE, 0);
    DuplicateHandle(GetCurrentProcess(), ke, GetCurrentProcess(), &hr, 2, FALSE, 0);
    check("ke.release.waitonly.key0.zero", pRelease(hw, (PVOID)0, FALSE, &zero), 0xC0000022);
    check("ke.wait.waitonly.key0.zero", pWait(hw, (PVOID)0, FALSE, &zero), 0x102);
    check("ke.wait.wakeonly.key0.zero", pWait(hr, (PVOID)0, FALSE, &zero), 0xC0000022);
    check("ke.release.wakeonly.key0.zero", pRelease(hr, (PVOID)0, FALSE, &zero), 0x102);
    CloseHandle(hw);
    CloseHandle(hr);
    CloseHandle(ke);

    // The system's keyed event by name.
    static WCHAR path[] = L"\\KernelObjects\\CritSecOutOfMemoryEvent";
    USTR name = {sizeof path - 2, sizeof path, path};
    OA oa = {sizeof oa, NULL, &name, 0x40, NULL, NULL}; // OBJ_CASE_INSENSITIVE
    HANDLE sys = NULL;
    check("ke.open.critsec", pOpen(&sys, 0x1F0003, &oa), 0xC0000022);
    if (sys)
        CloseHandle(sys);
    check("ke.open.nullattr", pOpen(&sys, 0x1F0003, NULL), 0xC000000D);
    printf("failures: %d\n", failures);
    return failures;
}
