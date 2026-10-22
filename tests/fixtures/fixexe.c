/* M1 loader fixture exe (see README.md): imports fixdll.dll by name and by
 * ordinal (including its forwarders), two API set contracts, and one
 * delay-loaded function; has DIR64 relocations. Never run, only loaded. */

__declspec(dllimport) int fix_add(int, int);
__declspec(dllimport) int fix_mul(int, int);
__declspec(dllimport) int fix_hidden(int);
__declspec(dllimport) extern int fix_data;
__declspec(dllimport) int fix_fwd_self(int, int);
__declspec(dllimport) int fix_fwd_ord(int);
__declspec(dllimport) int fix_fwd_chain(int, int);
__declspec(dllimport) void fix_fwd_k32(unsigned);
__declspec(dllimport) unsigned fix_fwd_apiset(void);
__declspec(dllimport) __attribute__((noreturn)) void ExitProcess(unsigned);
__declspec(dllimport) unsigned GetCurrentProcessId(void);
__declspec(dllimport) void Sleep(unsigned);
int delayed_fn(int);

/* Placeholder so the image links without the CRT's delayimp; the loader
 * must never bind the delay IAT itself (plan M1). */
void *__delayLoadHelper2(const void *desc, void **slot) { (void)desc; (void)slot; return 0; }

static int local_value = 7;
static int local_fn(int x) { return x + local_value; }
/* DIR64 relocation sites (an odd count, so the block gets ABSOLUTE padding). */
void *volatile fix_ptrs[] = { &local_value, (void *)local_fn, (void *)&fix_ptrs[0], (void *)"fixture" };

void entry(void) {
    int r = fix_add(1, 2) + fix_mul(3, 4) + fix_hidden(5) + fix_data;
    r += fix_fwd_self(1, 1) + fix_fwd_ord(2) + fix_fwd_chain(3, 3);
    r += (int)fix_fwd_apiset() + (int)GetCurrentProcessId();
    r += ((int (*)(int))fix_ptrs[1])(r);
    Sleep(0);
    if (r == 12345) r += delayed_fn(r);
    if (r == 54321) fix_fwd_k32(1);
    ExitProcess((unsigned)r);
}
