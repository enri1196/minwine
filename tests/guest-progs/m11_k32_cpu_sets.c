// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11 (D1107): the CPU sets a thread selects and the process's default ones,
// by id and by group mask, processor groups, the affinity update mode and
// GetThreadInformation, each through its documented contract. Self-checking
// (D49, oracle = no: Wine lacks several). A line that rests on what D1107
// infers says so. The functions are looked up with GetProcAddress, so a
// missing export is a FAIL line. Relations only: no ids or masks of this
// machine.
#include <stdio.h>
#include <string.h>
#include <windows.h>

static int fails;

static void check(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAIL");
    fails += !ok;
}

static void check_error(const char *what, BOOL r, DWORD want) {
    DWORD e = GetLastError();
    if (r || e != want)
        printf("  returned %d, error %lu\n", r, (unsigned long)e);
    check(what, !r && e == want);
}

typedef BOOL(WINAPI *get_ids_t)(HANDLE, ULONG *, ULONG, ULONG *);
typedef BOOL(WINAPI *set_ids_t)(HANDLE, const ULONG *, ULONG);
typedef BOOL(WINAPI *get_masks_t)(HANDLE, GROUP_AFFINITY *, USHORT, USHORT *);
typedef BOOL(WINAPI *set_masks_t)(HANDLE, GROUP_AFFINITY *, USHORT);
typedef BOOL(WINAPI *set_info_t)(void *, ULONG, ULONG *, HANDLE, ULONG);
typedef BOOL(WINAPI *thread_affinity_t)(HANDLE, GROUP_AFFINITY *);
typedef BOOL(WINAPI *process_affinity_t)(HANDLE, USHORT *, USHORT *);
typedef WORD(WINAPI *count_t)(void);
typedef BOOL(WINAPI *query_mode_t)(HANDLE, DWORD *);
typedef BOOL(WINAPI *set_mode_t)(HANDLE, DWORD);
typedef BOOL(WINAPI *thread_info_t)(HANDLE, int, void *, DWORD);

#define LOOKUP(type, name)                                                           \
    type name##_ = (type)(void *)GetProcAddress(GetModuleHandleA("kernel32"), #name); \
    if (!name##_) {                                                                  \
        check("export " #name, 0);                                                   \
        return;                                                                      \
    }

// The first two CPU set ids there are (the same twice with one processor).
static ULONG set_ids[2];

static void find_sets(void) {
    LOOKUP(set_info_t, GetSystemCpuSetInformation)
    static ULONG_PTR block[64 * 32 / 8 * 4];
    ULONG n = 0;
    BOOL ok = GetSystemCpuSetInformation_(block, sizeof block, &n, GetCurrentProcess(), 0);
    // SYSTEM_CPU_SET_INFORMATION: Size, Type, Id.
    BYTE *at = (BYTE *)block;
    set_ids[0] = set_ids[1] = ((ULONG *)at)[2];
    if (ok && n > *(ULONG *)at)
        set_ids[1] = ((ULONG *)(at + *(ULONG *)at))[2];
    check("the system has CPU sets", ok && n && set_ids[0]);
}

static void ids_and_masks(const char *who, HANDLE h, get_ids_t get, set_ids_t set, get_masks_t get_masks,
                          set_masks_t set_masks) {
    ULONG got[64] = {0}, need = 99, want = set_ids[0] == set_ids[1] ? 1 : 2, bad = 0xFFFFFF;
    USHORT masks_need = 99;
    GROUP_AFFINITY m[2];
    printf("-- %s\n", who);
    check("nothing is selected at first", get(h, NULL, 0, &need) && need == 0);
    check("nor as masks", get_masks(h, NULL, 0, &masks_need) && masks_need == 0);
    check("select by id", set(h, set_ids, 2));
    SetLastError(0);
    check_error("a short buffer", get(h, NULL, 0, &need), ERROR_INSUFFICIENT_BUFFER);
    check("gives the count needed", need == want);
    need = 0;
    check("the ids read back", get(h, got, 64, &need) && need == want && got[0] == set_ids[0] &&
                                   got[need - 1] == set_ids[1]);
    memset(m, 0xFF, sizeof m);
    check("and as one group mask", get_masks(h, m, 2, &masks_need) && masks_need == 1 && m[0].Group == 0 &&
                                       __builtin_popcountll(m[0].Mask) == (int)want && m[0].Reserved[0] == 0);
    SetLastError(0);
    check_error("a short mask buffer", get_masks(h, NULL, 0, &masks_need), ERROR_INSUFFICIENT_BUFFER);
    SetLastError(0);
    check_error("an unknown id", set(h, &bad, 1), 813 /* ERROR_CPU_SET_INVALID */);
    check("changes nothing", get(h, got, 64, &need) && need == want);

    memset(m, 0, sizeof m);
    m[0].Mask = 1;
    check("select by mask", set_masks(h, m, 1));
    check("reads back as an id", get(h, got, 64, &need) && need == 1 && got[0] == set_ids[0]);
    m[0].Group = 1;
    SetLastError(0);
    check_error("a group there is not (inferred)", set_masks(h, m, 1), ERROR_INVALID_PARAMETER);
    check("clear", set(h, NULL, 0) && get(h, NULL, 0, &need) && need == 0);
    m[0].Group = 0;
    check("clear by mask", set_masks(h, m, 1) && set_masks(h, NULL, 0) && get(h, NULL, 0, &need) && need == 0);
    SetLastError(0);
    check_error("a bad handle", get((HANDLE)(ULONG_PTR)0x1230, got, 64, &need), ERROR_INVALID_HANDLE);
}

static void cpu_sets(void) {
    LOOKUP(get_ids_t, GetThreadSelectedCpuSets)
    LOOKUP(set_ids_t, SetThreadSelectedCpuSets)
    LOOKUP(get_masks_t, GetThreadSelectedCpuSetMasks)
    LOOKUP(set_masks_t, SetThreadSelectedCpuSetMasks)
    LOOKUP(get_ids_t, GetProcessDefaultCpuSets)
    LOOKUP(set_ids_t, SetProcessDefaultCpuSets)
    LOOKUP(get_masks_t, GetProcessDefaultCpuSetMasks)
    LOOKUP(set_masks_t, SetProcessDefaultCpuSetMasks)
    ids_and_masks("thread", GetCurrentThread(), GetThreadSelectedCpuSets_, SetThreadSelectedCpuSets_,
                  GetThreadSelectedCpuSetMasks_, SetThreadSelectedCpuSetMasks_);
    ids_and_masks("process", GetCurrentProcess(), GetProcessDefaultCpuSets_, SetProcessDefaultCpuSets_,
                  GetProcessDefaultCpuSetMasks_, SetProcessDefaultCpuSetMasks_);
}

static void groups(void) {
    LOOKUP(thread_affinity_t, GetThreadGroupAffinity)
    LOOKUP(process_affinity_t, GetProcessGroupAffinity)
    LOOKUP(count_t, GetActiveProcessorGroupCount)
    printf("-- groups\n");
    check("there is a group", GetActiveProcessorGroupCount_() >= 1);
    GROUP_AFFINITY a;
    memset(&a, 0xFF, sizeof a);
    DWORD_PTR process, system;
    GetProcessAffinityMask(GetCurrentProcess(), &process, &system);
    check("the thread runs in its process's processors",
          GetThreadGroupAffinity_(GetCurrentThread(), &a) && a.Mask == process && a.Reserved[0] == 0 &&
              a.Reserved[1] == 0 && a.Reserved[2] == 0);
    SetThreadAffinityMask(GetCurrentThread(), 1);
    check("and in the one it was given", GetThreadGroupAffinity_(GetCurrentThread(), &a) && a.Mask == 1);
    SetThreadAffinityMask(GetCurrentThread(), process);
    SetLastError(0);
    check_error("a bad thread handle", GetThreadGroupAffinity_((HANDLE)(ULONG_PTR)0x1230, &a), ERROR_INVALID_HANDLE);

    USHORT group[8], n = 0;
    memset(group, 0xFF, sizeof group);
    SetLastError(0);
    check_error("an array too short", GetProcessGroupAffinity_(GetCurrentProcess(), &n, group),
                ERROR_INSUFFICIENT_BUFFER);
    check("gets the count", n >= 1 && n <= 8);
    check("the process's groups", GetProcessGroupAffinity_(GetCurrentProcess(), &n, group) && group[0] == a.Group);
}

static void update_mode(void) {
    LOOKUP(query_mode_t, QueryProcessAffinityUpdateMode)
    LOOKUP(set_mode_t, SetProcessAffinityUpdateMode)
    printf("-- affinity update mode\n");
    DWORD mode = 99;
    HANDLE me = GetCurrentProcess();
    check("off by default", QueryProcessAffinityUpdateMode_(me, &mode) && mode == 0);
    check("on", SetProcessAffinityUpdateMode_(me, 1) && QueryProcessAffinityUpdateMode_(me, &mode) && mode == 1);
    SetLastError(0);
    check_error("an unknown flag (inferred)", SetProcessAffinityUpdateMode_(me, 2), ERROR_INVALID_PARAMETER);
    check("off", SetProcessAffinityUpdateMode_(me, 0) && QueryProcessAffinityUpdateMode_(me, &mode) && mode == 0);
    check("not on again", !SetProcessAffinityUpdateMode_(me, 1));
}

static void thread_information(void) {
    LOOKUP(thread_info_t, GetThreadInformation)
    LOOKUP(thread_info_t, SetThreadInformation)
    enum { MEMORY_PRIORITY, ABSOLUTE_CPU_PRIORITY, DYNAMIC_CODE_POLICY };
    printf("-- thread information\n");
    HANDLE me = GetCurrentThread();
    DWORD v = 99, low = 1, absurd = 77;
    LONG before = 0, above = 0;
    check("the memory priority is normal", GetThreadInformation_(me, MEMORY_PRIORITY, &v, 4) && v == 5);
    check("set to very low", SetThreadInformation_(me, MEMORY_PRIORITY, &low, 4) &&
                                 GetThreadInformation_(me, MEMORY_PRIORITY, &v, 4) && v == 1);
    SetLastError(0);
    check_error("not to 77", SetThreadInformation_(me, MEMORY_PRIORITY, &absurd, 4), ERROR_INVALID_PARAMETER);
    check("the absolute priority", GetThreadInformation_(me, ABSOLUTE_CPU_PRIORITY, &before, 4) && before >= 1);
    SetThreadPriority(me, THREAD_PRIORITY_HIGHEST);
    check("rises with the priority", GetThreadInformation_(me, ABSOLUTE_CPU_PRIORITY, &above, 4) && above > before);
    SetThreadPriority(me, THREAD_PRIORITY_NORMAL);
    check("no dynamic code exemption", GetThreadInformation_(me, DYNAMIC_CODE_POLICY, &v, 4) && v == 0);
    SetLastError(0);
    check_error("a wrong size (inferred)", GetThreadInformation_(me, MEMORY_PRIORITY, &v, 2), ERROR_INVALID_PARAMETER);
    SetLastError(0);
    check_error("an unknown class (inferred)", GetThreadInformation_(me, 99, &v, 4), ERROR_INVALID_PARAMETER);
}

int main(void) {
    find_sets();
    cpu_sets();
    groups();
    update_mode();
    thread_information();
    printf("done: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
