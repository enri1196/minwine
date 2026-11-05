# Task 21 native regression data

Exact observation data from run 42085711142, artifact
`task21-windows-probe-windows-2025-42085711142`, Windows Server 2025
26100.33674. Manifest SHA-256:
`e17564c907ff36106d36324bcdcea8ab830c896bae85fe510594806de3943b66`.
D187 records interpretation and limitations. These are literal native output
expectations, not Wine goldens or Windows implementation tables.

`collation.tsv`: stdout file:line, flags, two comma-separated hexadecimal
UTF-16 sequences, native result. All 4756 successful CMP calls.
`orders.tsv`: stdout line, flags, exact stable ORDER list (six rows).
`wrapping.tsv`: stdout file:line, width, input UTF-16, output UTF-16 (126 rows).
Both owning crates consume these as independent regression expectations.

Extraction was read-only from the verified text artifact; no artifact binary
was executed. The extraction script is retained with the local findings.

D188 adds literal extraction of the same verified artifact:

- `normalization.tsv`:715 rows (line,precision,input,output,characteristic).
- `except-records.tsv`:40 rows (line,op,cw,MXCSR flags,arg,result,112 bytes).
- `except-calls.h`:236 rows replayed by `math_except1_windows`, each citing
  the exact EXC1 line, result/MXCSR, App/OS errno, callback category and any
  captured112-byte record. Pointer addresses are deliberately omitted.
- `public-wrapping.h`:126 public FormatMessageW controls, with source line,
  input,width,return length and text; consumed by `task21_native_windows`.
- `times.tsv`:all replayable successful TIME observations (fixed input time),
  including quoted deletion and `ttt`; fields line,flags,hour,minute,second,
  picture UTF-16 and output UTF-16. NULL-time observations remain unverified.

The ignored extraction scripts are retained under `target/m8b/task21/fix-all/`.
These are regression expectations, never runtime lookup tables. Uncaptured
legacy normalization/cw assertions are preserved verbatim in source comments
and the D188 report and added to the next probe; no new Windows value is
claimed for them.
