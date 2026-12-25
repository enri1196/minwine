// level: crt
//
// M11: requests no address space can hold. Every size from SIZE_MAX down to
// SIZE_MAX - 79 (where a header or a rounding added to it wraps), through
// each function that takes one: NULL, with ERROR_NOT_ENOUGH_MEMORY or ENOMEM
// where Learn names an error, and the old block untouched. With
// HEAP_GENERATE_EXCEPTIONS, on the call or on the heap, STATUS_NO_MEMORY is
// raised instead (Learn, HeapAlloc and HeapReAlloc); a thread of its own takes
// it, since the exception does not continue.

#include <windows.h>
#include <errno.h>
#include <malloc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define NEAR_TOP 80

static HANDLE heap;
static char *kept;

static void fill(char *p) {
    for (int i = 0; i < 24; i++)
        p[i] = (char)(i * 7 + 1);
}
static int intact(const char *p) {
    for (int i = 0; i < 24; i++)
        if (p[i] != (char)(i * 7 + 1))
            return 0;
    return 1;
}

static void *heap_alloc(SIZE_T n) { return HeapAlloc(heap, 0, n); }
static void *heap_zeroed(SIZE_T n) { return HeapAlloc(heap, HEAP_ZERO_MEMORY, n); }
static void *heap_unlocked(SIZE_T n) { return HeapAlloc(heap, HEAP_NO_SERIALIZE, n); }
static void *heap_realloc(SIZE_T n) { return HeapReAlloc(heap, 0, kept, n); }
static void *heap_in_place(SIZE_T n) { return HeapReAlloc(heap, HEAP_REALLOC_IN_PLACE_ONLY, kept, n); }
static void *global_fixed(SIZE_T n) { return GlobalAlloc(GMEM_FIXED, n); }
static void *global_moveable(SIZE_T n) { return GlobalAlloc(GMEM_MOVEABLE, n); }
static void *local_fixed(SIZE_T n) { return LocalAlloc(LPTR, n); }
static void *local_moveable(SIZE_T n) { return LocalAlloc(LHND, n); }

static HGLOBAL moveable;
static void *global_realloc(SIZE_T n) { return GlobalReAlloc(moveable, n, GMEM_MOVEABLE); }

static void *plain(SIZE_T n) { return malloc(n); }
static void *aligned(SIZE_T n) { return _aligned_malloc(n, 64); }
static void *calloc_one(SIZE_T n) { return calloc(1, n); }
static void *calloc_many(SIZE_T n) { return calloc(n, 1); }
// The product passes SIZE_MAX by a few bytes at most.
static void *calloc_wraps(SIZE_T n) { return calloc(n / 2 + 1, 2 + n % 2 * 2); }
static char *crt_kept;
static void *crt_realloc(SIZE_T n) { return realloc(crt_kept, n); }
static void *crt_recalloc(SIZE_T n) { return _recalloc(crt_kept, 1, n); }
static void *crt_expand(SIZE_T n) { return _expand(crt_kept, n); }

static void each(const char *name, void *(*f)(SIZE_T), DWORD last_error, int error) {
    int null = 0, right = 0;
    for (SIZE_T k = 0; k < NEAR_TOP; k++) {
        SetLastError(0);
        errno = 0;
        null += f(SIZE_MAX - k) == NULL;
        right += (!last_error || GetLastError() == last_error) && (!error || errno == error);
    }
    printf("%s: %d of %d are NULL, %d with the error\n", name, null, NEAR_TOP, right);
}

static LONG CALLBACK caught(EXCEPTION_POINTERS *e) {
    if (e->ExceptionRecord->ExceptionCode == STATUS_NO_MEMORY)
        ExitThread(STATUS_NO_MEMORY);
    return EXCEPTION_CONTINUE_SEARCH;
}

typedef struct {
    HANDLE heap;
    DWORD flags;
    void *block;
    SIZE_T size;
} Request;

static DWORD CALLBACK request(void *p) {
    const Request *r = p;
    void *q = r->block ? HeapReAlloc(r->heap, r->flags, r->block, r->size) : HeapAlloc(r->heap, r->flags, r->size);
    return q ? 1 : 0;
}

static void raises(const char *name, HANDLE h, DWORD flags, void *block) {
    static const SIZE_T sizes[] = {SIZE_MAX, SIZE_MAX - 16, SIZE_MAX - 32, SIZE_MAX - 48};
    printf("%s:", name);
    for (int i = 0; i < 4; i++) {
        Request r = {h, flags, block, sizes[i]};
        DWORD code = 2;
        HANDLE t = CreateThread(NULL, 0, request, &r, 0, NULL);
        WaitForSingleObject(t, INFINITE);
        GetExitCodeThread(t, &code);
        CloseHandle(t);
        printf(" %lx", (unsigned long)code);
    }
    printf("\n");
}

int main(void) {
    heap = GetProcessHeap();
    kept = HeapAlloc(heap, 0, 24);
    moveable = GlobalAlloc(GMEM_MOVEABLE, 24);
    crt_kept = malloc(24);
    fill(kept);
    fill(crt_kept);
    fill(GlobalLock(moveable));
    GlobalUnlock(moveable);

    each("HeapAlloc", heap_alloc, 0, 0);
    each("HeapAlloc zeroed", heap_zeroed, 0, 0);
    each("HeapAlloc unlocked", heap_unlocked, 0, 0);
    each("HeapReAlloc", heap_realloc, 0, 0);
    each("HeapReAlloc in place", heap_in_place, 0, 0);
    printf("block: %d, %d bytes\n", intact(kept), (int)HeapSize(heap, 0, kept));
    each("GlobalAlloc", global_fixed, ERROR_NOT_ENOUGH_MEMORY, 0);
    each("GlobalAlloc moveable", global_moveable, ERROR_NOT_ENOUGH_MEMORY, 0);
    each("LocalAlloc", local_fixed, ERROR_NOT_ENOUGH_MEMORY, 0);
    each("LocalAlloc moveable", local_moveable, ERROR_NOT_ENOUGH_MEMORY, 0);
    each("GlobalReAlloc", global_realloc, ERROR_NOT_ENOUGH_MEMORY, 0);
    printf("block: %d, %d bytes\n", intact(GlobalLock(moveable)), (int)GlobalSize(moveable));
    GlobalUnlock(moveable);
    each("malloc", plain, 0, ENOMEM);
    each("calloc 1, n", calloc_one, 0, ENOMEM);
    each("calloc n, 1", calloc_many, 0, ENOMEM);
    each("calloc past SIZE_MAX", calloc_wraps, 0, ENOMEM);
    each("realloc", crt_realloc, 0, ENOMEM);
    each("_recalloc", crt_recalloc, 0, ENOMEM);
    each("_expand", crt_expand, 0, 0);
    each("_aligned_malloc", aligned, 0, ENOMEM);
    printf("block: %d, %d bytes\n", intact(crt_kept), (int)_msize(crt_kept));

    // The older CRT has the same heap below it.
    HMODULE old = LoadLibraryA("msvcrt.dll");
    void *(*old_malloc)(SIZE_T) = (void *)GetProcAddress(old, "malloc");
    void *(*old_calloc)(SIZE_T, SIZE_T) = (void *)GetProcAddress(old, "calloc");
    void *(*old_realloc)(void *, SIZE_T) = (void *)GetProcAddress(old, "realloc");
    char *block = old_malloc(24);
    int null = 0;
    fill(block);
    for (SIZE_T k = 0; k < NEAR_TOP; k++)
        null += !old_malloc(SIZE_MAX - k) + !old_calloc(1, SIZE_MAX - k) + !old_realloc(block, SIZE_MAX - k);
    printf("msvcrt: %d of %d are NULL, block %d\n", null, 3 * NEAR_TOP, intact(block));

    AddVectoredExceptionHandler(1, caught);
    HANDLE loud = HeapCreate(HEAP_GENERATE_EXCEPTIONS, 0, 0);
    HANDLE fixed = HeapCreate(HEAP_GENERATE_EXCEPTIONS, 0, 0x10000);
    void *of_loud = HeapAlloc(loud, 0, 24);
    raises("no flag", heap, 0, NULL);
    raises("flag on HeapAlloc", heap, HEAP_GENERATE_EXCEPTIONS, NULL);
    raises("flag on HeapReAlloc", heap, HEAP_GENERATE_EXCEPTIONS, kept);
    raises("flag on the heap, HeapAlloc", loud, 0, NULL);
    raises("flag on the heap, HeapReAlloc", loud, 0, of_loud);
    raises("flag on a fixed heap", fixed, 0, NULL);
    // The heap still works, and its lock is free.
    void *after = HeapAlloc(loud, 0, 100);
    printf("after: %d, valid %d %d\n", after != NULL, HeapValidate(loud, 0, NULL), HeapValidate(heap, 0, NULL));
    printf("heap of SIZE_MAX bytes: %d\n", HeapCreate(0, 0, SIZE_MAX) != NULL);
    return 0;
}
