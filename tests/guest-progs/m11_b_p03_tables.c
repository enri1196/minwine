// level: crt
// link: ntdll
// ntdll's private atom tables, handle tables and reader/writer resources
// (D1165), as far as Wine has them and agrees with the rules there.

#include "m11_b_p03.h"

NT(NTSTATUS) RtlCreateAtomTable(ULONG, void **);
NT(NTSTATUS) RtlDestroyAtomTable(void *);
NT(NTSTATUS) RtlEmptyAtomTable(void *, BOOLEAN);
NT(NTSTATUS) RtlAddAtomToAtomTable(void *, const WCHAR *, USHORT *);
NT(NTSTATUS) RtlLookupAtomInAtomTable(void *, const WCHAR *, USHORT *);
NT(NTSTATUS) RtlDeleteAtomFromAtomTable(void *, USHORT);
NT(NTSTATUS) RtlPinAtomInAtomTable(void *, USHORT);
NT(NTSTATUS) RtlQueryAtomInAtomTable(void *, USHORT, ULONG *, ULONG *, WCHAR *, ULONG *);
NT(void) RtlInitializeHandleTable(ULONG, ULONG, HandleTable *);
NT(NTSTATUS) RtlDestroyHandleTable(HandleTable *);
NT(void *) RtlAllocateHandle(HandleTable *, ULONG *);
NT(BOOLEAN) RtlFreeHandle(HandleTable *, void *);
NT(BOOLEAN) RtlIsValidHandle(HandleTable *, void *);
NT(BOOLEAN) RtlIsValidIndexHandle(HandleTable *, ULONG, void **);
NT(void) RtlInitializeResource(Resource *);
NT(void) RtlDeleteResource(Resource *);
NT(BOOLEAN) RtlAcquireResourceShared(Resource *, BOOLEAN);
NT(BOOLEAN) RtlAcquireResourceExclusive(Resource *, BOOLEAN);
NT(void) RtlReleaseResource(Resource *);

static void *atoms;

static void add(const char *what, const WCHAR *name) {
    USHORT a = 0x1234, l = 0x1234;
    NTSTATUS added = RtlAddAtomToAtomTable(atoms, name, &a);
    NTSTATUS found = RtlLookupAtomInAtomTable(atoms, name, &l);
    printf("%s: add %08lx %04x, lookup %08lx %04x\n", what, added, a, found, l);
}

static void query(USHORT atom, ULONG room) {
    ULONG usage = 77, flags = 77, len = room;
    WCHAR name[300];
    memset(name, 0x55, sizeof name);
    NTSTATUS s = RtlQueryAtomInAtomTable(atoms, atom, &usage, &flags, name, &len);
    printf("query %04x, %lu bytes: %08lx", atom, room, s);
    if (!s)
        printf(" usage %lu flags %lx length %lu name '%.20ls'", usage, flags, len, name);
    else if (s == (NTSTATUS)0xC0000023)
        printf(" length %lu", len);
    printf("\n");
}

static void atom_tables(void) {
    static WCHAR longest[257], digits[320];
    void *same;
    printf("create: %08lx\n", RtlCreateAtomTable(0, &atoms));
    same = atoms;
    printf("create again: %08lx, same: %d\n", RtlCreateAtomTable(0, &same), same == atoms);
    printf("signature: %.4s\n", (char *)atoms);
    add("first", L"Oder");
    add("case", L"oDER");
    add("second", L"Neisse");
    add("number", L"#806");
    add("zeroes", L"#0031415");
    add("zero", L"#0");
    add("too high", L"#49152");
    add("hash", L"#");
    add("digits and more", L"#64k");
    add("a sign", L"#+35");
    add("empty", L"");
    add("integer", (WCHAR *)(ULONG_PTR)0xBFFF);
    add("null", NULL);
    for (int i = 0; i < 256; i++)
        longest[i] = L'k' + i % 7;
    add("256 characters", longest);
    longest[255] = 0;
    add("255 characters", longest);
    digits[0] = L'#';
    for (int i = 1; i < 310; i++)
        digits[i] = L'0';
    digits[310] = L'7';
    add("311 characters of a number", digits);
    for (ULONG room = 0; room <= 12; room += 2)
        query(0xC000, room);
    query(0xC000, 100);
    query(806, 100);
    query(0, 100);
    query(0xCFFF, 100);
    ULONG usage = 0;
    printf("no name: %08lx", RtlQueryAtomInAtomTable(atoms, 0xC000, &usage, NULL, NULL, NULL));
    printf(" %lu\n", usage);
    printf("delete: %08lx %08lx %08lx\n", RtlDeleteAtomFromAtomTable(atoms, 0xC000),
           RtlDeleteAtomFromAtomTable(atoms, 0xC000), RtlDeleteAtomFromAtomTable(atoms, 0xC000));
    printf("delete integer: %08lx, zero: %08lx\n", RtlDeleteAtomFromAtomTable(atoms, 5),
           RtlDeleteAtomFromAtomTable(atoms, 0));
    printf("pin: %08lx %08lx\n", RtlPinAtomInAtomTable(atoms, 0xC001), RtlPinAtomInAtomTable(atoms, 5));
    query(0xC001, 100);
    printf("delete pinned: %08lx\n", RtlDeleteAtomFromAtomTable(atoms, 0xC001));
    printf("empty: %08lx\n", RtlEmptyAtomTable(atoms, FALSE));
    query(0xC001, 100);
    query(0xC002, 100);
    printf("empty all: %08lx\n", RtlEmptyAtomTable(atoms, TRUE));
    query(0xC001, 100);
    // Many.
    int added = 0, same_name = 0, status = 0;
    for (int i = 0; i < 2000; i++) {
        WCHAR name[20];
        USHORT a = 0;
        swprintf(name, 20, L"atom %d", i);
        status = RtlAddAtomToAtomTable(atoms, name, &a);
        added += status == 0 && a >= 0xC000;
    }
    for (int i = 0; i < 2000; i++) {
        WCHAR name[20], back[20];
        USHORT a = 0;
        ULONG len = sizeof back;
        swprintf(name, 20, L"ATOM %d", i);
        same_name += !RtlLookupAtomInAtomTable(atoms, name, &a) &&
                     !RtlQueryAtomInAtomTable(atoms, a, NULL, NULL, back, &len) && !_wcsicmp(name, back);
    }
    printf("added %s, found %s\n", added == 2000 ? "all" : "not all", same_name == 2000 ? "all" : "not all");
    printf("destroy: %08lx\n", RtlDestroyAtomTable(atoms));
    printf("null table: %08lx %08lx\n", RtlDestroyAtomTable(NULL), RtlAddAtomToAtomTable(NULL, L"a", NULL));
}

// The strides are powers of two.
typedef union {
    ULONG_PTR next;
    ULONG value[4];
} Entry;

static void handle_tables(void) {
    static HandleTable t;
    static Entry *e[1000];
    ULONG index, wrong = 0, dirty = 0;
    memset(&t, 0xA5, sizeof t);
    RtlInitializeHandleTable(1500, sizeof(Entry), &t);
    printf("table: %lu handles, size ok: %d, nothing yet: %d\n", t.MaximumNumberOfHandles,
           t.SizeOfHandleTableEntry == sizeof(Entry),
           !t.FreeHandles && !t.CommittedHandles && !t.UnCommittedHandles && !t.MaxReservedHandles);
    int n = 0;
    for (; n < 1000; n++) {
        if (!(e[n] = RtlAllocateHandle(&t, &index)))
            break;
        wrong += index != (ULONG)n || (n && e[n] != e[n - 1] + 1);
        dirty += RtlIsValidHandle(&t, e[n]);
        *(ULONG *)e[n] = 1;
        e[n]->value[3] = n;
        dirty += !RtlIsValidHandle(&t, e[n]);
    }
    printf("allocated all that were asked for: %d, wrong %lu, dirty %lu\n", n == 1000, wrong, dirty);
    void *h = NULL;
    printf("index 999: %d, same: %d\n", RtlIsValidIndexHandle(&t, 999, &h), h == e[999]);
    printf("null: %d, inside: %d\n", RtlIsValidHandle(&t, NULL), RtlIsValidHandle(&t, (char *)e[5] + 1));
    printf("free: %d %d\n", RtlFreeHandle(&t, e[7]), RtlFreeHandle(&t, e[9]));
    printf("valid: %d %d, cleared: %d\n", RtlIsValidHandle(&t, e[7]), RtlIsValidIndexHandle(&t, 9, &h),
           e[9]->value[3] == 0);
    void *a = RtlAllocateHandle(&t, &index);
    printf("again: last freed %d, index %lu\n", a == e[9], index);
    a = RtlAllocateHandle(&t, NULL);
    printf("then the one before: %d\n", a == e[7]);
    printf("destroy: %08lx\n", RtlDestroyHandleTable(&t));
}

static Resource res;
static volatile LONG inside, writers, errors;

static DWORD WINAPI try_both(void *arg) {
    BOOLEAN shared = RtlAcquireResourceShared(&res, FALSE);
    if (shared)
        RtlReleaseResource(&res);
    BOOLEAN exclusive = RtlAcquireResourceExclusive(&res, FALSE);
    if (exclusive)
        RtlReleaseResource(&res);
    return shared | exclusive << 1;
}

static void others(const char *what) {
    DWORD code = 99;
    HANDLE t = CreateThread(NULL, 0, try_both, NULL, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    printf("%s: active %ld, others get shared %lu, exclusive %lu\n", what, res.NumberOfActive, code & 1, code >> 1);
}

static DWORD WINAPI worker(void *arg) {
    int seed = (int)(ULONG_PTR)arg;
    for (int i = 0; i < 400; i++) {
        if ((i + seed) % 4 == 0) {
            RtlAcquireResourceExclusive(&res, TRUE);
            if (InterlockedIncrement(&writers) != 1 || inside)
                InterlockedIncrement(&errors);
            if (i % 8 == 0)
                Sleep(0);
            InterlockedDecrement(&writers);
        } else {
            RtlAcquireResourceShared(&res, TRUE);
            InterlockedIncrement(&inside);
            if (writers)
                InterlockedIncrement(&errors);
            InterlockedDecrement(&inside);
        }
        RtlReleaseResource(&res);
    }
    return 0;
}

static void resources(void) {
    RtlInitializeResource(&res);
    others("free");
    printf("shared: %d %d\n", RtlAcquireResourceShared(&res, TRUE), RtlAcquireResourceShared(&res, FALSE));
    others("shared twice");
    printf("exclusive as well: %d\n", RtlAcquireResourceExclusive(&res, FALSE));
    RtlReleaseResource(&res);
    RtlReleaseResource(&res);
    printf("exclusive: %d %d\n", RtlAcquireResourceExclusive(&res, FALSE), RtlAcquireResourceExclusive(&res, TRUE));
    printf("owner: %d\n", res.ExclusiveOwnerThread == (HANDLE)(ULONG_PTR)GetCurrentThreadId());
    others("exclusive twice");
    RtlReleaseResource(&res);
    others("once");
    RtlReleaseResource(&res);
    others("free");
    HANDLE t[8];
    for (int i = 0; i < 8; i++)
        t[i] = CreateThread(NULL, 0, worker, (void *)(ULONG_PTR)i, 0, NULL);
    printf("threads done: %lu, errors %ld\n", WaitForMultipleObjects(8, t, TRUE, 30000), errors);
    for (int i = 0; i < 8; i++)
        CloseHandle(t[i]);
    printf("active %ld, waiting %lu %lu\n", res.NumberOfActive, res.NumberOfWaitingShared,
           res.NumberOfWaitingExclusive);
    RtlDeleteResource(&res);
}

int main(void) {
    atom_tables();
    handle_tables();
    resources();
    return 0;
}
