// level: crt
// link: ntdll
// cflags: -fms-extensions
// ntdll's tables where Wine lacks them or differs from phnt or the rules of
// D1275 and D1276 (oracle = no): integer atoms, handle tables on the heap,
// resource conversions and failed waits, dynamic hash tables, memory zones
// and block lookasides. Self-checking.
//
// Native run 52106714478 (D1416) corrected the size of handle tables and who
// goes first when a resource is released. It ended at the first call with a
// context that was not cleared, so what follows it is D1275's and D1276's yet:
// the entries of hash tables, zones and lookasides.

#include "m11_b_p03.h"

NT(NTSTATUS) RtlCreateAtomTable(ULONG, void **);
NT(NTSTATUS) RtlDestroyAtomTable(void *);
NT(NTSTATUS) RtlAddAtomToAtomTable(void *, const WCHAR *, USHORT *);
NT(NTSTATUS) RtlLookupAtomInAtomTable(void *, const WCHAR *, USHORT *);
NT(NTSTATUS) RtlQueryAtomInAtomTable(void *, USHORT, ULONG *, ULONG *, WCHAR *, ULONG *);
NT(BOOLEAN) RtlGetIntegerAtom(const WCHAR *, USHORT *);
NT(void) RtlInitializeHandleTable(ULONG, ULONG, HandleTable *);
NT(NTSTATUS) RtlDestroyHandleTable(HandleTable *);
NT(void *) RtlAllocateHandle(HandleTable *, ULONG *);
NT(BOOLEAN) RtlFreeHandle(HandleTable *, void *);
NT(BOOLEAN) RtlIsValidIndexHandle(HandleTable *, ULONG, void **);
NT(void) RtlInitializeResource(Resource *);
NT(void) RtlDeleteResource(Resource *);
NT(BOOLEAN) RtlAcquireResourceShared(Resource *, BOOLEAN);
NT(BOOLEAN) RtlAcquireResourceExclusive(Resource *, BOOLEAN);
NT(void) RtlReleaseResource(Resource *);
NT(void) RtlConvertSharedToExclusive(Resource *);
NT(void) RtlConvertExclusiveToShared(Resource *);
NT(void) RtlDumpResource(Resource *);
NT(BOOLEAN) RtlCreateHashTable(HashTable **, ULONG, ULONG);
NT(BOOLEAN) RtlCreateHashTableEx(HashTable **, ULONG, ULONG, ULONG);
NT(ULONG) RtlDeleteHashTable(HashTable *);
NT(BOOLEAN) RtlInsertEntryHashTable(HashTable *, HashEntry *, ULONG_PTR, HashContext *);
NT(BOOLEAN) RtlRemoveEntryHashTable(HashTable *, HashEntry *, HashContext *);
NT(HashEntry *) RtlLookupEntryHashTable(HashTable *, ULONG_PTR, HashContext *);
NT(HashEntry *) RtlGetNextEntryHashTable(HashTable *, HashContext *);
NT(BOOLEAN) RtlInitEnumerationHashTable(HashTable *, HashEnumerator *);
NT(HashEntry *) RtlEnumerateEntryHashTable(HashTable *, HashEnumerator *);
NT(void) RtlEndEnumerationHashTable(HashTable *, HashEnumerator *);
NT(BOOLEAN) RtlInitWeakEnumerationHashTable(HashTable *, HashEnumerator *);
NT(HashEntry *) RtlWeaklyEnumerateEntryHashTable(HashTable *, HashEnumerator *);
NT(void) RtlEndWeakEnumerationHashTable(HashTable *, HashEnumerator *);
NT(BOOLEAN) RtlInitStrongEnumerationHashTable(HashTable *, HashEnumerator *);
NT(HashEntry *) RtlStronglyEnumerateEntryHashTable(HashTable *, HashEnumerator *);
NT(void) RtlEndStrongEnumerationHashTable(HashTable *, HashEnumerator *);
NT(BOOLEAN) RtlExpandHashTable(HashTable *);
NT(BOOLEAN) RtlContractHashTable(HashTable *);
NT(NTSTATUS) RtlCreateMemoryZone(Zone **, SIZE_T, ULONG);
NT(NTSTATUS) RtlDestroyMemoryZone(Zone *);
NT(NTSTATUS) RtlAllocateMemoryZone(Zone *, SIZE_T, void **);
NT(NTSTATUS) RtlExtendMemoryZone(Zone *, SIZE_T);
NT(NTSTATUS) RtlResetMemoryZone(Zone *);
NT(NTSTATUS) RtlLockMemoryZone(Zone *);
NT(NTSTATUS) RtlUnlockMemoryZone(Zone *);
NT(NTSTATUS) RtlCreateMemoryBlockLookaside(void **, ULONG, SIZE_T, SIZE_T, SIZE_T);
NT(NTSTATUS) RtlDestroyMemoryBlockLookaside(void *);
NT(NTSTATUS) RtlAllocateMemoryBlockLookaside(void *, SIZE_T, void **);
NT(NTSTATUS) RtlFreeMemoryBlockLookaside(void *, void *);
NT(NTSTATUS) RtlExtendMemoryBlockLookaside(void *, SIZE_T);
NT(NTSTATUS) RtlResetMemoryBlockLookaside(void *);
NT(NTSTATUS) RtlLockMemoryBlockLookaside(void *);
NT(NTSTATUS) RtlUnlockMemoryBlockLookaside(void *);

#define INVALID ((NTSTATUS)0xC000000D)
#define NO_RESOURCES ((NTSTATUS)0xC000009A)
#define BIG sizeof(void *) == 8

static int integer(const WCHAR *name, BOOLEAN want, USHORT value) {
    USHORT a = 0x1234;
    return RtlGetIntegerAtom(name, &a) == want && a == value && OR_RAISES(RtlGetIntegerAtom(name, NULL) == want);
}

static void atoms(void) {
    check("integer atom", integer((WCHAR *)5, TRUE, 5));
    check("integer atom, text", integer(L"#2718", TRUE, 2718));
    check("integer atom, out of range", integer(L"#0", TRUE, 0xC000) && integer(L"#49152", TRUE, 0xC000));
    check("integer atom, name", integer(L"2718", FALSE, 0x1234) && integer(L"#27k", FALSE, 0x1234));
    void *t = NULL;
    USHORT a = 0x1234;
    RtlCreateAtomTable(3, &t);
    check("string atom as a pointer",
          OR_RAISES(RtlAddAtomToAtomTable(t, (WCHAR *)0xC000, &a) == (NTSTATUS)0xC0000005 && a == 0x1234));
    // Run r1's: a name too long is not found, and a room for no character is
    // too small and keeps its size.
    WCHAR longest[257] = {0}, back[8];
    for (int i = 0; i < 256; i++)
        longest[i] = L'k';
    check("256 characters", RtlAddAtomToAtomTable(t, longest, &a) == INVALID &&
                                RtlLookupAtomInAtomTable(t, longest, &a) == (NTSTATUS)0xC0000034 && a == 0x1234);
    check("a name", !RtlAddAtomToAtomTable(t, L"atom 0", &a) && a == 0xC000);
    for (ULONG room = 2; room < 4; room++) {
        ULONG size = room;
        check("room for no character", RtlQueryAtomInAtomTable(t, a, NULL, NULL, back, &size) == (NTSTATUS)0xC0000023 &&
                                           size == room);
    }
    // Windows wants the pointers to the name and its size, and a table to
    // destroy.
    check("add, no table", OR_RAISES(RtlAddAtomToAtomTable(NULL, L"a", NULL) == INVALID));
    int added = 0, last = 0;
    for (int i = 0; i < 0x4000; i++) {
        WCHAR name[20];
        swprintf(name, 20, L"atom %d", i);
        added += !RtlAddAtomToAtomTable(t, name, &a) && a == 0xC000 + i;
    }
    last = RtlAddAtomToAtomTable(t, L"one more", &a);
    check("every string atom", added == 0x4000 && last == (NTSTATUS)0xC0000017);
    check("destroy", !RtlDestroyAtomTable(t));
}

static void handles(void) {
    HandleTable t;
    ULONG index = 0;
    int n = 0, ok = 1;
    void *h;
    RtlInitializeHandleTable(20, 24 | 0x80000000, &t);
    check("heap handle table", t.HeapAllocated == 1 && t.SizeOfHandleTableEntry == 24);
    while ((h = RtlAllocateHandle(&t, &index))) {
        ok &= index == (ULONG)n && *(void **)h == NULL;
        *(ULONG *)h = 1;
        ((ULONG *)h)[5] = n++;
    }
    // It grows by 8, and stops once it has as many as it was asked for.
    check("heap handle table, full", n == 24 && ok);
    for (int i = 0; i < 20; i++)
        ok &= RtlIsValidIndexHandle(&t, i, &h) && ((ULONG *)h)[5] == (ULONG)i;
    check("heap handle table, moved entries", ok);
    h = &t;
    check("heap handle table, no such index", !RtlIsValidIndexHandle(&t, 24, &h) && h == &t);
    void *seventh, *third;
    ok = RtlIsValidIndexHandle(&t, 7, &seventh) && RtlIsValidIndexHandle(&t, 3, &third);
    ok &= RtlFreeHandle(&t, seventh) && RtlFreeHandle(&t, third);
    ok &= !RtlIsValidIndexHandle(&t, 7, &h) && !RtlIsValidIndexHandle(&t, 3, &h);
    check("heap handle table, free", ok);
    // The entry freed last comes first, and cleared.
    for (int i = 3; i <= 7; i += 4) {
        h = RtlAllocateHandle(&t, &index);
        ok &= index == (ULONG)i && h == (i == 3 ? third : seventh) && !((ULONG *)h)[5];
        *(ULONG *)h = 1;
    }
    check("heap handle table, reuse", ok && !RtlAllocateHandle(&t, &index));
    check("heap handle table, destroy", !RtlDestroyHandleTable(&t));
    RtlInitializeHandleTable(5, 1024, &t);
    for (n = 0, ok = 1; (h = RtlAllocateHandle(&t, NULL)); n++)
        ok &= *(void **)h == NULL;
    // To the end of the last page; that it is this many is inferred.
    check("handle table, more than the most", n > 5 && ok);
    if (n != 8) printf("it has %d\n", n);
    RtlDestroyHandleTable(&t);
    RtlInitializeHandleTable(5, 1024, &t);
    check("handle table, destroy unused", !RtlDestroyHandleTable(&t));
}

static Resource res;
static volatile LONG sequence, reader_at, writer_at;

static DWORD WINAPI reader(void *arg) {
    RtlAcquireResourceShared(&res, TRUE);
    reader_at = InterlockedIncrement(&sequence);
    RtlReleaseResource(&res);
    return 0;
}

static DWORD WINAPI writer(void *arg) {
    RtlAcquireResourceExclusive(&res, TRUE);
    writer_at = InterlockedIncrement(&sequence);
    RtlReleaseResource(&res);
    return 0;
}

static DWORD WINAPI upgrader(void *arg) {
    RtlAcquireResourceShared(&res, TRUE);
    SetEvent(arg);
    RtlConvertSharedToExclusive(&res);
    writer_at = InterlockedIncrement(&sequence);
    RtlConvertExclusiveToShared(&res);
    RtlReleaseResource(&res);
    return 0;
}

static void until_waiting(ULONG n) {
    while (res.NumberOfWaitingShared + res.NumberOfWaitingExclusive != n)
        Sleep(1);
}

static void join(HANDLE t) {
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
}

static void resources(void) {
    check("resource size", sizeof res == (BIG ? 96 : 56));
    RtlInitializeResource(&res);
    RtlAcquireResourceShared(&res, TRUE);
    RtlConvertSharedToExclusive(&res);
    check("shared to exclusive", res.NumberOfActive == -1 &&
                                     res.ExclusiveOwnerThread == (HANDLE)(ULONG_PTR)GetCurrentThreadId());
    check("owner takes it shared", RtlAcquireResourceShared(&res, FALSE) && res.NumberOfActive == -2);
    HANDLE r = CreateThread(NULL, 0, reader, NULL, 0, NULL);
    until_waiting(1);
    HANDLE w = CreateThread(NULL, 0, writer, NULL, 0, NULL);
    until_waiting(2);
    check("one of each waits", res.NumberOfWaitingShared == 1 && res.NumberOfWaitingExclusive == 1);
    RtlDumpResource(&res); // For a debugger: nothing to see here.
    RtlReleaseResource(&res);
    check("still held", !sequence);
    RtlReleaseResource(&res);
    join(r);
    join(w);
    check("the reader goes first", reader_at == 1 && writer_at == 2);
    sequence = 0;
    RtlAcquireResourceExclusive(&res, TRUE);
    r = CreateThread(NULL, 0, reader, NULL, 0, NULL);
    until_waiting(1);
    RtlConvertExclusiveToShared(&res);
    join(r);
    check("exclusive to shared lets readers in", reader_at == 1 && res.NumberOfActive == 1);
    HANDLE ready = CreateEventW(NULL, FALSE, FALSE, NULL);
    w = CreateThread(NULL, 0, upgrader, ready, 0, NULL);
    WaitForSingleObject(ready, INFINITE);
    until_waiting(1);
    check("an upgrade waits for the other reader", writer_at == 2 && sequence == 1);
    RtlReleaseResource(&res);
    join(w);
    check("and gets it", writer_at == 2 && res.NumberOfActive == 0 && !res.ExclusiveOwnerThread);
    CloseHandle(ready);
    RtlDeleteResource(&res);
}

static Resource broken;
static volatile DWORD raised_there;

static LONG CALLBACK on_raise(EXCEPTION_POINTERS *e) {
    raised_there = e->ExceptionRecord->ExceptionCode;
    ExitThread(7);
}

static DWORD WINAPI waiter(void *exclusive) {
    if (exclusive)
        RtlAcquireResourceExclusive(&broken, TRUE);
    else
        RtlAcquireResourceShared(&broken, TRUE);
    return 0;
}

// A wait on a semaphore somebody closed raises its status (inferred, D1276).
static void failed_waits(void) {
    for (int exclusive = 0; exclusive < 2; exclusive++) {
        DWORD code = 0;
        RtlInitializeResource(&broken);
        RtlAcquireResourceExclusive(&broken, TRUE);
        CloseHandle(exclusive ? broken.ExclusiveSemaphore : broken.SharedSemaphore);
        if (exclusive)
            broken.ExclusiveSemaphore = NULL;
        else
            broken.SharedSemaphore = NULL;
        raised_there = 0;
        void *handler = AddVectoredExceptionHandler(1, on_raise);
        HANDLE t = CreateThread(NULL, 0, waiter, (void *)(ULONG_PTR)exclusive, 0, NULL);
        int ended = WaitForSingleObject(t, 20000) == WAIT_OBJECT_0;
        GetExitCodeThread(t, &code);
        RemoveVectoredExceptionHandler(handler);
        CloseHandle(t);
        check(exclusive ? "exclusive, a failed wait raises" : "shared, a failed wait raises",
              ended && code == 7 && raised_there == 0xC0000008);
    }
}

typedef struct {
    HashEntry link;
    int value, seen;
} Item;
#define ITEMS 3000
static Item items[ITEMS];

static void hash_tables(void) {
    HashTable own, *t = &own, *u = NULL;
    HashContext c = {0};
    HashEnumerator e, f;
    HashEntry *h;
    int ok;
    check("hash structure sizes", sizeof own == (BIG ? 40 : 36) && sizeof e == (BIG ? 40 : 20));
    check("create in place", RtlCreateHashTable(&t, 0, 0) && t == &own && own.TableSize == 128 && !own.Flags);
    check("create", RtlCreateHashTableEx(&u, 1024, 6, 0) && u && u->TableSize == 1024 && u->Shift == 6 &&
                        u->DivisorMask == 1023 && !u->Pivot && u->Flags == 1);
    HashTable *none = NULL;
    check("create, bad size", !RtlCreateHashTableEx(&none, 100, 0, 0) && !RtlCreateHashTableEx(&none, 64, 0, 0) &&
                                  !RtlCreateHashTableEx(&none, 0x1000000, 0, 0) && !none);
    // Every signature three times.
    ok = 1;
    for (int i = 0; i < ITEMS; i++) {
        items[i].value = i % (ITEMS / 3);
        ok &= RtlInsertEntryHashTable(t, &items[i].link, (ULONG_PTR)items[i].value * 7 + 1, i & 1 ? &c : NULL);
        ok &= items[i].link.Signature == (ULONG_PTR)items[i].value * 7 + 1;
        if (i % 3 == 0)
            ok &= RtlExpandHashTable(t);
    }
    check("insert and expand", ok && own.NumEntries == ITEMS && own.TableSize == 1128);
    ok = 1;
    for (int i = 0; i < ITEMS / 3; i++) {
        int n = 0;
        for (h = RtlLookupEntryHashTable(t, i * 7 + 1, &c); h; h = RtlGetNextEntryHashTable(t, &c)) {
            Item *it = (Item *)h;
            ok &= it->value == i && !it->seen;
            it->seen = 1;
            n++;
        }
        ok &= n == 3;
    }
    check("lookup and get next", ok);
    // Back to 128 buckets, and up again.
    ok = 1;
    for (int i = 0; i < 1000; i++)
        ok &= RtlContractHashTable(t) && own.TableSize == 1127u - i && own.NumEntries == ITEMS;
    ok &= !RtlContractHashTable(t) && own.TableSize == 128 && own.DivisorMask == 127 && !own.Pivot;
    for (int i = 0; i < ITEMS / 3; i++) {
        int n = 0;
        for (h = RtlLookupEntryHashTable(t, i * 7 + 1, &c); h; h = RtlGetNextEntryHashTable(t, &c))
            n += ((Item *)h)->value == i;
        ok &= n == 3;
    }
    for (int i = 0; i < 300; i++)
        ok &= RtlExpandHashTable(t);
    check("contract", ok && own.TableSize == 428);
    c.Signature = 0;
    check("lookup, none", !RtlLookupEntryHashTable(t, 3, &c) && !RtlLookupEntryHashTable(t, 3, NULL));
    int n = 0;
    ok = RtlInitStrongEnumerationHashTable(t, &e) && own.NumEnumerators == 0;
    while ((h = RtlStronglyEnumerateEntryHashTable(t, &e)))
        n += ((Item *)h)->seen;
    RtlEndStrongEnumerationHashTable(t, &e);
    check("strong enumeration", ok && n == ITEMS);
    n = 0;
    ok = RtlInitWeakEnumerationHashTable(t, &e) && own.NumEnumerators == 1;
    while ((h = RtlWeaklyEnumerateEntryHashTable(t, &e)))
        n += ((Item *)h)->seen;
    ok &= !RtlExpandHashTable(t) && !RtlContractHashTable(t);
    RtlEndWeakEnumerationHashTable(t, &e);
    check("weak enumeration", ok && n == ITEMS && own.NumEnumerators == 0);
    n = 0;
    ok = RtlInitEnumerationHashTable(t, &e) && RtlInitEnumerationHashTable(t, &f) && own.NumEnumerators == 2;
    while ((h = RtlEnumerateEntryHashTable(t, &e))) {
        ok &= RtlEnumerateEntryHashTable(t, &f) == h && RtlRemoveEntryHashTable(t, h, n & 1 ? &c : NULL);
        n++;
    }
    RtlEndEnumerationHashTable(t, &e);
    RtlEndEnumerationHashTable(t, &f);
    check("enumeration that removes", ok && n == ITEMS && !own.NumEntries && !own.NonEmptyBuckets);
    RtlInsertEntryHashTable(u, &items[0].link, 0, NULL);
    check("a signature of zero", RtlLookupEntryHashTable(u, 0, NULL) == &items[0].link && items[0].link.Signature);
    RtlRemoveEntryHashTable(u, &items[0].link, NULL);
    check("delete", RtlDeleteHashTable(t) && RtlDeleteHashTable(u));
}

static void zones(void) {
    Zone *z = NULL;
    void *p, *q, *first;
    check("zone size", sizeof *z == (BIG ? 56 : 28));
    check("zone, bad arguments", RtlCreateMemoryZone(&z, 0, 0) == INVALID && RtlCreateMemoryZone(&z, 1, 1) == INVALID);
    check("zone", !RtlCreateMemoryZone(&z, 5000, 0) && !z->Segment.NextSegment && !z->LockCount &&
                      z->FirstSegment == &z->Segment &&
                      (char *)z->Segment.Limit - (char *)z->Segment.Next >= 5000 && !(z->Segment.Size & 0xFFF));
    int ok = !RtlAllocateMemoryZone(z, 5000, &first);
    memset(first, 0xAA, 5000);
    p = &z;
    ok &= RtlAllocateMemoryZone(z, 0, &p) == INVALID && !p;
    p = &z;
    ok &= RtlAllocateMemoryZone(z, 0x10000, &p) == NO_RESOURCES && !p;
    check("zone, allocate", ok);
    check("zone, extend", RtlExtendMemoryZone(z, 0) == INVALID && !RtlExtendMemoryZone(z, 0x10000) &&
                              z->FirstSegment->NextSegment == &z->Segment && !RtlAllocateMemoryZone(z, 0x10000, &p));
    memset(p, 0xBB, 0x10000);
    check("zone, lock", !RtlLockMemoryZone(z) && z->LockCount == 1 && !RtlLockMemoryZone(z) && z->LockCount == 2 &&
                            !RtlUnlockMemoryZone(z) && !RtlUnlockMemoryZone(z) && !z->LockCount);
    check("zone, reset", !RtlResetMemoryZone(z) && !RtlAllocateMemoryZone(z, 0x10000, &q) && q == p &&
                             !RtlAllocateMemoryZone(z, 5000, &q) && q == first);
    check("zone, destroy", !RtlDestroyMemoryZone(z));

    void *l = NULL, *b[8];
    check("lookaside, bad arguments",
          RtlCreateMemoryBlockLookaside(&l, 1, 1, 1, 1) == INVALID &&
              RtlCreateMemoryBlockLookaside(&l, 0, 0, 1, 1) == INVALID &&
              RtlCreateMemoryBlockLookaside(&l, 0, 1, 0, 1) == INVALID &&
              RtlCreateMemoryBlockLookaside(&l, 0, 1, 2, 1) == INVALID && !l);
    check("lookaside", !RtlCreateMemoryBlockLookaside(&l, 0, 0x4000, 32, 1000) && l);
    ok = 1;
    for (int i = 0; i < 8; i++) {
        ok &= !RtlAllocateMemoryBlockLookaside(l, 8u << i, &b[i]) && !((ULONG_PTR)b[i] % (2 * sizeof(void *)));
        memset(b[i], i, 8u << i);
    }
    for (int i = 0; i < 8; i++)
        for (int j = 0; j < 8 << i; j++)
            ok &= ((char *)b[i])[j] == i;
    check("lookaside, allocate", ok);
    p = &l;
    check("lookaside, too large", RtlAllocateMemoryBlockLookaside(l, 1025, &p) == INVALID && p == &l);
    check("lookaside, free and reuse", !RtlFreeMemoryBlockLookaside(l, b[5]) &&
                                           !RtlAllocateMemoryBlockLookaside(l, 200, &p) && p == b[5]);
    int n = 0;
    while (!RtlAllocateMemoryBlockLookaside(l, 1000, &p) && n < 100)
        n++;
    check("lookaside, exhausted", n >= 13 && n < 100);
    check("lookaside, extend", !RtlExtendMemoryBlockLookaside(l, 0x1000) && RtlExtendMemoryBlockLookaside(l, 0) &&
                                   !RtlAllocateMemoryBlockLookaside(l, 1000, &p));
    check("lookaside, lock", !RtlLockMemoryBlockLookaside(l) && !RtlUnlockMemoryBlockLookaside(l));
    check("lookaside, reset", !RtlResetMemoryBlockLookaside(l) && !RtlAllocateMemoryBlockLookaside(l, 1000, &p));
    check("lookaside, destroy", !RtlDestroyMemoryBlockLookaside(l));
}

int main(void) {
    STEP(atoms());
    STEP(handles());
    STEP(resources());
    STEP(failed_waits());
    STEP(hash_tables());
    STEP(zones());
    return finish();
}
