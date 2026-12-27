// level: kernel32-only
// link: msvcrt_state msvcrt_corpus19
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 19 (D178, D49): msvcrt behaviour Microsoft documents where the
// oracle Wine (11.21) differs, checked by the program itself. Prints
// "FAIL <check>" per failed check and exits with the count.
//
// - strerror(ERANGE) is the CRT's "Result too large" (the errno texts,
//   Microsoft Learn); Wine returns the host's "Numerical result out of
//   range".
// - signal with an unknown signal returns SIG_ERR and leaves errno alone
//   (native run 52106714478, D1418), against Microsoft Learn ("signal").

#include "k32.h"

__declspec(dllimport) char *__cdecl m_strerror(int) __asm__(CSYM("strerror"));
__declspec(dllimport) void *__cdecl m_signal(int, void *) __asm__(CSYM("signal"));
__declspec(dllimport) int *__cdecl m_errno(void) __asm__(CSYM("_errno"));

static int failures;
static void expect(const char *what, int ok) {
    if (!ok) {
        out("FAIL ");
        out(what);
        out("\n");
        failures++;
    }
}

void entry(void) {
    expect("strerror ERANGE", same(m_strerror(34), "Result too large"));
    *m_errno() = 0;
    expect("signal unknown SIG_ERR", m_signal(99, 0) == (void *)-1);
    expect("signal unknown errno", *m_errno() == 0);
    ExitProcess(failures);
}
