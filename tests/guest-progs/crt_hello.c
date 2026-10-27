// level: crt
//
// M8b first CRT program (D103 to D106): the llvm-mingw UCRT startup
// (argv, environment, initializers, atexit, exit), stdout and stderr
// streams in text mode, getenv, malloc, and the printf family on integers,
// strings and floats. Exits with 7 through exit().
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static void bye(void) { fputs("atexit ran\n", stdout); }

int main(int argc, char **argv) {
    atexit(bye);
    printf("argc=%d\n", argc);
    for (int i = 1; i < argc; i++)
        printf("argv[%d]=[%s]\n", i, argv[i]);
    printf("[%5d|%-5d|%05d|%+d|%x|%#X|%o|%llu]\n", 42, 42, -42, 7, 255, 255, 8, 18446744073709551615ull);
    printf("[%s|%8s|%-8s|%.2s|%c]\n", "abc", "right", "left", "trunc", 'Z');
    printf("[%f|%.2f|%e|%g|%g|%.0f|%.0f]\n", 1.5, 0.125, 12345.678, 0.0001, 1e20, 0.5, 2.5);
    printf("[%10.3f|%-10.1e|%G]\n", -3.25, 6.02e23, 1e-10);
    char buf[64];
    int n = snprintf(buf, sizeof buf, "%s-%d", "snprintf", 99);
    printf("%s %d\n", buf, n);
    n = snprintf(buf, 5, "%s", "truncated");
    printf("%s %d\n", buf, n);
    const char *v = getenv("USERNAME");
    printf("USERNAME=%s\n", v ? v : "(none)");
    printf("missing=%s\n", getenv("MINWINE_NO_SUCH_VARIABLE") ? "set" : "unset");
    char *p = malloc(100);
    strcpy(p, "heap ok");
    puts(p);
    free(p);
    fprintf(stderr, "to stderr %d\n", 1);
    fflush(stdout);
    exit(7);
}
