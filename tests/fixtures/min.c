/* Freestanding fixture for crates/pe golden tests: no CRT, no imports.
 * Rebuild with the commands in README.md; the output must stay byte-identical
 * (/Brepro makes the link deterministic). */
static const char msg[] = "minwine fixture";
volatile int counter;
int entry(void) {
    counter = (int)sizeof msg;
    return counter;
}
