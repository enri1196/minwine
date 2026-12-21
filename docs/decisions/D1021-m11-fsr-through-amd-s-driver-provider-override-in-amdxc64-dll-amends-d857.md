# D1021. M11: FSR through AMD's driver provider override in amdxc64.dll (amends D857)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** D1023
- **Superseded by:** —

minwine supports and upgrades AMD FidelityFX Super Resolution the way AMD's
Windows driver does. Our `amdxc64.dll` answers `IAmdExtFfxApi` and passes its
one method to AMD's FSR 4 provider DLL, `amdxcffx64.dll`. That DLL is a
pinned, unmodified component the user downloads (D1022), like DXVK (D762)
and vkd3d-proton (D765) but never shipped by minwine. Every game that uses
the FidelityFX API (FSR 3.1 and later) then gets the newest FSR that the
provider offers, without any change to the game's files. minwine writes only
this layer. Everything else is the game's own FidelityFX DLLs, vkd3d-proton
and AMD's provider. The user chose this design, with the provider fetched by
the user, on 2026-12-21.

## Why this route

- **What the games ship.** The installed targets all use the FidelityFX API
  (observed on the host, 2026-12-21):
  - God of War Ragnarök, Hogwarts Legacy and The Last of Us ship FSR 3.1's
    `amd_fidelityfx_dx12.dll`.
  - The Witcher 3 ships FSR SDK 2.x's loader, upscaler (FSR 4.1.1) and
    frame-generation DLLs; Clair Obscur ships the upscaler (4.0.2) and
    frame generation.
  - Deadlock ships `amd_fidelityfx_vk.dll`.

  None links the older FSR 2 statically.
- **The override protocol is public.** The FidelityFX API loader (MIT source,
  `ffx-api/src/ffx_provider.cpp`, read for behaviour only) does this once per
  process:
  1. It calls `GetModuleHandleA("amdxc64.dll")`. This finds an already loaded
     module and never loads one.
  2. It calls `AmdExtD3DCreateInterface(device, IID_IAmdExtFfxApi, &p)`.
  3. On each context creation or query it calls
     `UpdateFfxApiProvider(data, size)`, which fills an `ExternalProviderData`
     record (version 1: description type, version id with bit 31 set, name,
     and the `canProvide`, create, destroy, configure, query and dispatch
     entry points).

  The loader takes a driver provider only when it is newer than the game's
  own. So FSR 3.1 games move to FSR 4, and a game that ships a newer FSR
  keeps its own.
- **OptiScaler is not the first step.** It replaces DLSS, XeSS and FSR 2
  inputs too, but it is a GPL-3.0 proxy DLL placed as the game's `dxgi.dll`
  and spoofs an NVIDIA card. The targets need none of that for FSR. It may be
  added later as an optional pinned component, with its own entry.

## What minwine implements

1. **`amdxc64.dll` answers `IAmdExtFfxApi`**
   (`{b58d6601-7401-4234-8180-6febfc0e484c}`):
   - The interface is IUnknown plus `HRESULT UpdateFfxApiProvider(void *data,
     UINT size)`.
   - Its first call loads `amdxcffx64.dll` from System32 and forwards to its
     export of the same name; `UpdateFfxApiProviderEx` (needed for FSR 4's
     frame generation) is forwarded the same way.
   - Without the provider, or with the upgrade turned off, the interface
     itself is `E_NOINTERFACE`, as before.
   - `IAmdExtAntiLagApi` is answered by asking the D3D12 device passed as
     `pOuter` for it (vkd3d-proton implements it).
   - Every other interface id stays `E_NOINTERFACE` and is logged once
     (D857).
2. **`amdxc64.dll` is loaded at device creation.** Our `vulkan-1.dll` loads it
   when a Vulkan device is created on an AMD physical device (vendor 0x1002),
   if the file is in System32, and keeps it loaded.
   - On Windows the D3D12 runtime loads the adapter's user-mode driver at
     device creation, so the module is already there when the FidelityFX
     loader looks (inferred from the loader's use of `GetModuleHandleA`).
   - vkd3d-proton 3.2 loads it only when `winevulkan.dll` is loaded, that is
     under Wine (`d3d12_device_init_vendor_hacks`). minwine does not
     pretend to be Wine for this.
3. **`D3DKMTQueryAdapterInfo` answers `KMTQAITYPE_UMDRIVERPRIVATE`** (type 0)
   for AMD adapters, with the private data size AMD's driver uses (0x4360).
   - It carries the adapter's GPU family and external revision from the
     host's amdgpu kernel driver (`AMDGPU_INFO_DEV_INFO`): for example
     0x98/0x51 on an RX 9070 XT. These are real values of the card, never
     values of another card.
   - The rest of the record is zero.
   - FSR 4.1's provider reads the two fields to pick its FP8 or INT8 model.
4. **The upgrade is on whenever the provider is installed and the card is
   AMD.** A run can turn it off. Adrenalin's own FSR 4 upgrade is a per-game
   driver setting.

## What is inferred

None of the following has been observed on Windows: the AMD interface ids
other than `IAmdExtFfxApi`'s, the `UMDRIVERPRIVATE` size and the offsets of
the family and revision fields (0xa04 and 0xa08). They come from the
FidelityFX loader's source and from the reverse engineering in
GloriousEggroll's Proton patches and OptiScaler's amdxc64 hooks, read for
behaviour only. The Windows CI runners have no AMD GPU, so no native probe
can check them. The code says "inferred" next to each of them.

## What this rules out

- **Other GPUs.** FSR 4's shaders use AMD's matrix layouts, and
  vkd3d-proton exposes the needed WMMA operations only on AMD, so NVIDIA
  and Intel cards keep each game's own FSR.
- **Vulkan games.** The Vulkan FidelityFX API (`amd_fidelityfx_vk.dll`) has
  no override through `amdxc64.dll`. That route is separate work.
- **DLSS or XeSS inputs routed to FSR.** That needs OptiScaler and
  fakenvapi, a later and optional step.
- **Shipping `amdxcffx64.dll`** in minwine's package or prefix template
  (D1022).

Amends D857: `amdxc64.dll` now implements `IAmdExtFfxApi` and forwards
AntiLag, where D857 implemented no extension interface.
