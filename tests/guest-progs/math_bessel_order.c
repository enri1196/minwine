// level: crt
// cflags: -fms-extensions -fno-builtin
// D147 _jn/_yn smoke: published values, order symmetry and OS-twin agreement.
#include <windows.h>
#include <math.h>
#include <stdio.h>
typedef double (__cdecl *Order)(int, double);
static int failures;
static void check(const char *what, double got, double want) {
    double tolerance = 1e-13 * (fabs(want) > 1 ? fabs(want) : 1);
    if (!(fabs(got - want) <= tolerance)) {
        printf("FAIL %s: %.17g != %.17g\n", what, got, want);
        ++failures;
    }
}
int main(void) {
    HMODULE u = LoadLibraryA("ucrtbase.dll");
    if (!u) return 2;
    Order jn = (Order)GetProcAddress(u, "_jn"), yn = (Order)GetProcAddress(u, "_yn");
    Order ojn = (Order)GetProcAddress(u, "_o__jn"), oyn = (Order)GetProcAddress(u, "_o__yn");
    if (!jn || !yn || !ojn || !oyn) return 3;
    check("J2(0.5)", jn(2, 0.5), 0.030604023458682642);
    check("J0(1)", jn(0, 1.0), 0.76519768655796655);
    check("J1(1)", jn(1, 1.0), 0.44005058574493352);
    check("J5(10)", jn(5, 10.0), -0.23406152818679364);
    check("J-3(2)", jn(-3, 2.0), -jn(3, 2.0));
    check("J-2(2)", jn(-2, 2.0), jn(2, 2.0));
    check("Y2(1)", yn(2, 1.0), -1.6506826068162546);
    check("Y0(1)", yn(0, 1.0), 0.088256964215676956);
    check("Y-1(2)", yn(-1, 2.0), -yn(1, 2.0));
    check("OS J5(10)", ojn(5, 10.0), jn(5, 10.0));
    check("OS Y2(1)", oyn(2, 1.0), yn(2, 1.0));
    check("J1000(1)", jn(1000, 1.0), 0.0);
    if (failures) return 1;
    puts("math_bessel_order ok");
    return 0;
}
