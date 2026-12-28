// What the edges tests of kernelbase share (D1444): checks that run in processes of
// their own, a page that calls back when it is touched, and counts of what stays.
//
// A program defines `CHECKS` with PART lines and ends with `EDGES(name)`:
//   without an argument every part runs; `asked` runs those that Windows is asked
//   too, `own` minwine's own; a part's name runs that part here.
#pragma once
#define _CRT_SECURE_NO_WARNINGS
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#endif
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

#include "fault_code.h"
#ifdef __i386__
#include "seh32.h"
#endif

static int failures;

static void check(int cond, const char *what) {
    DWORD e = GetLastError();
    if (!cond) {
        failures++;
        printf("FAIL %s (error %lu)\n", what, e);
    }
    fflush(stdout);
}

// kernelbase's function `name`, of the type `type`.
#define PROC(type, name) \
    __typeof__(type) p_##name = (__typeof__(type))(void *)GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), #name)

// Memory that nobody may touch.
static BYTE *nowhere;
static WCHAR directory[MAX_PATH];

static inline HANDLE run(LPTHREAD_START_ROUTINE f, void *p) { return CreateThread(NULL, 0, f, p, 0, NULL); }
static inline void join(HANDLE t) {
    check(WaitForSingleObject(t, 20000) == WAIT_OBJECT_0, "a thread ends");
    CloseHandle(t);
}
static DWORD handles(void) {
    DWORD n = 0;
    GetProcessHandleCount(GetCurrentProcess(), &n);
    return n;
}
static SIZE_T heap_blocks(void) {
    PROCESS_HEAP_ENTRY e = {0};
    SIZE_T n = 0;
    while (HeapWalk(GetProcessHeap(), &e))
        n += (e.wFlags & PROCESS_HEAP_ENTRY_BUSY) != 0;
    return n;
}
static void spill(const WCHAR *name, const void *from, DWORD n) {
    DWORD put = 0;
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    check(h != INVALID_HANDLE_VALUE && WriteFile(h, from, n, &put, NULL) && put == n, "a file for the test");
    CloseHandle(h);
}
static inline int is_there(const WCHAR *name) { return GetFileAttributesW(name) != INVALID_FILE_ATTRIBUTES; }

// The first touch of the page `watched` calls `touched`, in the middle of the
// function that reads or writes it, and the function goes on.
static BYTE *watched;
static void (*touched)(void);
static LONG CALLBACK touches(EXCEPTION_POINTERS *p) {
    DWORD old;
    EXCEPTION_RECORD *r = p->ExceptionRecord;
    if (r->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || !touched ||
        (BYTE *)r->ExceptionInformation[1] - watched >= 4096ULL)
        return EXCEPTION_CONTINUE_SEARCH;
    void (*f)(void) = touched;
    touched = NULL;
    f();
    VirtualProtect(watched, 4096, PAGE_READWRITE, &old);
    return EXCEPTION_CONTINUE_EXECUTION;
}
static inline void on_touch(BYTE *page, void (*f)(void)) {
    static int there;
    DWORD old;
    if (!there++)
        AddVectoredExceptionHandler(1, touches);
    watched = page;
    touched = f;
    VirtualProtect(page, 4096, PAGE_NOACCESS, &old);
}

// `f(which)` in a `__try`, whose handler unwinds the frames of the call: the exception.
static inline DWORD guarded(void (*f)(int), int which) {
#ifdef __i386__
    struct frame32 frame;
    if (GUARD32(frame))
        f(which);
    unguard32(&frame);
    return frame.code;
#else
    DWORD code = 0;
    FAULT_CODE(code, f(which));
    return code;
#endif
}

// What `n` calls of `f(which)`, each with a bad pointer, leave behind.
static inline void leaves(const char *part, const char *name, void (*f)(int), int which) {
    SIZE_T before = 0;
    DWORD code = 0, open = 0;
    for (int i = 0; i < 110; i++) {
        if (i == 10)
            before = heap_blocks(), open = handles();
        code |= guarded(f, which);
    }
    int blocks = (int)(heap_blocks() - before), more = (int)(handles() - open);
    if (!code)
        printf("observe %s: %s raises nothing\n", part, name);
    if (blocks > 20 || more > 20)
        printf("  %s: 100 calls leave %d blocks and %d handles\n", name, blocks, more);
    check(blocks <= 20 && more <= 20, part);
}

// The error of a call that must fail, by its number.
static inline void fails(BOOL r, DWORD wanted, const char *what) {
    DWORD error = GetLastError();
    if (r || error != wanted)
        printf("  %s: %s, error %lu, not %lu\n", what, r ? "ok" : "fails", error, wanted);
    check(!r && error == wanted, what);
    SetLastError(777);
}
#define FAILS(wanted, call) fails((SetLastError(777), !!(call)), wanted, #call)

static HANDLE start_with(char *line, const char *program) {
    STARTUPINFOA si = {.cb = sizeof si};
    PROCESS_INFORMATION pi;
    if (!CreateProcessA(program, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi))
        return NULL;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}

// The part `name` in a copy of this program whose code page is UTF-8.
static inline void in_utf8(const char *name, const char *what) {
    static const char manifest[] =
        "<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\r\n"
        "<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'>"
        "<application xmlns='urn:schemas-microsoft-com:asm.v3'><windowsSettings>"
        "<activeCodePage xmlns='http://schemas.microsoft.com/SMI/2019/WindowsSettings'>UTF-8</activeCodePage>"
        "</windowsSettings></application></assembly>";
    char self[MAX_PATH], line[200];
    DWORD code = 1;
    GetModuleFileNameA(NULL, self, MAX_PATH);
    CopyFileA(self, "utf8.exe", FALSE);
    spill(L"utf8.exe.manifest", manifest, sizeof manifest - 1);
    sprintf(line, "utf8.exe %s", name);
    HANDLE p = start_with(line, "utf8.exe");
    if (p) {
        WaitForSingleObject(p, 20000);
        GetExitCodeProcess(p, &code);
        CloseHandle(p);
    }
    if (code > 100)
        printf("  the UTF-8 process ends with 0x%lX\n", code);
    check(!code, what);
}

// `call` with the last error 777 before it: whether it was well, its error, or the
// exception that it raised.
static inline void said(const char *what, DWORD code, int well, DWORD e) {
    if (code)
        printf("%s: exception 0x%lX\n", what, code);
    else if (well)
        printf("%s: ok%s\n", what, e == 777 ? "" : ", the last error changed");
    else
        printf("%s: error %lu\n", what, e);
}
#define SAY(what, call)                           \
    do {                                          \
        DWORD c_ = 0, e_;                         \
        volatile int r_ = 0;                      \
        SetLastError(777);                        \
        FAULT_CODE(c_, r_ = (call) ? 1 : 0);      \
        e_ = GetLastError();                      \
        said(what, c_, r_, e_);                   \
    } while (0)
// The number that `call` gives, an HRESULT say.
#define SAY_NUMBER(what, call)                                                    \
    do {                                                                          \
        DWORD c_ = 0;                                                             \
        volatile DWORD r_ = 0;                                                    \
        SetLastError(777);                                                        \
        FAULT_CODE(c_, r_ = (DWORD)(ULONG_PTR)(call));                            \
        DWORD e_ = GetLastError();                                                \
        if (c_)                                                                   \
            printf("%s: exception 0x%lX\n", what, c_);                            \
        else                                                                      \
            printf("%s: 0x%lX, error %lu\n", what, r_, e_);                       \
    } while (0)

struct part {
    const char *name;
    void (*run)(void);
    // OPEN: it fails until something outside the DLL is repaired, and is a case of its own.
    enum { ASKED, OWN, INNER, OPEN } kind;
};

// The part `name` in a process of its own: whether it fails.
static int alone(const char *name) {
    char self[MAX_PATH], line[MAX_PATH + 40];
    DWORD code = 1;
    GetModuleFileNameA(NULL, self, MAX_PATH);
    sprintf(line, "\"%s\" %s", self, name);
    HANDLE p = start_with(line, self);
    if (!p)
        return 1;
    if (WaitForSingleObject(p, 30000) != WAIT_OBJECT_0) {
        printf("FAIL %s never ends\n", name);
        TerminateProcess(p, 1);
        WaitForSingleObject(p, 5000);
    }
    GetExitCodeProcess(p, &code);
    if (code > 100)
        printf("FAIL %s ends with 0x%lX\n", name, code);
    fflush(stdout);
    CloseHandle(p);
    return code != 0;
}

static int edges(const char *program, const struct part *parts, int all, int argc, char **argv) {
    // What a part said before it faulted is kept.
    setvbuf(stdout, NULL, _IONBF, 0);
    // Only parts run in a UTF-8 process: one that lost its command line would
    // start all of them again.
    if (GetACP() == CP_UTF8 && (argc < 2 || !strstr(argv[1], "-child"))) {
        printf("FAIL a UTF-8 process gets its command line\n");
        fflush(stdout);
        TerminateProcess(GetCurrentProcess(), 90);
    }
    int group = argc < 2 || !strcmp(argv[1], "asked") ? ASKED : !strcmp(argv[1], "own") ? OWN : INNER;
    if (group != INNER) {
        int bad = 0, n = 0;
        for (int i = 0; i < all; i++)
            if ((int)parts[i].kind == group)
                bad += alone(parts[i].name), n++;
        printf("%s %s %s, %d of %d parts\n", program, group == OWN ? "own" : "asked", bad ? "failed" : "ok", n - bad, n);
        for (int i = 0; argc < 2 && i < all; i++)
            if (parts[i].kind == OWN || parts[i].kind == OPEN)
                printf("told: %s %s\n", parts[i].name, alone(parts[i].name) ? "differs" : "holds");
        return bad;
    }
    nowhere = VirtualAlloc(NULL, 4096, MEM_RESERVE, PAGE_NOACCESS);
    GetCurrentDirectoryW(MAX_PATH, directory);
    SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);
    for (int i = 0; i < all; i++)
        if (!strcmp(argv[1], parts[i].name))
            parts[i].run();
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), failures);
    return 1;
}

#define EDGES(program, parts) \
    int main(int argc, char **argv) { return edges(program, parts, sizeof parts / sizeof *parts, argc, argv); }
