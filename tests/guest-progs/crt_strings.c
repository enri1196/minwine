// level: crt
//
// M8b: string, memory, character-class and number-conversion functions of
// ucrtbase in the "C" locale (D106, D107). Prints one line per check.
// strerror is in crt_selfcheck: the pinned Wine returns host messages.
#include <ctype.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <wctype.h>

static int sgn(int v) { return v < 0 ? -1 : v > 0; }

// Through volatile pointers so the compiler calls the CRT instead of
// folding the calls.
static size_t (*volatile p_strlen)(const char *) = strlen;
static int (*volatile p_strcmp)(const char *, const char *) = strcmp;
static int (*volatile p_strncmp)(const char *, const char *, size_t) = strncmp;
static char *(*volatile p_strchr)(const char *, int) = strchr;
static char *(*volatile p_strrchr)(const char *, int) = strrchr;
static char *(*volatile p_strstr)(const char *, const char *) = strstr;
static void *(*volatile p_memchr)(const void *, int, size_t) = memchr;
static char *(*volatile p_strcpy)(char *, const char *) = strcpy;
static char *(*volatile p_strncpy)(char *, const char *, size_t) = strncpy;
static char *(*volatile p_strcat)(char *, const char *) = strcat;
static size_t (*volatile p_wcslen)(const wchar_t *) = wcslen;
static int (*volatile p_wcscmp)(const wchar_t *, const wchar_t *) = wcscmp;

int main(void) {
    const char *s = "hello, world";
    printf("strlen %zu %zu\n", p_strlen(s), p_strlen(""));
    printf("strcmp %d %d %d %d\n", sgn(p_strcmp("abc", "abd")), sgn(p_strcmp("abc", "abc")), sgn(p_strcmp("b", "abc")),
           sgn(p_strcmp("ab", "abc")));
    printf("strncmp %d %d\n", sgn(p_strncmp("abcX", "abcY", 3)), sgn(p_strncmp("abcX", "abcY", 4)));
    printf("_stricmp %d %d %d\n", sgn(_stricmp("HeLLo", "hello")), sgn(_stricmp("a", "B")), sgn(_strnicmp("ABCx", "abcy", 3)));
    printf("strchr %td %td %d\n", p_strchr(s, 'o') - s, p_strrchr(s, 'o') - s, p_strchr(s, 'z') == NULL);
    printf("strchr-nul %td\n", p_strchr(s, 0) - s);
    printf("strstr %td %d %d\n", p_strstr(s, "world") - s, p_strstr(s, "xyz") == NULL, p_strstr(s, "") == s);
    printf("memchr %td\n", (const char *)p_memchr(s, ',', 12) - s);
    printf("strspn %zu %zu %td\n", strspn("aabbcd", "ab"), strcspn("hello", "lo"), strpbrk("hello", "lo") - "hello" + 0);
    char buf[32];
    p_strcpy(buf, "abc");
    p_strcat(buf, "def");
    printf("strcpy/strcat [%s]\n", buf);
    memset(buf, 'x', sizeof buf);
    p_strncpy(buf, "ab", 5);
    printf("strncpy %d %d %d %c\n", buf[0], buf[2], buf[4], buf[5]);
    char *d = _strdup("dup");
    printf("_strdup [%s]\n", d);
    free(d);
    char tok[] = "  one, two,,three ";
    printf("strtok");
    for (char *t = strtok(tok, " ,"); t; t = strtok(NULL, " ,"))
        printf(" [%s]", t);
    printf("\n");
    printf("isalpha %d %d %d isdigit %d %d isspace %d %d %d\n", !!isalpha('a'), !!isalpha('Z'), !!isalpha('1'), !!isdigit('7'),
           !!isdigit('x'), !!isspace(' '), !!isspace('\t'), !!isspace('x'));
    printf("ispunct %d %d isxdigit %d %d isupper %d islower %d\n", !!ispunct('!'), !!ispunct('a'), !!isxdigit('F'), !!isxdigit('g'),
           !!isupper('Q'), !!islower('Q'));
    printf("high bytes %d %d %d\n", !!isalpha(0xe9), !!isspace(0xa0), !!isprint(0x80));
    printf("tolower %c %c toupper %c %c\n", tolower('A'), tolower('1'), toupper('b'), toupper('['));
    char *end;
    errno = 0;
    long l = strtol("  -1234xyz", &end, 10);
    printf("strtol %ld [%s] %d\n", l, end, errno);
    printf("strtol hex %ld oct %ld base36 %ld\n", strtol("0x1f", NULL, 16), strtol("017", NULL, 0), strtol("zz", NULL, 36));
    errno = 0;
    l = strtol("99999999999", &end, 10);
    printf("strtol overflow %ld %d\n", l, errno == ERANGE);
    errno = 0;
    unsigned long ul = strtoul("-1", NULL, 10);
    printf("strtoul %lu %d\n", ul, errno);
    printf("strtoll %lld strtoull %llu\n", strtoll("-9223372036854775808", NULL, 10), strtoull("18446744073709551615", NULL, 10));
    l = strtol("abc", &end, 10);
    printf("strtol none %ld %d\n", l, *end == 'a');
    printf("atoi %d %d %d\n", atoi("42"), atoi(" -7z"), atoi("x"));
    double v = strtod("  3.25e2rest", &end);
    printf("strtod %g [%s]\n", v, end);
    printf("strtod hex %g %g\n", strtod("0x1.8p3", NULL), strtod("-0x.4", NULL));
    errno = 0;
    v = strtod("1e999", NULL);
    printf("strtod overflow %d %d\n", v > 1e308, errno == ERANGE);
    printf("strtod inf/nan %g %d\n", strtod("-infinity", NULL), strtod("nan(1)", &end) != strtod("nan", NULL));
    printf("atof %.17g\n", atof("0.1"));
    char nb[40];
    printf("_itoa %s %s %s\n", _itoa(-255, nb, 10), _itoa(255, nb + 10, 16), _ultoa(4294967295u, nb + 20, 2) + 28);
    const wchar_t *w = L"wide text";
    printf("wcslen %zu wcscmp %d %d\n", p_wcslen(w), sgn(p_wcscmp(L"a", L"b")), sgn(p_wcscmp(w, L"wide text")));
    printf("wcschr %td wcsstr %td\n", wcschr(w, L't') - w, wcsstr(w, L"text") - w);
    printf("wcstol %ld wcstod %g\n", wcstol(L" 77", NULL, 10), wcstod(L"2.5", NULL));
    printf("iswalpha %d %d towupper %c\n", !!iswalpha(L'x'), !!iswalpha(L'3'), (char)towupper(L'q'));
    return 0;
}
