// level: crt
// link: ntdll
//
// M11, D1326, self-checking (D49, oracle = no): the kernel's profiles and
// NtSystemDebugControl are refused to a program without SeSystemProfilePrivilege
// and SeDebugPrivilege, and nothing is written. The calls are undocumented:
// the statuses are native run 52106714478's (D1417). There a program profiles
// itself; minwine has no profiles and says so.
#include "m11_b_p18.h"

NTSTATUS NTAPI NtCreateProfile(HANDLE *profile, HANDLE process, void *base, SIZE_T size, ULONG bucket, ULONG *buffer,
                               ULONG bytes, ULONG source, KAFFINITY affinity);
NTSTATUS NTAPI NtCreateProfileEx(HANDLE *profile, HANDLE process, void *base, SIZE_T size, ULONG bucket, ULONG *buffer,
                                 ULONG bytes, ULONG source, USHORT groups, GROUP_AFFINITY *affinity);
NTSTATUS NTAPI NtStartProfile(HANDLE profile);
NTSTATUS NTAPI NtStopProfile(HANDLE profile);
NTSTATUS NTAPI NtQueryIntervalProfile(ULONG source, ULONG *interval);
NTSTATUS NTAPI NtSetIntervalProfile(ULONG interval, ULONG source);
NTSTATUS NTAPI NtSystemDebugControl(ULONG command, void *in, ULONG in_len, void *out, ULONG out_len, ULONG *returned);

#define UNTOUCHED ((HANDLE)(ULONG_PTR)0x5A5A)

int main(void) {
    static ULONG counts[256];
    ULONG_PTR base = (ULONG_PTR)GetModuleHandleW(NULL);
    HANDLE me = GetCurrentProcess(), p = UNTOUCHED;
    DWORD s = NtCreateProfile(&p, me, (void *)base, 0x1000, 4, counts, sizeof counts, 0, 1);
    check("create", s == 0 ? CloseHandle(p) : s == 0xC00000BB && p == UNTOUCHED);
    p = UNTOUCHED;
    s = NtCreateProfileEx(&p, me, (void *)base, 0x1000, 4, counts, sizeof counts, 0, 0, NULL);
    check("create-ex", s == 0 ? CloseHandle(p) : s == 0xC00000BB && p == UNTOUCHED);
    p = UNTOUCHED;
    is("no-room", (DWORD)NtCreateProfile(&p, me, (void *)base, 0x1000, 4, counts, 0, 0, 1), 0xC00000F5);
    is("small-bucket", (DWORD)NtCreateProfile(&p, me, (void *)base, 0x1000, 1, counts, sizeof counts, 0, 1), 0xC000000D);
    is("large-bucket", (DWORD)NtCreateProfileEx(&p, me, (void *)base, 0x1000, 32, counts, sizeof counts, 0, 0, NULL),
       0xC000000D);
    is("whole-system", (DWORD)NtCreateProfile(&p, NULL, (void *)base, 0x1000, 4, counts, sizeof counts, 0, 1),
       0xC0000061);
    is("bad-process", (DWORD)NtCreateProfile(&p, (HANDLE)0x7F0, (void *)base, 0x1000, 4, counts, sizeof counts, 0, 1),
       0xC0000008);
    check("no-handle", p == UNTOUCHED);

    HANDLE event = CreateEventW(NULL, TRUE, FALSE, NULL);
    is("start-bad", (DWORD)NtStartProfile((HANDLE)0x7F0), 0xC0000008);
    is("stop-bad", (DWORD)NtStopProfile(NULL), 0xC0000008);
    is("start-event", (DWORD)NtStartProfile(event), 0xC0000024);
    is("stop-event", (DWORD)NtStopProfile(event), 0xC0000024);

    ULONG interval = 0x5A5A;
    is("interval", (DWORD)NtQueryIntervalProfile(0, &interval), 0);
    is("interval-time", interval, 10000);
    is("interval-null", (DWORD)NtQueryIntervalProfile(0, NULL), 0xC0000005);
    is("set-interval", (DWORD)NtSetIntervalProfile(10000, 0), 0xC0000061);

    ULONG version[16], returned = 0x5A5A;
    memset(version, 0x5A, sizeof version);
    s = NtSystemDebugControl(7, NULL, 0, version, sizeof version, &returned);
    // WoW64 has no such call. An administrator, who holds the privilege, hears
    // that there is no debugger (the run); that others are refused is inferred.
    check("debug-control", sizeof(void *) == 4 ? s == 0xC0000002 : s == 0xC0000022 || s == 0xC0000354);
    check("debug-control-nothing", version[0] == 0x5A5A5A5A && returned == 0x5A5A);
    printf("failures: %d\n", failures);
    return failures != 0;
}
