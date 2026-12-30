# D1633. Costs and valid states in msi.dll, and ValidateProductID never stops an install (amends D925)

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `msi.dll` answers what InstallShield's setups ask of a session, and
`ValidateProductID` ends with success whatever `PIDKEY` is.

- **`MsiViewFetch`** writes a handle of 0 with `ERROR_NO_MORE_ITEMS`, as Learn says.
  A loop that looks at the handle and not at the return ran on without it.
- **`MsiGetFeatureValidStates`, `MsiGetFeatureCost`, `MsiEnumComponentCosts`** by the
  package's tables, once the session has costed. Costs are in units of 512 bytes.
- **`MsiOpenProduct`** opens the package that an installed product keeps.
  **`MsiQueryFeatureState`** gives `INSTALLSTATE_UNKNOWN` for a product that is not
  installed; the features of one that is are not known, and the log says so.
  **`MsiSetExternalUIRecord`** keeps the handler and never calls it, as
  `MsiSetExternalUI` does (D1198), and the log says so.
- **`ValidateProductID`.** Learn: the action sets `ProductID` when the key is valid,
  and "always returns a success". D925 had it fail the install when the package has a
  `PIDTemplate`. minwine still compares no `PIDKEY` with a template: `ProductID` stays
  unset and the log says so. What a package does next (a launch condition, a dialog)
  is the package's.

**From Microsoft's documentation:** the bits of the valid states, the unit, the
errors of the three functions, and the action's success.

**Inferred, not observed on Windows:**
- the valid states of a feature that follows its parent;
- the cost of a removal as a negative number;
- the installer's own cost (a NULL component) as the size of the package it caches;
- that without a `PIDKEY` nothing is set.

**What this does not reach.** AMD's Dual-Core Optimizer setup, which Batman: Arkham
City brings, ends with 1603 (`/S /v/qn`). It asks for a per-user installation, and
minwine registers only the per-machine layout that a native run showed (D926). The
layout of the other has to be observed first; it is not guessed.
