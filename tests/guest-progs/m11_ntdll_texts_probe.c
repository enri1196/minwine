// level: crt
// cflags: -fms-extensions
//
// M11, D1430, observation only: what ntdll's texts, atom tables, zones, trees, hash
// tables and compression do when a pointer of the program's is bad, and when the links
// of a structure that lies in the program's memory are broken.
//
// Each part runs in a process of its own under this one as its debugger, which tells how
// it ends: some fail fast, and some may never end. With the argument `plain` there is no
// debugger. Nothing printed is an address.
#include "m11_ntdll_parts.h"

typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } STRING16;
typedef struct { USHORT Length, MaximumLength; char *Buffer; } STRING8;
#define F(name, ...) ((LONG(NTAPI *)(__VA_ARGS__))nt(#name))
#define PF(name, ...) ((void *(NTAPI *)(__VA_ARGS__))nt(#name))
typedef void *P;
typedef const WCHAR *T;

static HANDLE heap(void) { return GetProcessHeap(); }

/// `n` bytes whose end is the end of what can be read and written.
static BYTE *at_end(SIZE_T n) {
    SIZE_T room = (n + 4095) & ~(SIZE_T)4095;
    BYTE *p = VirtualAlloc(NULL, room + 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    DWORD old;
    VirtualProtect(p + room, 4096, PAGE_NOACCESS, &old);
    return p + room - n;
}

static void protect(void *at, DWORD how) {
    DWORD old;
    VirtualProtect(at, 1, how, &old);
}

/// A page with `n` bytes of `from` at its start, that can be read and not written.
static void *read_only(const void *from, SIZE_T n) {
    BYTE *p = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (from) memcpy(p, from, n);
    protect(p, PAGE_READONLY);
    return p;
}

/// Is `p` a block in use of the process heap?
static BOOL in_use(void *p) {
    PROCESS_HEAP_ENTRY e = {0};
    BOOL yes = FALSE;
    HeapLock(heap());
    while (HeapWalk(heap(), &e)) yes |= e.lpData == p && (e.wFlags & PROCESS_HEAP_ENTRY_BUSY);
    HeapUnlock(heap());
    return yes;
}

/// Run `call`, whose answer goes to `r`, and say how it ended.
static volatile LONG r;
#define SHOW(what, call)                                                        \
    do {                                                                        \
        r = 0x7777;                                                             \
        CAUGHT(r = (call));                                                     \
        printf("%s: %s %#lx", what, raised ? "raises" : "answers", raised ? raised : (DWORD)r); \
    } while (0)
#define MORE(...) (printf(", " __VA_ARGS__), printf("\n"), fflush(stdout))
#define END (printf("\n"), fflush(stdout))

/// 32 calls more, and the blocks that they leave.
#define LEFT(call)                                                              \
    do {                                                                        \
        int before_ = blocks();                                                 \
        for (int i_ = 0; i_ < 32; i_++) CAUGHT((void)(call));                     \
        before_ = blocks() - before_;                                           \
        printf(", 32 calls leave %s blocks", before_ < 8 ? "no" : before_ < 40 ? "32" : "more than 32"); \
    } while (0)

// ------------------------------------------------------- texts

static void copy_full(void) {
    static WCHAR from[0x8000];
    for (int i = 0; i < 0x8000; i++) from[i] = L'x';
    for (DWORD max = 0xFFFC; max <= 0xFFFF; max++) {
        WCHAR *to = HeapAlloc(heap(), 0, 0x10010);
        memset(to, 0xCC, 0x10010);
        STRING16 s = {0xFFFE, 0xFFFE, from}, d = {0, (USHORT)max, to};
        F(RtlCopyUnicodeString, P, P)(&d, &s);
        printf("copy.%lx: Length %x, behind it %x %x %x\n", max, d.Length, to[0x7FFE], to[0x7FFF], to[0x8000]);
    }
}

static void free_fixed(void) {
    static const char *const names[] = {"RtlFreeUnicodeString", "RtlFreeAnsiString", "RtlFreeOemString", "RtlFreeUTF8String"};
    for (int i = 0; i < 4; i++) {
        STRING16 s = {2, 4, HeapAlloc(heap(), 0, 16)};
        STRING16 *d = read_only(&s, sizeof s);
        FARPROC f = nt(names[i]);
        if (!f) { printf("%s: not there\n", names[i]); continue; }
        SHOW(names[i], (((void(NTAPI *)(P))f)(d), 0));
        MORE("the block is %s", in_use(s.Buffer) ? "in use" : "free");
        STRING16 e = {2, 4, HeapAlloc(heap(), 0, 16)};
        ((void(NTAPI *)(P))f)(&e);
        printf("%s: afterwards Length %u, MaximumLength %u, Buffer %s\n", names[i], e.Length, e.MaximumLength, e.Buffer ? "there" : "NULL");
        STRING16 z = {2, 4, NULL};
        ((void(NTAPI *)(P))f)(&z);
        printf("%s: with no buffer Length %u, MaximumLength %u\n", names[i], z.Length, z.MaximumLength);
    }
}

static void show16(const STRING16 *d) {
    printf(", Length %x, MaximumLength %x, Buffer %s", d->Length, d->MaximumLength, d->Buffer == (P)0x1110 ? "as it was" : d->Buffer ? "new" : "NULL");
}

/// Functions that make a text: from one that cannot be read, and for a place that
/// cannot be written.
static void makes(void) {
    const STRING16 was = {0x11, 0x12, (P)0x1110};
    STRING16 d, *fixed = read_only(&was, sizeof was);
    WCHAR *no16 = (WCHAR *)at_end(4);
    char *no8 = (char *)at_end(2);
    no16[0] = no16[1] = L'a', no8[0] = no8[1] = 'a';
    STRING16 s16 = {8, 10, no16}, good16 = {4, 6, L"ab"};
    STRING8 s8 = {4, 5, no8}, good8 = {2, 3, "ab"};
#define MAKES(what, bad, good_fixed)                                            \
    d = was; SHOW(what ".bad-text", bad); show16(&d); LEFT(bad); END;           \
    SHOW(what ".fixed-place", good_fixed); LEFT(good_fixed); END
    MAKES("create", F(RtlCreateUnicodeString, P, P)(&d, no16) & 0xFF, F(RtlCreateUnicodeString, P, P)(fixed, L"ab") & 0xFF);
    MAKES("create-from-asciiz", F(RtlCreateUnicodeStringFromAsciiz, P, P)(&d, no8) & 0xFF, F(RtlCreateUnicodeStringFromAsciiz, P, P)(fixed, "ab") & 0xFF);
    MAKES("duplicate", F(RtlDuplicateUnicodeString, ULONG, P, P)(1, &s16, &d), F(RtlDuplicateUnicodeString, ULONG, P, P)(1, &good16, fixed));
    MAKES("upcase", F(RtlUpcaseUnicodeString, P, P, BOOLEAN)(&d, &s16, 1), F(RtlUpcaseUnicodeString, P, P, BOOLEAN)(fixed, &good16, 1));
    MAKES("downcase", F(RtlDowncaseUnicodeString, P, P, BOOLEAN)(&d, &s16, 1), F(RtlDowncaseUnicodeString, P, P, BOOLEAN)(fixed, &good16, 1));
    MAKES("ansi-to-unicode", F(RtlAnsiStringToUnicodeString, P, P, BOOLEAN)(&d, &s8, 1), F(RtlAnsiStringToUnicodeString, P, P, BOOLEAN)(fixed, &good8, 1));
    MAKES("oem-to-unicode", F(RtlOemStringToUnicodeString, P, P, BOOLEAN)(&d, &s8, 1), F(RtlOemStringToUnicodeString, P, P, BOOLEAN)(fixed, &good8, 1));
    MAKES("unicode-to-ansi", F(RtlUnicodeStringToAnsiString, P, P, BOOLEAN)(&d, &s16, 1), F(RtlUnicodeStringToAnsiString, P, P, BOOLEAN)(fixed, &good16, 1));
    MAKES("unicode-to-oem", F(RtlUnicodeStringToOemString, P, P, BOOLEAN)(&d, &s16, 1), F(RtlUnicodeStringToOemString, P, P, BOOLEAN)(fixed, &good16, 1));
    MAKES("upcase-to-oem", F(RtlUpcaseUnicodeStringToOemString, P, P, BOOLEAN)(&d, &s16, 1), F(RtlUpcaseUnicodeStringToOemString, P, P, BOOLEAN)(fixed, &good16, 1));
    MAKES("utf8-to-unicode", F(RtlUTF8StringToUnicodeString, P, P, BOOLEAN)(&d, &s8, 1), F(RtlUTF8StringToUnicodeString, P, P, BOOLEAN)(fixed, &good8, 1));
    MAKES("unicode-to-utf8", F(RtlUnicodeStringToUTF8String, P, P, BOOLEAN)(&d, &s16, 1), F(RtlUnicodeStringToUTF8String, P, P, BOOLEAN)(fixed, &good16, 1));
}

static void ansi_char(void) {
    char *none = no_page(), *p = none;
    SHOW("ansi-char.bad-byte", (USHORT)F(RtlAnsiCharToUnicodeChar, P)(&p));
    MORE("the pointer has moved by %d", (int)(p - none));
}

// ------------------------------------------------------- atom tables

static P make_atoms(void) {
    P t = NULL;
    F(RtlCreateAtomTable, ULONG, P)(0, &t);
    return t;
}

static LONG usage(P t, const WCHAR *name) {
    USHORT a = 0;
    ULONG n = 0;
    if (F(RtlLookupAtomInAtomTable, P, const WCHAR *, P)(t, name, &a)) return 0;
    F(RtlQueryAtomInAtomTable, P, USHORT, P, P, P, P)(t, a, &n, NULL, NULL, NULL);
    return n;
}

static void atom_table(void) {
    P zero = NULL, fixed = read_only(&zero, sizeof zero);
    SHOW("atoms.create.fixed-place", F(RtlCreateAtomTable, ULONG, P)(0, fixed));
    LEFT(F(RtlCreateAtomTable, ULONG, P)(0, fixed)); END;
}

static void atom_names(void) {
    P t = make_atoms();
    USHORT a = 0x77;
    WCHAR *open = (WCHAR *)at_end(4);
    open[0] = open[1] = L'a';
    SHOW("atoms.add.bad-name", F(RtlAddAtomToAtomTable, P, P, P)(t, no_page(), &a)); MORE("atom %x", a);
    SHOW("atoms.add.open-name", F(RtlAddAtomToAtomTable, P, P, P)(t, open, &a)); MORE("atom %x", a);
    SHOW("atoms.add.after", F(RtlAddAtomToAtomTable, P, P, P)(t, L"after", &a)); MORE("atom %x", a);
    a = 0x77;
    SHOW("atoms.lookup.bad-name", F(RtlLookupAtomInAtomTable, P, P, P)(t, no_page(), &a)); MORE("atom %x", a);
    SHOW("atoms.integer.bad-name", F(RtlGetIntegerAtom, P, P)(no_page(), &a) & 0xFF); MORE("atom %x", a);
}

static void atom_places(void) {
    P t = make_atoms();
    P none = no_page();
    USHORT a = 0x77;
    SHOW("atoms.add.bad-place", F(RtlAddAtomToAtomTable, P, P, P)(t, L"one", none)); MORE("references %ld", usage(t, L"one"));
    SHOW("atoms.add.bad-place.again", F(RtlAddAtomToAtomTable, P, P, P)(t, L"one", none)); MORE("references %ld", usage(t, L"one"));
    SHOW("atoms.lookup.bad-place", F(RtlLookupAtomInAtomTable, P, P, P)(t, L"one", none)); END;
    SHOW("atoms.integer.bad-place", F(RtlGetIntegerAtom, P, P)(L"#12", none) & 0xFF); END;
    F(RtlAddAtomToAtomTable, P, P, P)(t, L"two", &a);
#define QUERY(what, u, f, n, l)                                                 \
    do {                                                                        \
        ULONG used = 0x77, flags = 0x77, length = 20;                           \
        WCHAR name[10] = L"?????";                                              \
        (void)used, (void)flags, (void)length;                                  \
        SHOW(what, F(RtlQueryAtomInAtomTable, P, USHORT, P, P, P, P)(t, a, u, f, n, l)); \
        MORE("usage %lx, flags %lx, length %lx, name %ls", used, flags, length, name); \
    } while (0)
    QUERY("atoms.query.good", &used, &flags, name, &length);
    QUERY("atoms.query.bad-usage", none, &flags, name, &length);
    QUERY("atoms.query.bad-flags", &used, none, name, &length);
    QUERY("atoms.query.bad-name", &used, &flags, none, &length);
    QUERY("atoms.query.bad-length", &used, &flags, name, none);
    WCHAR *two = (WCHAR *)at_end(4);
    QUERY("atoms.query.short-name", &used, &flags, two, &length);
    SHOW("atoms.after", F(RtlDeleteAtomFromAtomTable, P, USHORT)(t, a)); END;
}

// ------------------------------------------------------- zones

static void zones(void) {
    P none = no_page(), zone = NULL, look = NULL, b = (P)0x77;
    SHOW("zone.create.bad-place", F(RtlCreateMemoryZone, P, SIZE_T, ULONG)(none, 4096, 0)); END;
    SHOW("zone.create", F(RtlCreateMemoryZone, P, SIZE_T, ULONG)(&zone, 4096, 0)); END;
    SHOW("zone.allocate.bad-place", F(RtlAllocateMemoryZone, P, SIZE_T, P)(zone, 16, none)); END;
    SHOW("zone.allocate", F(RtlAllocateMemoryZone, P, SIZE_T, P)(zone, 16, &b)); END;
    SHOW("lookaside.create.bad-place", F(RtlCreateMemoryBlockLookaside, P, ULONG, SIZE_T, SIZE_T, SIZE_T)(none, 0, 4096, 16, 64)); END;
    SHOW("lookaside.create", F(RtlCreateMemoryBlockLookaside, P, ULONG, SIZE_T, SIZE_T, SIZE_T)(&look, 0, 4096, 16, 64)); END;
    SHOW("lookaside.allocate.bad-place", F(RtlAllocateMemoryBlockLookaside, P, SIZE_T, P)(look, 16, none)); END;
    SHOW("lookaside.allocate", F(RtlAllocateMemoryBlockLookaside, P, SIZE_T, P)(look, 16, &b)); END;
}

static P lookaside(P *block) {
    P look = NULL;
    F(RtlCreateMemoryBlockLookaside, P, ULONG, SIZE_T, SIZE_T, SIZE_T)(&look, 0, 4096, 16, 64);
    F(RtlAllocateMemoryBlockLookaside, P, SIZE_T, P)(look, 16, block);
    return look;
}

static void lookaside_bad(void) {
    P b, look = lookaside(&b), page_ = no_page();
    SHOW("lookaside.free.bad-block", F(RtlFreeMemoryBlockLookaside, P, P)(look, (BYTE *)page_ + 64)); END;
    SHOW("lookaside.free.after", F(RtlFreeMemoryBlockLookaside, P, P)(look, b)); END;
    SHOW("lookaside.allocate.after", F(RtlAllocateMemoryBlockLookaside, P, SIZE_T, P)(look, 16, &b)); END;
}

static void lookaside_foreign(void) {
    P b, look = lookaside(&b), other = VirtualAlloc(NULL, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    SHOW("lookaside.free.foreign", F(RtlFreeMemoryBlockLookaside, P, P)(look, (BYTE *)other + 64)); END;
}

static void lookaside_twice(void) {
    P b, look = lookaside(&b);
    SHOW("lookaside.free.once", F(RtlFreeMemoryBlockLookaside, P, P)(look, b)); END;
    SHOW("lookaside.free.twice", F(RtlFreeMemoryBlockLookaside, P, P)(look, b)); END;
}

// ------------------------------------------------------- the mapping of pointers

static void mapping(void) {
    P none = no_page(), was = (P)0x77, key = (P)0x1000, zero = NULL;
    if (!nt("RtlCompareExchangePointerMapping")) { printf("mapping: not there\n"); return; }
#define CX(k, v, c, p) F(RtlCompareExchangePointerMapping, P, P, P, P)(k, v, c, p)
#define ASK(k) F(RtlQueryPointerMapping, P, P)(k, &was)
    SHOW("mapping.bad-compare", CX(key, (P)0x10, none, &was)); was = (P)0x77, r = ASK(key); MORE("then %#lx, %lx", r, (DWORD)(SIZE_T)was);
    SHOW("mapping.bad-previous", CX(key, (P)0x20, &zero, none)); was = (P)0x77, r = ASK(key); MORE("then %#lx, %lx", r, (DWORD)(SIZE_T)was);
    SHOW("mapping.exists", CX(key, (P)0x30, NULL, &was)); MORE("previous %lx", (DWORD)(SIZE_T)was);
    SHOW("mapping.exists.bad-previous", CX(key, (P)0x40, NULL, none)); was = (P)0x77, r = ASK(key); MORE("then %#lx, %lx", r, (DWORD)(SIZE_T)was);
    SHOW("mapping.query.bad-place", F(RtlQueryPointerMapping, P, P)(key, none)); END;
    SHOW("mapping.remove.bad-place", F(RtlRemovePointerMapping, P, P)(key, none)); was = (P)0x77, r = ASK(key); MORE("then %#lx, %lx", r, (DWORD)(SIZE_T)was);
}

// ------------------------------------------------------- broken trees

typedef struct SPLAY { struct SPLAY *parent, *left, *right; } SPLAY;
static SPLAY s[8];

static const char *which(P n) {
    static char text[16];
    if (!n) return "NULL";
    sprintf(text, "node %d", (int)((SPLAY *)n - s));
    return text;
}
#define SPLAY_IS(what, call)                                                    \
    do {                                                                        \
        P n_ = NULL;                                                            \
        printf("%s\n", what), fflush(stdout);                                   \
        CAUGHT(n_ = call);                                                      \
        printf("%s: raises %#lx, %s\n", what, raised, which(n_)), fflush(stdout); \
    } while (0)

/// Two nodes that are each other's parent.
static void splay_parents(void) {
    s[0] = (SPLAY){&s[1], &s[1], NULL}, s[1] = (SPLAY){&s[0], &s[0], NULL};
    SPLAY_IS("splay.parents", PF(RtlSplay, P)(&s[0]));
}
/// Three nodes, each the parent of the next.
static void splay_ring(void) {
    for (int i = 0; i < 3; i++) s[i] = (SPLAY){&s[(i + 1) % 3], &s[(i + 2) % 3], NULL};
    SPLAY_IS("splay.ring", PF(RtlSplay, P)(&s[0]));
}
/// A right child whose left children go round.
static void splay_children(void) {
    s[0] = (SPLAY){&s[0], NULL, &s[1]}, s[1] = (SPLAY){&s[0], &s[2], NULL}, s[2] = (SPLAY){&s[1], &s[1], NULL};
    SPLAY_IS("splay.successor", PF(RtlRealSuccessor, P)(&s[0]));
}
static void splay_delete(void) {
    s[0] = (SPLAY){&s[0], &s[1], &s[3]}, s[3] = (SPLAY){&s[0], NULL, NULL};
    s[1] = (SPLAY){&s[0], NULL, &s[2]}, s[2] = (SPLAY){&s[1], NULL, &s[1]};
    SPLAY_IS("splay.delete", PF(RtlDelete, P)(&s[0]));
}
/// A node whose parent does not know it.
static void splay_stranger(void) {
    s[0] = (SPLAY){&s[0], NULL, NULL}, s[1] = (SPLAY){&s[0], NULL, NULL};
    SPLAY_IS("splay.stranger", PF(RtlSplay, P)(&s[1]));
}

typedef struct NODE { struct NODE *left, *right; ULONG_PTR parent; } NODE;
typedef struct { NODE *root, *min; } TREE;
static NODE n[16];
static TREE tree;
static BOOL red_black;

static void insert_node(NODE *parent, BOOLEAN right, NODE *node) {
    if (red_black) F(RtlRbInsertNodeEx, P, P, BOOLEAN, P)(&tree, parent, right, node);
    else F(RtlAvlInsertNodeEx, P, P, BOOLEAN, P)(&tree.root, parent, right, node);
}
static void remove_node(NODE *node) {
    if (red_black) F(RtlRbRemoveNode, P, P)(&tree, node);
    else F(RtlAvlRemoveNode, P, P)(&tree.root, node);
}
/// Nodes 1 to 9, in the order of their addresses, the last always the highest.
static void grow(void) {
    for (int i = 1; i < 10; i++) {
        NODE *at = tree.root;
        while (at && at->right) at = at->right;
        insert_node(at, 1, &n[i]);
    }
}
/// Some node that has a parent and two children.
static NODE *inner(void) {
    for (int i = 1; i < 10; i++) if ((n[i].parent & ~(ULONG_PTR)7) && n[i].left && n[i].right) return &n[i];
    return tree.root;
}
static NODE *leaf(void) {
    for (int i = 1; i < 10; i++) if (!n[i].left && !n[i].right) return &n[i];
    return tree.root;
}
static NODE *parent(NODE *x) { return (NODE *)(x->parent & ~(ULONG_PTR)7); }
static void set_parent(NODE *x, NODE *p) { x->parent = (ULONG_PTR)p | (x->parent & 7); }

static void balanced(const char *what) {
    char name[64];
    printf("%s.%s\n", red_black ? "rb" : "avl", what), fflush(stdout);
    grow();
    NODE *x = !strncmp(what, "leaf", 4) ? leaf() : inner();
    if (strstr(what, "stranger")) { NODE *p = parent(x); if (p->left == x) p->left = &n[12]; else p->right = &n[12]; set_parent(&n[12], p); }
    if (strstr(what, "other-parent")) set_parent(x, x == &n[1] ? &n[2] : &n[1]);
    if (strstr(what, "child-astray")) set_parent(x->left, &n[13]);
    if (strstr(what, "ring")) x->right = x->left = x;
    if (strstr(what, "own-parent")) set_parent(x, x);
    if (strstr(what, "insert")) CAUGHT(insert_node(x, 0, &n[14])); else CAUGHT(remove_node(x));
    sprintf(name, "%s.%s", red_black ? "rb" : "avl", what);
    printf("%s: raises %#lx\n", name, raised), fflush(stdout);
}
#define TREES(fn, what) static void rb_##fn(void) { red_black = TRUE, balanced(what); } static void avl_##fn(void) { red_black = FALSE, balanced(what); }
TREES(good, "remove")
TREES(stranger, "stranger")
TREES(other, "other-parent")
TREES(astray, "child-astray")
TREES(ring, "ring")
TREES(own, "own-parent")
TREES(leaf_insert, "leaf-insert-own-parent")
TREES(leaf_other, "leaf-insert-other-parent")
TREES(leaf_stranger, "leaf-insert-stranger")

// ------------------------------------------------------- generic tables

typedef struct { ULONG key; BYTE more[12]; } ITEM;
static int allocated, freed;
static ULONG NTAPI compare(P t, P a, P b) {
    (void)t;
    ULONG x = *(ULONG *)a, y = *(ULONG *)b;
    return x < y ? 0 : x > y ? 1 : 2;
}
static P NTAPI take(P t, ULONG bytes) { (void)t; allocated++; return HeapAlloc(heap(), 0, bytes); }
static void NTAPI give_back(P t, P at) { (void)t; freed++; HeapFree(heap(), 0, at); }

static void generic(BOOL avl) {
    static ULONG_PTR table[32];
    const char *w = avl ? "avl-table" : "table";
    char what[64];
    BYTE new = 0x77;
    ((void(NTAPI *)(P, P, P, P, P))nt(avl ? "RtlInitializeGenericTableAvl" : "RtlInitializeGenericTable"))(table, compare, take, give_back, NULL);
    P(NTAPI * insert)(P, P, ULONG, P) = (void *)nt(avl ? "RtlInsertElementGenericTableAvl" : "RtlInsertElementGenericTable");
    ULONG(NTAPI * count)(P) = (void *)nt(avl ? "RtlNumberGenericTableElementsAvl" : "RtlNumberGenericTableElements");
    P(NTAPI * each)(P, BOOLEAN) = (void *)nt(avl ? "RtlEnumerateGenericTableAvl" : "RtlEnumerateGenericTable");
    ITEM a = {5}, *half = (ITEM *)at_end(4);
    insert(table, &a, sizeof a, NULL);
    half->key = 7, allocated = freed = 0;
    sprintf(what, "%s.insert.bad-data", w);
    SHOW(what, (insert(table, half, sizeof *half, &new), 0));
    MORE("new %x, allocated %d, freed %d, elements %lu", new, allocated, freed, count(table));
    int seen = 0;
    CAUGHT(for (P e = each(table, 1); e && seen < 10; e = each(table, 0)) seen++);
    printf("%s: raises %#lx, %d elements seen\n", what, raised, seen);
    a.key = 9;
    sprintf(what, "%s.insert.bad-new", w);
    SHOW(what, (insert(table, &a, sizeof a, no_page()), 0));
    MORE("allocated %d, freed %d, elements %lu", allocated, freed, count(table));
}
static void table_splay(void) { generic(FALSE); }
static void table_avl(void) { generic(TRUE); }

/// The list of the order of insertion, whose head is the second pointer of the table,
/// has a last entry that does not know the head.
static void table_order(void) {
    static ULONG_PTR table[32];
    static LIST_ENTRY other;
    ITEM a = {5}, b = {6};
    ((void(NTAPI *)(P, P, P, P, P))nt("RtlInitializeGenericTable"))(table, compare, take, give_back, NULL);
    PF(RtlInsertElementGenericTable, P, P, ULONG, P)(table, &a, sizeof a, NULL);
    LIST_ENTRY *head = (LIST_ENTRY *)&table[1];
    printf("table.order: the head is %s\n", head->Flink->Flink == head ? "found" : "elsewhere"), fflush(stdout);
    head->Blink->Flink = &other;
    CAUGHT(PF(RtlInsertElementGenericTable, P, P, ULONG, P)(table, &b, sizeof b, NULL));
    printf("table.order: raises %#lx\n", raised);
}

// ------------------------------------------------------- hash tables

typedef struct { LIST_ENTRY link; ULONG_PTR signature; } ENTRY;
static ENTRY e[4];
static P hash;

static void hash_make(int entries) {
    F(RtlCreateHashTable, P, ULONG, ULONG)(&hash, 0, 0);
    // The same bucket, and signatures in their order.
    for (int i = 0; i < entries; i++) F(RtlInsertEntryHashTable, P, P, ULONG_PTR, P)(hash, &e[i], 5 + 128 * i, NULL);
}
#define HASHES(what, call) do { printf("%s\n", what), fflush(stdout); SHOW(what, call); END; } while (0)

static void hash_places(void) {
    P zero = NULL, fixed = read_only(&zero, sizeof zero), astray = no_page();
    SHOW("hash.create.fixed-place", F(RtlCreateHashTable, P, ULONG, ULONG)(fixed, 0, 0) & 0xFF);
    LEFT(F(RtlCreateHashTable, P, ULONG, ULONG)(fixed, 0, 0)); END;
    SHOW("hash.create.bad-table", F(RtlCreateHashTable, P, ULONG, ULONG)(&astray, 0, 0) & 0xFF);
    LEFT(F(RtlCreateHashTable, P, ULONG, ULONG)(&astray, 0, 0)); END;
}
static void hash_remove(void) { hash_make(3), e[0].link.Flink = &e[2].link; HASHES("hash.remove.broken", F(RtlRemoveEntryHashTable, P, P, P)(hash, &e[1], NULL) & 0xFF); }
static void hash_remove_back(void) { hash_make(3), e[2].link.Blink = &e[0].link; HASHES("hash.remove.broken-back", F(RtlRemoveEntryHashTable, P, P, P)(hash, &e[1], NULL) & 0xFF); }
static void hash_twice(void) {
    hash_make(3);
    HASHES("hash.remove.once", F(RtlRemoveEntryHashTable, P, P, P)(hash, &e[1], NULL) & 0xFF);
    HASHES("hash.remove.twice", F(RtlRemoveEntryHashTable, P, P, P)(hash, &e[1], NULL) & 0xFF);
}
static void hash_insert(void) { hash_make(3), e[1].link.Blink = &e[2].link; HASHES("hash.insert.broken", F(RtlInsertEntryHashTable, P, P, ULONG_PTR, P)(hash, &e[3], 5 + 128, NULL) & 0xFF); }
static void hash_ring(void) { hash_make(3), e[1].link.Flink = &e[0].link; HASHES("hash.lookup.ring", !!PF(RtlLookupEntryHashTable, P, ULONG_PTR, P)(hash, 5 + 128 * 9, NULL)); }
static void hash_enumerate(void) {
    ENTRY it[2];
    hash_make(2);
    F(RtlInitEnumerationHashTable, P, P)(hash, it);
    it[0].link.Flink = &e[0].link;
    HASHES("hash.end.broken", (F(RtlEndEnumerationHashTable, P, P)(hash, it), 0));
}
static void hash_expand(void) { hash_make(3), e[1].link.Flink = &e[0].link; for (int i = 0; i < 6; i++) HASHES("hash.expand.ring", F(RtlExpandHashTable, P)(hash) & 0xFF); }

// ------------------------------------------------------- prefix tables

typedef struct { USHORT code, length; P next; SPLAY links; STRING8 *prefix; } PREFIX;
static struct { USHORT code, length; P next; } names;
static PREFIX prefix[3];
static STRING8 paths[3] = {{2, 2, "\\a"}, {4, 4, "\\a\\b"}, {2, 2, "\\c"}};

static void prefix_make(void) {
    F(PfxInitialize, P)(&names);
    for (int i = 0; i < 3; i++) F(PfxInsertPrefix, P, P, P)(&names, &paths[i], &prefix[i]);
}
static void prefix_ring(void) {
    STRING8 full = {4, 4, "\\x\\y"};
    prefix_make();
    prefix[1].next = &prefix[1];
    SHOW("prefix.trees-ring", !!PF(PfxFindPrefix, P, P)(&names, &full)); END;
}
static void prefix_links(void) {
    STRING8 full = {2, 2, "\\b"};
    prefix_make();
    prefix[0].links.right = &prefix[2].links, prefix[0].links.left = &prefix[2].links;
    prefix[2].links.right = &prefix[0].links, prefix[2].links.left = &prefix[0].links;
    SHOW("prefix.links-ring", !!PF(PfxFindPrefix, P, P)(&names, &full)); END;
}

// ------------------------------------------------------- compression

static BYTE plain[20000], packed[40000], out[20000];

static void compression(void) {
    static const char *const names_[] = {"lznt1", "xpress", "huffman"};
    for (int i = 0; i < 20000; i++) plain[i] = (BYTE)(i % 251 ^ i / 700);
    for (int f = 2; f <= 4; f++) {
        ULONG work = 0, piece = 0, n_ = 0, n2 = 0x77;
        char what[64];
        const char *name = names_[f - 2];
        F(RtlGetCompressionWorkSpaceSize, USHORT, P, P)(f, &work, &piece);
        P room = HeapAlloc(heap(), 0, work + 65536);
        LONG ok = F(RtlCompressBuffer, USHORT, P, ULONG, P, ULONG, ULONG, P, P)(f, plain, sizeof plain, packed, sizeof packed, 4096, &n_, room);
        printf("%s: %#lx\n", name, ok);
#define PACK(src, dst, size) F(RtlCompressBuffer, USHORT, P, ULONG, P, ULONG, ULONG, P, P)(f, src, sizeof plain, dst, sizeof packed, 4096, size, room)
#define UNPACK(src, dst, size) F(RtlDecompressBufferEx, USHORT, P, ULONG, P, ULONG, P, P)(f, dst, sizeof plain, src, n_, size, room)
        BYTE *half = at_end(12000), *half_packed = at_end(n_ / 2), *half_out = at_end(12000), *half_room = at_end(n_ / 2);
        memcpy(half, plain, 12000), memcpy(half_packed, packed, n_ / 2);
        sprintf(what, "%s.compress.bad-source", name); SHOW(what, PACK(half, out, &n2)); LEFT(PACK(half, out, &n2)); MORE("size %lx", n2);
        n2 = 0x77, sprintf(what, "%s.compress.bad-room", name); SHOW(what, PACK(plain, half_room, &n2)); LEFT(PACK(plain, half_room, &n2)); MORE("size %lx", n2);
        n2 = 0x77, sprintf(what, "%s.compress.bad-size", name); SHOW(what, PACK(plain, packed, no_page())); END;
        n2 = 0x77, memset(out, 0xCC, sizeof out), sprintf(what, "%s.decompress.bad-source", name); SHOW(what, UNPACK(half_packed, out, &n2));
        MORE("size %lx, the first bytes are %s", n2, !memcmp(out, plain, 1000) ? "written" : "not written");
        n2 = 0x77, sprintf(what, "%s.decompress.bad-room", name); SHOW(what, UNPACK(packed, half_out, &n2));
        MORE("size %lx, the first bytes are %s", n2, !memcmp(half_out, plain, 1000) ? "written" : "not written");
        sprintf(what, "%s.decompress.bad-size", name); SHOW(what, UNPACK(packed, out, no_page())); END;
        if (f == 2) {
#define PIECE(src, dst) F(RtlDecompressFragment, USHORT, P, ULONG, P, ULONG, ULONG, P, P)(f, dst, 15000, src, n_, 100, &n2, room)
            n2 = 0x77; SHOW("lznt1.fragment.bad-source", PIECE(half_packed, out)); LEFT(PIECE(half_packed, out)); MORE("size %lx", n2);
            n2 = 0x77; SHOW("lznt1.fragment.bad-room", PIECE(packed, half_out)); LEFT(PIECE(packed, half_out)); MORE("size %lx", n2);
        }
    }
}

// ------------------------------------------------------- addresses and digests

static void addresses(void) {
    P none = no_page();
    DWORD ip = 0x77777777, size = 32;
    USHORT port = 0x7777;
    const WCHAR *end = NULL, *text = L"1.2.3.4:80";
    WCHAR room[32] = L"?";
    SHOW("ip4.parse.bad-end", F(RtlIpv4StringToAddressW, T, BOOLEAN, P, P)(L"1.2.3.4", 1, none, &ip)); MORE("address %lx", ip);
    SHOW("ip4.parse.bad-address", F(RtlIpv4StringToAddressW, T, BOOLEAN, P, P)(L"1.2.3.4", 1, &end, none)); MORE("end %s", end ? "written" : "not written");
    ip = 0x77777777;
    SHOW("ip4.parse-ex.bad-port", F(RtlIpv4StringToAddressExW, T, BOOLEAN, P, P)(text, 1, &ip, none)); MORE("address %lx", ip);
    SHOW("ip4.parse-ex.bad-address", F(RtlIpv4StringToAddressExW, T, BOOLEAN, P, P)(text, 1, none, &port)); MORE("port %x", port);
    SHOW("ip4.text-ex.bad-size", F(RtlIpv4AddressToStringExW, P, USHORT, P, P)(&ip, 0, room, none)); MORE("text %ls", room);
    SHOW("ip4.text-ex.bad-room", F(RtlIpv4AddressToStringExW, P, USHORT, P, P)(&ip, 0, none, &size)); MORE("size %lx", size);
}

static void digests(void) {
    BYTE context[256] = {0}, before[256];
    F(MD5Init, P)(context), memcpy(before, context, 256);
    BYTE *half = at_end(100);
    memset(half, 1, 100);
    SHOW("md5.update.bad-data", (F(MD5Update, P, P, ULONG)(context, half, 200), 0)); MORE("the context has %s", memcmp(before, context, 256) ? "changed" : "stayed");
    F(A_SHAInit, P)(context), memcpy(before, context, 256);
    SHOW("sha.update.bad-data", (F(A_SHAUpdate, P, P, ULONG)(context, half, 200), 0)); MORE("the context has %s", memcmp(before, context, 256) ? "changed" : "stayed");
}

// ------------------------------------------------------- asked in run A47

/// The text's end and what is behind it, for an odd length.
static void copy_odd(void) {
    STRING16 s = {5, 5, L"abcdef"};
    for (USHORT max = 5; max <= 8; max++) {
        BYTE to[12];
        memset(to, 0xCC, sizeof to);
        STRING16 d = {0, max, (P)to};
        F(RtlCopyUnicodeString, P, P)(&d, &s);
        printf("copy.odd.%x: Length %x, bytes", max, d.Length);
        for (int i = 0; i < 12; i++) printf(" %02x", to[i]);
        END;
    }
}

static void atom_missing(void) {
    P atoms = NULL;
    USHORT a = 0x77;
    F(RtlCreateAtomTable, ULONG, P)(7, &atoms);
    SHOW("atoms.lookup.missing", F(RtlLookupAtomInAtomTable, P, T, P)(atoms, L"none", &a)); MORE("atom %x", a);
    SHOW("atoms.lookup.missing.no-place", F(RtlLookupAtomInAtomTable, P, T, P)(atoms, L"none", NULL)); END;
    SHOW("atoms.lookup.missing.bad-place", F(RtlLookupAtomInAtomTable, P, T, P)(atoms, L"none", no_page())); END;
    a = 0x77;
    SHOW("atoms.lookup.empty", F(RtlLookupAtomInAtomTable, P, T, P)(atoms, L"", &a)); MORE("atom %x", a);
    a = 0x77;
    SHOW("atoms.add.empty", F(RtlAddAtomToAtomTable, P, T, P)(atoms, L"", &a)); MORE("atom %x", a);
}

/// The questions of `mapping`, one in each process.
#define MAPPING(part, call)                                                      \
    static void part(void) {                                                     \
        P none = no_page(), was = (P)0x77, key = (P)0x1000, zero = NULL;         \
        (void)none, (void)zero, (void)key;                                       \
        SHOW(#part, call);                                                       \
        printf(", previous %lx", (DWORD)(SIZE_T)was), was = (P)0x77;             \
        fflush(stdout), r = ASK(key), MORE("then %#lx, %lx", r, (DWORD)(SIZE_T)was); \
    }
MAPPING(mapping_new, CX(key, (P)0x10, NULL, &was))
MAPPING(mapping_exists, (CX(key, (P)0x10, NULL, NULL), CX(key, (P)0x20, NULL, &was)))
MAPPING(mapping_zero, CX(key, (P)0x10, &zero, &was))
MAPPING(mapping_bad_compare, CX(key, (P)0x10, none, &was))
MAPPING(mapping_bad_previous, CX(key, (P)0x10, NULL, none))
MAPPING(mapping_exists_bad_compare, (CX(key, (P)0x10, NULL, NULL), CX(key, (P)0x20, none, &was)))
MAPPING(mapping_exists_bad_previous, (CX(key, (P)0x10, NULL, NULL), CX(key, (P)0x20, NULL, none)))
MAPPING(mapping_query_bad, (CX(key, (P)0x10, NULL, NULL), F(RtlQueryPointerMapping, P, P)(key, none)))
MAPPING(mapping_remove_bad, (CX(key, (P)0x10, NULL, NULL), F(RtlRemovePointerMapping, P, P)(key, none)))

/// Nodes with no parent that are not the root: one that was in no tree, one that was taken
/// out before, and the only one, twice.
static void orphans(const char *what) {
    const char *kind = red_black ? "rb" : "avl";
    printf("%s.%s\n", kind, what), fflush(stdout);
    if (!strcmp(what, "only-twice")) insert_node(NULL, 0, &n[1]); else grow();
    NODE *x = !strcmp(what, "orphan") ? &n[12] : !strcmp(what, "only-twice") ? &n[1] : inner();
    if (x != &n[12]) {
        remove_node(x);
        printf("%s.%s: taken out once, the root is %s\n", kind, what, tree.root ? "there" : "NULL"), fflush(stdout);
    }
    CAUGHT(remove_node(x));
    printf("%s.%s: raises %#lx, the root is %s\n", kind, what, raised, tree.root ? "there" : "NULL"), fflush(stdout);
}
#define ORPHANS(fn, what) static void rb_##fn(void) { red_black = TRUE, orphans(what); } static void avl_##fn(void) { red_black = FALSE, orphans(what); }
ORPHANS(orphan, "orphan")
ORPHANS(twice, "twice")
ORPHANS(only_twice, "only-twice")

/// Which place the other address functions write first.
static void address_order(void) {
    P none = no_page();
    BYTE to[16];
    DWORD size = 64, scope = 0x77777777;
    USHORT port = 0x7777;
    WCHAR room[64] = L"?";
    const WCHAR *end = NULL;
    memset(to, 0x77, sizeof to);
    SHOW("ip4.parse.bad-text-end", F(RtlIpv4StringToAddressW, T, BOOLEAN, P, P)(L"1.2.x", 1, none, to)); MORE("address %x", to[0]);
    SHOW("ip6.parse.bad-end", F(RtlIpv6StringToAddressW, T, P, P)(L"1::2", none, to)); MORE("address %x %x", to[1], to[15]);
    SHOW("ip6.parse.bad-address", F(RtlIpv6StringToAddressW, T, P, P)(L"1::2", &end, none)); MORE("end %s", end ? "written" : "not written");
    memset(to, 0x77, sizeof to), end = NULL;
    SHOW("eth.parse.bad-end", F(RtlEthernetStringToAddressW, T, P, P)(L"01-02-03-04-05-06", none, to)); MORE("address %x", to[0]);
    SHOW("eth.parse.bad-address", F(RtlEthernetStringToAddressW, T, P, P)(L"01-02-03-04-05-06", &end, none)); MORE("end %s", end ? "written" : "not written");
    memset(to, 0x77, sizeof to);
    SHOW("ip6.parse-ex.bad-scope", F(RtlIpv6StringToAddressExW, T, P, P, P)(L"[1::2%3]:80", to, none, &port)); MORE("address %x, port %x", to[1], port);
    memset(to, 0x77, sizeof to), port = 0x7777;
    SHOW("ip6.parse-ex.bad-port", F(RtlIpv6StringToAddressExW, T, P, P, P)(L"[1::2%3]:80", to, &scope, none)); MORE("address %x, scope %lx", to[1], scope);
    scope = 0x77777777;
    SHOW("ip6.parse-ex.bad-address", F(RtlIpv6StringToAddressExW, T, P, P, P)(L"[1::2%3]:80", none, &scope, &port)); MORE("scope %lx, port %x", scope, port);
    SHOW("ip6.text-ex.bad-size", F(RtlIpv6AddressToStringExW, P, ULONG, USHORT, P, P)(to, 0, 0, room, none)); MORE("text %s", room[0] == L'?' ? "not written" : "written");
    SHOW("ip6.text-ex.bad-room", F(RtlIpv6AddressToStringExW, P, ULONG, USHORT, P, P)(to, 0, 0, none, &size)); MORE("size %lx", size);
    size = 3;
    SHOW("ip4.text-ex.short", F(RtlIpv4AddressToStringExW, P, USHORT, P, P)(to, 0, none, &size)); MORE("size %lx", size);
}

#define PART(f) {#f, f, FALSE}
#define BOTH(f) PART(rb_##f), PART(avl_##f)
static const Part parts[] = {
    PART(copy_full), PART(free_fixed), PART(makes), PART(ansi_char), PART(atom_table), PART(atom_names), PART(atom_places),
    PART(zones), PART(lookaside_bad), PART(lookaside_foreign), PART(lookaside_twice), PART(mapping),
    PART(splay_parents), PART(splay_ring), PART(splay_children), PART(splay_delete), PART(splay_stranger),
    BOTH(good), BOTH(stranger), BOTH(other), BOTH(astray), BOTH(ring), BOTH(own), BOTH(leaf_insert), BOTH(leaf_other), BOTH(leaf_stranger),
    PART(table_splay), PART(table_avl), PART(table_order),
    PART(hash_places), PART(hash_remove), PART(hash_remove_back), PART(hash_twice), PART(hash_insert), PART(hash_ring), PART(hash_enumerate), PART(hash_expand),
    PART(prefix_ring), PART(prefix_links), PART(compression), PART(addresses), PART(digests),
    PART(copy_odd), PART(atom_missing), PART(mapping_new), PART(mapping_exists), PART(mapping_zero), PART(mapping_bad_compare),
    PART(mapping_bad_previous), PART(mapping_exists_bad_compare), PART(mapping_exists_bad_previous), PART(mapping_query_bad),
    PART(mapping_remove_bad), BOTH(orphan), BOTH(twice), BOTH(only_twice), PART(address_order),
};

/// Part `name` in a process that this one debugs: how it ends.
static void watch(const char *name) {
    char path[MAX_PATH], line[MAX_PATH + 60];
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    GetModuleFileNameA(NULL, path, sizeof path);
    sprintf(line, "\"%s\" part %s", path, name);
    if (!CreateProcessA(path, line, NULL, NULL, TRUE, DEBUG_ONLY_THIS_PROCESS, NULL, NULL, &si, &pi)) { printf("%s: no process\n", name); return; }
    DWORD end = GetTickCount() + 4000;
    BOOL stopped = FALSE;
    for (;;) {
        DEBUG_EVENT d;
        LONG left = (LONG)(end - GetTickCount());
        if (!WaitForDebugEvent(&d, left > 0 ? left : 0)) {
            if (stopped) break;
            printf("%s: does not end\n", name);
            stopped = TRUE, end = GetTickCount() + 4000;
            TerminateProcess(pi.hProcess, 1);
            continue;
        }
        DWORD how = DBG_CONTINUE;
        if (d.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) CloseHandle(d.u.CreateProcessInfo.hFile);
        if (d.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) CloseHandle(d.u.LoadDll.hFile);
        if (d.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
            EXCEPTION_RECORD *x = &d.u.Exception.ExceptionRecord;
            if (x->ExceptionCode != EXCEPTION_BREAKPOINT && x->ExceptionCode != 0x4000001F) how = DBG_EXCEPTION_NOT_HANDLED;
            if (x->ExceptionCode == 0xC0000409) printf("%s: fails fast, code %lu\n", name, x->NumberParameters ? (DWORD)x->ExceptionInformation[0] : ~0ul);
            else if (!d.u.Exception.dwFirstChance) printf("%s: ends by exception %#lx\n", name, x->ExceptionCode);
        }
        DWORD code = d.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT ? d.u.ExitProcess.dwExitCode : 0;
        ContinueDebugEvent(d.dwProcessId, d.dwThreadId, how);
        if (d.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) {
            if (code && !stopped) printf("%s: exit code %#lx\n", name, code);
            break;
        }
    }
    fflush(stdout);
    CloseHandle(pi.hThread), CloseHandle(pi.hProcess);
}

int main(int argc, char **argv) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    if (argc == 3) return run_parts(parts, sizeof parts / sizeof *parts, argc, argv);
    for (size_t i = 0; i < sizeof parts / sizeof *parts; i++) {
        printf("-- %s\n", parts[i].name), fflush(stdout);
        if (argc == 2) run_part(parts[i].name); else watch(parts[i].name);
    }
    printf("done\n");
    return 0;
}
