// level: crt
// cflags: -fms-extensions
//
// M11 (D1349): the sentry of msvcp140's stream functions, on stream buffers
// whose _Lock, _Unlock, sync and overflow are this program's own and count
// their calls.
//
//   throw.*   a function that throws ios_base::failure has unlocked every
//             buffer that it locked: its own, and the tied stream's
//   osfx.*    _Osfx, which flushes a `unitbuf` stream, never throws: a failed
//             flush is badbit alone, also at the end of put
//   state.*   a stream that put left bad is not flushed by _Osfx
//
// The rules are the header's (__msvc_ostream.hpp and istream of Microsoft's
// STL): `sentry` unlocks in its base's destructor, which an exception runs;
// _Osfx is noexcept; setstate comes before the sentry's destructor. An exception
// is handled outside of the call, so what the header does in a
// destructor or a catch block of its own has run. Native run 52106714478 confirmed
// what this program checked then, but for these: it ended the thread at the throw,
// before any of that (D1418).
//
// m11_wow64_msvcp_sentry.c builds it for x86 (D1176).
#include <windows.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <stdint.h>

#include "msvcp_call.h"

static int failures;

static void check(int ok, const char *what) {
    printf("check %s %s\n", what, ok ? "yes" : "no");
    if (!ok) {
        printf("FAIL %s\n", what);
        failures++;
    }
}

static HMODULE msvcp;

static void *need(const char *name) {
    void *f = msvcp ? msvcp_find(msvcp, name) : NULL;
    if (!f) {
        printf("FAIL missing %s\n", name);
        ExitProcess(3);
    }
    return f;
}

typedef u64 (*Fn1)(void *);
typedef u64 (*Fn2)(void *, u64);
typedef u64 (*Fn4)(void *, u64, u64, u64);

#define SB "?$basic_streambuf@DU?$char_traits@D@std@@@std@@"
#define IS "?$basic_istream@DU?$char_traits@D@std@@@std@@"
#define OS "?$basic_ostream@DU?$char_traits@D@std@@@std@@"
#define EOFBIT 1
#define FAILBIT 2
#define BADBIT 4
#define UNITBUF 2

// ------------------------------------------------------------- the buffer

/// A streambuf of this program's: basic_streambuf<char>, then its counts.
typedef struct {
    word base[AT(13, 14)];
    int depth, locks, syncs, puts;
    int sync_answer, put_answer;
} Buffer;

static void MEMBER buffer_lock(Buffer *b) {
    b->depth++;
    b->locks++;
}
static void MEMBER buffer_unlock(Buffer *b) { b->depth--; }
static int MEMBER buffer_sync(Buffer *b) {
    b->syncs++;
    return b->sync_answer;
}
static int MEMBER buffer_overflow(Buffer *b, int c) {
    b->puts++;
    return b->put_answer ? c : -1;
}

/// basic_streambuf's vftable, with the four functions above.
static word table[15];

static void buffer(Buffer *b, int sync_answer, int put_answer) {
    memset(b, 0, sizeof *b);
    ((Fn1)need("??0" SB "IEAA@XZ"))(b);
    memcpy(table, *(word **)b, sizeof table);
    table[1] = (word)buffer_lock;
    table[2] = (word)buffer_unlock;
    table[3] = (word)buffer_overflow;
    table[13] = (word)buffer_sync;
    b->base[0] = (word)table;
    b->sync_answer = sync_answer;
    b->put_answer = put_answer;
}

// ------------------------------------------------------------ the streams

typedef struct {
    u64 bytes[16];
} Stream;

static void *ios_of(Stream *s) {
    const int *vbtable = *(const int **)s;
    return (char *)s + vbtable[1];
}

static void stream(Stream *s, const char *ctor, Buffer *b, int exceptions) {
    memset(s, 0, sizeof *s);
    ((Fn4)need(ctor))(s, P(b), 0, 1);
    ((Fn2)need("?exceptions@ios_base@std@@QEAAXH@Z"))(ios_of(s), exceptions);
}

static void ostream(Stream *s, Buffer *b, int exceptions) {
    stream(s, "??0" OS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z", b, exceptions);
}

static void istream(Stream *s, Buffer *b, int exceptions) {
    stream(s, "??0" IS "QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z", b, exceptions);
}

/// basic_ios::tie(os): the member after the buffer.
static void tie(Stream *s, Stream *os) { *(void **)((char *)ios_of(s) + AT(0x50, 0x3C)) = os; }

static void unitbuf(Stream *s) { ((Fn2)need("?setf@ios_base@std@@QEAAHH@Z"))(ios_of(s), UNITBUF); }

static int state(Stream *s) { return (int)((Fn1)need("?rdstate@ios_base@std@@QEBAHXZ"))(ios_of(s)); }

// ----------------------------------------------- what a call does and throws

static int threw;
static char type[64];

/// The type of a C++ exception that left the function.
static LONG thrown(EXCEPTION_POINTERS *e) {
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (r->ExceptionCode != 0xE06D7363 || r->NumberParameters != CXX_PARAMETERS) return EXCEPTION_CONTINUE_SEARCH;
    threw = 1;
    snprintf(type, sizeof type, "%s", thrown_type_name(r->ExceptionInformation[2], r->ExceptionInformation[3]));
    return EXCEPTION_EXECUTE_HANDLER;
}

static const char *call_name;
static void *call_this;
static u64 call_arg;

#ifdef _WIN64
static void guarded(Fn2 call) {
    __try {
        call(call_this, call_arg);
    } __except (thrown(GetExceptionInformation())) {
    }
}
#else
/// The same with a registration of our own: clang has no __try for x86 here.
typedef struct Registration {
    struct Registration *next;
    void *handler;
    void *place[5];
} Registration;

static int __cdecl on_exception(EXCEPTION_RECORD *r, Registration *frame, CONTEXT *c, void *d) {
    (void)d;
    EXCEPTION_POINTERS p = {r, c};
    if (r->ExceptionFlags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND)) return ExceptionContinueSearch;
    if (thrown(&p) != EXCEPTION_EXECUTE_HANDLER) return ExceptionContinueSearch;
    RtlUnwind(frame, NULL, r, NULL);
    __builtin_longjmp(frame->place, 1);
}

static __attribute__((noinline)) void guarded(Fn2 call) {
    Registration here = {.next = (Registration *)__readfsdword(0), .handler = (void *)on_exception};
    if (!__builtin_setjmp(here.place)) {
        __writefsdword(0, (DWORD)&here);
        call(call_this, call_arg);
    }
    __writefsdword(0, (DWORD)here.next);
}
#endif

static DWORD WINAPI call_thread(void *unused) {
    (void)unused;
    guarded(need(call_name));
    return 0;
}

/// Call the member on a thread of its own; did it throw ios_base::failure?
static int throws(const char *name, Stream *s, u64 arg) {
    call_name = name;
    call_this = s;
    call_arg = arg;
    threw = 0;
    type[0] = 0;
    HANDLE t = CreateThread(NULL, 0, call_thread, NULL, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    if (threw && strcmp(type, ".?AVfailure@ios_base@std@@") != 0) {
        printf("FAIL threw %s\n", type);
        failures++;
    }
    return threw;
}

#define PUT "?put@" OS "QEAAAEAV12@D@Z"
#define FLUSH "?flush@" OS "QEAAAEAV12@XZ"
#define OSFX "?_Osfx@" OS "QEAAXXZ"
#define GET "?get@" IS "QEAAHXZ"
#define EXTRACT_INT "??5" IS "QEAAAEAV01@AEAH@Z"

static void output(void) {
    Buffer b, tied_b;
    Stream os, tied;

    buffer(&b, -1, 1);
    ostream(&os, &b, BADBIT);
    check(throws(FLUSH, &os, 0) && state(&os) == BADBIT, "throw.flush.sync-fails");
    check(b.locks == 1 && b.depth == 0, "throw.flush.unlocked");

    buffer(&b, 0, 0);
    ostream(&os, &b, BADBIT);
    check(throws(PUT, &os, 'x') && state(&os) == BADBIT, "throw.put.overflow-fails");
    check(b.locks == 1 && b.depth == 0, "throw.put.unlocked");

    buffer(&b, 0, 1);
    buffer(&tied_b, -1, 1);
    ostream(&os, &b, 0);
    ostream(&tied, &tied_b, BADBIT);
    tie(&os, &tied);
    check(throws(PUT, &os, 'x') && state(&tied) == BADBIT && state(&os) == 0, "throw.tied-flush");
    check(tied_b.locks == 1 && tied_b.depth == 0, "throw.tied-flush.tied-unlocked");
    check(b.locks == 1 && b.depth == 0 && b.puts == 0, "throw.tied-flush.own-unlocked");

    buffer(&b, -1, 1);
    ostream(&os, &b, BADBIT);
    unitbuf(&os);
    check(!throws(OSFX, &os, 0) && b.syncs == 1 && state(&os) == BADBIT, "osfx.no-throw");

    buffer(&b, -1, 1);
    ostream(&os, &b, BADBIT);
    unitbuf(&os);
    check(!throws(PUT, &os, 'x') && b.puts == 1 && b.syncs == 1 && state(&os) == BADBIT, "osfx.put.no-throw");
    check(b.locks == 1 && b.depth == 0, "osfx.put.unlocked");

    buffer(&b, 0, 0);
    ostream(&os, &b, 0);
    unitbuf(&os);
    check(!throws(PUT, &os, 'x') && state(&os) == BADBIT && b.syncs == 0, "state.put.bad-not-flushed");
}

static void input(void) {
    Buffer b, tied_b;
    Stream is, tied;
    char blank[] = "   ", number[] = " 12 ";
    Fn4 setg = need("?setg@" SB "IEAAXPEAD00@Z");
    int v = 5;

    buffer(&b, 0, 1);
    setg(&b, P(blank), P(blank), P(blank + 3));
    istream(&is, &b, EOFBIT | FAILBIT);
    check(throws(EXTRACT_INT, &is, P(&v)) && state(&is) == (EOFBIT | FAILBIT) && v == 5, "throw.skip-to-end");
    check(b.locks == 1 && b.depth == 0, "throw.skip-to-end.unlocked");

    // The next one finds the stream not good.
    check(throws(GET, &is, 0), "throw.not-good");
    check(b.locks == 2 && b.depth == 0, "throw.not-good.unlocked");

    buffer(&b, 0, 1);
    buffer(&tied_b, -1, 1);
    setg(&b, P(number), P(number), P(number + 4));
    istream(&is, &b, 0);
    ostream(&tied, &tied_b, BADBIT);
    tie(&is, &tied);
    check(throws(EXTRACT_INT, &is, P(&v)) && state(&is) == 0 && v == 5, "throw.in.tied-flush");
    check(b.locks == 1 && b.depth == 0 && tied_b.depth == 0, "throw.in.tied-flush.unlocked");

    // The tied stream is bad now, so its flush does nothing.
    check(!throws(EXTRACT_INT, &is, P(&v)) && state(&is) == 0 && v == 12, "in.after");
    check(b.locks == 2 && b.depth == 0, "in.after.unlocked");
}

int main(void) {
    msvcp = LoadLibraryA("msvcp140.dll");
    output();
    input();
    failures += msvcp_bad_pops;
    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
