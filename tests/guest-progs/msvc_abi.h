// Shared by the `// abi: msvc` test programs (M8b Task 13, D167): programs
// built for the Microsoft C++ ABI by `cargo xtask guest-progs` with clang
// `--target=x86_64-pc-windows-msvc` and lld-link, or i686's with
// `// arch: x86` (D1150). There are no MSVC or
// mingw headers and no CRT: this file declares the few kernel32 functions
// the programs use and gives them D49 self-check output over WriteFile.
// The same sources compile unchanged with Microsoft's cl (D167), which is
// how their FH4 and MSVC-built FH3 forms are produced.
//
// `??_7type_info@@6B@` is `type_info`'s vftable. Every TypeDescriptor's
// first field points at it. Microsoft's CRT links it into each image from
// its static library; a program linked without that library gets this
// table instead through `/alternatename`, which applies only when nothing
// else defines the symbol. The exception runtime never calls through it
// (D165: matching compares type names), so two null pointers are enough.

#pragma once

typedef unsigned long DWORD;
typedef void *HANDLE;

extern "C" {
__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) HANDLE __stdcall CreateThread(void *, __SIZE_TYPE__, DWORD(__stdcall *)(void *), void *, DWORD, DWORD *);
__declspec(dllimport) DWORD __stdcall WaitForSingleObject(HANDLE, DWORD);
__declspec(dllimport) int __stdcall CloseHandle(HANDLE);
__declspec(dllimport) DWORD __stdcall GetCurrentThreadId(void);
}

/// The parameters of a C++ exception's record: the image base is the fourth,
/// which x86, whose tables hold addresses, has no use for.
#ifdef __i386__
#define CXX_PARAMETERS 3
#else
#define CXX_PARAMETERS 4
#endif

extern "C" const void *const msvc_type_info_vftable[2] = {0, 0};
#ifdef __i386__
#pragma comment(linker, "/alternatename:??_7type_info@@6B@=_msvc_type_info_vftable")
// The compiler calls the throw function by its __stdcall symbol; the DLL
// exports the plain name (D1150).
#pragma comment(linker, "/alternatename:__CxxThrowException@8=__CxxThrowException")
#else
#pragma comment(linker, "/alternatename:??_7type_info@@6B@=msvc_type_info_vftable")
#endif

static void out_n(const char *s, DWORD n) {
    DWORD written;
    WriteFile(GetStdHandle((DWORD)-11), s, n, &written, 0);
}

static void out(const char *s) {
    DWORD n = 0;
    while (s[n])
        n++;
    out_n(s, n);
}

[[maybe_unused]] static void dec(long long v) {
    char b[24];
    int n = 24;
    unsigned long long u = v < 0 ? 0ull - (unsigned long long)v : (unsigned long long)v;
    do {
        b[--n] = (char)('0' + u % 10);
        u /= 10;
    } while (u);
    if (v < 0)
        b[--n] = '-';
    out_n(b + n, 24 - n);
}

/// A layout number of the x64 ABI and of the x86 one (D1176).
#define ABI(x64, x86) (sizeof(void *) == 8 ? (x64) : (x86))

static int msvc_failures;

/// `label yes|no\n`; a `no` counts as a failure.
static void check(const char *label, bool ok) {
    out(label);
    out(ok ? " yes\n" : " no\n");
    if (!ok)
        msvc_failures++;
}
