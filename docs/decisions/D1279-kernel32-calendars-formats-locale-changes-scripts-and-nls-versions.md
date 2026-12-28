# D1279. kernel32's calendars, formats, locale changes, scripts and NLS versions

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1280, D1404, D1418, D1448
- **Superseded by:** —

kernel32 exports 46 of the 53 functions of package P06 of the base API plan.
The rules are in host-tested modules: `crates/crt` `calsys.rs` (calendars),
`duration.rs`, `nls_user.rs` (what a user can change) and `crates/rtl`
`scripts.rs`. kernelbase has the wide functions (`nls_calendar.rs`,
`nls_scripts.rs`, `nls_user.rs`, `nls.rs`) and kernel32 those that are its own
code on Windows 26100 (native run 49113584341): the CALDATETIME functions
(`calendar.rs`), the ANSI forms and `GetDurationFormat` (`nls_a.rs`). Decided
by the agent building the package, and flagged for review in the pull request.

## Sources

Behaviour is Microsoft Learn's, prototypes are the SDK's and Learn's. No Wine
or ReactOS source, test or data was opened; Wine only ran as the oracle of
`m11_b_p06_ansi`. What Learn does not say is marked
*inferred*; the self-checking programs print most inferred rules as `observe`
lines, for a native run to compare.

- **Calendars** are computed from the rules Learn publishes on .NET's calendar
  classes, and the published arithmetic of the Hebrew calendar (the mean
  conjunction and four postponements).
- **Lists of formats** are what Learn's samples of
  `DateTime.GetDateTimeFormats` (English, United States) and
  `DateTimeFormatInfo.GetAllDateTimePatterns` (the invariant locale) print.
  Windows' own lists may be longer or in another order.
- **Scripts and defined characters** are Unicode 18's, through the pinned
  crate unicode-script 0.5.9, which `cargo xtask unicode-tables` now reads as
  D1116 has it read unicode-normalization: the crate runs in the generator and
  in tests, and only the table (`crates/rtl/src/script_data.rs`) is in minwine.
  Learn names Unicode 4.1: characters added since are `Zzzz` there and have
  their script here.

## The locale model

minwine keeps D107's two locales, English (United States) and the invariant
one, each with the Gregorian calendar alone. Every other locale is
`ERROR_INVALID_PARAMETER`. No locale data was added beyond five English items
(`LOCALE_SDURATION`, `SSCRIPTS`, `SMONTHDAY`, `IDIGITSUBSTITUTION`, the
shortest day names). `EnumCalendarInfo*` (D1136) now answer for the invariant
locale too; `GetLocaleInfo` still does not.

## Changes the user makes

- `SetLocaleInfo` takes the constants Learn lists as settable and writes them
  as strings to the user's `Control Panel\International`, the key Learn names.
  The value names are Windows' well-known ones. `GetLocaleInfo`, the date,
  time, number and currency formats and the enumerations then use them, unless
  `LOCALE_NOUSEROVERRIDE` is given or the caller passes its own format.
  Before, D183's and D838's functions ignored the user.
- Constants that follow from a changed one (Learn's table of closely related
  constants) are computed from it. Setting `LOCALE_SDATE`, `LOCALE_STIME` or
  `LOCALE_ITIME` rewrites the picture it is a part of (inferred).
- `LOCALE_IREADINGLAYOUT` is `ERROR_CALL_NOT_IMPLEMENTED`: its value name is
  not documented. Other constants are `ERROR_INVALID_FLAGS`. Values that break
  Learn's limits are `ERROR_INVALID_PARAMETER`, and are ignored when found in
  the registry.
- `SetCalendarInfo` takes `CAL_ITWODIGITYEARMAX`, the one type Learn allows,
  for years 99 to 9999. The key, `Calendars\TwoDigitYearMax`, is inferred.
- `SetUserGeoID` and `SetUserGeoName` keep the location in `Geo` (inferred
  names `Nation` and `Name`) and take the three nations minwine has data for
  (D838); another is `ERROR_INVALID_PARAMETER`.
- Each call that needs the user's values opens the key and reads them, so a
  change by any process holds at once. That costs about 3 µs a call in a
  release build, where the locale's own value takes 0.02 µs. A call with
  `LOCALE_NOUSEROVERRIDE` or the caller's own format reads nothing, except
  for a time format with an AM/PM mark.
- No change message is sent: Learn leaves `WM_SETTINGCHANGE` to the caller.

## Calendars

- Identifiers 1 to 12 work: the Gregorian ones, Japan, Taiwan, Korea, Hijri,
  Thai and Hebrew. An era of 0 is the current one (inferred, as .NET).
- `CAL_UMALQURA` (23) is `ERROR_INVALID_PARAMETER`, though Learn lists it: its
  months follow a published table, not a rule, and a table is a new data
  source. ICU's (Unicode licence) or .NET's (MIT) could serve. That choice is
  open. Its `CAL_ITWODIGITYEARMAX` alone answers.
- Learn's `ERROR_DATE_OUT_OF_RANGE` has no value in the SDK's headers, so a
  date outside a calendar's range is `ERROR_INVALID_PARAMETER`.
- These prototypes are in no Microsoft source. They are inferred from the size
  of their x86 arguments, the documented functions beside them and .NET's
  methods: `CompareCalendarDates`, `ConvertNLSDayOfWeekToWin32DayOfWeek`,
  `GetCalendarDateFormat`, `GetCalendarDaysInMonth`,
  `GetCalendarDifferenceInDays`, `GetCalendarMonthsInYear`,
  `IsCalendarLeapDay`, `IsCalendarLeapMonth`.
- `AdjustCalendarDate` by `EraUnit` is `ERROR_INVALID_PARAMETER`. A FALSE that
  is an answer leaves `ERROR_SUCCESS`. Both inferred.
- Learn says that `yyyy` prints five digits for Thai and Korean years. A
  four-digit year such as 2544 is printed as it is, without a leading 0
  (inferred).
- Two-digit years end at 2049 (Learn, .NET 8's "TwoDigitYearMax default is
  2049") and, for Japan and Taiwan, at 99 (Learn). The other calendars' ends
  are inferred.

## Durations, scripts and versions

- A duration's first field takes the whole duration, later ones what the next
  larger unit leaves (inferred for fields out of order).
- `GetStringScripts` lists names in alphabetical order, as Learn's text says;
  its table shows "Latn;Cyrl;". `VerifyScripts` answers TRUE for an empty test
  list, as Learn's table shows; its text says FALSE.
- `GetNLSVersion` answers minwine's own version, 1.0, because its comparison
  tables are not one Windows version's (D185, D214). A program that kept an
  index from Windows sees another version and rebuilds it. The effective
  locale is the locale itself (inferred). `IsValidNLSVersion` knows that one
  version.

## Difference from Wine

Wine 12.0-rc3 passes the callback of `EnumDateFormatsExA` a wide string, where
Learn has `LPSTR`: the check is in `m11_b_p06_formats`, not in the golden case.

## Refusals

The first use of `CAL_UMALQURA`, `LOCALE_IREADINGLAYOUT` or a location minwine
lacks writes a line to minwine's log, because callers seldom check these.

## Left out

- Windows 26100's kernel32 does not export `CreateNlsSecurityDescriptor`,
  `NlsConvertIntegerToString`, `ValidateLCType` and `ValidateLocale`.
- No public source gives the parameters of `GetEraNameCountedString`,
  `IsValidCalDateTime` and `GetCalendarWeekNumber`. `GetProcAddress` finds
  none of the seven.
