# D1280. The user's locale changes in formats and in oleaut32

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1320, D1404, D1418
- **Superseded by:** —

This amends D1279, after the review of package P06. Where the user's changes
reach is made exact, and three of D1279's rules are corrected. Decided by the
agent building the package, and flagged for review in the pull request.

## Numbers and currency

- **The limits of NUMBERFMT and CURRENCYFMT** (separators of 1 to 3
  characters, native run 48995863837) hold for a caller's format only. The
  user's values have Learn's limits for `SetLocaleInfo`, which allow an empty
  `LOCALE_STHOUSAND` and `LOCALE_SMONTHOUSANDSEP`: the groups then stand
  together. That Learn's "maximum" of four characters with the terminator
  allows none at all is inferred.
- **`LOCALE_SNEGATIVESIGN` is printed** wherever a negative order has a sign.
  It is used with a caller's format too: neither structure has the sign, and
  Learn's page of `GetCurrencyFormat` leaves "the string value for the
  negative sign" to the locale. That `GetNumberFormat` does the same, and
  that the user's sign counts as the locale's there, is inferred.

## oleaut32 follows the user

`VariantChangeType` and `VariantChangeTypeEx` print a DATE through kernelbase's
`GetDateFormatW` and `GetTimeFormatW` (`date_text` in
`guest-dlls/oleaut32/src/variant.rs`), so D1279 changed them too. They follow
the user's formats, and `VARIANT_NOUSEROVERRIDE` now passes
`LOCALE_NOUSEROVERRIDE` on, as Learn says of that flag. A date or a time may
be longer than the 63 characters that fitted before: there is room for 511 of
each, more than any picture the user can set gives. No other DLL of minwine
calls these functions, except kernel32's own ANSI forms. oleaut32's text of
numbers and currency is its own and does not follow the user.

## What the user's values cost

The key is opened only for a constant that can be changed, or that follows
from one: the name of a day or of the locale costs nothing. The program
times 20,000 calls 5 times and keeps the best; the table has the range of 3
such runs, in µs a call, on a release build of a shared machine, with nothing
changed by the user:

| call | follows the user | `LOCALE_NOUSEROVERRIDE` |
|---|---|---|
| `GetLocaleInfoW`, `LOCALE_SDECIMAL` | 2.0 to 2.1 | 0.01 |
| `GetLocaleInfoW`, `LOCALE_SDAYNAME1` | 0.02 | |
| `GetDateFormatW`, default | 2.1 to 3.5 | |
| `GetTimeFormatW`, default | 2.9 to 3.3 | |
| `GetNumberFormatW`, default | 3.6 to 5.6 | 0.13 to 0.19 |
| the same, negative amount | 3.8 to 5.9 | |
| `GetNumberFormatW`, a caller's format | 0.11 to 0.15 | |
| the same, negative amount | 2.1 to 3.2 | |
| `GetCurrencyFormatW`, default | 4.2 to 6.4 | 0.16 to 0.24 |
| the same, negative amount | 5.9 to 6.8 | |
| `VariantChangeTypeEx`, a date and a time | 5.4 to 7.8 | 0.46 to 0.71 (`VARIANT_NOUSEROVERRIDE`) |

Default formats read more than one value from the one key they open: numbers
6, currency 8, and each one more for a negative amount. A caller's format
reads the sign alone, and only for a negative amount.

## Corrected rules

- `GetDurationFormat(Ex)` answers `ERROR_INVALID_PARAMETER` for bad flags.
  D1279 had `ERROR_INVALID_FLAGS`, which is not among the errors Learn lists.
- `LOCALE_ICALENDARTYPE` takes only a calendar that the locale has (Learn):
  the Gregorian one, 1. Another is `ERROR_INVALID_PARAMETER`, and is ignored
  when found in the registry.
- That `IsNLSDefinedString` answers FALSE for private-use characters is
  inferred. Learn names undefined characters and lone surrogates only.

## The source of the eight inferred prototypes

D1279 inferred eight prototypes from "the size of their x86 arguments". The
sizes are those of the decorated names in llvm-mingw's i686 import library,
`libkernel32.a`: `CompareCalendarDates@12`,
`ConvertNLSDayOfWeekToWin32DayOfWeek@4`, `GetCalendarDateFormat@24`,
`GetCalendarDaysInMonth@16`, `GetCalendarDifferenceInDays@12`,
`GetCalendarMonthsInYear@12`, `IsCalendarLeapDay@20` and
`IsCalendarLeapMonth@16`. That library is mingw-w64's work, not Microsoft's,
and how mingw-w64 found the sizes was not checked. Only the sizes were taken
from it.
