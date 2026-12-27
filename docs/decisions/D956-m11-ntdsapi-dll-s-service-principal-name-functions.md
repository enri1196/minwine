# D956. ntdsapi.dll's service principal name functions

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D1420
- **Superseded by:** —

minwine has its own ntdsapi.dll with three exports: `DsMakeSpnA`, `DsGetSpnA` and `DsFreeSpnArrayA`. These are what God of War Ragnarök's PS PC SDK runtime imports (D955's context). They compose strings and ask no directory. The rest of ntdsapi is absent. No dependency is added; the IP-address test reuses `crates/winsock`'s text parsers.

**Context.** At `0x18007e5c0`, `PsPcSdk.dll` calls `DsGetSpnA(DS_SPN_NB_HOST, "Host", NULL, 0, 0, NULL, NULL, &count, &array)`. It uses the first SPN if it is shorter than 260 characters, then frees the array with `DsFreeSpnArrayA`. Its fallback is `DsMakeSpnA("Host", name, NULL, 0, NULL, &len, buf)`, with a 260-character buffer.

**Rules.**
- **`DsMakeSpnA`.**
  - Its composition follows the answers Windows gave in the cases Wine's ntdsapi tests record (read for behaviour only, D1). All nine cases are unit tests in `crates/spn`; the guest case checks eight of them:
    - An instance name is the host, and the service name is the last part. The referrer is then ignored.
    - A service name that is an IP address is the host, and the referrer is the last part.
    - Any other service name is the host, with no last part.
  - Accepted as addresses: `127.0.0.1:22`, and an IPv6 address with `%2`. `127.0.0.1garbage` is a name. The rest of the address grammar is inferred:
    - IPv4 with an optional port;
    - IPv6 with an optional numeric scope;
    - the bracketed form with a port.
  - Learn's size protocol:
    - The length counts the NUL.
    - A NULL or short buffer gives `ERROR_BUFFER_OVERFLOW` with the length needed. A NULL buffer with a nonzero length is treated as a size request (inferred).
    - A NULL class or service name gives `ERROR_INVALID_PARAMETER`, as recorded.
- **`DsGetSpnA`.** It follows Learn:
  - The host types (`DS_SPN_DNS_HOST`, `_DN_HOST`, `_NB_HOST`) give `class/instance[:port]` and take no service name.
  - The domain and service types give `class/instance[:port]/service` and need a service name.
  - With no instance names there is one SPN, on the computer's name:
    - the NetBIOS name (`GetComputerNameA`) for `_NB_HOST` and `_NB_DOMAIN`;
    - otherwise the fully qualified DNS name (`GetComputerNameExA(ComputerNameDnsFullyQualified)`), with `InstancePort`.
  - With instance names, each SPN's port comes from `pInstancePorts`, or there is no port when it is NULL.
  - `DS_SPN_DN_HOST` composes like the DNS host type. No directory is asked for a distinguished name (inferred).
  - The answer is one process-heap block: the pointer array, then the strings. `DsFreeSpnArrayA` frees it, and NULL is nothing.
- **Argument errors (inferred).** They are `ERROR_INVALID_PARAMETER`:
  - an unknown type;
  - a NULL class, count or array pointer;
  - names missing for a nonzero count;
  - a service name where one is not taken, or none where one is needed.

**How it is built.** The rules are in `crates/spn`, which is no_std and tested on the host. The exports are in `guest-dlls/ntdsapi`, over our ntdll's heap and kernelbase's computer names. Its base is `0x3FF8_4800_0000`.

**Rules out.** Directory binding (`DsBind*`), name cracking, and the W functions, until a program needs them.
