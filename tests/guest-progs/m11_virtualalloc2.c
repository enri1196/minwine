// level: crt
// cflags: -D_WIN32_WINNT=0x0A00
//
// M11 slice 3c (D838): VirtualAlloc2, VirtualAlloc2FromApp and
// NtAllocateVirtualMemoryEx (the EOS SDK The Last of Us Part I ships calls
// VirtualAlloc2), checked against native run 48995863837 of
// m11_filemem_probe (docs/m11-evidence/three-games/run-48995863837).
// Placeholders exist on Windows and not here: their valid requests are
// ERROR_NOT_SUPPORTED in minwine (D838), checked as such and marked.
//
// Self-checking (D49): "FAIL <what>" for each difference, the failure count
// as the exit code. No address is printed.
#include <stdio.h>
#include <windows.h>

static int failures;

static void verify(const char *what, int ok) {
    printf("%s: %s\n", what, ok ? "ok" : "FAILED");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

typedef struct {
    ULONG64 type;
    ULONG64 value;
} param_t;

typedef struct {
    ULONG64 lowest, highest, alignment;
} requirements_t;

typedef PVOID(WINAPI *alloc2_fn)(HANDLE, PVOID, SIZE_T, ULONG, ULONG, param_t *, ULONG);
typedef LONG(NTAPI *nt_alloc_ex_fn)(HANDLE, PVOID *, SIZE_T *, ULONG, ULONG, param_t *, ULONG);

static alloc2_fn alloc2, alloc2_app;
static nt_alloc_ex_fn nt_alloc_ex;

/// VirtualAlloc2's answer: NULL with `err`, or an address meeting `align`
/// (then freed).
static void expect(const char *what, PVOID p, DWORD err, ULONG64 align) {
    DWORD e = GetLastError();
    int ok = err ? (p == NULL && e == err) : (p != NULL && ((ULONG64)p % align) == 0);
    verify(what, ok);
    if (!ok) printf("  got %s err=%lu\n", p ? "an address" : "NULL", e);
    if (p) VirtualFree(p, 0, MEM_RELEASE);
}

static PVOID with_requirements(ULONG64 lowest, ULONG64 highest, ULONG64 alignment, SIZE_T size) {
    requirements_t r = {lowest, highest, alignment};
    param_t p = {1, (ULONG64)(ULONG_PTR)&r};
    SetLastError(0);
    return alloc2(NULL, NULL, size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, &p, 1);
}

int main(void) {
    const ULONG rc = MEM_RESERVE | MEM_COMMIT;
    HMODULE kb = GetModuleHandleW(L"kernelbase.dll");
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    alloc2 = (alloc2_fn)(void *)GetProcAddress(kb, "VirtualAlloc2");
    alloc2_app = (alloc2_fn)(void *)GetProcAddress(kb, "VirtualAlloc2FromApp");
    nt_alloc_ex = (nt_alloc_ex_fn)(void *)GetProcAddress(nt, "NtAllocateVirtualMemoryEx");
    verify("exports", alloc2 && alloc2_app && nt_alloc_ex && GetProcAddress(nt, "ZwAllocateVirtualMemoryEx"));
    if (!alloc2 || !alloc2_app || !nt_alloc_ex) return 1;

    SetLastError(0);
    PVOID p = alloc2(NULL, NULL, 0x10000, rc, PAGE_READWRITE, NULL, 0);
    MEMORY_BASIC_INFORMATION mbi;
    verify("va2-plain", p && ((ULONG_PTR)p & 0xFFFF) == 0 && VirtualQuery(p, &mbi, sizeof mbi) &&
                            mbi.Type == MEM_PRIVATE && mbi.State == MEM_COMMIT);
    if (p) {
        *(volatile int *)p = 1;
        VirtualFree(p, 0, MEM_RELEASE);
    }
    SetLastError(0);
    expect("va2-current-process", alloc2(GetCurrentProcess(), NULL, 0x1000, rc, PAGE_READWRITE, NULL, 0), 0, 0x10000);
    SetLastError(0);
    expect("va2-size-0", alloc2(NULL, NULL, 0, rc, PAGE_READWRITE, NULL, 0), 87, 1);
    SetLastError(0);
    expect("va2-reserve-only", alloc2(NULL, NULL, 0x10000, MEM_RESERVE, PAGE_READWRITE, NULL, 0), 0, 0x10000);
    SetLastError(0);
    expect("va2-commit-only-no-base", alloc2(NULL, NULL, 0x1000, MEM_COMMIT, PAGE_READWRITE, NULL, 0), 0, 0x10000);
    SetLastError(0);
    expect("va2-protect-0", alloc2(NULL, NULL, 0x1000, rc, 0, NULL, 0), 87, 1);
    SetLastError(0);
    expect("va2-count-with-null-array", alloc2(NULL, NULL, 0x1000, rc, PAGE_READWRITE, NULL, 1), 87, 1);

    expect("va2-highest-2g", with_requirements(0, 0x7FFFFFFF, 0, 0x10000), 0, 0x10000);
    expect("va2-lowest-16t", with_requirements(0x100000000000ull, 0, 0, 0x10000), 0, 0x10000);
    expect("va2-window-16t-4g", with_requirements(0x100000000000ull, 0x1000FFFFFFFFull, 0, 0x10000), 0, 0x10000);
    PVOID w = with_requirements(0x100000000000ull, 0x1000FFFFFFFFull, 0, 0x10000);
    verify("va2-window-in-range", w && (ULONG64)w >= 0x100000000000ull && (ULONG64)w < 0x100100000000ull);
    if (w) VirtualFree(w, 0, MEM_RELEASE);
    expect("va2-align-64k", with_requirements(0, 0, 0x10000, 0x10000), 0, 0x10000);
    expect("va2-align-1m", with_requirements(0, 0, 0x100000, 0x10000), 0, 0x100000);
    expect("va2-align-1g", with_requirements(0, 0, 0x40000000, 0x10000), 0, 0x40000000);
    expect("va2-requirements-zero", with_requirements(0, 0, 0, 0x10000), 0, 0x10000);
    expect("va2-align-4k", with_requirements(0, 0, 0x1000, 0x10000), 87, 1);
    expect("va2-align-192k", with_requirements(0, 0, 0x30000, 0x10000), 87, 1);
    expect("va2-highest-not-ffff", with_requirements(0, 0x7FFFF000, 0, 0x10000), 87, 1);
    expect("va2-lowest-unaligned", with_requirements(0x1000, 0, 0, 0x10000), 87, 1);
    expect("va2-lowest-above-highest", with_requirements(0x20000, 0x1FFFF, 0, 0x10000), 87, 1);
    expect("va2-window-too-small", with_requirements(0x100000, 0x10FFFF, 0, 0x20000), 87, 1);

    requirements_t r = {0, 0, 0};
    param_t two[2] = {{1, (ULONG64)(ULONG_PTR)&r}, {1, (ULONG64)(ULONG_PTR)&r}};
    SetLastError(0);
    expect("va2-two-requirements", alloc2(NULL, NULL, 0x1000, rc, PAGE_READWRITE, two, 2), 87, 1);
    param_t one = {1, (ULONG64)(ULONG_PTR)&r};
    SetLastError(0);
    expect("va2-base-with-requirements",
           alloc2(NULL, (PVOID)0x500000000ull, 0x1000, rc, PAGE_READWRITE, &one, 1), 87, 1);
    param_t bad = {1 | (1ull << 8), (ULONG64)(ULONG_PTR)&r};
    SetLastError(0);
    expect("va2-reserved-bits", alloc2(NULL, NULL, 0x1000, rc, PAGE_READWRITE, &bad, 1), 87, 1);
    param_t null_req = {1, 0};
    SetLastError(0);
    expect("va2-null-requirements", alloc2(NULL, NULL, 0x1000, rc, PAGE_READWRITE, &null_req, 1), 998, 1);
    static const ULONG64 bad_types[] = {0, 7, 200};
    for (int i = 0; i < 3; i++) {
        param_t t = {bad_types[i], 0};
        SetLastError(0);
        expect("va2-bad-type", alloc2(NULL, NULL, 0x1000, rc, PAGE_READWRITE, &t, 1), 87, 1);
    }
    param_t node0 = {2, 0}, node63 = {2, 63}, node_high = {2, 0x8000000000000000ull}, flags0 = {5, 0};
    SetLastError(0);
    expect("va2-numa-0", alloc2(NULL, NULL, 0x1000, rc, PAGE_READWRITE, &node0, 1), 0, 0x10000);
    SetLastError(0);
    expect("va2-numa-63", alloc2(NULL, NULL, 0x1000, rc, PAGE_READWRITE, &node63, 1), 87, 1);
    SetLastError(0);
    expect("va2-numa-high-bit", alloc2(NULL, NULL, 0x1000, rc, PAGE_READWRITE, &node_high, 1), 87, 1);
    SetLastError(0);
    expect("va2-attribute-flags-0", alloc2(NULL, NULL, 0x1000, rc, PAGE_READWRITE, &flags0, 1), 0, 0x10000);

    // Placeholder misuse (observed); a valid request is Windows' success,
    // minwine's ERROR_NOT_SUPPORTED (D838, marked "minwine").
    const ULONG ph = MEM_RESERVE | 0x40000;
    SetLastError(0);
    expect("va2-placeholder-readwrite", alloc2(NULL, NULL, 0x10000, ph, PAGE_READWRITE, NULL, 0), 87, 1);
    SetLastError(0);
    expect("va2-placeholder-without-reserve", alloc2(NULL, NULL, 0x10000, 0x40000, PAGE_NOACCESS, NULL, 0), 87, 1);
    SetLastError(0);
    expect("va2-placeholder-with-commit", alloc2(NULL, NULL, 0x10000, ph | MEM_COMMIT, PAGE_NOACCESS, NULL, 0), 87,
           1);
    SetLastError(0);
    expect("minwine: va2-placeholder-not-supported", alloc2(NULL, NULL, 0x10000, ph, PAGE_NOACCESS, NULL, 0), 50, 1);

    // The NT statuses.
    PVOID base = NULL;
    SIZE_T size = 0x1000;
    verify("nt-null-base-pointer", nt_alloc_ex(GetCurrentProcess(), NULL, &size, rc, PAGE_READWRITE, NULL, 0) ==
                                       (LONG)0xC0000005);
    verify("nt-null-size-pointer", nt_alloc_ex(GetCurrentProcess(), &base, NULL, rc, PAGE_READWRITE, NULL, 0) ==
                                       (LONG)0xC0000005);
    verify("nt-protect-0", nt_alloc_ex(GetCurrentProcess(), &base, &size, rc, 0, NULL, 0) == (LONG)0xC0000045);
    verify("nt-count-with-null-array",
           nt_alloc_ex(GetCurrentProcess(), &base, &size, rc, PAGE_READWRITE, NULL, 1) == (LONG)0xC000000D);
    verify("nt-type-0", nt_alloc_ex(GetCurrentProcess(), &base, &size, 0, PAGE_READWRITE, NULL, 0) == (LONG)0xC000000D);
    base = NULL;
    size = 0x1001;
    verify("nt-size-rounded", nt_alloc_ex(GetCurrentProcess(), &base, &size, rc, PAGE_READWRITE, NULL, 0) == 0 &&
                                  size == 0x2000 && base != NULL);
    PVOID reserved = base;
    VirtualFree(reserved, 0, MEM_RELEASE);
    base = (char *)reserved + 0x1234;
    size = 0x1000;
    LONG s = nt_alloc_ex(GetCurrentProcess(), &base, &size, MEM_RESERVE, PAGE_READWRITE, NULL, 0);
    verify("nt-unaligned-base-rounded-down", s == 0 && base == reserved && size == 0x3000);
    if (s == 0) VirtualFree(base, 0, MEM_RELEASE);

    SetLastError(0);
    expect("va2-from-app-readwrite", alloc2_app(NULL, NULL, 0x1000, rc, PAGE_READWRITE, NULL, 0), 0, 0x10000);
    static const ULONG exec[] = {PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY};
    for (int i = 0; i < 4; i++) {
        SetLastError(0);
        expect("va2-from-app-execute", alloc2_app(NULL, NULL, 0x1000, rc, exec[i], NULL, 0), 87, 1);
    }

    printf("failures %d\n", failures);
    return failures;
}
