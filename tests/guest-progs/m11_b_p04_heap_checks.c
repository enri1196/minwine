// level: crt
// link: ntdll
// cflags: -fms-extensions
//
// M11, D1277: the rarer heap functions, the secure memory callbacks, copies
// past the caches and what critical sections have no more of, checked by the
// program itself (D49): how full a heap is, its tags and its blocks' user
// values are minwine's own. The rules are phnt's and Learn's (HeapCompact,
// AddSecureMemoryCacheCallback); the checks marked "inferred" are minwine's.
// Native run 52106714478 corrected some (D1416).

#include "m11_b_p04.h"

typedef ULONG(NTAPI *EachHeap)(HANDLE, void *);
typedef BOOLEAN(NTAPI *Secured)(void *, SIZE_T);
typedef struct {
    ULONG Length;
    SIZE_T BytesAllocated, BytesCommitted, BytesReserved, BytesReservedMaximum;
    void *Entries, *AddedEntries, *RemovedEntries;
    ULONG_PTR Reserved[8];
} Usage;

NT(ULONG) RtlEnumProcessHeaps(EachHeap, void *);
NT(BOOLEAN) RtlValidateProcessHeaps(void);
NT(void) RtlFlushHeaps(void);
NT(SIZE_T) RtlCompactHeap(HANDLE, ULONG);
NTP(RtlUsageHeap, HANDLE, ULONG, Usage *);
NT(ULONG) RtlZeroHeap(HANDLE, ULONG);
NT(void) RtlProtectHeap(HANDLE, BOOLEAN);
NTP(RtlExtendHeap, HANDLE, ULONG, void *, SIZE_T);
NT(BOOLEAN) RtlGetUserInfoHeap(HANDLE, ULONG, void *, void **, ULONG *);
NT(BOOLEAN) RtlSetUserValueHeap(HANDLE, ULONG, void *, void *);
NT(BOOLEAN) RtlSetUserFlagsHeap(HANDLE, ULONG, void *, ULONG, ULONG);
NT(ULONG) RtlCreateTagHeap(HANDLE, ULONG, const WCHAR *, const WCHAR *);
NT(WCHAR *) RtlQueryTagHeap(HANDLE, ULONG, USHORT, BOOLEAN, void *);
NT(ULONG) RtlRegisterSecureMemoryCacheCallback(Secured);
NT(BOOLEAN) RtlDeregisterSecureMemoryCacheCallback(Secured);
NT(BOOLEAN) RtlFlushSecureMemoryCache(void *, SIZE_T);
// Two arguments, as run r1 has them; the i686 library says one.
static HANDLE(NTAPI *RtlQueryCriticalSectionOwner)(HANDLE, BOOLEAN);
NT(char *) RtlEnableEarlyCriticalSectionEventCreation(void);
NT(ULONG) RtlGetNtGlobalFlags(void);
#ifdef _WIN64
NT(void) RtlCopyMemoryNonTemporal(void *, const void *, SIZE_T);
NT(void) RtlFillMemoryNonTemporal(void *, SIZE_T, UCHAR);
#endif

#define ST_INVALID_HANDLE 0xC0000008u
#define ST_LENGTH_MISMATCH 0xC0000004u
#define ST_NOT_SUPPORTED 0xC00000BBu
#define ST_NOT_IMPLEMENTED 0xC0000002u
#define ST_STOP 0xC0000120u

static void many(void) {
    HANDLE fixed = HeapCreate(0, 0, 0x10000);
    void *blocks[300] = {0};
    EQUAL(RtlMultipleAllocateHeap(fixed, HEAP_ZERO_MEMORY, 24, 7, blocks), 7);
    int sizes = 0, zero = 1;
    for (int i = 0; i < 7; i++) {
        sizes += HeapSize(fixed, 0, blocks[i]) == 24;
        for (int k = 0; k < 24; k++)
            zero &= !((char *)blocks[i])[k];
    }
    CHECK(sizes == 7 && zero && blocks[0] != blocks[6] && !blocks[7]);
    EQUAL(RtlMultipleFreeHeap(fixed, 0, 7, blocks), 7);
    // The first failure ends it. (A bad block ends a Windows process, so none
    // is given to RtlMultipleFreeHeap.)
    ULONG got = RtlMultipleAllocateHeap(fixed, 0, 1000, 300, blocks);
    CHECK(got > 40 && got < 66 && blocks[got - 1] && !blocks[got]);
    EQUAL(RtlMultipleFreeHeap(fixed, 0, got, blocks), got);
    EQUAL(RtlMultipleAllocateHeap(fixed, 0, 8, 0, blocks), 0);
    HeapDestroy(fixed);
}

static struct {
    HANDLE wanted;
    int calls, found;
    ULONG answer;
} walk;
static ULONG NTAPI each(HANDLE heap, void *parameter) {
    CHECK(parameter == &walk);
    walk.calls++;
    walk.found += heap == walk.wanted;
    return walk.answer;
}
static void all(void) {
    HANDLE heap = HeapCreate(0, 0, 0), list[64];
    walk.wanted = heap;
    EQUAL(RtlEnumProcessHeaps(each, &walk), 0);
    EQUAL(walk.found, 1);
    EQUAL(walk.calls, GetProcessHeaps(64, list));
    // A failure ends it (inferred), another status does not.
    walk.calls = 0, walk.answer = ST_STOP;
    EQUAL(RtlEnumProcessHeaps(each, &walk), ST_STOP);
    EQUAL(walk.calls, 1);
    CHECK(RtlValidateProcessHeaps());
    HeapDestroy(heap);
}

// Windows 11 has neither (docs/m11-evidence/msi-install/run-49606840429).
static void of_older_versions(void) {
    if (!IMPORT(RtlUsageHeap) || !IMPORT(RtlExtendHeap))
        return;
    HANDLE heap = HeapCreate(0, 0, 0);
    Usage before = {sizeof before}, after = {sizeof after};
    EQUAL(RtlUsageHeap(heap, 0, &before), 0);
    char *a = HeapAlloc(heap, 0, 5000), *b = HeapAlloc(heap, 0, 0x200000);
    EQUAL(RtlUsageHeap(heap, 0, &after), 0);
    EQUAL(after.BytesAllocated - before.BytesAllocated, 5000 + 0x200000);
    CHECK(after.BytesCommitted >= before.BytesCommitted + 0x200000 && after.BytesReserved >= after.BytesCommitted);
    CHECK(after.BytesReservedMaximum >= after.BytesReserved && !after.Entries && after.Length == sizeof after);
    // Inferred.
    after.Length--;
    EQUAL(RtlUsageHeap(heap, 0, &after), ST_LENGTH_MISMATCH);
    after.Length++;
    EQUAL(RtlUsageHeap(heap, 0x10, &after), ST_NOT_SUPPORTED);
    EQUAL(RtlUsageHeap(NULL, 0, &after), ST_INVALID_HANDLE);
    HeapFree(heap, 0, a), HeapFree(heap, 0, b);
    void *more = VirtualAlloc(NULL, 0x10000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    EQUAL(RtlExtendHeap(heap, 0, more, 0x10000), ST_NOT_IMPLEMENTED);
    EQUAL(RtlExtendHeap(NULL, 0, more, 0x10000), ST_INVALID_HANDLE);
    HeapDestroy(heap);
}

static void contents(void) {
    HANDLE heap = HeapCreate(0, 0, 0);
    char *a = HeapAlloc(heap, 0, 5000), *b;
    memset(a, 0x77, 5000);
    HeapFree(heap, 0, a);
    SIZE_T largest = RtlCompactHeap(heap, 0);
    CHECK(largest >= 5000);
    SetLastError(5);
    EQUAL(HeapCompact(heap, 0), largest);
    EQUAL(GetLastError(), 5);
    // A block of that size can come from what is committed.
    a = HeapAlloc(heap, 0, largest);
    CHECK(a != NULL);
    HeapFree(heap, 0, a);

    // Past the start, where the heap links its free blocks.
    a = HeapAlloc(heap, 0, 20000);
    memset(a, 0x77, 20000);
    HeapFree(heap, 0, a);
    EQUAL(RtlZeroHeap(heap, 0), 0);
    int zero = 1;
    for (int i = 16; i < 20000; i++)
        zero &= !a[i];
    CHECK(zero && HeapValidate(heap, 0, NULL));

    // Read-only: its blocks can be read, and written again after. A big one is
    // left as it is.
    a = HeapAlloc(heap, 0, 100), b = HeapAlloc(heap, 0, 0x180000);
    a[0] = 1, b[0x100000] = 2;
    RtlProtectHeap(heap, TRUE);
    MEMORY_BASIC_INFORMATION info;
    VirtualQuery(a, &info, sizeof info);
    EQUAL(info.Protect, PAGE_READONLY);
    VirtualQuery(b + 0x100000, &info, sizeof info);
    EQUAL(info.Protect, PAGE_READWRITE);
    CHECK(a[0] == 1 && b[0x100000] == 2);
    RtlProtectHeap(heap, FALSE);
    VirtualQuery(a, &info, sizeof info);
    EQUAL(info.Protect, PAGE_READWRITE);
    a[0]++, b[0x100000]++;
    CHECK(HeapFree(heap, 0, a) && HeapFree(heap, 0, b));
    HeapDestroy(heap);

    heap = HeapCreate(HEAP_CREATE_ENABLE_EXECUTE, 0, 0);
    RtlProtectHeap(heap, TRUE);
    VirtualQuery(heap, &info, sizeof info);
    EQUAL(info.Protect, PAGE_EXECUTE_READ);
    RtlProtectHeap(heap, FALSE);
    VirtualQuery(heap, &info, sizeof info);
    EQUAL(info.Protect, PAGE_EXECUTE_READWRITE);

    // What minwine's heaps do not have, and say so. Windows keeps a value and
    // flags for this block, and raises an exception for the tags of a heap
    // without any.
    a = HeapAlloc(heap, 0x100, 10);
    void *value = heap;
    ULONG flags = 7;
    int set = RtlSetUserValueHeap(heap, 0, a, heap);
    CHECK(RtlSetUserFlagsHeap(heap, 0, a, 0, 0x200) == set);
    CHECK(RtlGetUserInfoHeap(heap, 0, a, &value, &flags) && value == (set ? heap : NULL));
    CHECK(OR_RAISES(RtlCreateTagHeap(heap, 0, L"p04!", L"one\0two\0") == 0));
    CHECK(OR_RAISES(RtlQueryTagHeap(heap, 0, 1, FALSE, NULL) == NULL));
    HeapDestroy(heap);
}

// The blocks a thread keeps when it frees them (D393) are other threads' only
// after a flush. That is minwine's: Windows gave the other thread none of them
// after it either.
enum { KEPT = 8, KEPT_SIZE = 200 };
static void *kept[KEPT];
static HANDLE turn[2];
static int met[2];
static DWORD WINAPI meets(void *unused) {
    (void)unused;
    for (int round = 0; round < 2; round++) {
        WaitForSingleObject(turn[0], 20000);
        void *p[KEPT];
        for (int i = 0; i < KEPT; i++) {
            p[i] = HeapAlloc(GetProcessHeap(), 0, KEPT_SIZE);
            for (int k = 0; k < KEPT; k++)
                met[round] += p[i] == kept[k];
        }
        // Held to the end: a free one would go to this thread's own.
        SetEvent(turn[1]);
    }
    return 0;
}
static void flushed(void) {
    turn[0] = CreateEventW(NULL, FALSE, FALSE, NULL), turn[1] = CreateEventW(NULL, FALSE, FALSE, NULL);
    HANDLE thread = CreateThread(NULL, 0, meets, NULL, 0, NULL);
    for (int i = 0; i < KEPT; i++)
        kept[i] = HeapAlloc(GetProcessHeap(), 0, KEPT_SIZE);
    for (int i = 0; i < KEPT; i++)
        HeapFree(GetProcessHeap(), 0, kept[i]);
    for (int round = 0; round < 2; round++) {
        if (round)
            RtlFlushHeaps();
        SetEvent(turn[0]);
        EQUAL(WaitForSingleObject(turn[1], 20000), 0);
    }
    EQUAL(met[0], 0);
    CHECK(met[1] == KEPT || !met[1]);
    WaitForSingleObject(thread, 20000);
    CHECK(RtlValidateProcessHeaps());
}

static int first, second;
static BOOLEAN NTAPI holds(void *address, SIZE_T length) {
    first++;
    return address == &first && length == 3;
}
static BOOLEAN NTAPI holds_not(void *address, SIZE_T length) {
    (void)address;
    (void)length;
    second++;
    return FALSE;
}
static void secured(void) {
    EQUAL(RtlFlushSecureMemoryCache(&first, 3), FALSE);
    EQUAL(RtlRegisterSecureMemoryCacheCallback(holds_not), 0);
    EQUAL(RtlRegisterSecureMemoryCacheCallback(holds), 0);
    EQUAL(RtlFlushSecureMemoryCache(&first, 3), TRUE);
    CHECK(first == 1 && second == 1);
    EQUAL(RtlFlushSecureMemoryCache(&first, 4), FALSE);
    EQUAL(RtlDeregisterSecureMemoryCacheCallback(holds), TRUE);
    EQUAL(RtlDeregisterSecureMemoryCacheCallback(holds), FALSE);
    EQUAL(RtlFlushSecureMemoryCache(&first, 3), FALSE);
    CHECK(first == 2 && second == 3);
    EQUAL(RtlDeregisterSecureMemoryCacheCallback(holds_not), TRUE);
}

int main(void) {
    STEP(many());
    STEP(all());
    STEP(contents());
    STEP(of_older_versions());
    STEP(flushed());
    STEP(secured());

    // No event is a critical section's here.
    HANDLE event = CreateEventW(NULL, FALSE, FALSE, NULL);
    CHECK(IMPORT(RtlQueryCriticalSectionOwner) && !RtlQueryCriticalSectionOwner(event, FALSE));
    ULONG flags = RtlGetNtGlobalFlags();
#ifdef _WIN64
    char *peb = (char *)__readgsqword(0x60);
#else
    char *peb = (char *)__readfsdword(0x30);
#endif
    CHECK(RtlEnableEarlyCriticalSectionEventCreation() == peb);
    EQUAL(RtlGetNtGlobalFlags(), flags | 0x10000000);

#ifdef _WIN64
    char from[100], to[100];
    for (int i = 0; i < 100; i++)
        from[i] = (char)(i * 3);
    RtlFillMemoryNonTemporal(to, 100, 0x5A);
    CHECK(to[0] == 0x5A && to[99] == 0x5A);
    RtlCopyMemoryNonTemporal(to + 3, from + 1, 91);
    CHECK(to[2] == 0x5A && !memcmp(to + 3, from + 1, 91) && to[94] == 0x5A);
#endif
    return checked();
}
