/* M1 loader fixture DLL (see README.md): named, ordinal-only and DATA
 * exports, forwarders in both forms (fixdll.def), DIR64 relocations, and a
 * hand-built TLS directory with two callbacks. Built with -nostdlib, so
 * `_tls_used` and the TLS bounds are defined here instead of by the CRT. */

typedef unsigned long long u64;
typedef void (*tls_callback)(void *, unsigned long, void *);
typedef struct {
    u64 start, end, index, callbacks;
    unsigned zero_fill, characteristics;
} tls_directory;

unsigned int _tls_index = 0;
/* `.tls` sorts before clang's `.tls$` thread variables, `.tls$ZZZ` after. */
__attribute__((section(".tls"))) char _tls_start = 0;
__attribute__((section(".tls$ZZZ"))) char _tls_end = 0;
__thread int fix_tls_value = 0x1234;

int fix_tls_seen = 0;
static void on_tls_a(void *h, unsigned long reason, void *r) { (void)h; (void)r; fix_tls_seen += (int)reason; }
static void on_tls_b(void *h, unsigned long reason, void *r) { (void)h; (void)r; fix_tls_seen -= (int)reason; }
static const tls_callback callbacks[] = { on_tls_a, on_tls_b, 0 };
const tls_directory _tls_used = { (u64)&_tls_start, (u64)&_tls_end, (u64)&_tls_index, (u64)callbacks, 16, 0 };

int fix_data = 42;
int fix_add(int a, int b) { return a + b; }
int fix_mul(int a, int b) { return a * b; }
int fix_hidden(int a) { return fix_tls_value + a; }

int DllEntry(void *h, unsigned reason, void *r) { (void)h; (void)reason; (void)r; return 1; }
