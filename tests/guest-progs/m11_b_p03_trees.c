// level: crt
// link: ntdll
// ntdll's splay links, red-black nodes and generic tables on splay trees
// (D1165). Expected output from Wine: the trees' shapes are printed by the
// indices of the nodes, and as hashes for the long random runs.

#include "m11_b_p03.h"

NT(Splay *) RtlSplay(Splay *);
NT(Splay *) RtlDelete(Splay *);
NT(void) RtlDeleteNoSplay(Splay *, Splay **);
NT(Splay *) RtlSubtreeSuccessor(Splay *);
NT(Splay *) RtlSubtreePredecessor(Splay *);
NT(Splay *) RtlRealSuccessor(Splay *);
NT(Splay *) RtlRealPredecessor(Splay *);
NT(void) RtlRbInsertNodeEx(RbTree *, Balanced *, BOOLEAN, Balanced *);
NT(void) RtlRbRemoveNode(RbTree *, Balanced *);
NT(void) RtlInitializeGenericTable(Table *, TableCompare, TableAllocate, TableFree, void *);
NT(void *) RtlInsertElementGenericTable(Table *, void *, ULONG, BOOLEAN *);
NT(BOOLEAN) RtlDeleteElementGenericTable(Table *, void *);
NT(void *) RtlLookupElementGenericTable(Table *, void *);
NT(void *) RtlEnumerateGenericTable(Table *, BOOLEAN);
NT(void *) RtlEnumerateGenericTableWithoutSplaying(Table *, void **);
NT(void *) RtlGetElementGenericTable(Table *, ULONG);
NT(ULONG) RtlNumberGenericTableElements(Table *);
NT(BOOLEAN) RtlIsGenericTableEmpty(Table *);

static Splay nodes[9];

static int id(const Splay *n) {
    return n ? (int)(n - nodes) : -1;
}

static void show(const Splay *n, const Splay *up) {
    if (!n) {
        printf("-");
        return;
    }
    printf("%d%s", id(n), n->Parent == up ? "" : "!");
    if (n->LeftChild || n->RightChild) {
        printf("(");
        show(n->LeftChild, n);
        printf(",");
        show(n->RightChild, n);
        printf(")");
    }
}

static void line(const char *name, int i, const Splay *root) {
    printf("%s %d: ", name, i);
    show(root, root);
    printf("\n");
}

static void hang(int p, int l, int r) {
    if (l >= 0) {
        nodes[p].LeftChild = &nodes[l];
        nodes[l].Parent = &nodes[p];
    }
    if (r >= 0) {
        nodes[p].RightChild = &nodes[r];
        nodes[r].Parent = &nodes[p];
    }
}

// A lopsided tree in the order of the indices.
static Splay *nine(void) {
    memset(nodes, 0, sizeof nodes);
    nodes[5].Parent = &nodes[5];
    hang(5, 2, 7);
    hang(2, 0, 4);
    hang(0, -1, 1);
    hang(4, 3, -1);
    hang(7, 6, 8);
    return &nodes[5];
}

static void splay(void) {
    for (int i = 0; i < 9; i++) {
        nine();
        printf("neighbours %d: %d %d %d %d\n", i, id(RtlSubtreePredecessor(&nodes[i])),
               id(RtlSubtreeSuccessor(&nodes[i])), id(RtlRealPredecessor(&nodes[i])), id(RtlRealSuccessor(&nodes[i])));
        line("splay", i, RtlSplay(&nodes[i]));
        nine();
        line("delete", i, RtlDelete(&nodes[i]));
        Splay *root = nine();
        RtlDeleteNoSplay(&nodes[i], &root);
        line("delete, no splay", i, root);
    }
    memset(nodes, 0, sizeof nodes);
    nodes[0].Parent = &nodes[0];
    line("delete the last", 0, RtlDelete(&nodes[0]));
}

typedef struct {
    Balanced node;
    int key, used;
} Item;

static Item items[200];

static ULONG hash(const Balanced *n, ULONG h) {
    if (!n)
        return h * 31 + 7;
    const Item *i = (const Item *)n;
    Balanced *up = (Balanced *)(n->ParentValue & ~(ULONG_PTR)3);
    h = h * 31 + (ULONG)i->key;
    h = h * 31 + (up ? (ULONG)((Item *)up)->key : 9999);
    h = h * 31 + (ULONG)(n->ParentValue & 3);
    return hash(n->Children[1], hash(n->Children[0], h));
}

static void insert(RbTree *t, Item *it) {
    Balanced *p = t->Root;
    BOOLEAN right = FALSE;
    while (p) {
        right = it->key > ((Item *)p)->key;
        if (!p->Children[right])
            break;
        p = p->Children[right];
    }
    RtlRbInsertNodeEx(t, p, right, &it->node);
    it->used = 1;
}

static void red_black(void) {
    RbTree t = {0};
    int count = 0;
    for (int i = 0; i < 200; i++) {
        items[i].key = i;
        memset(&items[i].node, 0xCC, sizeof items[i].node);
    }
    for (int step = 0; step < 2000; step++) {
        Item *it = &items[lcg(200)];
        int grow = (step / 500) % 2 == 0;
        if (!it->used && (grow || lcg(4) == 0)) {
            insert(&t, it);
            count++;
        } else if (it->used && (!grow || lcg(4) == 0)) {
            RtlRbRemoveNode(&t, &it->node);
            it->used = 0;
            count--;
        }
        if (step % 100 == 99)
            printf("red-black %d: %d nodes, min %d, %08lx\n", step, count, t.Min ? ((Item *)t.Min)->key : -1,
                   hash(t.Root, 1));
    }
    for (int i = 0; i < 200; i++)
        if (items[i].used)
            RtlRbRemoveNode(&t, &items[i].node);
    printf("red-black empty: %d %d\n", t.Root == NULL, t.Min == NULL);
}

static ULONG last_size;
static int live;

static ULONG NTAPI compare(Table *t, void *a, void *b) {
    (void)t;
    int x = *(int *)a, y = *(int *)b;
    return x < y ? 0 : x > y ? 1 : 2;
}
static void *NTAPI allocate(Table *t, ULONG size) {
    (void)t;
    last_size = size;
    live++;
    return HeapAlloc(GetProcessHeap(), 0, size);
}
static void NTAPI release(Table *t, void *p) {
    (void)t;
    live--;
    HeapFree(GetProcessHeap(), 0, p);
}

static int value(const int *p) {
    return p ? *p : -1;
}

static void table(void) {
    static int numbers[] = {5, 0, 11, 6, 1, 12, 7, 2, 13, 8, 3, 14, 9, 4, 15, 10};
    Table t;
    memset(&t, 0xCC, sizeof t);
    RtlInitializeGenericTable(&t, compare, allocate, release, &live);
    printf("new table: %d %d %d %d %lu %lu %d\n", t.TableRoot == NULL, t.InsertOrderList.Flink == &t.InsertOrderList,
           t.InsertOrderList.Blink == &t.InsertOrderList, t.OrderedPointer == &t.InsertOrderList,
           t.WhichOrderedElement, t.NumberGenericTableElements, t.TableContext == &live);
    int key = 6;
    printf("empty table: %d %d %d %d %lu %d\n", value(RtlLookupElementGenericTable(&t, &key)),
           RtlDeleteElementGenericTable(&t, &key), value(RtlEnumerateGenericTable(&t, TRUE)),
           value(RtlGetElementGenericTable(&t, 0)), RtlNumberGenericTableElements(&t), RtlIsGenericTableEmpty(&t));
    BOOLEAN fresh = 7;
    for (int i = 0; i < 16; i++) {
        int *p = RtlInsertElementGenericTable(&t, &numbers[i], sizeof(int), &fresh);
        quiet("insert", p && p != &numbers[i] && *p == numbers[i] && fresh == 1);
        quiet("the new node is the root", (char *)p - (char *)t.TableRoot == (ptrdiff_t)(last_size - sizeof(int)));
    }
    printf("header %s, %lu elements, empty %d\n",
           last_size == ((5 * sizeof(void *) + 7) & ~7ull) + sizeof(int) ? "ok" : "FAILED",
           RtlNumberGenericTableElements(&t), RtlIsGenericTableEmpty(&t));
    key = 13;
    printf("again: %d", value(RtlInsertElementGenericTable(&t, &key, sizeof key, &fresh)));
    printf(" new %d\n", fresh);
    key = 40;
    printf("without a flag: %d\n", value(RtlInsertElementGenericTable(&t, &key, sizeof key, NULL)));
    printf("by insertion:");
    for (ULONG i = 0; i < 18; i++)
        printf(" %d", value(RtlGetElementGenericTable(&t, i)));
    static const ULONG order[] = {2, 14, 13, 1, 15, 7, 10, 0};
    printf("\nout of order:");
    for (int i = 0; i < 8; i++) {
        printf(" %d", value(RtlGetElementGenericTable(&t, order[i])));
        printf("/%lu", t.WhichOrderedElement);
    }
    printf("\ndelete 40: %d", RtlDeleteElementGenericTable(&t, &key));
    printf(" again %d, ordered %lu %d\n", RtlDeleteElementGenericTable(&t, &key), t.WhichOrderedElement,
           t.OrderedPointer == &t.InsertOrderList);
    printf("sorted:");
    void *restart = NULL;
    Splay *root = t.TableRoot;
    for (int *p; (p = RtlEnumerateGenericTableWithoutSplaying(&t, &restart));)
        printf(" %d", *p);
    printf("\nthe root stayed: %d\nsplaying:", root == t.TableRoot);
    for (int *p = RtlEnumerateGenericTable(&t, TRUE); p; p = RtlEnumerateGenericTable(&t, FALSE)) {
        printf(" %d", *p);
        quiet("the root moves along", (char *)p - (char *)t.TableRoot == (ptrdiff_t)(last_size - sizeof(int)));
    }
    printf("\nfound:");
    for (key = -1; key < 17; key += 3)
        printf(" %d", value(RtlLookupElementGenericTable(&t, &key)));
    for (int i = 0; i < 16; i++)
        RtlDeleteElementGenericTable(&t, &numbers[i]);
    printf("\nemptied: %lu elements, %d blocks, empty %d\n", RtlNumberGenericTableElements(&t), live,
           RtlIsGenericTableEmpty(&t));
}

int main(void) {
    splay();
    red_black();
    table();
    return finish();
}
