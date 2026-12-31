# D1115. FormatMessage reads message tables, and the system's texts come from Microsoft's documentation

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1159, D1262, D1451
- **Superseded by:** —

**Decision.** `FormatMessageA` and `FormatMessageW` take `FORMAT_MESSAGE_FROM_HMODULE` and
`FORMAT_MESSAGE_FROM_SYSTEM`. A module's texts come from its `RT_MESSAGETABLE` resource.
The system's come from two sets of Microsoft's documentation pages, under CC BY 4.0. The
user agreed the scope on 2026-12-24 and approved this source the same day.

Before, both flags failed with `ERROR_MR_MID_NOT_FOUND` for every message, so a program
that prints an error showed no text.

## The source of the system's texts

- **Source.** The MicrosoftDocs/win32 repository at commit
  `bc82a65f74ef2c4f2f44a3d7db5f7cfebfdc3583`: the ten "System Error Codes" pages and the ten
  "COM Error Codes" pages. `xtask/deps.toml` has each page's SHA-256.
- **Licence.** The repository's `ThirdPartyNotices` grants its documentation under CC BY 4.0;
  `LICENSE` is that licence's text. Both are in `docs/third-party/win32-messages/`, byte for
  byte, with `SOURCE.txt`: author, source, licence, what was changed, and that Microsoft
  does not endorse minwine.
- **No other source.** Nothing is taken from [MS-ERREF], SDK headers, a Windows DLL, Wine or
  memory, not for a single entry. A code the pages do not have is
  `ERROR_MR_MID_NOT_FOUND`. The texts of NTSTATUS values are not included. Another page
  needs a new question to the user.
- **No corrections.** A text that differs from the one Windows prints stays as the page has
  it.
- **The table.** `cargo xtask message-table` downloads the pages, checks them and writes
  `crates/win32-messages/src/table.rs`; `--check` compares. The pages are not committed. The
  file begins with a short form of the notice, and `win32_messages::text` is the only way to
  it, so that the table can be removed without other changes.
- **What is left out.** Of the pages' codes: two ranges that name another page
  (`ERROR_INTERNET_*`, `ERROR_WINHTTP_*`), one value that is no 32-bit number
  (`TPM_20_E_PRIVATE`, 0x80280010B) and one code with two texts (0x80280087). 5411 remain.
- **Shipping.** `guest-dlls` puts the notice beside the DLLs' other licences, and the package
  and the compatibility tool carry and check it as they do Mesa's and FFmpeg's.

## The rules

| rule | source |
|---|---|
| With both flags the module's table is searched first, then the system's. | Learn |
| A NULL module is the program's own file. | Learn |
| No table is 1813, no such language 1815, no such message 317. | Learn for 1815 and 317; 1813 is the loader's status for a missing type |
| A system text ends in a line break. | Wine 11.23; **inferred** for Windows, no native run of ours |
| The system has English texts only: another language than 0x409 or a neutral one is 1815. | Learn's rule for a language that is not installed; that 0x9 and other English ones are refused is **inferred** |
| `FROM_STRING` with another source is taken as `FROM_STRING`. | **inferred** |
| In `FormatMessageA`, `%s` of a table's Unicode message takes an ANSI string. | **inferred** |

`RtlFindMessage` (D181) uses the same parser, `rtl::message_table`. It checks each block,
entry and length against the resource's size.

## Not supported

- NTSTATUS texts, as `RtlFindMessage` on ntdll would give on Windows: minwine's DLLs have no
  message tables of their own.
- `*` widths and precisions, as before.
