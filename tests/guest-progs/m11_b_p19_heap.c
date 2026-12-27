// level: crt
//
// M11 (D1329): msvcrt's heap functions beyond malloc, its aligned blocks, and
// its sorting and searching (tests/conformance/m11_b_p19_heap). The scenarios
// are written from Microsoft Learn's pages of the functions named, not from
// another implementation's tests.
//
//   size.*    _msize, _expand; _get_heap_handle's heap holds malloc's blocks
//   heap.*    _heapchk, _heapmin, _heapset, a _heapwalk that finds a block
//   new.*     the new handler: _callnewh, and malloc under mode 1
//   aligned.* the aligned blocks: address, contents after a resize, offsets,
//             errors
//   sort.*    qsort, qsort_s, bsearch, bsearch_s
//   find.*    _lfind, _lsearch and their _s forms
#include <windows.h>
#define FUNCTIONS \
    X(int *, _errno, (void)) X(void *, malloc, (size_t)) X(void, free, (void *)) X(void *, calloc, (size_t, size_t)) \
    X(void *, realloc, (void *, size_t)) X(size_t, _msize, (void *)) X(void *, _expand, (void *, size_t)) \
    X(intptr_t, _get_heap_handle, (void)) X(int, _heapchk, (void)) X(int, _heapmin, (void)) \
    X(int, _heapset, (unsigned)) X(int, _heapwalk, (_HEAPINFO *)) X(int, _callnewh, (size_t)) \
    X(int, _resetstkoflw, (void)) \
    X(void *, _aligned_malloc, (size_t, size_t)) X(void *, _aligned_realloc, (void *, size_t, size_t)) \
    X(void *, _aligned_offset_malloc, (size_t, size_t, size_t)) \
    X(void *, _aligned_offset_realloc, (void *, size_t, size_t, size_t)) X(void, _aligned_free, (void *)) \
    X(void, qsort, (void *, size_t, size_t, compare)) \
    X(void, qsort_s, (void *, size_t, size_t, compare_s, void *)) \
    X(void *, bsearch, (const void *, const void *, size_t, size_t, compare)) \
    X(void *, bsearch_s, (const void *, const void *, size_t, size_t, compare_s, void *)) \
    X(void *, _lfind, (const void *, const void *, unsigned *, unsigned, compare)) \
    X(void *, _lfind_s, (const void *, const void *, unsigned *, size_t, compare_s, void *)) \
    X(void *, _lsearch, (const void *, void *, unsigned *, unsigned, compare)) \
    X(void *, _lsearch_s, (const void *, void *, unsigned *, size_t, compare_s, void *))
#include <errno.h>
#include <malloc.h>
#include <stdint.h>
typedef int(__cdecl *compare)(const void *, const void *);
typedef int(__cdecl *compare_s)(void *, const void *, const void *);
#include "m11_b_p19.h"

#ifdef _WIN64
#define SET_NEW_HANDLER "?_set_new_handler@@YAP6AH_K@ZP6AH0@Z@Z"
#define QUERY_NEW_HANDLER "?_query_new_handler@@YAP6AH_K@ZXZ"
#else
#define SET_NEW_HANDLER "?_set_new_handler@@YAP6AHI@ZP6AHI@Z@Z"
#define QUERY_NEW_HANDLER "?_query_new_handler@@YAP6AHI@ZXZ"
#endif
typedef int(__cdecl *new_handler)(size_t);
#define TOO_MUCH ((size_t)-1 - 4096)

static void size(void) {
    char *p = p_malloc(100);
    check("size.msize", p__msize(p), 100);
    // Windows' is a heap of msvcrt's own (run 52106714478), minwine's the process heap.
    printf("observe size.heap-handle: %d\n", (HANDLE)p__get_heap_handle() == GetProcessHeap());
    yes("size.heap-holds", HeapValidate((HANDLE)p__get_heap_handle(), 0, p));
    memset(p, 'x', 100);
    yes("size.expand-smaller", p__expand(p, 40) == p);
    check("size.expand-smaller.msize", p__msize(p), 40);
    yes("size.expand-kept", p[0] == 'x' && p[39] == 'x');
    ERR("size.expand-much", p__expand(p, TOO_MUCH) == 0, 1, ENOMEM);
    check("size.expand-much.msize", p__msize(p), 40);
    ERR("size.expand-null", p__expand(0, 10) == 0, 1, EINVAL);
    ERR("size.msize-null", (int)p__msize(0), -1, EINVAL);
    p_free(p);
    p = p_malloc(0);
    yes("size.malloc-0", p != 0);
    p_free(p);
    ERR("size.malloc-much", p_malloc(TOO_MUCH) == 0, 1, ENOMEM);
    ERR("size.calloc-product", p_calloc((size_t)1 << (sizeof(size_t) * 4), (size_t)1 << (sizeof(size_t) * 4)) == 0, 1, ENOMEM);
    check("size.resetstkoflw", p__resetstkoflw() != 0, 1);
}

// Walk the heap: whether the block at `want` is used, and how the walk ends.
static int walk(void *want, int *used, size_t *bytes) {
    _HEAPINFO info = {0};
    int r;
    *used = -1;
    for (int i = 0; i < 1000000 && (r = p__heapwalk(&info)) == _HEAPOK; i++)
        if ((void *)info._pentry == want) {
            *used = info._useflag;
            *bytes = info._size;
        }
    return r;
}

static void heap(void) {
    void *p = p_malloc(1234);
    int used;
    size_t bytes = 0;
    check("heap.check", p__heapchk(), _HEAPOK);
    check("heap.walk-end", walk(p, &used, &bytes), _HEAPEND);
    check("heap.walk-used", used, _USEDENTRY);
    yes("heap.walk-size", bytes >= 1234);
    ERR("heap.walk-null", p__heapwalk(0), _HEAPBADPTR, EINVAL);
    p_free(p);
    check("heap.min", p__heapmin(), 0);
    check("heap.set", p__heapset('z'), _HEAPOK);
    check("heap.check-after", p__heapchk(), _HEAPOK);
}

static int calls;
static size_t asked;
static int __cdecl twice(size_t n) {
    asked = n;
    return ++calls < 3;
}

static void new_handlers(void) {
    HMODULE m = GetModuleHandleW(MODULE);
    new_handler(__cdecl * set)(new_handler) = (void *)GetProcAddress(m, SET_NEW_HANDLER);
    new_handler(__cdecl * query)(void) = (void *)GetProcAddress(m, QUERY_NEW_HANDLER);
    int(__cdecl * set_mode)(int) = (void *)GetProcAddress(m, "?_set_new_mode@@YAHH@Z");
    int(__cdecl * query_mode)(void) = (void *)GetProcAddress(m, "?_query_new_mode@@YAHXZ");
    yes("new.exports", set && query && set_mode && query_mode);
    if (!set || !query || !set_mode || !query_mode) return;
    set_mode(0);
    check("new.none", p__callnewh(8), 0);
    yes("new.set", set(twice) == 0 && query() == twice);
    check("new.callnewh", p__callnewh(77), 1);
    check("new.callnewh.size", asked, 77);
    calls = 0;
    ERR("new.mode-0", p_malloc(TOO_MUCH) == 0, 1, ENOMEM);
    check("new.mode-0.calls", calls, 0);
    check("new.set-mode", set_mode(1), 0);
    check("new.query-mode", query_mode(), 1);
    ERR("new.mode-1", p_malloc(TOO_MUCH) == 0, 1, ENOMEM);
    check("new.mode-1.calls", calls, 3);
    yes("new.mode-1.size", asked == TOO_MUCH);
    ERR("new.bad-mode", set_mode(2), -1, EINVAL);
    check("new.mode-back", set_mode(0), 1);
    yes("new.reset", set(0) == twice && query() == 0);
}

static int filled(const unsigned char *p, int from, int to) {
    for (int i = from; i < to; i++)
        if (p[i] != (unsigned char)(i * 7)) return 0;
    return 1;
}

static void fill(unsigned char *p, int n) {
    for (int i = 0; i < n; i++) p[i] = (unsigned char)(i * 7);
}

static void aligned(void) {
    for (int a = 1; a <= 4096; a *= 16) {
        char name[40];
        unsigned char *p = p__aligned_malloc(100, a);
        sprintf(name, "aligned.malloc-%d", a);
        yes(name, p && (uintptr_t)p % a == 0);
        fill(p, 100);
        p = p__aligned_realloc(p, 9000, a);
        sprintf(name, "aligned.realloc-%d", a);
        yes(name, p && (uintptr_t)p % a == 0 && filled(p, 0, 100));
        p = p__aligned_realloc(p, 50, a);
        sprintf(name, "aligned.smaller-%d", a);
        yes(name, p && (uintptr_t)p % a == 0 && filled(p, 0, 50));
        p__aligned_free(p);
    }
    unsigned char *p = p__aligned_offset_malloc(200, 64, 12);
    yes("aligned.offset", p && ((uintptr_t)p + 12) % 64 == 0);
    fill(p, 200);
    p = p__aligned_offset_realloc(p, 500, 64, 12);
    yes("aligned.offset-realloc", p && ((uintptr_t)p + 12) % 64 == 0 && filled(p, 0, 200));
    p__aligned_free(p);
    p = p__aligned_realloc(0, 30, 32);
    yes("aligned.realloc-null", p && (uintptr_t)p % 32 == 0);
    yes("aligned.realloc-0", p__aligned_realloc(p, 0, 32) == 0);
    p__aligned_free(0);
    ERR("aligned.not-power", p__aligned_malloc(100, 24) == 0, 1, EINVAL);
    // An alignment of 0 is none (native run 51923981536, [aligned]; Learn: a power of 2).
    p = p__aligned_malloc(70, 0);
    yes("aligned.zero", p != 0);
    if (p) memset(p, 7, 70);
    p = p__aligned_realloc(p, 700, 0);
    yes("aligned.zero-realloc", p && p[0] == 7 && p[69] == 7);
    p__aligned_free(p);
    p = p__aligned_offset_malloc(70, 0, 3);
    yes("aligned.zero-offset", p != 0);
    p__aligned_free(p);
    ERR("aligned.offset-past", p__aligned_offset_malloc(100, 16, 100) == 0, 1, EINVAL);
    ERR("aligned.much", p__aligned_malloc(TOO_MUCH, 16) == 0, 1, ENOMEM);
}

typedef struct {
    int key;
    char pad[9];
} odd;

static int __cdecl by_int(const void *a, const void *b) { return (*(int *)a > *(int *)b) - (*(int *)a < *(int *)b); }
// The context is the sign of the order.
static int __cdecl by_int_s(void *context, const void *a, const void *b) { return *(int *)context * by_int(a, b); }
static int __cdecl by_key(const void *a, const void *b) { return ((odd *)a)->key - ((odd *)b)->key; }

static void numbers(const char *name, const int *v, int n) {
    printf("%s:", name);
    for (int i = 0; i < n; i++) printf(" %d", v[i]);
    printf("\n");
}

static void sort(void) {
    int v[] = {5, -3, 9, 0, 5, 1000000, -2147483647, 2, 8}, down = -1, up = 1;
    p_qsort(v, 9, sizeof *v, by_int);
    numbers("sort.qsort", v, 9);
    int key = 9;
    yes("sort.bsearch", p_bsearch(&key, v, 9, sizeof *v, by_int) == &v[7]);
    yes("sort.bsearch_s", p_bsearch_s(&key, v, 9, sizeof *v, by_int_s, &up) == &v[7]);
    key = 7;
    yes("sort.bsearch-none", p_bsearch(&key, v, 9, sizeof *v, by_int) == 0);
    yes("sort.bsearch_s-none", p_bsearch_s(&key, v, 9, sizeof *v, by_int_s, &up) == 0);
    p_qsort_s(v, 9, sizeof *v, by_int_s, &down);
    numbers("sort.qsort_s", v, 9);
    static odd o[700];
    int ok = 1;
    for (int i = 0; i < 700; i++) {
        o[i].key = (i * 7919) % 700;
        memset(o[i].pad, o[i].key & 0xff, sizeof o[i].pad);
    }
    p_qsort(o, 700, sizeof *o, by_key);
    for (int i = 0; i < 700; i++) ok &= o[i].key == i && (unsigned char)o[i].pad[8] == (i & 0xff);
    yes("sort.qsort-700", ok);
    int one = 1;
    ERR("sort.qsort-none", (p_qsort(&one, 0, 4, by_int), 0), 0, 0);
    ERR("sort.qsort_s-null-base", (p_qsort_s(0, 2, 4, by_int_s, 0), 0), 0, EINVAL);
    ERR("sort.qsort_s-null-compare", (p_qsort_s(&one, 1, 4, 0, 0), 0), 0, EINVAL);
    ERR("sort.qsort_s-width", (p_qsort_s(&one, 1, 0, by_int_s, 0), 0), 0, EINVAL);
    ERR("sort.bsearch_s-null-key", p_bsearch_s(0, &one, 1, 4, by_int_s, 0) == 0, 1, EINVAL);
    ERR("sort.bsearch-count", p_bsearch(&one, &one, (size_t)-1 / 4, 8, by_int) == 0, 1, EINVAL);
}

static void find(void) {
    int v[8] = {4, 2, 7}, key = 7, same = 1;
    unsigned n = 3;
    yes("find.lfind", p__lfind(&key, v, &n, sizeof *v, by_int) == &v[2]);
    yes("find.lfind_s", p__lfind_s(&key, v, &n, sizeof *v, by_int_s, &same) == &v[2]);
    key = 5;
    yes("find.lfind-none", p__lfind(&key, v, &n, sizeof *v, by_int) == 0);
    yes("find.lfind_s-none", p__lfind_s(&key, v, &n, sizeof *v, by_int_s, &same) == 0);
    check("find.count-kept", n, 3);
    yes("find.lsearch-added", p__lsearch(&key, v, &n, sizeof *v, by_int) == &v[3]);
    yes("find.lsearch-found", p__lsearch(&key, v, &n, sizeof *v, by_int) == &v[3]);
    key = 6;
    yes("find.lsearch_s-added", p__lsearch_s(&key, v, &n, sizeof *v, by_int_s, &same) == &v[4]);
    check("find.count", n, 5);
    numbers("find.array", v, n);
    ERR("find.lfind_s-null-count", p__lfind_s(&key, v, 0, 4, by_int_s, 0) == 0, 1, EINVAL);
    ERR("find.lsearch_s-null-key", p__lsearch_s(0, v, &n, 4, by_int_s, 0) == 0, 1, EINVAL);
    ERR("find.lsearch_s-width", p__lsearch_s(&key, v, &n, 0, by_int_s, 0) == 0, 1, EINVAL);
    ERR("find.lfind_s-null-base", p__lfind_s(&key, 0, &n, 4, by_int_s, 0) == 0, 1, EINVAL);
    ERR("find.lfind_s-null-compare", p__lfind_s(&key, v, &n, 4, 0, 0) == 0, 1, EINVAL);
}

int main(void) {
    load();
    size();
    heap();
    new_handlers();
    aligned();
    sort();
    find();
    return done();
}
