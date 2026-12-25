// "observe" lines for the self-checking programs of the 32-bit games task:
// the values a call gave, for a native run to show (D1241). The including
// program has put(). Print no address, process id or path.

#pragma once

// The values, in decimal, or as 8 hexadecimal digits for `hex`.
static void observe_values(const char *name, const int *v, int n, BOOL hex) {
    put("observe ");
    put(name);
    for (int i = 0; i < n; i++) {
        char s[16];
        int at = sizeof s;
        unsigned u = (unsigned)v[i];
        s[--at] = 0;
        if (hex) {
            while (at > 7) {
                s[--at] = "0123456789abcdef"[u & 15];
                u >>= 4;
            }
        } else {
            if (v[i] < 0) u = 0 - u;
            do {
                s[--at] = (char)('0' + u % 10);
                u /= 10;
            } while (u);
            if (v[i] < 0) s[--at] = '-';
        }
        put(" ");
        put(s + at);
    }
    put("\r\n");
}

#define OBSERVE(name, ...)                                                                                             \
    do {                                                                                                               \
        const int v_[] = {__VA_ARGS__};                                                                                \
        observe_values(name, v_, sizeof v_ / sizeof *v_, FALSE);                                                       \
    } while (0)

#define OBSERVE_HEX(name, ...)                                                                                         \
    do {                                                                                                               \
        const int v_[] = {__VA_ARGS__};                                                                                \
        observe_values(name, v_, sizeof v_ / sizeof *v_, TRUE);                                                        \
    } while (0)
