# Native run D2 of the typing work

Run 52150303458 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit f7f8ebabe of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

It asks what combase's marshaler has to do. `m11_typed_marshal_probe` only observes, each question in a process
of its own: the bytes of the free-threaded marshaler's data and the contexts it answers for; the references that
normal, strong and weak data hold on an object, in another apartment, at home and after the home apartment's end;
proxies whose own apartment has ended; a call that reaches an apartment while it ends; `CoDisconnectObject` from
another apartment; what a proxy answers itself; and the order in which `PropVariantClear` and `VariantClear`
clear a variant. `m11_typed_object` is the self-checking test of D1480's and D1481's repairs of the shared object
code, and says `failures: 0` in both widths.

`m11_typed_combase` is the self-checking test of combase's repairs, and says `failures: 6` in both widths here.
Those six expected what Windows does not do, and the test was changed for them: `addref-registers`, `taken-once`
and `error-strings` hang or crash Windows' own COM, `error-at-the-end` expected a release that Windows does not
make, `next-mta` waited longer for the second MTA than Windows lets it start, and `one-host` could not tell where
its object was made. What follows from the run is in D1481.
