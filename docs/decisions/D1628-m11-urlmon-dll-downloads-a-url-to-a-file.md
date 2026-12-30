# D1628. urlmon.dll downloads a URL to a file and does nothing else yet

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine has its own `urlmon.dll` with `URLDownloadToFileA` and
`URLDownloadToFileW`, over its `wininet.dll`. Setup programs import the DLL for
this function, and Microsoft's .NET Framework setup does not start without the DLL.

- `http` and `https` alone. Another scheme gives `INET_E_UNKNOWN_PROTOCOL` and the
  line `urlmon-protocols` in the log; an answer other than 200 to 299 gives
  `INET_E_DOWNLOAD_FAILURE`.
- The caller's `IBindStatusCallback` gets `OnProgress` with the beginning, the
  progress and the end of the download, and may end it with `E_ABORT`. Its other
  methods are not called.
- A file that did not come whole is deleted. A download shorter than the answer's
  `Content-Length` is such a one, and gives `INET_E_DOWNLOAD_FAILURE`.

**Inferred, not observed on Windows:** which failure gives which of the `INET_E_`
codes, how often `OnProgress` is called, and that a partial file goes.

**Not here:** monikers, security zones, MIME sniffing, `IUri` and
`CoInternetSetFeatureEnabled`. A lookup answers NULL.
