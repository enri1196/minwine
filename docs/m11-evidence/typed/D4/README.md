# Native run D4 of the typing work

Run 52156716036 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit dea189267 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

`m11_typed_combase` says `failures: 0` in both widths. The marshal probe has these new answers, alike in both:

- A thread without an apartment that revokes a class object gets `CO_E_NOTINITIALIZED` when there is no
  multithreaded apartment. After another apartment's revoke the class object is still found in its own, whose revoke
  then releases it (`revoke-twice`).
- The last `CoUninitialize`, not an earlier one, releases the thread's error object, while the thread is still in
  the apartment (`error-ends`).

minwine answered `S_OK` to the first and released the error object after it had left; both were changed.
