# D203. Windows locale names per DLL, correcting D193 (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** D1463
- **Superseded by:** —

Recorded 2026-11-06. Authority: Windows Server 2025 build 26100.33674,
`target/m8b/task18/windows-observations/run-42117821746-locale-time/`
(source df4363f) and `run-42215027991-locale-time/` (source 108fac4).
Read probe-stdout.txt, environment.txt and source.txt in both runs; their
LOCALE lines are identical. Every result/codepage in this table cites BOTH
runs 42117821746 and 42215027991, rather than an inference from Wine.

| Input | UCRT result / cp | msvcrt result / cp |
|---|---|---|
| C | C / 0 | C / 0 |
| empty | English_United States.1252 / 1252 | same / 1252 |
| .1252 | English_United States.1252 / 1252 | same / 1252 |
| .UTF-8 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |
| .UTF8 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |
| .utf8 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |
| English_United States.1252 | English_United States.1252 / 1252 | same / 1252 |
| English_United States.utf8 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |
| en-US | en-US / 1252 | NULL / unchanged 1252 |
| .65001 | English_United States.utf8 / 65001 | NULL / unchanged 1252 |

D193's rejection of English_United States.1252 in both DLLs and its UCRT
en-US result English_United States.1252 are superseded. Add the explicit ANSI
name in both lookups, return en-US for the UCRT LC_ALL setter, and remove all
three legacy UTF-8 extensions. msvcrt accepts exactly the four observed names;
no unobserved UTF-8 spelling is added. Other previous results/codepages stay.

Documented default: preserve stored locale names and LC_ALL query formatting;
neither probe queries the string after a setter. In particular, an en-US
setter returns en-US while the stored ANSI name remains the prior canonical
name. Queries and non-LC_ALL setter result spelling remain unverified on
Windows. No new locale storage category, alias state or dependency.

Tests: crt::locale covers both exact lookup sets, setter names and codepages;
crt_locale_time_windows asserts every UCRT result/cp above; msvcrt_locale_time
asserts the legacy set, rejections, unchanged cp on rejection and DLL isolation.
Remove legacy UTF-8 filename/format tests because the enabling names are now
rejected; retain ANSI filename/format and all independent state/lifetime tests.
crt_locale_time and msvcrt_locale_time were checked: no common golden asserts
a Windows-contradicted value. msvcrt_locale_time already uses oracle=no.
