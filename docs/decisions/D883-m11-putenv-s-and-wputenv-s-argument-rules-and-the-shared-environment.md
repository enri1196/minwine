# D883. M11: _putenv_s and _wputenv_s, their argument rules and the environment they change

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D1461
- **Superseded by:** —

ucrtbase exports `_putenv_s` next to the existing `_wputenv_s`, and both go
through one helper. Each builds the text `name=value` and hands it to the
table update that `_putenv` and `_wputenv` use, so a call changes the CRT
table of its own width, the other width's table when it has been created
(converted through the ANSI code page), and the process's OS environment
block through `SetEnvironmentVariableA`/`W`, the same function the Win32
setters use (D211). There is no separate copy for the secure forms.

The rules, and where each comes from:

- A NULL `varname` or a NULL `value_string` calls the invalid parameter
  handler and, if it returns, returns `EINVAL` and sets `errno` to `EINVAL`
  (Learn, "_putenv_s, _wputenv_s", error conditions table). A NULL value is
  therefore an error, not a removal.
- An empty `value_string` removes the variable (Learn, same page, Remarks).
- An existing name is replaced and the name matches without case, as the
  CRT table lookup already does (D104).
- An empty `varname`, or one that holds `=`, is the invalid parameter:
  `EINVAL` returned and set (inferred; Learn does not say). This keeps the
  narrow form identical to what `_wputenv_s` already did (D182).
- A failure after the arguments are accepted that set no `errno` (an
  allocation) returns and sets `ENOMEM` (inferred). An OS failure returns the
  `errno` that `putenv_impl` mapped from the Win32 error (D211). Success
  leaves `errno` as it was.
- Removing a variable that is absent succeeds (inferred).

Context: a Windows program's launcher stopped on the missing `_putenv_s`
while unsetting variables before it starts its next stage. Learn's
"_environ, _wenviron" page states that the runtime keeps the narrow and wide
copies in step, which the shared table update does.

What is unobserved on Windows: the empty-name, `=`-in-name, absent-removal
and allocation-failure answers, and whether the OS block changes (D211's
choice). The conformance case `m11_crt_environment` (`oracle = no`) checks
Learn's rules and D211's, and prints the inferred answers as `observe` lines.

This rules out treating a NULL value as a removal, and a separate environment
store for the secure forms.
