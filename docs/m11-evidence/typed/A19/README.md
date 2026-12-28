# Native run A19 of the typing work

Run 52259699542 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit f3442d980 of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_bcrypt_races` with the checks of D1433:

- `algorithm.mode-replaced`, `algorithm.length-replaced`: `BCryptSetProperty` on an algorithm that is closed, and
  whose handle another one has, when the value is read: the call is a success, and the later algorithm keeps what
  it had. Both widths.
- `keypair.sign-fault-rsa`, `keypair.sign-fault-ecdsa`, `keypair.decrypt-fault`: no copy of the private key stays
  in the process heap when a pointer is bad (64 bits). In 32 bits the program itself faulted: it read the free
  blocks of the heap's walk, some of which have no memory there. Run A20 has the repaired program.
- `provider.choice-heap` (64 bits only): a thread that has the heap opens an algorithm while another one that
  opens it waits for the heap. An algorithm whose provider is no longer registered is opened still.
