# D1658. The shared Steam profile always exists and has Windows' junctions (amends D816, D980)

- **Status:** active
- **Recorded:** 2027-01-02
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Before each launch under the steam-compat entry point, minwine
sees to it that `compatdata/<appid>/pfx/drive_c/users/steamuser` exists, that
it is the prefix's `C:\Users\steamuser`, and that the three old folder names
that Steam's Cloud paths use lead where they lead on Windows:

| Name | Leads to |
|---|---|
| `Application Data` | `AppData\Roaming` |
| `Local Settings\Application Data` | `AppData\Local` |
| `My Documents` | `Documents` |

They are host links with the text that Proton gives them.

## Why

D980 left open what happens to a game that never ran under Proton. Steam's
Cloud sync runs before the launch and makes the folders of its paths as real
ones. On Windows each of these names is a junction, so that the game and Steam
have one folder. Here they had two:

- **Crimson Desert (3321460), 2027-01-02:** Steam had put the user's five
  saves in `Local Settings/Application Data/Pearl Abyss`, and the game read and
  wrote `AppData/Local/Pearl Abyss`. The game showed none of them, and would
  have sent none of its own to the cloud. With the five in the other folder it
  listed them all, and one loaded.
- **1903340:** the same folder, and a profile of minwine's own besides, made
  before Steam's. D816 kept that one for good.
- **1113560:** `My Documents` is a folder there.

## What a launch does

1. A missing profile is made, empty. Steam's paths lead there whether Proton
   ever ran or not.
2. A profile with links that lead out of it stops the launch, and the profile
   is backed up once, both as in D816.
3. A junction that is missing is made. One that is a folder is merged into its
   target first. A link is left alone, and so is a folder that its target is a
   link to, as older Wine versions had it.
4. A profile of minwine's own (a folder at `minwine/drive_c/Users/steamuser`)
   is merged into the shared one, and becomes D816's link.
5. The known folders of a new profile (D326) are made where missing, in a
   shared profile too. The marker is `.known-folders-2-<user>`, so that
   existing prefixes get them once.

**Merging** moves files by renaming them, with their times, and compares names
without case. Two files of one name and the same bytes become one. Of two that
differ, the one in the folder that Steam uses keeps the name, and the other
goes to `minwine/backup/steamuser-replaced-<date>/`. No content is deleted, `steam-compat.log` says what moved,
and a merge that was interrupted goes on at the next launch.

The time of a file does not decide. A game that did not see the cloud's saves
started from nothing, so its own are newer and worth less. A first version
that kept the newest was tried on copies of two prefixes on 2027-01-02: it
replaced a playthrough of Clair Obscur (230 KB, 2025) with a new start
(60 KB, 2026), and two of Crimson Desert's saves with those of a test. Steam
would then have sent these to the cloud, which keeps no older ones.

## Consequences

- Saves that only the game had go to the cloud when it ends. Those that the
  cloud has too stay as they are there.
- D816's "the prefix does not add folders to a linked profile", "it is kept;
  nothing is merged" and "minwine makes its own profile" no longer hold. A
  prefix made before D816 for another user is still not shared.

## Rules out

- Copying saves by hand or telling users to.
- Choosing between two differing saves by their time, or asking: a launch has
  no place to ask.

## Open

- Windows has more such junctions (`Cookies`, `Recent`, `SendTo` and others, and
  `C:\Documents and Settings`). They are not made, and neither are any in a
  prefix outside Steam.
- That Proton later accepts a profile that minwine made is inferred: it is
  what Steam's own sync already leaves there.

## Files

- `crates/cli/src/shared_profile.rs` and its tests, `crates/cli/src/prefix.rs`.
