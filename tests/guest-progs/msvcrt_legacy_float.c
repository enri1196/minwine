// level: kernel32-only
// link: msvcrt_state
// cflags: -ffreestanding -fno-builtin
//
// M8b Task 08 (D106, D119): msvcrt's legacy float formatting through
// crates/crt. Three-digit exponents; exact ties rounded away from zero;
// infinities and NaNs spelled 1.#INF, 1.#QNAN and 1.#IND and cut at the
// precision as if they were digits (%.2f of infinity is 1.#J), with
// widths, flags and every conversion. Digits beyond the 17th significant
// one are not printed: Windows' msvcrt was not observed there, and the
// pinned Wine prints the exact expansion; this behavior is intentionally
// outside the documented compatibility subset (D106, D119).

#include "k32.h"

__declspec(dllimport) int __cdecl sprintf(char *, const char *, ...);

static char buf[256];
static volatile double zero = 0.0, one = 1.0;

static void p(const char *label, int r) {
    out(label);
    out(" ");
    dec(r);
    out(" [");
    out(buf);
    out("]\n");
}

void entry(void) {
    double inf = one / zero, ninf = -one / zero, ind = zero / zero;
    unsigned long long q = 0x7ff8000000000000ull;
    double qnan = *(volatile double *)&q;
    p("exponents", sprintf(buf, "%e|%E|%.3e|%e|%e|%.0e|%#.0e", 1.0, 12345.678, 0.000123456, 1e300, 1e-300, 2.5, 3.0));
    p("general", sprintf(buf, "%g|%g|%g|%g|%G|%g|%#g|%.3g|%g", 1e-5, 123456.0, 1234567.0, 0.0001, 1e-10, 100.0, 1.0,
                         2.5e-7, 5e-324));
    p("ties", sprintf(buf, "%.0f|%.0f|%.0f|%.0f|%.2f|%.2f|%.1f|%.1f|%.0e|%.1g", 0.5, 1.5, 2.5, -0.5, 0.125, 0.375,
                      0.25, 0.35, 2.5, 2.5));
    p("not ties", sprintf(buf, "%.2f|%.2f|%.1f|%.3f|%.0f", 1.005, 2.675, 0.15, 1.0005, 1e15 + 0.5));
    p("fixed", sprintf(buf, "%f|%.10f|%10.3f|%-10.1f|%+f|% f|%010.2f|%#.0f|%f", 1.5, 1.0 / 3, -3.25, 2.5, 1.0, 1.0,
                       -2.5, 3.0, 1e17));
    p("inf f", sprintf(buf, "%f|%f|%.0f|%.1f|%.2f|%.3f|%.8f", inf, ninf, inf, inf, inf, inf, inf));
    p("inf e g", sprintf(buf, "%e|%E|%g|%G|%.2e|%.3g", inf, ninf, inf, ninf, inf, inf));
    // Not %-12f: the pinned Wine drops the zeros of 1.#INF00 when it
    // left-justifies; Windows was not observed there.
    p("inf width", sprintf(buf, "[%12f|%+f|% f|%012f]", inf, inf, inf, ninf));
    p("qnan", sprintf(buf, "%f|%e|%g|%.2f|%.1f", qnan, qnan, qnan, qnan, qnan));
    p("ind", sprintf(buf, "%f|%e|%g|%.2f|%G", ind, ind, ind, ind, ind));
    p("negative zero", sprintf(buf, "%f|%e|%g", -zero, -zero, -zero));
    ExitProcess(0);
}
