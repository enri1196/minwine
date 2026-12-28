# Native run A20 of the typing work

Run 52261011899 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 08547bcc5 of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_bcrypt_races` again (D1433), which reads only the busy blocks of the heap:

- `algorithm.mode-replaced`: Windows goes on with the closed algorithm's block. In 64 bits the call ended with an
  access violation in bcryptprimitives.dll, in 32 it answered `STATUS_NOT_SUPPORTED`. In run A19 it was a success
  both times. `algorithm.length-replaced` was a success in both runs. The later algorithm kept its settings each
  time. These two are checks of the argument `own` from here on.
- `keypair.sign-fault-rsa`, `keypair.sign-fault-ecdsa`, `keypair.decrypt-fault`, `provider.choice-heap`: passed in
  64 bits.
- In 32 bits the fault checks ended the program: `seh32.h` used a register after `RtlUnwind`, which leaves none as
  it was. Run A21 has the repaired program.
