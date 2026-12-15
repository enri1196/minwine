# The MSI reader on the Visual C++ v14 x64 redistributable (D886), run 2026-12-15

Installer slice 2's hand check (D874, D886). `crates/msi-package` read the two x64 packages
of the same `VC_redist.x64.exe` that `docs/m11-evidence/vc-redist/observation.txt` describes.
Nothing was run as a Windows program and no binary is filed (D874).

## Method

- `VC_redist.x64.exe` was downloaded with curl from the URL in `observation.txt` into a scratch
  folder. Its sha256 is `7aca0477c32519e54d888102ecf02495c8c05f83d61858a73bf75958ddc29835`,
  the hash `observation.txt` records.
- `checker.rs` (with `checker-Cargo.toml`, the repository's `rust-toolchain.toml` beside it) is a
  scratch program outside the workspace, filed here so the run can be repeated. It opens the
  bundle's attached containers with `redist::burn`, and each container's cabinet entries with
  `redist::cab`. It treats each entry that opens with `msi_package::Package::open` as a
  package, and keeps those whose ProductName contains `X64`. For each package it prints the
  Word Count flags, five properties, the table names, the Media rows, the Component and
  Registry rows of the runtime key, the resolved Directory table (no property overrides) and
  every file record. It then extracts the files.
- Both packages name an external cabinet, `cab1.cab` (Media `Cabinet` without `#`). So every
  file came back as `Source::External`, and `Package::extract` had nothing embedded to read
  ("extracted 0 of N"). The checker therefore looked each File key up in the bundle's other
  cabinet payloads (container 1, entries a3 to a5). It asserted that the entry's size equals
  the reader's `FileSize`, and wrote the bytes out.
- Command: `msicheck VC_redist.x64.exe <out>`, exit 0. Its stdout is
  `vc-redist-14.52.37025-x64.txt`, unedited.

## Results

- The packages' sha256 equal `observation.txt`'s: `08a602fd…` (`a1`,
  vc_runtimeMinimum_x64.msi) and `83cd625d…` (`a2`, vc_runtimeAdditional_x64.msi).
- Word Count flags: compressed, long names. 25 tables each.
- The Component attributes (4 and 260 = 0x104) and the 12 Registry rows of
  `SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64` are the values `observation.txt`
  recorded, in the same table order.
- The Directory table resolves to `TARGETDIR` (`SourceDir`) and `System64Folder`
  (`SourceDir\System64`, source `System64`). Every file lands in `System64Folder`, as the
  property `System64Folder` would place it at install time (slice 3).
- 12 and 14 files: each File key names an entry of the external cabinet, with the same size.
  The extracted msvcp140.dll, vcruntime140.dll and vcruntime140_1.dll have the sha256 that
  `observation.txt` records. All extracted files:

```
08a602fd83a8894423166042d5187c8ef42fd897a0ba4a5ec921990a2e471787  c1-a1.msi
83cd625d7f8417ae852a2d74f2a0afdbe7f2c138aea05b83e33b1da75d534ea3  c1-a2.msi
7707c325b7cc7a238b6d49113415606095d34b71fd87d9bd0fa02c4996cf0a0e  c1-a1/concrt140.dll
dc1a23807996fa7876a73df67568e1d447e11c100bdcd55bd93c16102b342264  c1-a1/msvcp140.dll
bc62834072e3e2174924d486140e2dc4cac49f051122146a26373bcefc7404ee  c1-a1/msvcp140_1.dll
04f59ef26e5b13b0cacf3eb23b4cb31bb6eb6f82d488bb9621787f9fd291a95e  c1-a1/msvcp140_2.dll
060d73773fe26183a3ec3bc4dc2e3c0823d64699abb12a599f8a3793e16e968b  c1-a1/msvcp140_atomic_wait.dll
a60dae421c4bc9f027a62096452082b42cc426ad3312c6ba4f3cf68ec9ab4032  c1-a1/msvcp140_codecvt_ids.dll
a6e14fa654db66fc2ed2692634f7321f2eab0c7343230e1c48daded4d638e166  c1-a1/vcamp140.dll
4a4730b1c8651824615496cd3567443a38ce0d5d6882c43169f0c5a99ec9aa83  c1-a1/vccorlib140.dll
d5ef4be381928612d118ada9aa8700bd2e23d46abe1124d7ec716897cf1b2012  c1-a1/vcomp140.dll
79fff492268d30dd8a9b0d36ad40f9fb1128fe9c94f3b1fb5059f31a38584055  c1-a1/vcruntime140.dll
6355ae86da8aa1ae02abd22dec90ef1cf84157eb208312380674dfe056912a47  c1-a1/vcruntime140_1.dll
56c2245321016fb228ab344d453e043108bb666a0bb64464cb6f90e6be8faaf4  c1-a1/vcruntime140_threads.dll
405feba03b22bb80b9e1eccf63db94caa6d466e6305bc1116833a90b68d9d3c5  c1-a2/mfc140.dll
f7c48003d7c30574d11b451cbf413637025369e68dbc96d3ffff41ea8e41d18a  c1-a2/mfc140chs.dll
b1b525ab356386ab4dd46d057bfc7f78bc239748e00c3e990ca949f1aa4fd070  c1-a2/mfc140cht.dll
9f5255fc3464ac890a94f857a57aec53f11cd41e929c34d76a89e8b5fe566be3  c1-a2/mfc140deu.dll
48bc1ba8da8a58f6dc670e9c72bfb7f644254effe1792ec944420fcca31f1633  c1-a2/mfc140enu.dll
dba5812cd51ee675007431c9a187ad9ceff87e2c65feada90d39ac410a0e4e56  c1-a2/mfc140esn.dll
76ad233fe5f124e554229a1b9e5dbbaaaf8e48f8606a1e4a03e4ff3583c28e0c  c1-a2/mfc140fra.dll
4e8c551eaa337d54554df41cede0b927ff1a2288e8b2ad57ad3e1d71e2429af9  c1-a2/mfc140ita.dll
a6aed667531c06b290b3017c3d4f8cbe61e7b1ab3097ddf8cfe0fdf9c35b4e89  c1-a2/mfc140jpn.dll
3b5c4f0ca66e926d610d340baf351007497995a950cd14a56dada3986393ee11  c1-a2/mfc140kor.dll
494b897a0f80f3a2adf333a92dd2600add9db59c27ec7e05dc3ae72c60761449  c1-a2/mfc140rus.dll
4adc7ef3ab52d71e932bc05921cd76e2e7c083ffaf5aefc578fc0cef18948bc0  c1-a2/mfc140u.dll
0e365d261719a62f7276e66b4c10642030d5e3fab8ed5a3c2e1e8913594ee55b  c1-a2/mfcm140.dll
5031b082fde1809d6f127507391f34b60f2309b8abad9f89ff47343a20144381  c1-a2/mfcm140u.dll
```
