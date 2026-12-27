// level: crt
// cflags: -fms-extensions -D_WIN32_WINNT=0x0A00 -Wno-format
//
// Observation only (M11): what ntdll does where D1271 to D1277, D1283, D1300
// and D1301 infer, or know it from Wine alone. It checks nothing.
//
// The questions, the ones a wrong answer hurts most first:
//   args        (32-bit) how many bytes of arguments functions take whose
//               prototype is in no Microsoft source, or on which phnt and the
//               toolchain's library disagree
//   heap        sizes next to the largest; is HEAP_GENERATE_EXCEPTIONS kept?
//   avl-ex      does RtlDeleteElementGenericTableAvlEx take a node or a key?
//   trees       what the AVL and red-black insertions return; how a tree with
//               encoded links keeps them
//   crc, random the polynomials of RtlCrc32 and RtlCrc64, RtlUniform's numbers
//   lznt1, compress  what MS-XCA leaves open: text that does not fit, short
//               chunks before others, signatures, engine bits, sizes
//   resource    do readers pass a writer that waits?
//   crt-*       ntdll's own C runtime: classes above 0x7F, comparisons, other
//               scripts' digits, overflow, floating point in printf and scanf,
//               who writes _errno
//   atoms       integer atoms, names cut to a buffer
//   address, short-names, time  text of addresses, 8.3 names from the fifth
//               collision on, cutover times
#include "m11_waves.h"

typedef LONG ST;

// ---------------------------------------------------------------- arguments

#ifdef __i386__
static const char *const unknown[] = {
    // phnt and the toolchain's library disagree (D1277).
    "nLdrSetAppCompatDllRedirectionCallback", "nLdrAddLoadAsDataTable", "nRtlQueryCriticalSectionOwner", "nLdrInitShimEngineDynamic",
    "nRtlGetLocaleFileMappingAddress",
    // The prototype is inferred or known from one source (D1273, D1275, D1279, D1310).
    "nRtlAddMandatoryAce", "nRtlInitializeSidEx", "nRtlSidHashInitialize", "nRtlSidHashLookup", "nRtlAvlInsertNodeEx", "nRtlRbInsertNodeEx", "nRtlRbRemoveNode",
    "nRtlDeleteElementGenericTableAvlEx", "kCompareCalendarDates", "kConvertNLSDayOfWeekToWin32DayOfWeek", "kGetCalendarDateFormat", "kGetCalendarDaysInMonth",
    "kGetCalendarDifferenceInDays", "kGetCalendarMonthsInYear", "kIsCalendarLeapDay", "kIsCalendarLeapMonth", "gGetTransform", "gGetCharABCWidthsFloatI",
    // Left out for want of a prototype.
    "nRtlCrc32", "nRtlCrc64", "nRtlNormalizeSecurityDescriptor", "nRtlComputeImportTableHash", "nEtwEventWriteNoRegistration", "nEtwEventWriteStartScenario",
    "nEtwEventWriteEndScenario", "nRtlCanonicalizeDomainName", "nRtlFindClosestEncodableLength", "nRtlQueryValidationRunlevel", "nLdrStandardizeSystemPath",
    "nRtlConvertUiListToApiList", "nRtlCheckProcessParameters", "nRtlUpdateClonedCriticalSection", "nLdrSetDllManifestProber", "nRtlCheckForOrphanedCriticalSections",
    "nTpSetDefaultPoolMaxThreads", "nTpTrimPools", "nTpTimerOutstandingCallbackCount", "kGetEraNameCountedString", "kIsValidCalDateTime", "kGetCalendarWeekNumber",
    "gBeginGdiRendering", "gEndGdiRendering", "gCreateScaledCompatibleBitmap", "gCreateDCExW", "gGetCharWidthInfo",
    // Known ones, for comparison.
    "nRtlAddAce", "kGetTickCount", "gGetWorldTransform",
};
#define UNKNOWN COUNT(unknown)

/// Called with zeroes, and when that raises with pointers to zeroes.
static void arguments(void) {
    const char *name = unknown[which] + 1;
    HMODULE m = unknown[which][0] == 'n' ? nt : unknown[which][0] == 'k' ? k32 : LoadLibraryA("gdi32.dll");
    static DWORD zeroes[1024];
    DWORD args[20] = {0};
    popped(m, name, args, 20);
    if (raised) {
        for (int i = 0; i < 20; i++)
            args[i] = (DWORD)(zeroes + 32 * i);
        printf("  with pointers: ");
        popped(m, name, args, 20);
    }
}
#else
#define UNKNOWN 1
static void arguments(void) {
    printf("only a 32-bit program can ask\n");
}
#endif

// ---------------------------------------------------------------- heap

static void heap(void) {
    F(void *NTAPI, RtlAllocateHeap, (void *, ULONG, SIZE_T));
    F(void *NTAPI, RtlReAllocateHeap, (void *, ULONG, void *, SIZE_T));
    if (!HAS(nt, RtlAllocateHeap) || !HAS(nt, RtlReAllocateHeap))
        return;
    static const int below[] = {0, 15, 16, 17, 31, 32, 48, 4096, 0x10000};
    HANDLE all[] = {GetProcessHeap(), HeapCreate(0, 0, 0), HeapCreate(HEAP_NO_SERIALIZE, 0, 0x100000), HeapCreate(HEAP_GENERATE_EXCEPTIONS, 0, 0)};
    static const char *const names[] = {"process heap", "own heap", "own heap of 1 MiB", "own heap that raises"};
    for (int h = 0; h < 4; h++)
        for (int i = 0; i < COUNT(below); i++) {
            SIZE_T n = (SIZE_T)-1 - below[i];
            printf("%s, the largest size less %d: ", names[h], below[i]);
            P("plain", pRtlAllocateHeap(all[h], 0, n) != 0);
            P(", zeroed", pRtlAllocateHeap(all[h], HEAP_ZERO_MEMORY, n) != 0);
            P(", raising", pRtlAllocateHeap(all[h], HEAP_GENERATE_EXCEPTIONS, n) != 0);
            void *p = pRtlAllocateHeap(all[h], 0, 24);
            PL(", again", pRtlReAllocateHeap(all[h], 0, p, n) != 0);
        }
    printf("half of all sizes: ");
    P("plain", pRtlAllocateHeap(all[0], 0, (SIZE_T)-1 / 2) != 0);
    P(", raising", pRtlAllocateHeap(all[0], HEAP_GENERATE_EXCEPTIONS, (SIZE_T)-1 / 2) != 0);
    P(", a megabyte more than a fixed heap has", pRtlAllocateHeap(all[2], 0, 0x200000) != 0);
    PL(", half a megabyte and a bit of it", pRtlAllocateHeap(all[2], 0, 0x80000) != 0);
}

// ---------------------------------------------------------------- trees

typedef struct {
    void *parent, *left, *right;
    CHAR balance;
    UCHAR reserved[3];
} Links;
typedef struct Table {
    Links root;
    void *ordered;
    ULONG which, count, depth;
    void *restart;
    ULONG deletes;
    void *compare, *allocate, *release, *context;
    BYTE spare[64];
} Table;

static int NTAPI compare_ints(Table *t, void *a, void *b) {
    (void)t;
    int x = *(int *)a, y = *(int *)b;
    return x < y ? 0 : x > y ? 1 : 2;
}
static void *NTAPI allocate(Table *t, ULONG n) {
    (void)t;
    return calloc(1, n);
}
static int released;
static void NTAPI release(Table *t, void *p) {
    (void)t, (void)p;
    released++;
}

static void avl_ex(void) {
    F(void NTAPI, RtlInitializeGenericTableAvl, (Table *, void *, void *, void *, void *));
    F(void *NTAPI, RtlInsertElementGenericTableAvl, (Table *, void *, ULONG, BOOLEAN *));
    F(void *NTAPI, RtlLookupElementGenericTableFullAvl, (Table *, void *, void **, int *));
    F(void NTAPI, RtlDeleteElementGenericTableAvlEx, (Table *, void *));
    if (!HAS(nt, RtlInitializeGenericTableAvl) || !HAS(nt, RtlInsertElementGenericTableAvl) || !HAS(nt, RtlLookupElementGenericTableFullAvl) ||
        !HAS(nt, RtlDeleteElementGenericTableAvlEx))
        return;
    static const char *const what[] = {"the node", "the element", "a key"};
    static Table t;
    pRtlInitializeGenericTableAvl(&t, compare_ints, allocate, release, NULL);
    for (int i = 1; i <= 7; i++)
        pRtlInsertElementGenericTableAvl(&t, &i, sizeof i, NULL);
    int key = 3, found = -1;
    void *node = NULL;
    int *element = pRtlLookupElementGenericTableFullAvl(&t, &key, &node, &found);
    printf("%d elements; the element is %d bytes after its node\n", (int)t.count, (int)((BYTE *)element - (BYTE *)node));
    void *argument = which == 0 ? node : which == 1 ? (void *)element : &key;
    GUARD(pRtlDeleteElementGenericTableAvlEx(&t, argument));
    printf("RtlDeleteElementGenericTableAvlEx of %s: ", what[which]);
    if (raised)
        printf("exception %lx", raised);
    printf(" %d elements, %d released, left:", (int)t.count, released);
    for (int i = 1; i <= 7; i++) {
        void *e = NULL;
        GUARD(e = pRtlLookupElementGenericTableFullAvl(&t, &i, &node, &found));
        printf(" %s", raised ? "!" : e ? "yes" : "no");
    }
    printf("\n");
}

typedef struct Node {
    struct Node *child[2];
    ULONG_PTR parent;
} Node;
static struct {
    Node *root;
    ULONG_PTR min;
} tree;
static Node node[4];

/// What a link of the tree holds: which node, by which key, and its low bits.
static void link_of(const char *name, ULONG_PTR *field, const Node *of) {
    ULONG_PTR v = *field;
    const struct {
        const char *name;
        ULONG_PTR key;
    } keys[] = {{"plain", 0}, {"by the tree's address", (ULONG_PTR)&tree}, {"by its own address", (ULONG_PTR)field}, {"by its node's address", (ULONG_PTR)of}};
    printf(" %s", name);
    if (!v) {
        printf(" 0;");
        return;
    }
    int found = 0;
    for (int k = 0; k < COUNT(keys); k++) {
        ULONG_PTR to = v ^ keys[k].key;
        if (!(to & ~(ULONG_PTR)3)) {
            printf(" none %s, bits %d;", keys[k].name, (int)(to & 3));
            found = 1;
        }
        for (int i = 0; i < 4; i++)
            if ((to & ~(ULONG_PTR)3) == (ULONG_PTR)&node[i]) {
                printf(" node %d %s, bits %d;", i, keys[k].name, (int)(to & 3));
                found = 1;
            }
    }
    if (!found)
        printf(" something else;");
}
static void show_tree(void) {
    printf(" ");
    link_of("root", (ULONG_PTR *)&tree.root, NULL);
    link_of("least", &tree.min, NULL);
    printf("\n");
    for (int i = 0; i < 4; i++) {
        printf("  node %d:", i);
        link_of("left", (ULONG_PTR *)&node[i].child[0], &node[i]);
        link_of("right", (ULONG_PTR *)&node[i].child[1], &node[i]);
        link_of("parent", &node[i].parent, &node[i]);
        printf("\n");
    }
}

static void trees(void) {
    F(ULONG_PTR NTAPI, RtlAvlInsertNodeEx, (void *, Node *, BOOLEAN, Node *));
    F(ULONG_PTR NTAPI, RtlAvlRemoveNode, (void *, Node *));
    F(ULONG_PTR NTAPI, RtlRbInsertNodeEx, (void *, Node *, BOOLEAN, Node *));
    F(ULONG_PTR NTAPI, RtlRbRemoveNode, (void *, Node *));
    if (!HAS(nt, RtlAvlInsertNodeEx) || !HAS(nt, RtlAvlRemoveNode) || !HAS(nt, RtlRbInsertNodeEx) || !HAS(nt, RtlRbRemoveNode))
        return;
    // Node 1 is the first; 0 and 2 its children, 3 right of 2.
    static const struct {
        int at, parent, right;
    } steps[] = {{1, -1, 0}, {0, 1, 0}, {2, 1, 1}, {3, 2, 1}};
    static const char *const kinds[] = {"AVL", "red-black", "red-black with encoded links"};
    printf("%s\n", kinds[which]);
    if (which == 2)
        tree.min = 1;
    for (int i = 0; i < 4; i++) {
        Node *parent = steps[i].parent < 0 ? NULL : &node[steps[i].parent];
        int r = 0;
        if (which)
            GUARD(r = (BYTE)pRtlRbInsertNodeEx(&tree, parent, (BOOLEAN)steps[i].right, &node[steps[i].at]));
        else
            GUARD(r = (BYTE)pRtlAvlInsertNodeEx(&tree, parent, (BOOLEAN)steps[i].right, &node[steps[i].at]));
        raised ? printf(" insertion of %d: exception %lx\n", steps[i].at, raised) : printf(" insertion of %d: %d in its low byte\n", steps[i].at, r);
        show_tree();
    }
    for (int i = 0; i < 4; i++) {
        int r = 0;
        Node *n = &node[steps[i].at];
        if (which)
            GUARD(r = (BYTE)pRtlRbRemoveNode(&tree, n));
        else
            GUARD(r = (BYTE)pRtlAvlRemoveNode(&tree, n));
        raised ? printf(" removal of %d: exception %lx\n", steps[i].at, raised) : printf(" removal of %d: %d in its low byte\n", steps[i].at, r);
        memset(n, 0, sizeof *n);
    }
    show_tree();
}

// ---------------------------------------------------------------- checksums, random numbers

static void crcs(void) {
    F(ULONG NTAPI, RtlCrc32, (const void *, SIZE_T, ULONG));
    F(ULONGLONG NTAPI, RtlCrc64, (const void *, SIZE_T, ULONGLONG));
    F(ULONG NTAPI, RtlComputeCrc32, (ULONG, const void *, ULONG));
    static const struct {
        const char *text;
        int n;
    } in[] = {{"123456789", 9}, {"", 0}, {"\0", 1}, {"a", 1}, {"The quick brown fox", 19}};
    for (int i = 0; i < COUNT(in); i++) {
        printf("%d bytes", in[i].n);
        for (int k = 0; k < 3; k++) {
            ULONGLONG start = k == 0 ? 0 : k == 1 ? ~0ull : 0x1234567;
            printf(" from %llx:", start);
            if (HAS(nt, RtlCrc32))
                GUARD(printf(" RtlCrc32 %lx", pRtlCrc32(in[i].text, in[i].n, (ULONG)start)));
            if (HAS(nt, RtlCrc64))
                GUARD(printf(" RtlCrc64 %llx", pRtlCrc64(in[i].text, in[i].n, start)));
            if (HAS(nt, RtlComputeCrc32))
                GUARD(printf(" RtlComputeCrc32 %lx", pRtlComputeCrc32((ULONG)start, in[i].text, in[i].n)));
        }
        printf("\n");
    }
}

static void random_numbers(void) {
    static const ULONG seeds[] = {0, 1, 12345, 0x7FFFFFFE, 0x7FFFFFFF, 0x80000000, 0xFFFFFFFF};
    static const char *const names[] = {"RtlUniform", "RtlRandom", "RtlRandomEx"};
    for (int f = 0; f < 3; f++) {
        ULONG(NTAPI * next)(ULONG *) = (void *)GetProcAddress(nt, names[f]);
        if (!next) {
            missing(names[f]);
            continue;
        }
        for (int i = 0; i < COUNT(seeds); i++) {
            ULONG seed = seeds[i];
            printf("%s from %lx:", names[f], seed);
            for (int k = 0; k < 4; k++) {
                ULONG r = next(&seed);
                printf(" %lx (%lx)", r, seed);
            }
            printf("\n");
        }
    }
}

// ---------------------------------------------------------------- compression

F(ST NTAPI, RtlDecompressBuffer, (USHORT, void *, ULONG, const void *, ULONG, ULONG *));
F(ST NTAPI, RtlDecompressFragment, (USHORT, void *, ULONG, const void *, ULONG, ULONG, ULONG *, void *));
F(ST NTAPI, RtlCompressBuffer, (USHORT, const void *, ULONG, void *, ULONG, ULONG, ULONG *, void *));
F(ST NTAPI, RtlGetCompressionWorkSpaceSize, (USHORT, ULONG *, ULONG *));

static BYTE out[20000];

static void open_chunks(const char *what, const BYTE *in, ULONG n, ULONG room) {
    ULONG done = 0xABCD;
    ST s = 0;
    memset(out, 0xEE, sizeof out);
    GUARD(s = pRtlDecompressBuffer(2, out, room, in, n, &done));
    printf("%s into %lu: ", what, room);
    raised ? printf("exception %lx", raised) : printf("%lx", (ULONG)s);
    printf(" size %lu ", done);
    put_bytes(out, 20);
    if (room > 4096) {
        printf(" .. at 4094 ");
        put_bytes(out + 4094, 8);
    }
    printf("\n");
}

static void lznt1(void) {
    if (!HAS(nt, RtlDecompressBuffer) || !HAS(nt, RtlDecompressFragment))
        return;
    // Made from the grammar of [MS-XCA] 2.5.1: a chunk's header is its size
    // less 3, a signature of 3 and whether it is compressed; an element is a
    // byte, or a displacement and a length in 16 bits.
    static const BYTE plain3[] = {0x03, 0xB0, 0x00, 'k', 'l', 'm'};
    // Four bytes and 12 more from 4 behind.
    static const BYTE match[] = {0x06, 0xB0, 0x10, 'p', 'q', 'r', 's', 0x09, 0x30};
    static const BYTE far_match[] = {0x04, 0xB0, 0x02, 'p', 0x00, 0x50};
    static const BYTE signature0[] = {0x03, 0x80, 0x00, 'k', 'l', 'm'}, signature5[] = {0x03, 0xD0, 0x00, 'k', 'l', 'm'};
    static const BYTE two[] = {0x03, 0xB0, 0x00, 'k', 'l', 'm', 0x02, 0xB0, 0x00, 'x', 'y'};
    static const BYTE stored[] = {0x03, 0x30, 'k', 'l', 'm', 'n'}, stored_two[] = {0x03, 0x30, 'k', 'l', 'm', 'n', 0x02, 0xB0, 0x00, 'x', 'y'};
    static const BYTE ended[] = {0x03, 0xB0, 0x00, 'k', 'l', 'm', 0, 0, 0x02, 0xB0, 0x00, 'x', 'y'};
    static const BYTE cut_match[] = {0x05, 0xB0, 0x10, 'p', 'q', 'r', 's', 0x09};
    open_chunks("three bytes", plain3, sizeof plain3, 8);
    open_chunks("three bytes", plain3, sizeof plain3, 3);
    open_chunks("three bytes", plain3, sizeof plain3, 2);
    open_chunks("three bytes", plain3, sizeof plain3, 0);
    static const int rooms[] = {17, 16, 15, 7, 5, 4, 3};
    for (int i = 0; i < COUNT(rooms); i++)
        open_chunks("four and a match of 12", match, sizeof match, rooms[i]);
    open_chunks("a match before the start", far_match, sizeof far_match, 32);
    open_chunks("a signature of 0", signature0, sizeof signature0, 32);
    open_chunks("a signature of 5", signature5, sizeof signature5, 32);
    open_chunks("two short chunks", two, sizeof two, 8192);
    open_chunks("two short chunks", two, sizeof two, 32);
    open_chunks("two short chunks", two, sizeof two, 4096);
    open_chunks("two short chunks", two, sizeof two, 4097);
    open_chunks("a stored chunk", stored, sizeof stored, 32);
    open_chunks("a stored chunk", stored, sizeof stored, 2);
    open_chunks("a stored chunk before another", stored_two, sizeof stored_two, 8192);
    open_chunks("a header of 0 between two", ended, sizeof ended, 8192);
    open_chunks("a match cut in two", cut_match, sizeof cut_match, 32);
    for (ULONG n = 0; n < sizeof plain3; n++) {
        printf("%lu bytes of ", n);
        open_chunks("three bytes", plain3, n, 32);
    }
    static BYTE space[0x10000];
    static const ULONG offsets[] = {0, 1, 2, 3, 4, 100, 4095, 4096, 4097, 4098, 4099, 8192};
    for (int k = 0; k < 2; k++)
        for (int i = 0; i < COUNT(offsets); i++) {
            ULONG done = 0xABCD;
            ST s = 0;
            memset(out, 0xEE, 16);
            GUARD(s = pRtlDecompressFragment(2, out, 6, k ? stored_two : two, k ? sizeof stored_two : sizeof two, offsets[i], &done, space));
            printf("fragment of %s at %lu: ", k ? "a stored chunk and another" : "two short chunks", offsets[i]);
            raised ? printf("exception %lx", raised) : printf("%lx", (ULONG)s);
            printf(" size %lu ", done);
            put_bytes(out, 8);
            printf("\n");
        }
    static const USHORT formats[] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0x102, 0x103, 0x202, 0x402};
    for (int i = 0; i < COUNT(formats); i++) {
        ULONG done = 0xABCD, a = 0xABCD, b = 0xABCD;
        ST s = 0;
        GUARD(s = pRtlDecompressBuffer(formats[i], out, 32, plain3, sizeof plain3, &done));
        printf("format %x: RtlDecompressBuffer ", formats[i]);
        raised ? printf("exception %lx", raised) : printf("%lx", (ULONG)s);
        done = 0xABCD;
        GUARD(s = pRtlDecompressFragment(formats[i], out, 32, plain3, sizeof plain3, 0, &done, space));
        printf(", RtlDecompressFragment ");
        raised ? printf("exception %lx", raised) : printf("%lx", (ULONG)s);
        if (HAS(nt, RtlGetCompressionWorkSpaceSize)) {
            GUARD(s = pRtlGetCompressionWorkSpaceSize(formats[i], &a, &b));
            printf(", work space ");
            raised ? printf("exception %lx", raised) : printf("%lx %lu %lu", (ULONG)s, a, b);
        }
        printf("\n");
    }
}

static void compressing(void) {
    if (!HAS(nt, RtlCompressBuffer) || !HAS(nt, RtlDecompressBuffer))
        return;
    static BYTE in[9000];
    static BYTE space[0x100000];
    static const char *const kinds[] = {"18 repeating", "300 zeroes", "5 bytes", "none", "4200 of a pattern", "4096 zeroes and a one"};
    for (int k = 0; k < COUNT(kinds); k++) {
        int n = k == 0 ? 18 : k == 1 ? 300 : k == 2 ? 5 : k == 3 ? 0 : k == 4 ? 4200 : 4097;
        memset(in, 0, sizeof in);
        for (int i = 0; i < n; i++)
            in[i] = k == 0 ? "xyz"[i % 3] : k == 2 ? (BYTE)(i + 1) : k == 4 ? (BYTE)(i * i / 7) : k == 5 ? i == 4096 : 0;
        for (int f = 2; f <= 4; f++)
            for (int e = 0; e <= 0x100; e += 0x100) {
                static const ULONG rooms[] = {sizeof out, 6};
                for (int r = 0; r < 2; r++) {
                    ULONG done = 0xABCD;
                    ST s = 0;
                    memset(out, 0xEE, sizeof out);
                    GUARD(s = pRtlCompressBuffer((USHORT)(f | e), in, n, out, rooms[r], 4096, &done, space));
                    printf("%s, format %x, into %lu: ", kinds[k], f | e, rooms[r]);
                    raised ? printf("exception %lx", raised) : printf("%lx", (ULONG)s);
                    printf(" size %lu", done);
                    if (!raised && s >= 0 && done <= sizeof out) {
                        printf(" ");
                        put_bytes(out, done < 32 ? (int)done : 32);
                        ULONG sum = 0;
                        for (ULONG i = 0; i < done; i++)
                            sum = sum * 31 + out[i];
                        printf(" sum %lx", sum);
                    }
                    printf("\n");
                }
            }
    }
}

// ---------------------------------------------------------------- locks

typedef struct {
    BYTE of[256];
} Resource;
static Resource lock;
F(void NTAPI, RtlInitializeResource, (Resource *));
F(BOOLEAN NTAPI, RtlAcquireResourceShared, (Resource *, BOOLEAN));
F(BOOLEAN NTAPI, RtlAcquireResourceExclusive, (Resource *, BOOLEAN));
F(void NTAPI, RtlReleaseResource, (Resource *));
static volatile LONG got_exclusive, got_shared, at_once = -1;
static DWORD WINAPI writer(void *p) {
    (void)p;
    got_exclusive = pRtlAcquireResourceExclusive(&lock, TRUE);
    Sleep(200);
    pRtlReleaseResource(&lock);
    return 0;
}
static DWORD WINAPI reader(void *p) {
    (void)p;
    at_once = pRtlAcquireResourceShared(&lock, FALSE);
    if (at_once)
        pRtlReleaseResource(&lock);
    pRtlAcquireResourceShared(&lock, TRUE);
    // Whether the writer had it before this reader.
    got_shared = 1 + got_exclusive;
    pRtlReleaseResource(&lock);
    return 0;
}
static void resources(void) {
    if (!HAS(nt, RtlInitializeResource) || !HAS(nt, RtlAcquireResourceShared) || !HAS(nt, RtlAcquireResourceExclusive) || !HAS(nt, RtlReleaseResource))
        return;
    pRtlInitializeResource(&lock);
    if (which == 1) {
        GUARD(pRtlReleaseResource(&lock));
        printf("release of a resource nobody holds: ");
        raised ? printf("exception %lx", raised) : printf("returned");
        BOOLEAN r = 0;
        GUARD(r = pRtlAcquireResourceExclusive(&lock, FALSE));
        printf(", then exclusive at once %d\n", r);
        return;
    }
    pRtlAcquireResourceShared(&lock, TRUE);
    printf("held shared; exclusive at once for its holder: %d\n", pRtlAcquireResourceExclusive(&lock, FALSE));
    HANDLE w = CreateThread(NULL, 0, writer, NULL, 0, NULL);
    Sleep(300);
    HANDLE r = CreateThread(NULL, 0, reader, NULL, 0, NULL);
    Sleep(300);
    printf("a writer waits; another reader at once: %ld, when it waits it has it: %ld\n", at_once, got_shared);
    BOOLEAN more = pRtlAcquireResourceShared(&lock, FALSE);
    printf("the holder once more: %d\n", more);
    if (more)
        pRtlReleaseResource(&lock);
    pRtlReleaseResource(&lock);
    DWORD a = WaitForSingleObject(w, 5000), b = WaitForSingleObject(r, 5000);
    printf("released: the writer %s, the reader %s, after the writer: %ld\n", a ? "waits" : "is done", b ? "waits" : "is done", got_shared == 2);
}

// ---------------------------------------------------------------- ntdll's C runtime

#define C(type, name, args) type(__cdecl *name) args = (type(__cdecl *) args)(void *)GetProcAddress(nt, #name)

static void crt_classes(void) {
    static const char *const narrow[] = {"isalpha", "isupper", "islower", "isdigit", "isxdigit", "isspace", "ispunct", "isalnum", "isprint", "isgraph", "iscntrl"};
    static const char *const wide[] = {"iswalpha", "iswdigit", "iswlower", "iswspace", "iswxdigit", "iswalnum", "iswgraph", "iswprint"};
    for (int k = 0; k < COUNT(narrow) + COUNT(wide); k++) {
        const char *name = k < COUNT(narrow) ? narrow[k] : wide[k - COUNT(narrow)];
        int(__cdecl * f)(int) = (void *)GetProcAddress(nt, name);
        if (!f) {
            missing(name);
            continue;
        }
        int last = k < COUNT(narrow) ? 0xFF : 0x17F, run = -1;
        printf("%s:", name);
        for (int c = 0; c <= last + 1; c++) {
            int is = c <= last && f(c);
            if (is && run < 0)
                run = c;
            if (!is && run >= 0) {
                run == c - 1 ? printf(" %x", run) : printf(" %x-%x", run, c - 1);
                run = -1;
            }
        }
        printf("; of -1 %d\n", f(-1) != 0);
    }
    C(int, iswctype, (WCHAR, unsigned short));
    if (iswctype) {
        printf("iswctype:");
        for (int c = 0x80; c < 0x100; c++) {
            int mask = 0;
            for (int b = 1; b < 0x10000; b <<= 1)
                if (iswctype((WCHAR)c, (unsigned short)b))
                    mask |= b;
            printf(" %x", mask);
        }
        int above = 0, first = 0;
        for (int c = 0x100; c < 0x10000; c++)
            if (iswctype((WCHAR)c, 0xFFFF)) {
                if (!above++)
                    first = c;
            }
        printf("; with a class above ff: %d, the first %x\n", above, first);
    }
    // kernel32's own, for the letters without a case (D1283).
    printf("CTYPE1:");
    for (int c = 0x80; c < 0x100; c++) {
        WCHAR w = (WCHAR)c;
        WORD t = 0;
        GetStringTypeW(CT_CTYPE1, &w, 1, &t);
        printf(" %x", t);
    }
    printf("\n");
    static const char *const maps[] = {"tolower", "toupper", "towlower", "towupper"};
    for (int k = 0; k < 4; k++) {
        int(__cdecl * f)(int) = (void *)GetProcAddress(nt, maps[k]);
        if (!f) {
            missing(maps[k]);
            continue;
        }
        printf("%s: -1=%x", maps[k], f(-1));
        int changed = 0;
        for (int c = 0x80; c < (k < 2 ? 0x100 : 0x10000); c++) {
            int to = k < 2 ? f(c) : (WCHAR)f(c);
            if (to != c && ++changed <= 40)
                printf(" %x=%x", c, to);
        }
        printf(" changed %d; of 141 %x\n", changed, f(0x141));
    }
}

static void crt_compare(void) {
    static const struct {
        const char *a, *b;
    } q[] = {{"ab", "ae"}, {"ae", "ab"}, {"ab", "ab"}, {"a", "abc"}, {"a\xE9", "az"}, {"A_", "ab"}, {"AB", "ae"}, {"[", "a"}, {"\xC9", "\xE9"}, {"", "z"}};
    static const char *const names[] = {"strcmp", "_stricmp", "_strcmpi", "strncmp", "_strnicmp", "memcmp", "_memicmp"};
    static const char *const wide[] = {"wcscmp", "_wcsicmp", "wcsncmp", "_wcsnicmp"};
    for (int f = 0; f < COUNT(names); f++) {
        int(__cdecl * p)(const char *, const char *, size_t) = (void *)GetProcAddress(nt, names[f]);
        if (!p) {
            missing(names[f]);
            continue;
        }
        printf("%s:", names[f]);
        for (int i = 0; i < COUNT(q); i++)
            printf(" %d", p(q[i].a, q[i].b, f >= 5 ? 1 + strlen(q[i].a) * (strlen(q[i].a) <= strlen(q[i].b)) * (i < 3) : 3));
        printf("\n");
    }
    for (int f = 0; f < COUNT(wide); f++) {
        int(__cdecl * p)(const WCHAR *, const WCHAR *, size_t) = (void *)GetProcAddress(nt, wide[f]);
        if (!p) {
            missing(wide[f]);
            continue;
        }
        printf("%s:", wide[f]);
        for (int i = 0; i < COUNT(q); i++) {
            WCHAR a[8], b[8];
            for (int k = 0; k < 8; k++)
                a[k] = k <= (int)strlen(q[i].a) ? (BYTE)q[i].a[k] : 0, b[k] = k <= (int)strlen(q[i].b) ? (BYTE)q[i].b[k] : 0;
            printf(" %d", p(a, b, 3));
        }
        printf("\n");
    }
}

static void crt_numbers(void) {
    C(long, strtol, (const char *, char **, int));
    C(unsigned long, strtoul, (const char *, char **, int));
    C(long, wcstol, (const WCHAR *, WCHAR **, int));
    C(unsigned long, wcstoul, (const WCHAR *, WCHAR **, int));
    C(__int64, _wcstoi64, (const WCHAR *, WCHAR **, int));
    C(int, atoi, (const char *));
    C(__int64, _atoi64, (const char *));
    C(int, _wtoi, (const WCHAR *));
    C(int *, _errno, (void));
    if (!strtol || !strtoul || !wcstol || !wcstoul || !_wcstoi64 || !atoi || !_atoi64 || !_wtoi || !_errno) {
        missing("strtol or one of its kin");
        return;
    }
    static const char *const text[] = {"2147483648", "-2147483649", "4294967296", "-1", "-4294967297", "99999999999999999999", "-99999999999999999999", "0x", "0x1F", ("\xA0" "5"), "\v5", ""};
    for (int i = 0; i < COUNT(text); i++) {
        char *a, *b;
        put_a(text[i], -1);
        *_errno() = 0;
        printf(": strtol %ld", strtol(text[i], &a, 0));
        printf(" end %d errno %d", (int)(a - text[i]), *_errno());
        *_errno() = 0;
        printf(", strtoul %lu", strtoul(text[i], &b, 0));
        printf(" end %d errno %d", (int)(b - text[i]), *_errno());
        *_errno() = 0;
        printf(", atoi %d", atoi(text[i]));
        printf(" errno %d, _atoi64 %lld\n", *_errno(), _atoi64(text[i]));
    }
    static const WCHAR *const wide[] = {L"\x0664\x0665", L"\x0967", L"\x0E53", L"\xFF15", L"\xB2", L"\xA0" L"5", L"\x3000" L"5", L"\x85" L"5", L"\xFF0D" L"5", L"-1", L"4294967296", L"9223372036854775808"};
    for (int i = 0; i < COUNT(wide); i++) {
        WCHAR *a, *b, *c;
        put_w(wide[i], -1);
        printf(": wcstol %ld end %d", wcstol(wide[i], &a, 10), (int)(a - wide[i]));
        printf(", wcstoul %lu", wcstoul(wide[i], &b, 10));
        printf(" end %d, _wcstoi64 %lld", (int)(b - wide[i]), _wcstoi64(wide[i], &c, 10));
        printf(" end %d, _wtoi %d\n", (int)(c - wide[i]), _wtoi(wide[i]));
    }
    static const int bases[] = {1, 37, -1};
    for (int i = 0; i < 3; i++) {
        char *end = NULL;
        const char *s = " 12";
        volatile long v = 0;
        GUARD(v = strtol(s, &end, bases[i]));
        printf("strtol in base %d: ", bases[i]);
        raised ? printf("exception %lx\n", raised) : printf("%ld, end %d\n", v, end ? (int)(end - s) : -1);
    }
    // Which functions write errno?
    C(int, _itoa_s, (int, char *, size_t, int));
    C(int, strcpy_s, (char *, size_t, const char *));
    C(int, _snprintf, (char *, size_t, const char *, ...));
    char room[8];
    *_errno() = 77;
    if (_itoa_s)
        GUARD(printf("_itoa_s that does not fit: %d", _itoa_s(12345, room, 3, 10)));
    printf(" errno %d\n", *_errno());
    *_errno() = 77;
    if (strcpy_s)
        GUARD(printf("strcpy_s that does not fit: %d", strcpy_s(room, 3, "abcdef")));
    printf(" errno %d\n", *_errno());
    *_errno() = 77;
    if (_snprintf)
        GUARD(printf("_snprintf that does not fit: %d", _snprintf(room, 3, "%d", 12345)));
    printf(" errno %d\n", *_errno());
}

/// Each formatting function with each question: which have floating point?
static void crt_formats(void) {
    static const char *const formats[] = {"%f", "%.3e|%g", "%a", "%hhd", "%#.o|%#x", "%lld", "%I64x", "%zd", "%s", "%.2s|%S", "%p", "%y", "%05s", "%n!", "%Lf", "%-6d|%+d"};
    static const char *const names[] = {"sprintf", "_snprintf", "sprintf_s", "_snprintf_s", "swprintf", "_snwprintf", "swprintf_s", "_snwprintf_s"};
    const char *name = names[which];
    void *f = (void *)GetProcAddress(nt, name);
    if (!f) {
        missing(name);
        return;
    }
    for (int i = 0; i < COUNT(formats); i++) {
        union {
            char a[128];
            WCHAR w[128];
        } to = {{0}};
        WCHAR format[32];
        for (int k = 0; k < 32; k++)
            format[k] = k <= (int)strlen(formats[i]) ? formats[i][k] : 0;
        int r = 0, n = 0;
        typedef int(__cdecl * A2)(char *, const char *, ...);
        typedef int(__cdecl * A3)(char *, size_t, const char *, ...);
        typedef int(__cdecl * A4)(char *, size_t, size_t, const char *, ...);
        typedef int(__cdecl * W2)(WCHAR *, const WCHAR *, ...);
        typedef int(__cdecl * W3)(WCHAR *, size_t, const WCHAR *, ...);
        typedef int(__cdecl * W4)(WCHAR *, size_t, size_t, const WCHAR *, ...);
#define CALL(...)                                                                                                      \
    switch (which) {                                                                                                   \
    case 0: GUARD(r = ((A2)f)(to.a, formats[i], __VA_ARGS__)); break;                                                  \
    case 1: GUARD(r = ((A3)f)(to.a, 100, formats[i], __VA_ARGS__)); break;                                             \
    case 2: GUARD(r = ((A3)f)(to.a, 100, formats[i], __VA_ARGS__)); break;                                             \
    case 3: GUARD(r = ((A4)f)(to.a, 100, 99, formats[i], __VA_ARGS__)); break;                                         \
    case 4: GUARD(r = ((W2)f)(to.w, format, __VA_ARGS__)); break;                                                      \
    case 5: GUARD(r = ((W3)f)(to.w, 100, format, __VA_ARGS__)); break;                                                 \
    case 6: GUARD(r = ((W3)f)(to.w, 100, format, __VA_ARGS__)); break;                                                 \
    case 7: GUARD(r = ((W4)f)(to.w, 100, 99, format, __VA_ARGS__)); break;                                             \
    }
        switch (i) {
        case 0: case 2: case 14: CALL(2.5, 7); break;
        case 1: CALL(1234.5, 0.25, 7); break;
        case 5: case 6: CALL(0x123456789ALL, 7); break;
        case 7: CALL((size_t)7, 7); break;
        case 8: CALL((void *)NULL, 7); break;
        case 9:
            if (which < 4)
                CALL("abc", L"wide")
            else
                CALL(L"abc", "narrow")
            break;
        case 10: CALL((void *)(ULONG_PTR)0x1A2B, 7); break;
        case 12: CALL(which < 4 ? (void *)"ab" : (void *)L"ab", 7); break;
        case 13: CALL(&n, 7); break;
        case 4: CALL(0, 0); break;
        default: CALL(300, 300); break;
        }
        printf("%s %s: ", name, formats[i]);
        if (raised) {
            printf("exception %lx\n", raised);
            continue;
        }
        printf("%d ", r);
        which < 4 ? put_a(to.a, -1) : put_w(to.w, -1);
        i == 13 ? printf(" stored %d\n", n) : printf("\n");
    }
}

static void crt_scan(void) {
    static const char *const names[] = {"sscanf", "sscanf_s", "swscanf_s"};
    static const struct {
        const char *text, *format;
    } q[] = {{"2.5", "%f"}, {"2.5", "%lf"}, {"2.5 7", "%*f %d"}, {"12AB", "%p"}, {"300", "%hhd"}, {"5000000000", "%lld"}, {"0x", "%i"}, {"-1", "%u"}, {"99999999999", "%d"}, {"7", "%zd"}};
    for (int f = 0; f < 3; f++) {
        int(__cdecl * scan)(const void *, const void *, ...) = (void *)GetProcAddress(nt, names[f]);
        if (!scan) {
            missing(names[f]);
            continue;
        }
        for (int i = 0; i < COUNT(q); i++) {
            WCHAR text[32] = {0}, format[32] = {0};
            BYTE to[16];
            for (int k = 0; q[i].text[k]; k++)
                text[k] = q[i].text[k];
            for (int k = 0; q[i].format[k]; k++)
                format[k] = q[i].format[k];
            memset(to, 0xEE, sizeof to);
            int r = 0;
            if (f == 2)
                GUARD(r = scan(text, format, to, to + 8));
            else
                GUARD(r = scan(q[i].text, q[i].format, to, to + 8));
            printf("%s %s by %s: ", names[f], q[i].text, q[i].format);
            raised ? printf("exception %lx ", raised) : printf("%d ", r);
            put_bytes(to, 8);
            printf("\n");
        }
    }
}

/// A bad argument a child: a code, or the end of the process?
static void crt_invalid(void) {
    char a[8] = "#######";
    C(int, strcpy_s, (char *, size_t, const char *));
    C(int, strcat_s, (char *, size_t, const char *));
    C(int, strncpy_s, (char *, size_t, const char *, size_t));
    C(int, _itoa_s, (int, char *, size_t, int));
    C(int, sprintf_s, (char *, size_t, const char *, ...));
    C(int, _snprintf_s, (char *, size_t, size_t, const char *, ...));
    C(void, qsort, (void *, size_t, size_t, void *));
    C(void, qsort_s, (void *, size_t, size_t, void *, void *));
    C(int, memcpy_s, (void *, size_t, const void *, size_t));
    C(long, strtol, (const char *, char **, int));
    C(int, _snprintf, (char *, size_t, const char *, ...));
    int r = -999;
    if (!strcpy_s || !strcat_s || !strncpy_s || !_itoa_s || !sprintf_s || !_snprintf_s || !qsort || !qsort_s || !memcpy_s || !strtol || !_snprintf) {
        missing("a function of these questions");
        return;
    }
    switch (which) {
    case 0: printf("strcpy_s without a source"); GUARD(r = strcpy_s(a, 7, NULL)); break;
    case 1: printf("strcpy_s without a buffer"); GUARD(r = strcpy_s(NULL, 7, "a")); break;
    case 2: printf("strcpy_s that does not fit"); GUARD(r = strcpy_s(a, 3, "abc")); break;
    case 3: printf("strcat_s without an end"); GUARD(r = strcat_s(a, 3, "abc")); break;
    case 4: printf("strncpy_s, _TRUNCATE"); GUARD(r = strncpy_s(a, 3, "abcdef", _TRUNCATE)); break;
    case 5: printf("strncpy_s that does not fit"); GUARD(r = strncpy_s(a, 3, "abcdef", 5)); break;
    case 6: printf("_itoa_s of a bad base"); GUARD(r = _itoa_s(5, a, 7, 1)); break;
    case 7: printf("_itoa_s that does not fit"); GUARD(r = _itoa_s(12345, a, 3, 10)); break;
    case 8: printf("sprintf_s that does not fit"); GUARD(r = sprintf_s(a, 3, "%d", 12345)); break;
    case 9: printf("sprintf_s without a format"); GUARD(r = sprintf_s(a, 3, NULL)); break;
    case 10: printf("_snprintf_s that does not fit"); GUARD(r = _snprintf_s(a, 3, 10, "%d", 12345)); break;
    case 11: printf("_snprintf_s, _TRUNCATE"); GUARD(r = _snprintf_s(a, 3, _TRUNCATE, "%d", 12345)); break;
    case 12: printf("qsort without a compare"); GUARD((qsort(a, 3, 1, NULL), r = 0)); break;
    case 13: printf("qsort_s without a compare"); GUARD((qsort_s(a, 3, 1, NULL, NULL), r = 0)); break;
    case 14: printf("memcpy_s that does not fit"); GUARD(r = memcpy_s(a, 3, "abcdef", 5)); break;
    case 15: printf("strtol of NULL"); GUARD(r = (int)strtol(NULL, NULL, 10)); break;
    case 16: printf("_snprintf to nowhere, room 0"); GUARD(r = _snprintf(NULL, 0, "%d", 12345)); break;
    case 17: printf("_snprintf to nowhere, room 5"); GUARD(r = _snprintf(NULL, 5, "%d", 12345)); break;
    case 18: printf("sprintf_s with room 0"); GUARD(r = sprintf_s(a, 0, "%d", 12345)); break;
    }
    printf(": ");
    raised ? printf("exception %lx ", raised) : printf("%d ", r);
    put_a(a, 8);
    printf("\n");
}

// ---------------------------------------------------------------- atoms

static void atoms(void) {
    F(ST NTAPI, RtlCreateAtomTable, (ULONG, void **));
    F(ST NTAPI, RtlAddAtomToAtomTable, (void *, const WCHAR *, USHORT *));
    F(ST NTAPI, RtlLookupAtomInAtomTable, (void *, const WCHAR *, USHORT *));
    F(ST NTAPI, RtlQueryAtomInAtomTable, (void *, USHORT, ULONG *, ULONG *, WCHAR *, ULONG *));
    F(ST NTAPI, RtlPinAtomInAtomTable, (void *, USHORT));
    F(ST NTAPI, RtlDeleteAtomFromAtomTable, (void *, USHORT));
    if (!HAS(nt, RtlCreateAtomTable) || !HAS(nt, RtlAddAtomToAtomTable) || !HAS(nt, RtlLookupAtomInAtomTable) || !HAS(nt, RtlQueryAtomInAtomTable) ||
        !HAS(nt, RtlPinAtomInAtomTable) || !HAS(nt, RtlDeleteAtomFromAtomTable))
        return;
    void *t = NULL, *was;
    XL("RtlCreateAtomTable(0)", pRtlCreateAtomTable(0, &t));
    was = t;
    X("RtlCreateAtomTable with a table there", pRtlCreateAtomTable(11, &t));
    printf(", kept %d\n", was == t);
    static WCHAR zeroes[320], long255[256], long256[257];
    zeroes[0] = '#';
    for (int i = 1; i < 300; i++)
        zeroes[i] = '0';
    zeroes[300] = '7';
    for (int i = 0; i < 256; i++)
        long256[i] = 'n', i < 255 ? long255[i] = 'm' : 0;
    const WCHAR *names[] = {L"#0", L"#1", L"#49151", L"#49152", L"#65536", L"#7x", L"#", L"# 7", L"#-1", L"", L"Name", L"NAME", zeroes, long255, long256, (WCHAR *)5, (WCHAR *)0xC000};
    static const char *const say[] = {"#0", "#1", "#49151", "#49152", "#65536", "#7x", "#", "# 7", "#-1", "empty", "Name", "NAME", "# 299 zeroes and 7", "255 long", "256 long", "MAKEINTATOM(5)", "MAKEINTATOM(0xC000)"};
    for (int i = 0; i < COUNT(names); i++) {
        USHORT a = 0xEEEE, b = 0xEEEE;
        ST s = 0, l = 0;
        GUARD(s = pRtlAddAtomToAtomTable(t, names[i], &a));
        printf("atom %s: ", say[i]);
        raised ? printf("exception %lx", raised) : printf("%lx %x", (ULONG)s, a);
        GUARD(l = pRtlLookupAtomInAtomTable(t, names[i], &b));
        raised ? printf(", lookup exception %lx\n", raised) : printf(", lookup %lx %x\n", (ULONG)l, b);
    }
    USHORT a = 0;
    pRtlAddAtomToAtomTable(t, L"Spelling", &a);
    for (ULONG n = 0; n <= 20; n += n < 4 ? 1 : 2) {
        WCHAR w[16];
        ULONG size = n, refs = 0xEE, flags = 0xEE;
        memset(w, 0x5A, sizeof w);
        ST s = pRtlQueryAtomInAtomTable(t, a, &refs, &flags, w, &size);
        printf("RtlQueryAtomInAtomTable of 8 letters into %lu bytes: %lx size %lu references %lu flags %lx ", n, (ULONG)s, size, refs, flags);
        put_w(w, 11);
        printf("\n");
    }
    ULONG size = 32, refs = 0xEE, flags = 0xEE;
    WCHAR w[16] = {0};
    X("RtlQueryAtomInAtomTable of the integer atom 7", pRtlQueryAtomInAtomTable(t, 7, &refs, &flags, w, &size));
    printf(" size %lu references %lu flags %lx ", size, refs, flags);
    put_w(w, -1);
    printf("\n");
    XL("RtlPinAtomInAtomTable of none", pRtlPinAtomInAtomTable(t, 0xC0FF));
    XL("RtlPinAtomInAtomTable of an integer", pRtlPinAtomInAtomTable(t, 7));
    XL("RtlPinAtomInAtomTable", pRtlPinAtomInAtomTable(t, a));
    XL("RtlDeleteAtomFromAtomTable of a pinned one", pRtlDeleteAtomFromAtomTable(t, a));
    XL("RtlDeleteAtomFromAtomTable of none", pRtlDeleteAtomFromAtomTable(t, 0xC0FF));
    // The global table, by a name of the program's own.
    F(ST NTAPI, NtAddAtom, (const WCHAR *, ULONG, USHORT *));
    F(ST NTAPI, NtDeleteAtom, (USHORT));
    F(ST NTAPI, NtQueryInformationAtom, (USHORT, int, void *, ULONG, ULONG *));
    if (!HAS(nt, NtAddAtom) || !HAS(nt, NtDeleteAtom) || !HAS(nt, NtQueryInformationAtom))
        return;
    a = 0;
    XL("NtAddAtom", pNtAddAtom(L"MinwineProbeAtom", 32, &a));
    for (ULONG n = 0; n <= 42; n += n < 12 ? 1 : 5) {
        union {
            struct {
                USHORT uses, flags, length;
                WCHAR name[24];
            } b;
            BYTE raw[64];
        } u;
        ULONG back = 0xEEEE;
        memset(&u, 0xEE, sizeof u);
        ST s = pNtQueryInformationAtom(a, 0, &u, n, &back);
        printf("NtQueryInformationAtom, %lu bytes: %lx returned %lu; ", n, (ULONG)s, back);
        put_bytes(&u, 12);
        printf("\n");
    }
    XL("NtAddAtom, no name", pNtAddAtom(NULL, 0, &a) & 0xFFFFFFFF);
    XL("NtDeleteAtom", pNtDeleteAtom((USHORT)GlobalFindAtomW(L"MinwineProbeAtom")));
}

// ---------------------------------------------------------------- text

static void addresses(void) {
    F(ST NTAPI, RtlIpv4StringToAddressW, (const WCHAR *, BOOLEAN, const WCHAR **, BYTE *));
    F(ST NTAPI, RtlIpv4StringToAddressExW, (const WCHAR *, BOOLEAN, BYTE *, USHORT *));
    F(ST NTAPI, RtlIpv6StringToAddressW, (const WCHAR *, const WCHAR **, BYTE *));
    F(ST NTAPI, RtlIpv6StringToAddressExW, (const WCHAR *, BYTE *, ULONG *, USHORT *));
    F(WCHAR *NTAPI, RtlIpv6AddressToStringW, (const BYTE *, WCHAR *));
    if (!HAS(nt, RtlIpv4StringToAddressW) || !HAS(nt, RtlIpv4StringToAddressExW) || !HAS(nt, RtlIpv6StringToAddressW) || !HAS(nt, RtlIpv6StringToAddressExW) ||
        !HAS(nt, RtlIpv6AddressToStringW))
        return;
    static const WCHAR *const four[] = {L"10.1.2.3", L"10.1.2", L"10.1", L"167838211", L"0x0A010203", L"012.1.2.3", L"10.1.2.3x", L"10.1.2.256", L"10.1.2.3.4", L"4294967296", L"0x100000001",
                                        L"10.08.2.3", L"10..2.3", L"", L"10.1.2.", L" 10.1.2.3", L"10.1.2.3:80", L"10.1.2.3:", L"10.1.2.3:99999", L"10.1.2.3:0x50", L"10.1.2.3:010", L"10.1.2.3:0"};
    for (int i = 0; i < COUNT(four); i++) {
        put_w(four[i], -1);
        for (int strict = 0; strict < 2; strict++) {
            BYTE a[4] = {0xEE, 0xEE, 0xEE, 0xEE}, b[4] = {0xEE, 0xEE, 0xEE, 0xEE};
            const WCHAR *end = NULL;
            USHORT port = 0xEEEE;
            printf("%s %lx end ", strict ? ", strict" : ":", (ULONG)pRtlIpv4StringToAddressW(four[i], (BOOLEAN)strict, &end, a));
            printf("%d ", end ? (int)(end - four[i]) : -1);
            put_bytes(a, 4);
            printf(", ex %lx ", (ULONG)pRtlIpv4StringToAddressExW(four[i], (BOOLEAN)strict, b, &port));
            put_bytes(b, 4);
            printf(" port %x", port);
        }
        printf("\n");
    }
    static const WCHAR *const six[] = {L"::", L"::1", L"1:2:3:4:5:6:7:8", L"1:2:3:4:5:6:7", L"1:2:3:4:5:6:7:8:9", L"12345::", L"1::2::3", L"::1.2.3.4", L"::ffff:1.2.3.4", L"1:2:3:4:5:6:1.2.3.4",
                                       L"1:2:3:4:5:6:7:1.2.3.4", L"::1.2.3", L"::1.2.3.400", L"::01.2.3.4", L"::0x1.2.3.4", L"fe80::1%5", L"fe80::1%", L"fe80::1%x", L"[::1]:80", L"[::1]", L"[::1", L"::1]", L"[::1]:0x50",
                                       L"[::1]:70000", L"[fe80::1%5]:443", L":1", L"1:", L"1::", L"::g", L"0001::00002", L""};
    for (int i = 0; i < COUNT(six); i++) {
        BYTE a[16], b[16];
        const WCHAR *end = NULL;
        ULONG scope = 0xEEEE;
        USHORT port = 0xEEEE;
        memset(a, 0xEE, 16);
        memset(b, 0xEE, 16);
        put_w(six[i], -1);
        printf(": %lx end ", (ULONG)pRtlIpv6StringToAddressW(six[i], &end, a));
        printf("%d ", end ? (int)(end - six[i]) : -1);
        put_bytes(a, 16);
        printf(", ex %lx ", (ULONG)pRtlIpv6StringToAddressExW(six[i], b, &scope, &port));
        put_bytes(b, 16);
        printf(" scope %lx port %x\n", scope, port);
    }
    static const USHORT groups[][8] = {
        {0, 0, 0, 0, 0, 0, 0, 0}, {0, 0, 0, 0, 0, 0, 0, 1}, {0, 0, 0, 0, 0, 0, 0x102, 0x304}, {0, 0, 0, 0, 0, 0, 0, 0x304}, {0, 0, 0, 0, 0, 0xFFFF, 0x102, 0x304}, {0, 0, 0, 0, 0, 0xFFFF, 0, 0x304},
        {0, 0, 0, 0, 0xFFFF, 0, 0x102, 0x304}, {0xFE80, 0, 0, 0, 0, 0x5EFE, 0x102, 0x304}, {0xFE80, 0, 0, 0, 0x200, 0x5EFE, 0x102, 0x304}, {1, 0, 2, 0, 0, 3, 0, 0}, {1, 0, 0, 2, 0, 0, 3, 4},
        {1, 0, 2, 3, 4, 5, 6, 7}, {1, 0, 0, 0, 2, 0, 0, 0}, {0x64, 0xFF9B, 0, 0, 0, 0, 0x102, 0x304}, {0, 1, 0, 0, 0, 0, 0x102, 0x304}, {0xABCD, 0xEF, 1, 1, 1, 1, 1, 0}};
    for (int i = 0; i < COUNT(groups); i++) {
        BYTE a[16];
        WCHAR w[64] = {0};
        for (int k = 0; k < 8; k++)
            a[2 * k] = (BYTE)(groups[i][k] >> 8), a[2 * k + 1] = (BYTE)groups[i][k];
        put_bytes(a, 16);
        WCHAR *end = pRtlIpv6AddressToStringW(a, w);
        printf(": ");
        put_w(w, -1);
        printf(" returns the end %d\n", (int)(end - w));
    }
}

static void short_names(void) {
    typedef struct {
        USHORT checksum;
        BOOLEAN inserted;
        UCHAR length;
        WCHAR name[8];
        ULONG extension_length;
        WCHAR extension[4];
        ULONG last;
    } Context;
    F(ST NTAPI, RtlGenerate8dot3Name, (UNICODE_STRING *, BOOLEAN, Context *, UNICODE_STRING *));
    if (!HAS(nt, RtlGenerate8dot3Name))
        return;
    static WCHAR *const names[] = {L"Long name of a file.text", L"Another long name.text", L"a.b.c.data", L"ab", L"[x]+y,z.c++", L"\x00E9t\x00E9 sans fin.txt", L"...", L".profile", L"nine45678"};
    for (int i = 0; i < COUNT(names); i++) {
        Context c = {0};
        WCHAR to[16];
        UNICODE_STRING in = {(USHORT)(2 * lstrlenW(names[i])), (USHORT)(2 * lstrlenW(names[i])), names[i]}, r = {0, 24, to};
        put_w(names[i], -1);
        for (int k = 0; k < 14; k++) {
            ST s = 0;
            GUARD(s = pRtlGenerate8dot3Name(&in, FALSE, &c, &r));
            if (raised || s) {
                printf(" %lx", raised ? raised : (ULONG)s);
                break;
            }
            printf(" ");
            put_w(to, r.Length / 2);
        }
        printf("\n");
    }
}

static void times(void) {
    typedef struct {
        SHORT year, month, day, hour, minute, second, ms, weekday;
    } Fields;
    F(BOOLEAN NTAPI, RtlCutoverTimeToSystemTime, (Fields *, LONGLONG *, LONGLONG *, BOOLEAN));
    F(void NTAPI, RtlTimeToTimeFields, (LONGLONG *, Fields *));
    F(BOOLEAN NTAPI, RtlTimeFieldsToTime, (Fields *, LONGLONG *));
    F(void NTAPI, RtlTimeToElapsedTimeFields, (LONGLONG *, Fields *));
    if (!HAS(nt, RtlCutoverTimeToSystemTime) || !HAS(nt, RtlTimeToTimeFields) || !HAS(nt, RtlTimeFieldsToTime) || !HAS(nt, RtlTimeToElapsedTimeFields))
        return;
    static const Fields cutovers[] = {{0, 3, 2, 2, 0, 0, 0, 0},    {0, 10, 5, 3, 0, 0, 0, 0},   {0, 6, 1, 0, 0, 0, 0, 6},    {2013, 9, 17, 4, 30, 0, 0, 0}, {2012, 9, 17, 4, 30, 0, 0, 0},
                                      {2014, 9, 17, 4, 30, 0, 0, 0}, {0, 0, 1, 2, 0, 0, 0, 0}, {0, 3, 6, 2, 0, 0, 0, 0}, {0, 3, 0, 2, 0, 0, 0, 0}, {0, 2, 5, 2, 0, 0, 0, 5}};
    static const Fields now[] = {{2013, 1, 15, 12, 0, 0, 0, 0}, {2013, 6, 15, 12, 0, 0, 0, 0}, {2013, 12, 15, 12, 0, 0, 0, 0}};
    for (int i = 0; i < COUNT(cutovers); i++) {
        const Fields *c = &cutovers[i];
        printf("cutover %d-%d day %d weekday %d %d:%02d", c->year, c->month, c->day, c->weekday, c->hour, c->minute);
        for (int n = 0; n < 3; n++)
            for (int this = 0; this < 2; this++) {
                LONGLONG at, r = 0;
                Fields f = now[n], g = *c;
                pRtlTimeFieldsToTime(&f, &at);
                BOOLEAN ok = 0;
                GUARD(ok = pRtlCutoverTimeToSystemTime(&g, &r, &at, (BOOLEAN)this));
                printf("; in month %d%s ", f.month, this ? " this year" : "");
                if (raised) {
                    printf("exception %lx", raised);
                    continue;
                }
                pRtlTimeToTimeFields(&r, &f);
                ok ? printf("%d-%d-%d %d:%02d", f.year, f.month, f.day, f.hour, f.minute) : printf("FALSE");
            }
        printf("\n");
    }
    static const LONGLONG spans[] = {0, 10000000, 864000000000ll * 40 + 36000000000ll * 5 + 123 * 10000, -10000000};
    for (int i = 0; i < COUNT(spans); i++) {
        Fields f = {77, 77, 77, 77, 77, 77, 77, 77};
        LONGLONG t = spans[i];
        pRtlTimeToElapsedTimeFields(&t, &f);
        printf("elapsed %lld: %d %d %d %d %d %d %d weekday %d\n", t, f.year, f.month, f.day, f.hour, f.minute, f.second, f.ms, f.weekday);
    }
    // The packing of the version, not the version.
    F(void NTAPI, RtlGetDeviceFamilyInfoEnum, (ULONGLONG *, ULONG *, ULONG *));
    F(ST NTAPI, RtlGetVersion, (OSVERSIONINFOW *));
    F(BOOLEAN NTAPI, RtlGetProductInfo, (ULONG, ULONG, ULONG, ULONG, ULONG *));
    if (HAS(nt, RtlGetDeviceFamilyInfoEnum) && HAS(nt, RtlGetVersion)) {
        ULONGLONG packed = 0;
        ULONG family = 0, form = 0;
        OSVERSIONINFOW v = {.dwOSVersionInfoSize = sizeof v};
        pRtlGetVersion(&v);
        pRtlGetDeviceFamilyInfoEnum(&packed, &family, &form);
        printf("device family %lu; its version is major, minor, build in 16 bits each: %d\n", family,
               (packed >> 48) == v.dwMajorVersion && ((packed >> 32) & 0xFFFF) == v.dwMinorVersion && ((packed >> 16) & 0xFFFF) == v.dwBuildNumber);
    }
    if (HAS(nt, RtlGetProductInfo))
        for (ULONG major = 4; major <= 11; major++) {
            ULONG type = 0xEEEEEEEE;
            printf("RtlGetProductInfo(%lu): %d type %s\n", major, pRtlGetProductInfo(major, 1, 0, 0, &type), type == 0xEEEEEEEE ? "left" : type == 0 ? "0" : type == 0xABCDABCD ? "unlicensed" : "given");
        }
}

static const Section sections[] = {
    {"args", arguments, UNKNOWN, 5},     {"heap", heap, 0, 0},            {"avl-ex", avl_ex, 3, 0},         {"trees", trees, 3, 0},           {"crc", crcs, 0, 0},
    {"random", random_numbers, 0, 0},    {"lznt1", lznt1, 0, 0},          {"compress", compressing, 0, 0},  {"resource", resources, 2, 0},    {"crt-classes", crt_classes, 0, 0},
    {"crt-compare", crt_compare, 0, 0},  {"crt-numbers", crt_numbers, 0, 0}, {"crt-formats", crt_formats, 8, 0}, {"crt-scan", crt_scan, 0, 0}, {"crt-invalid", crt_invalid, 19, 0},
    {"atoms", atoms, 0, 0},              {"address", addresses, 0, 0},    {"short-names", short_names, 0, 0}, {"time", times, 0, 0},
};

int main(int argc, char **argv) {
    return main_of("m11_waves_nt", sections, COUNT(sections), argc, argv);
}
