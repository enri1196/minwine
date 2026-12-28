// level: kernel32-only
// cflags: -fno-builtin -Wno-parentheses -Wno-misleading-indentation -Wno-unused-function
//
// The calls of m11_crt_random_probe that minwine answered differently from native run C24,
// told in full: what each is given and what it leaves (D1463, D1464).
#define TOLD \
    {0, "_wcsicmp", 2, 10}, {0, "_wcsicmp", 2, 165}, {0, "_wcsnicmp", 2, 147}, {0, "_wcsnicmp", 2, 216}, \
    {0, "_wcsnicmp_l", 2, 40}, {0, "_wcsnicmp_l", 2, 240}, {0, "_stricoll", 2, 21}, {0, "_stricoll", 2, 34}, \
    {0, "_stricoll", 2, 74}, {0, "_strncoll", 2, 1}, {0, "_strncoll", 2, 20}, {0, "_strncoll", 2, 31}, \
    {0, "_strnicoll", 0, 0}, {0, "_strnicoll", 1, 0}, {0, "_strnicoll", 2, 10}, {0, "_wcsicoll", 2, 24}, \
    {0, "_wcsicoll", 2, 83}, {0, "_wcsicoll", 2, 113}, {0, "_wcsncoll", 0, 0}, {0, "_wcsncoll", 1, 0}, \
    {0, "_wcsncoll", 2, 1}, {0, "_wcsnicoll", 2, 0}, {0, "_wcsnicoll", 2, 14}, {0, "_wcsnicoll", 2, 48}, \
    {0, "strcoll", 2, 25}, {0, "strcoll", 2, 30}, {0, "strcoll", 2, 82}, {0, "wcscoll", 2, 14}, \
    {0, "wcscoll", 2, 16}, {0, "wcscoll", 2, 30}, {0, "_strlwr", 2, 0}, {0, "_strlwr", 2, 4}, \
    {0, "_strlwr", 2, 7}, {0, "_strupr", 2, 1}, {0, "_strupr", 2, 2}, {0, "_strupr", 2, 5}, \
    {0, "_strlwr_s", 2, 0}, {0, "_strlwr_s", 2, 1}, {0, "_strlwr_s", 2, 4}, {0, "_strupr_s", 2, 0}, \
    {0, "_strupr_s", 2, 1}, {0, "_strupr_s", 2, 5}, {0, "_strlwr_l", 2, 2}, {0, "_strlwr_l", 2, 3}, \
    {0, "_strlwr_l", 2, 4}, {0, "wcsncmp", 0, 0}, {0, "wcsncmp", 1, 0}, {0, "wcsncmp", 2, 0}, \
    {0, "memcmp", 0, 0}, {0, "memcmp", 1, 0}, {0, "memcmp", 2, 0}, {0, "strtok_s", 0, 7}, \
    {0, "strtok_s", 1, 43}, {0, "strtok_s", 2, 2}, {0, "strxfrm", 0, 0}, {0, "strxfrm", 1, 0}, \
    {0, "strxfrm", 2, 0}, {0, "wcsxfrm", 0, 0}, {0, "wcsxfrm", 1, 0}, {0, "wcsxfrm", 2, 0}, \
    {0, "strerror", 0, 35}, {0, "strerror", 1, 5}, {0, "strerror", 2, 7}, {0, "_wcserror", 0, 22}, \
    {0, "_wcserror", 1, 3}, {0, "_wcserror", 2, 13}, {0, "strerror_s", 0, 44}, {0, "strerror_s", 1, 11}, \
    {0, "strerror_s", 2, 27}, {0, "_wcserror_s", 0, 3}, {0, "_wcserror_s", 1, 52}, {0, "_wcserror_s", 2, 39}, \
    {0, "atof", 0, 16}, {0, "atof", 1, 9}, {0, "atof", 2, 2}, {0, "_wtof", 0, 128}, {0, "_wtof", 1, 45}, \
    {0, "_wtof", 2, 3}, {0, "strtod", 0, 0}, {0, "strtod", 1, 11}, {0, "strtod", 2, 4}, {0, "wcstod", 0, 4}, \
    {0, "wcstod", 1, 51}, {0, "wcstod", 2, 44}, {0, "strtof", 0, 6}, {0, "strtof", 1, 17}, \
    {0, "strtof", 2, 10}, {0, "wcstof", 0, 10}, {0, "wcstof", 1, 3}, {0, "wcstof", 2, 50}, \
    {0, "_atodbl", 0, 12}, {0, "_atodbl", 1, 5}, {0, "_atodbl", 2, 199}, {0, "_atoflt", 0, 13}, \
    {0, "_atoflt", 1, 6}, {0, "_atoflt", 2, 17}, {0, "_atoldbl", 0, 10}, {0, "_atoldbl", 1, 3}, \
    {0, "_atoldbl", 2, 41}, {0, "_atof_l", 0, 19}, {0, "_atof_l", 1, 12}, {0, "_atof_l", 2, 5}, \
    {0, "_itoa_s", 0, 28}, {0, "_itoa_s", 1, 1}, {0, "_itoa_s", 2, 2}, {0, "_ltoa_s", 0, 8}, \
    {0, "_ltoa_s", 1, 7}, {0, "_ltoa_s", 2, 0}, {0, "_ultoa_s", 0, 0}, {0, "_ultoa_s", 1, 7}, \
    {0, "_ultoa_s", 2, 1}, {0, "_i64toa_s", 0, 2}, {0, "_i64toa_s", 1, 2}, {0, "_i64toa_s", 2, 0}, \
    {0, "_ui64toa_s", 0, 2}, {0, "_ui64toa_s", 1, 1}, {0, "_ui64toa_s", 2, 1}, {0, "_itow_s", 0, 1}, \
    {0, "_itow_s", 1, 1}, {0, "_itow_s", 2, 6}, {0, "_ltow_s", 0, 2}, {0, "_ltow_s", 1, 4}, \
    {0, "_ltow_s", 2, 1}, {0, "_ultow_s", 0, 9}, {0, "_ultow_s", 1, 8}, {0, "_ultow_s", 2, 2}, \
    {0, "_i64tow_s", 0, 1}, {0, "_i64tow_s", 1, 0}, {0, "_i64tow_s", 2, 1}, {0, "_ui64tow_s", 0, 3}, \
    {0, "_ui64tow_s", 1, 7}, {0, "_ui64tow_s", 2, 1}, {0, "btowc", 0, 0}, {0, "btowc", 1, 0}, \
    {0, "btowc", 2, 26}, {0, "_mbsrchr", 1, 18}, {0, "_mbsrchr", 1, 23}, {0, "_mbsrchr", 1, 46}, \
    {0, "_mbsicmp", 1, 15}, {0, "_mbsicmp", 1, 26}, {0, "_mbsicmp", 1, 55}, {0, "_mbscoll", 1, 1}, \
    {0, "_mbscoll", 2, 0}, {0, "_mbscoll", 1, 2}, {0, "_mbsicoll", 1, 0}, {0, "_mbsicoll", 2, 0}, \
    {0, "_mbsicoll", 1, 1}, {0, "_mbsncoll", 1, 1}, {0, "_mbsncoll", 2, 0}, {0, "_mbsncoll", 1, 2}, \
    {0, "_mbsnicoll", 0, 0}, {0, "_mbsnicoll", 1, 3}, {0, "_mbsnicoll", 2, 0}, {0, "_mbsnbcoll", 1, 0}, \
    {0, "_mbsnbcoll", 2, 0}, {0, "_mbsnbcoll", 1, 1}, {0, "_mbsnbicoll", 0, 0}, {0, "_mbsnbicoll", 1, 0}, \
    {0, "_mbsnbicoll", 2, 0}, {0, "_mbsinc", 1, 146}, {0, "_mbsinc", 1, 173}, {0, "_mbsinc", 1, 244}, \
    {0, "_mbsnextc", 1, 35}, {0, "_mbsnextc", 1, 36}, {0, "_mbsnextc", 1, 59}, {0, "_mbspbrk", 1, 3}, \
    {0, "_mbspbrk", 1, 5}, {0, "_mbspbrk", 1, 6}, {0, "_mbsspn", 1, 11}, {0, "_mbsspn", 1, 15}, \
    {0, "_mbsspn", 1, 25}, {0, "_mbscspn", 1, 0}, {0, "_mbscspn", 1, 2}, {0, "_mbscspn", 1, 3}, \
    {0, "_mbsspnp", 1, 6}, {0, "_mbsspnp", 1, 17}, {0, "_mbsspnp", 1, 26}, {0, "_mbstok", 1, 2}, \
    {0, "_mbstok", 1, 3}, {0, "_mbstok", 1, 9}, {0, "_mbstok_s", 0, 16}, {0, "_mbstok_s", 1, 0}, \
    {0, "_mbstok_s", 2, 3}, {0, "_mbslwr", 1, 0}, {0, "_mbslwr", 1, 4}, {0, "_mbslwr", 1, 9}, \
    {0, "_mbsupr", 1, 0}, {0, "_mbsupr", 1, 2}, {0, "_mbsupr", 1, 7}, {0, "_mbslwr_s", 1, 3}, \
    {0, "_mbslwr_s", 1, 5}, {0, "_mbslwr_s", 1, 9}, {0, "_mbsupr_s", 1, 3}, {0, "_mbsupr_s", 1, 5}, \
    {0, "_mbsupr_s", 1, 6}, {0, "_mbsrev", 1, 17}, {0, "_mbsrev", 1, 28}, {0, "_mbsrev", 1, 33}, \
    {0, "_mbscpy_s", 1, 2}, {0, "_mbscpy_s", 1, 31}, {0, "_mbscpy_s", 1, 63}, {0, "_mbscat_s", 1, 3}, \
    {0, "_mbscat_s", 1, 9}, {0, "_mbscat_s", 1, 10}, {0, "_mbsncpy", 1, 15}, {0, "_mbsncpy", 1, 47}, \
    {0, "_mbsncpy", 1, 51}, {0, "_mbsncat", 1, 0}, {0, "_mbsncat", 1, 2}, {0, "_mbsncat", 1, 3}, \
    {0, "_mbsnbcat", 1, 0}, {0, "_mbsnbcat", 1, 1}, {0, "_mbsnbcat", 1, 2}, {0, "_mbsncpy_s", 1, 18}, \
    {0, "_mbsncpy_s", 1, 21}, {0, "_mbsncpy_s", 1, 23}, {0, "_mbsnbcpy_s", 1, 4}, {0, "_mbsnbcpy_s", 1, 5}, \
    {0, "_mbsnbcpy_s", 1, 8}, {0, "_mbsncat_s", 1, 1}, {0, "_mbsncat_s", 1, 6}, {0, "_mbsncat_s", 1, 9}, \
    {0, "_mbsnbcat_s", 1, 0}, {0, "_mbsnbcat_s", 1, 1}, {0, "_mbsnbcat_s", 1, 2}, {0, "_mbsbtype", 1, 0}, \
    {0, "_mbsbtype", 1, 1}, {0, "_mbsbtype", 1, 2}, {0, "_mbclen", 1, 42}, {0, "_mbclen", 1, 114}, \
    {0, "_mbclen", 1, 173}, {0, "_ismbbtrail", 1, 1}, {0, "_ismbbtrail", 1, 2}, {0, "_ismbbtrail", 1, 3}, \
    {0, "_mbcjistojms", 1, 32}, {0, "_mbcjistojms", 1, 43}, {0, "_mbcjistojms", 1, 69}, \
    {0, "_makepath", 1, 85}, {0, "_makepath", 1, 101}, {0, "_makepath", 1, 230}, {0, "_makepath_s", 0, 3}, \
    {0, "_makepath_s", 1, 1}, {0, "_makepath_s", 2, 0}, {0, "_wmakepath_s", 0, 0}, {0, "_wmakepath_s", 1, 1}, \
    {0, "_wmakepath_s", 2, 0}, {0, "printf", 0, 0}, {0, "printf", 1, 123}, {0, "wprintf", 2, 151}, \
    {0, "wprintf", 2, 234}, {0, "wprintf", 2, 238}, {0, "scanf", 0, 2}, {0, "scanf", 1, 10}, \
    {0, "scanf", 2, 2}, {0, "wscanf", 0, 9}, {0, "wscanf", 1, 6}, {0, "wscanf", 2, 3}, {0, "time", 0, 4}, \
    {0, "time", 1, 4}, {0, "time", 2, 17}, {0, "wtime", 0, 6}, {0, "wtime", 1, 24}, {0, "wtime", 2, 22}, \
    {0, "qsort", 0, 0}, {0, "qsort", 1, 0}, {0, "qsort", 2, 0}, {0, "qsort_s", 0, 0}, {0, "qsort_s", 1, 0}, \
    {0, "qsort_s", 2, 0}, {0, "splitpath", 0, 6}, {0, "splitpath", 1, 7}, {0, "splitpath", 2, 5}, \
    {0, "wsplitpath", 0, 29}, {0, "wsplitpath", 1, 36}, {0, "wsplitpath", 2, 7}, {1, "_stricoll", 2, 0}, \
    {1, "_stricoll", 2, 11}, {1, "_stricoll", 2, 21}, {1, "_strncoll", 2, 8}, {1, "_strncoll", 2, 20}, \
    {1, "_strncoll", 2, 31}, {1, "_strnicoll", 2, 9}, {1, "_strnicoll", 2, 50}, {1, "_strnicoll", 2, 61}, \
    {1, "_wcsicoll", 2, 24}, {1, "_wcsicoll", 2, 83}, {1, "_wcsicoll", 2, 113}, {1, "_wcsncoll", 0, 0}, \
    {1, "_wcsncoll", 1, 0}, {1, "_wcsncoll", 2, 1}, {1, "_wcsnicoll", 0, 96}, {1, "_wcsnicoll", 1, 7}, \
    {1, "_wcsnicoll", 2, 0}, {1, "strcoll", 2, 10}, {1, "strcoll", 2, 25}, {1, "strcoll", 2, 30}, \
    {1, "wcscoll", 2, 14}, {1, "wcscoll", 2, 16}, {1, "wcscoll", 2, 30}, {1, "wcsncmp", 0, 0}, \
    {1, "wcsncmp", 1, 0}, {1, "wcsncmp", 2, 0}, {1, "memcmp", 0, 0}, {1, "memcmp", 1, 0}, \
    {1, "memcmp", 2, 0}, {1, "strtok_s", 0, 7}, {1, "strtok_s", 1, 43}, {1, "strtok_s", 2, 2}, \
    {1, "strxfrm", 0, 0}, {1, "strxfrm", 1, 0}, {1, "strxfrm", 2, 1}, {1, "wcsxfrm", 0, 0}, \
    {1, "wcsxfrm", 1, 0}, {1, "wcsxfrm", 2, 0}, {1, "_strerror", 1, 44}, {1, "_strerror", 1, 50}, \
    {1, "_strerror", 1, 52}, {1, "_strerror_s", 0, 11}, {1, "_strerror_s", 1, 3}, {1, "_strerror_s", 2, 0}, \
    {1, "__wcserror_s", 0, 0}, {1, "__wcserror_s", 1, 6}, {1, "__wcserror_s", 2, 2}, {1, "_atoi_l", 0, 0}, \
    {1, "_atoi_l", 1, 6}, {1, "_atoi_l", 2, 3}, {1, "_wtoi_l", 0, 13}, {1, "_wtoi_l", 1, 6}, \
    {1, "_wtoi_l", 2, 0}, {1, "strtod", 0, 170}, {1, "strtod", 1, 53}, {1, "strtod", 2, 46}, \
    {1, "wcstod", 0, 16}, {1, "wcstod", 2, 195}, {1, "wcstod", 0, 27}, {1, "_itoa_s", 0, 217}, \
    {1, "_itoa_s", 1, 133}, {1, "_itoa_s", 2, 243}, {1, "_ltoa_s", 0, 14}, {1, "_ltoa_s", 1, 49}, \
    {1, "_ltoa_s", 2, 113}, {1, "_ultoa_s", 0, 6}, {1, "_ultoa_s", 1, 18}, {1, "_ultoa_s", 0, 55}, \
    {1, "_i64toa_s", 0, 69}, {1, "_i64toa_s", 1, 13}, {1, "_i64toa_s", 2, 100}, {1, "_ui64toa_s", 0, 231}, \
    {1, "_ui64toa_s", 1, 12}, {1, "_ui64toa_s", 2, 193}, {1, "_ltow_s", 0, 107}, {1, "_ltow_s", 1, 176}, \
    {1, "_ltow_s", 2, 41}, {1, "_ultow_s", 0, 40}, {1, "_ultow_s", 1, 13}, {1, "_ultow_s", 0, 106}, \
    {1, "_i64tow_s", 0, 235}, {1, "_i64tow_s", 1, 43}, {1, "_i64tow_s", 2, 177}, {1, "_ui64tow_s", 0, 50}, \
    {1, "_ui64tow_s", 1, 129}, {1, "_ui64tow_s", 0, 148}, {1, "wcstombs", 2, 9}, {1, "wcstombs", 2, 24}, \
    {1, "wcstombs", 2, 39}, {1, "wcstombs_s", 2, 67}, {1, "wcstombs_s", 2, 74}, {1, "wcstombs_s", 2, 81}, \
    {1, "_wcstombs_l", 2, 1}, {1, "_wcstombs_l", 2, 16}, {1, "_wcstombs_l", 2, 27}, {1, "wctomb", 2, 11}, \
    {1, "wctomb", 2, 13}, {1, "wctomb", 2, 47}, {1, "wctomb_s", 2, 57}, {1, "wctomb_s", 2, 199}, \
    {1, "wctomb_s", 2, 249}, {1, "_mbsrchr", 1, 18}, {1, "_mbsrchr", 1, 23}, {1, "_mbsrchr", 1, 46}, \
    {1, "_mbsicmp", 1, 15}, {1, "_mbsicmp", 1, 26}, {1, "_mbsicmp", 1, 55}, {1, "_mbscoll", 1, 1}, \
    {1, "_mbscoll", 2, 4}, {1, "_mbscoll", 1, 2}, {1, "_mbsicoll", 1, 0}, {1, "_mbsicoll", 2, 0}, \
    {1, "_mbsicoll", 1, 1}, {1, "_mbsncoll", 0, 1}, {1, "_mbsncoll", 1, 1}, {1, "_mbsncoll", 2, 1}, \
    {1, "_mbsnicoll", 1, 3}, {1, "_mbsnicoll", 2, 1}, {1, "_mbsnicoll", 1, 6}, {1, "_mbsnbcoll", 0, 0}, \
    {1, "_mbsnbcoll", 1, 0}, {1, "_mbsnbcoll", 2, 4}, {1, "_mbsnbicoll", 1, 0}, {1, "_mbsnbicoll", 2, 0}, \
    {1, "_mbsnbicoll", 1, 1}, {1, "_mbsinc", 1, 146}, {1, "_mbsinc", 1, 173}, {1, "_mbsinc", 1, 244}, \
    {1, "_mbsnextc", 1, 35}, {1, "_mbsnextc", 1, 36}, {1, "_mbsnextc", 1, 59}, {1, "_mbspbrk", 1, 3}, \
    {1, "_mbspbrk", 1, 5}, {1, "_mbspbrk", 1, 6}, {1, "_mbsspn", 1, 11}, {1, "_mbsspn", 1, 15}, \
    {1, "_mbsspn", 1, 25}, {1, "_mbscspn", 1, 0}, {1, "_mbscspn", 1, 2}, {1, "_mbscspn", 1, 3}, \
    {1, "_mbsspnp", 1, 6}, {1, "_mbsspnp", 1, 17}, {1, "_mbsspnp", 1, 26}, {1, "_mbstok", 1, 2}, \
    {1, "_mbstok", 1, 3}, {1, "_mbstok", 1, 9}, {1, "_mbstok_s", 0, 16}, {1, "_mbstok_s", 1, 0}, \
    {1, "_mbstok_s", 2, 3}, {1, "_mbslwr", 1, 0}, {1, "_mbslwr", 1, 4}, {1, "_mbslwr", 1, 9}, \
    {1, "_mbsupr", 1, 0}, {1, "_mbsupr", 1, 2}, {1, "_mbsupr", 1, 7}, {1, "_mbslwr_s", 1, 3}, \
    {1, "_mbslwr_s", 1, 5}, {1, "_mbslwr_s", 1, 9}, {1, "_mbsupr_s", 1, 3}, {1, "_mbsupr_s", 1, 5}, \
    {1, "_mbsupr_s", 1, 6}, {1, "_mbsrev", 1, 17}, {1, "_mbsrev", 1, 28}, {1, "_mbsrev", 1, 33}, \
    {1, "_mbscpy_s", 1, 2}, {1, "_mbscpy_s", 1, 31}, {1, "_mbscpy_s", 1, 63}, {1, "_mbscat_s", 1, 3}, \
    {1, "_mbscat_s", 1, 9}, {1, "_mbscat_s", 1, 10}, {1, "_mbsncpy", 1, 15}, {1, "_mbsncpy", 1, 47}, \
    {1, "_mbsncpy", 1, 51}, {1, "_mbsncat", 1, 0}, {1, "_mbsncat", 1, 2}, {1, "_mbsncat", 1, 3}, \
    {1, "_mbsnbcat", 1, 0}, {1, "_mbsnbcat", 1, 1}, {1, "_mbsnbcat", 1, 2}, {1, "_mbsncpy_s", 1, 18}, \
    {1, "_mbsncpy_s", 1, 21}, {1, "_mbsncpy_s", 1, 23}, {1, "_mbsnbcpy_s", 1, 4}, {1, "_mbsnbcpy_s", 1, 5}, \
    {1, "_mbsnbcpy_s", 1, 8}, {1, "_mbsncat_s", 1, 1}, {1, "_mbsncat_s", 1, 6}, {1, "_mbsncat_s", 1, 9}, \
    {1, "_mbsnbcat_s", 1, 0}, {1, "_mbsnbcat_s", 1, 1}, {1, "_mbsnbcat_s", 1, 2}, {1, "_mbsbtype", 1, 0}, \
    {1, "_mbsbtype", 1, 1}, {1, "_mbsbtype", 1, 2}, {1, "_mbclen", 1, 42}, {1, "_mbclen", 1, 114}, \
    {1, "_mbclen", 1, 173}, {1, "_ismbbtrail", 1, 1}, {1, "_ismbbtrail", 1, 2}, {1, "_ismbbtrail", 1, 3}, \
    {1, "_mbcjistojms", 1, 32}, {1, "_mbcjistojms", 1, 43}, {1, "_mbcjistojms", 1, 69}, \
    {1, "_makepath", 1, 85}, {1, "_makepath", 1, 101}, {1, "_makepath", 1, 230}, {1, "_makepath_s", 0, 3}, \
    {1, "_makepath_s", 1, 1}, {1, "_makepath_s", 2, 0}, {1, "_wmakepath_s", 0, 0}, {1, "_wmakepath_s", 1, 1}, \
    {1, "_wmakepath_s", 2, 0}, {1, "printf", 0, 0}, {1, "printf", 1, 0}, {1, "printf", 2, 1}, \
    {1, "wprintf", 0, 7}, {1, "wprintf", 1, 1}, {1, "wprintf", 2, 6}, {1, "scanf", 0, 2}, \
    {1, "scanf", 1, 10}, {1, "scanf", 2, 2}, {1, "wscanf", 0, 41}, {1, "wscanf", 1, 6}, {1, "wscanf", 2, 3}, \
    {1, "time", 0, 47}, {1, "time", 1, 22}, {1, "time", 2, 17}, {1, "wtime", 0, 6}, {1, "wtime", 1, 24}, \
    {1, "wtime", 2, 22}, {1, "qsort", 0, 0}, {1, "qsort", 1, 0}, {1, "qsort", 2, 0}, {1, "qsort_s", 0, 0}, \
    {1, "qsort_s", 1, 0}, {1, "qsort_s", 2, 0}, {1, "splitpath", 0, 6}, {1, "splitpath", 1, 7}, \
    {1, "splitpath", 2, 5}, {1, "wsplitpath", 0, 29}, {1, "wsplitpath", 1, 36}, {1, "wsplitpath", 2, 7}, \
    {0, "_strnicmp", 0, 0}, {0, "_strnicmp", 1, 0}, {0, "_strnicmp", 0, 1}, {0, "_memicmp", 0, 0}, \
    {0, "_memicmp", 1, 0}, {0, "_memicmp", 0, 1}, {0, "_strnicmp_l", 0, 0}, {0, "_strnicmp_l", 1, 0}, \
    {0, "_strnicmp_l", 0, 1}, {0, "_mbsnicmp", 0, 0}, {0, "_mbsnicmp", 0, 1}, {0, "_mbsnicmp", 0, 2}, \
    {0, "_mbsnbicmp", 0, 1}, {0, "_mbsnbicmp", 0, 2}, {0, "_mbsnbicmp", 0, 3}, {1, "strncmp", 0, 0}, \
    {1, "strncmp", 1, 1}, {1, "strncmp", 2, 0}, {1, "_mbsncmp", 0, 0}, {1, "_mbsncmp", 2, 0}, \
    {1, "_mbsncmp", 0, 1}, {1, "_mbsnbcmp", 0, 0}, {1, "_mbsnbcmp", 2, 0}, {1, "_mbsnbcmp", 0, 1},
#include "m11_crt_random_probe.c"
