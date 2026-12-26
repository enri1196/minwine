// level: crt
// link: ntdll
// What Wine lacks of ntdll's trees (D1275, oracle = no): AVL nodes, generic
// tables on AVL trees, the "Full" functions, ANSI prefix tables and the
// pointer mapping. Self-checking.

#include "m11_b_p03.h"

NT(void) RtlAvlInsertNodeEx(Balanced **, Balanced *, BOOLEAN, Balanced *);
NT(void) RtlAvlRemoveNode(Balanced **, Balanced *);
NT(void) RtlRbRemoveNode(RbTree *, Balanced *);
NT(void) RtlRbInsertNodeEx(RbTree *, Balanced *, BOOLEAN, Balanced *);
NT(void) RtlInitializeGenericTable(Table *, TableCompare, TableAllocate, TableFree, void *);
NT(void *) RtlLookupElementGenericTableFull(Table *, void *, void **, ULONG *);
NT(void *) RtlInsertElementGenericTableFull(Table *, void *, ULONG, BOOLEAN *, void *, ULONG);
NT(ULONG) RtlNumberGenericTableElements(Table *);
NT(BOOLEAN) RtlDeleteElementGenericTable(Table *, void *);
NT(void) RtlInitializeGenericTableAvl(AvlTable *, TableCompare, TableAllocate, TableFree, void *);
NT(void *) RtlInsertElementGenericTableAvl(AvlTable *, void *, ULONG, BOOLEAN *);
NT(void *) RtlInsertElementGenericTableFullAvl(AvlTable *, void *, ULONG, BOOLEAN *, void *, ULONG);
NT(BOOLEAN) RtlDeleteElementGenericTableAvl(AvlTable *, void *);
NT(void) RtlDeleteElementGenericTableAvlEx(AvlTable *, void *);
NT(void *) RtlLookupElementGenericTableAvl(AvlTable *, void *);
NT(void *) RtlLookupElementGenericTableFullAvl(AvlTable *, void *, void **, ULONG *);
NT(void *) RtlLookupFirstMatchingElementGenericTableAvl(AvlTable *, void *, void **);
NT(void *) RtlEnumerateGenericTableAvl(AvlTable *, BOOLEAN);
NT(void *) RtlEnumerateGenericTableWithoutSplayingAvl(AvlTable *, void **);
typedef NTSTATUS(NTAPI *TableMatch)(AvlTable *, void *, void *);
NT(void *) RtlEnumerateGenericTableLikeADirectory(AvlTable *, TableMatch, void *, ULONG, void **, ULONG *, void *);
NT(void *) RtlGetElementGenericTableAvl(AvlTable *, ULONG);
NT(ULONG) RtlNumberGenericTableElementsAvl(AvlTable *);
NT(BOOLEAN) RtlIsGenericTableEmptyAvl(AvlTable *);
NT(void) PfxInitialize(PrefixTable *);
NT(BOOLEAN) PfxInsertPrefix(PrefixTable *, AnsiString *, PrefixEntry *);
NT(void) PfxRemovePrefix(PrefixTable *, PrefixEntry *);
NT(PrefixEntry *) PfxFindPrefix(PrefixTable *, AnsiString *);
NT(NTSTATUS) RtlCompareExchangePointerMapping(void *, void *, void **, void **);
NT(NTSTATUS) RtlQueryPointerMapping(void *, void **);
NT(NTSTATUS) RtlRemovePointerMapping(void *, void **);

typedef struct {
    Balanced node;
    int key, used;
} Item;

static Item items[100];

// The height below n, -100 or less for a broken tree.
static int height(const Balanced *n, const Balanced *up) {
    if (!n)
        return 0;
    int l = height(n->Children[0], n), r = height(n->Children[1], n);
    int balance = (int)(n->ParentValue & 3);
    if (((n->ParentValue ^ (ULONG_PTR)up) & ~(ULONG_PTR)3) || r - l != (balance == 3 ? -1 : balance))
        return -100;
    return (l > r ? l : r) + 1;
}

static void avl_nodes(void) {
    Balanced *root = NULL;
    int count = 0, bad = 0, most = 0;
    for (int i = 0; i < 100; i++)
        items[i].key = i;
    for (int step = 0; step < 2000; step++) {
        Item *it = &items[lcg(100)];
        if (it->used) {
            RtlAvlRemoveNode(&root, &it->node);
            count--;
        } else {
            Balanced *p = root;
            BOOLEAN right = FALSE;
            while (p) {
                right = it->key > ((Item *)p)->key;
                if (!p->Children[right])
                    break;
                p = p->Children[right];
            }
            RtlAvlInsertNodeEx(&root, p, right, &it->node);
            count++;
        }
        it->used = !it->used;
        most = count > most ? count : most;
        bad += height(root, NULL) < 0;
    }
    check("AVL nodes stay balanced", bad == 0 && most > 40);
}

// With bit 0 of Min set, a link is kept XORed with the address of the tree or
// the node it is in, NULL as NULL, and the colour as it is (run r1, D1330).
static Balanced *decoded(const void *owner, const void *link) {
    return link ? (Balanced *)((ULONG_PTR)link ^ (ULONG_PTR)owner) : NULL;
}

static Balanced *previous;

// Is the tree below n in order, with its parents right?
static int in_order(Balanced *n, Balanced *up, int *count) {
    if (!n)
        return 1;
    int ok = decoded(n, (void *)(n->ParentValue & ~(ULONG_PTR)3)) == up && in_order(decoded(n, n->Children[0]), n, count);
    ok &= !previous || ((Item *)previous)->key < ((Item *)n)->key;
    previous = n;
    ++*count;
    return ok && in_order(decoded(n, n->Children[1]), n, count);
}

static void encoded_nodes(void) {
    RbTree t = {NULL, (Balanced *)1};
    int ok = 1;
    for (int i = 0; i < 100; i++) {
        Item *it = &items[i * 37 % 100];
        Balanced *p = decoded(&t, t.Root);
        BOOLEAN right = FALSE;
        it->key = i * 37 % 100;
        while (p) {
            right = it->key > ((Item *)p)->key;
            Balanced *next = decoded(p, p->Children[right]);
            if (!next)
                break;
            p = next;
        }
        RtlRbInsertNodeEx(&t, p, right, &it->node);
        if (i >= 60)
            RtlRbRemoveNode(&t, &items[(i - 60) * 37 % 100].node);
        int count = 0;
        previous = NULL;
        ok &= in_order(decoded(&t, t.Root), NULL, &count) && count == (i < 60 ? i + 1 : 60);
        ok &= ((ULONG_PTR)t.Min & 1) == 1;
        Balanced *first = decoded(&t, t.Root);
        while (first && first->Children[0])
            first = decoded(first, first->Children[0]);
        ok &= decoded(&t, (void *)((ULONG_PTR)t.Min & ~(ULONG_PTR)1)) == first;
    }
    check("an encoded red-black tree", ok);
}

static int live, fail, ignore;

static ULONG NTAPI compare(Table *t, void *a, void *b) {
    (void)t;
    int x = *(int *)a >> ignore, y = *(int *)b >> ignore;
    return x < y ? 0 : x > y ? 1 : 2;
}
static void *NTAPI allocate(Table *t, ULONG size) {
    (void)t;
    if (fail)
        return NULL;
    live++;
    return HeapAlloc(GetProcessHeap(), 0, size);
}
static void NTAPI release(Table *t, void *p) {
    (void)t;
    live--;
    HeapFree(GetProcessHeap(), 0, p);
}

static int is(const int *p, int v) {
    return p && *p == v;
}

static void full(void) {
    Table t;
    RtlInitializeGenericTable(&t, compare, allocate, release, NULL);
    void *node = &t;
    ULONG where = 9;
    BOOLEAN fresh;
    int key = 10;
    check("full lookup in an empty table",
          !RtlLookupElementGenericTableFull(&t, &key, &node, &where) && where == 0 && node == &t);
    int *p = RtlInsertElementGenericTableFull(&t, &key, sizeof key, &fresh, node, where);
    check("full insertion", is(p, 10) && fresh);
    key = 5;
    check("full lookup, left",
          !RtlLookupElementGenericTableFull(&t, &key, &node, &where) && where == 2 && node == t.TableRoot);
    p = RtlInsertElementGenericTableFull(&t, &key, sizeof key, &fresh, node, where);
    check("full insertion, left", is(p, 5) && fresh && RtlNumberGenericTableElements(&t) == 2);
    key = 7;
    check("full lookup, between them",
          !RtlLookupElementGenericTableFull(&t, &key, &node, &where) && where == 2 && node == t.TableRoot->RightChild);
    key = 10;
    p = RtlLookupElementGenericTableFull(&t, &key, &node, &where);
    check("full lookup, found", is(p, 10) && where == 1 && node == t.TableRoot);
    check("full insertion, there", RtlInsertElementGenericTableFull(&t, &key, sizeof key, &fresh, node, where) == p && !fresh);
    fail = 1;
    key = 11;
    fresh = 1;
    RtlLookupElementGenericTableFull(&t, &key, &node, &where);
    check("no memory", !RtlInsertElementGenericTableFull(&t, &key, sizeof key, &fresh, node, where) && !fresh &&
                           RtlNumberGenericTableElements(&t) == 2);
    fail = 0;
    for (key = 5; key <= 10; key += 5)
        RtlDeleteElementGenericTable(&t, &key);
}

static NTSTATUS NTAPI every_third(AvlTable *t, void *user, void *data) {
    (void)t;
    int v = *(int *)user;
    if (v > *(int *)data)
        return (NTSTATUS)0xC0000273; // STATUS_NO_MORE_MATCHES
    return v % 3 ? (NTSTATUS)0xC0000272 : 0; // STATUS_NO_MATCH
}

static void avl_table(void) {
    AvlTable t;
    memset(&t, 0xCC, sizeof t);
    RtlInitializeGenericTableAvl(&t, compare, allocate, release, &live);
    check("a new AVL table", t.BalancedRoot.Parent == &t.BalancedRoot && !t.BalancedRoot.RightChild &&
                                 t.CompareRoutine == compare && t.AllocateRoutine == allocate &&
                                 t.FreeRoutine == release && t.TableContext == &live && !t.DepthOfTree);
    int key = 1;
    void *node = &t;
    ULONG where = 9;
    check("an empty AVL table",
          RtlIsGenericTableEmptyAvl(&t) && !RtlLookupElementGenericTableAvl(&t, &key) &&
              !RtlLookupElementGenericTableFullAvl(&t, &key, &node, &where) && where == 0 && node == &t &&
              !RtlDeleteElementGenericTableAvl(&t, &key) && !RtlEnumerateGenericTableAvl(&t, TRUE) &&
              !RtlGetElementGenericTableAvl(&t, 0));
    BOOLEAN fresh = 0;
    int ok = 1, before = live;
    for (int i = 0; i < 64; i++) {
        key = i * 37 % 64;
        fresh = 0;
        int *p = RtlInsertElementGenericTableAvl(&t, &key, sizeof key, &fresh);
        ok &= is(p, key) && fresh;
        fresh = 1;
        ok &= RtlInsertElementGenericTableAvl(&t, &key, sizeof key, &fresh) == p && !fresh;
    }
    check("AVL insertions", ok && live - before == 64 && RtlNumberGenericTableElementsAvl(&t) == 64 &&
                                !RtlIsGenericTableEmptyAvl(&t));
    check("the depth", t.DepthOfTree >= 7 && t.DepthOfTree <= 8);
    ok = 1;
    for (ULONG i = 0; i < 64; i++)
        ok &= is(RtlGetElementGenericTableAvl(&t, i * 29 % 64), (int)(i * 29 % 64));
    check("elements by sorted position", ok && !RtlGetElementGenericTableAvl(&t, 64));
    int n = 0;
    for (int *p = RtlEnumerateGenericTableAvl(&t, TRUE); p; p = RtlEnumerateGenericTableAvl(&t, FALSE))
        ok &= *p == n++;
    check("enumeration", ok && n == 64);
    node = NULL;
    n = 0;
    for (int *p; (p = RtlEnumerateGenericTableWithoutSplayingAvl(&t, &node));)
        ok &= *p == n++;
    check("enumeration with a key", ok && n == 64);

    key = 100;
    check("AVL full lookup, right", !RtlLookupElementGenericTableFullAvl(&t, &key, &node, &where) && where == 3);
    check("AVL full insertion", is(RtlInsertElementGenericTableFullAvl(&t, &key, sizeof key, &fresh, node, where), 100) && fresh);
    check("AVL full lookup, found", is(RtlLookupElementGenericTableFullAvl(&t, &key, &node, &where), 100) && where == 1);
    check("AVL deletion", RtlDeleteElementGenericTableAvl(&t, &key) && !RtlDeleteElementGenericTableAvl(&t, &key) &&
                              t.DeleteCount == 1 && !RtlLookupElementGenericTableAvl(&t, &key));

    // The "Ex" form takes the element's node, not its data (run r1).
    key = 200;
    RtlInsertElementGenericTableAvl(&t, &key, sizeof key, &fresh);
    RtlLookupElementGenericTableFullAvl(&t, &key, &node, &where);
    before = live;
    RtlDeleteElementGenericTableAvlEx(&t, node);
    check("AVL deletion by node", live == before - 1 && RtlNumberGenericTableElementsAvl(&t) == 64 &&
                                      !RtlLookupElementGenericTableAvl(&t, &key));
    before = live - 64;
    ULONG64 deleted = t.DeleteCount;
    check("its deletion is counted", deleted == 2);

    ignore = 3;
    key = 21;
    int *p = RtlLookupFirstMatchingElementGenericTableAvl(&t, &key, &node);
    check("the first of several matches", is(p, 16) && is(RtlEnumerateGenericTableWithoutSplayingAvl(&t, &node), 17));
    ignore = 0;

    ULONG deletes = 0;
    int limit = 20;
    node = NULL;
    key = 7;
    p = RtlEnumerateGenericTableLikeADirectory(&t, every_third, &limit, FALSE, &node, &deletes, &key);
    check("a directory's first match", is(p, 9) && deletes == 2);
    p = RtlEnumerateGenericTableLikeADirectory(&t, every_third, &limit, TRUE, &node, &deletes, &key);
    check("its next", is(p, 12));
    key = 12;
    RtlDeleteElementGenericTableAvl(&t, &key);
    p = RtlEnumerateGenericTableLikeADirectory(&t, every_third, &limit, TRUE, &node, &deletes, &key);
    check("after a deletion", is(p, 15) && deletes == 3);
    p = RtlEnumerateGenericTableLikeADirectory(&t, every_third, &limit, TRUE, &node, &deletes, &key);
    check("the last", is(p, 18));
    check("no more", !RtlEnumerateGenericTableLikeADirectory(&t, every_third, &limit, TRUE, &node, &deletes, &key));
    node = NULL;
    key = 63;
    check("without a match function",
          is(RtlEnumerateGenericTableLikeADirectory(&t, NULL, NULL, FALSE, &node, &deletes, &key), 63) &&
              !RtlEnumerateGenericTableLikeADirectory(&t, NULL, NULL, TRUE, &node, &deletes, &key));
    for (key = 0; key < 64; key++)
        RtlDeleteElementGenericTableAvl(&t, &key);
    check("an emptied AVL table", RtlIsGenericTableEmptyAvl(&t) && live == before && t.DepthOfTree == 0);
}

static PrefixEntry *find(PrefixTable *t, const char *s) {
    AnsiString full = {(USHORT)strlen(s), (USHORT)strlen(s), (char *)s};
    return PfxFindPrefix(t, &full);
}

static void prefixes(void) {
    static const char *names[] = {"\\a\\b", "\\a", "\\c\\d", "\\"};
    AnsiString s[4];
    PrefixEntry e[4], extra;
    PrefixTable t;
    PfxInitialize(&t);
    check("an empty prefix table", !find(&t, "\\a"));
    int ok = 1;
    for (int i = 0; i < 4; i++) {
        s[i] = (AnsiString){(USHORT)strlen(names[i]), (USHORT)strlen(names[i]), (char *)names[i]};
        ok &= PfxInsertPrefix(&t, &s[i], &e[i]);
        ok &= !PfxInsertPrefix(&t, &s[i], &extra);
    }
    check("prefix insertions", ok && e[0].Prefix == &s[0]);
    check("the longest prefix", find(&t, "\\a\\b\\c") == &e[0] && find(&t, "\\a\\b") == &e[0]);
    check("only whole components", find(&t, "\\a\\bc") == &e[1] && find(&t, "\\ab") == &e[3]);
    check("letter case counts", find(&t, "\\A") == &e[3]);
    check("a relative name", !find(&t, "a"));
    PfxRemovePrefix(&t, &e[1]);
    check("a removed prefix", find(&t, "\\a\\bc") == &e[3] && find(&t, "\\a\\b\\c") == &e[0]);
}

static void mapping(void) {
    void *key = &fails, *old = &key, *v = &old;
    void *one = (void *)1, *two = (void *)2, *three = (void *)3;
    check("no mapping", RtlQueryPointerMapping(key, &v) == (NTSTATUS)0xC0000225 && v == &old);
    check("a new mapping", RtlCompareExchangePointerMapping(key, one, NULL, &old) == 0 && !old);
    check("query", RtlQueryPointerMapping(key, &v) == 0 && v == one);
    check("a failed exchange", RtlCompareExchangePointerMapping(key, three, &two, &old) == 0x40000000 && old == one &&
                                   RtlQueryPointerMapping(key, &v) == 0 && v == one);
    check("an exchange", RtlCompareExchangePointerMapping(key, two, &one, &old) == 0x40000000 && old == one &&
                             RtlQueryPointerMapping(key, &v) == 0 && v == two);
    check("a replacement", RtlCompareExchangePointerMapping(key, three, NULL, NULL) == 0x40000000 &&
                               RtlQueryPointerMapping(key, &v) == 0 && v == three);
    check("a new mapping with a comparison",
          RtlCompareExchangePointerMapping(one, one, &two, &old) == 0 && old == two);
    check("removal", RtlRemovePointerMapping(key, &v) == 0 && v == three &&
                         RtlRemovePointerMapping(key, &v) == (NTSTATUS)0xC0000225 && RtlRemovePointerMapping(one, &v) == 0);
}

int main(void) {
    avl_nodes();
    encoded_nodes();
    full();
    avl_table();
    prefixes();
    mapping();
    return finish();
}
