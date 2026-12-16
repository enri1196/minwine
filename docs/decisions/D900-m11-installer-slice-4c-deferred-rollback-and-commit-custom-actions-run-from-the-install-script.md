# D900. M11 installer slice 4c: deferred, rollback and commit custom actions run from the install script

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D901
- **Superseded by:** —

Installer slice 4c (D896) runs the custom actions with the in-script option (`msidbCustomActionTypeInScript`, 0x400) from the install script (D891). Deferred actions run in script order in `InstallFinalize`'s execution, among the file and registry operations. Rollback actions (0x400|0x100) run only when the script is undone, and commit actions (0x400|0x200) run only after it succeeds. Each runs with a deferred session that carries `CustomActionData`. Where Learn does not say what Windows does, the rule waits for a native probe: the user asked on 2026-12-16 to probe first and implement after. The probe's rules are recorded by a later decision that amends this one.

**From Learn** ("Deferred Execution Custom Actions", "Rollback Custom Actions", "Commit Custom Actions", "Custom Action In-Script Execution Options", "Obtaining Context Information for Deferred Execution Custom Actions", "Custom Action Return Processing Options"):
- *Scheduling.* An in-script action is not run when its sequence row is reached. The row writes it into the script, with `CustomActionData` set to the value of the property named after the action at that moment ("Value at time custom action is processed in sequence table"). Deferred actions belong between `InstallInitialize` and `InstallFinalize`. Under minwine, an in-script action outside that range fails the install with 1603, through the script's existing "outside InstallInitialize and InstallFinalize" error.
- *Types.* The DLL and EXE types of slices 4a and 4b (1, 17, 2, 18, 34 and 50) can be in-script. Any other base type with the in-script option still fails visibly.
- *Rollback actions* are written into the rollback script as the script runs. When the script fails, the rollback script runs, so a rollback action sequenced after the failing operation never runs ("A rollback custom action must always precede the deferred custom action it rolls back"). They cannot be asynchronous.
- *Commit actions* run "upon successful completion of the installation script". A failing commit action "initiates rollback but can only rollback those operations already written to the rollback script". Continue (0x40) ignores its return. "Rollback and commit custom actions do not run when rollback is disabled": minwine fails `DisableRollback` (D891), so that case does not arise yet.
- *The deferred session.* `MsiGetProperty` gives only `CustomActionData`, `ProductCode` and `UserSID`. `MsiFormatRecord` resolves only `CustomActionData` and `ProductCode`. `MsiGetLanguage` and `MsiProcessMessage` work. `MsiGetMode` answers SCHEDULED in a deferred action, ROLLBACK in a rollback action and COMMIT in a commit action, and FALSE for every other mode.
- *Options with no effect under minwine.* NoImpersonate (0x800) and TSAware (0x4000) choose the account that runs the action. minwine has one user and is no sandbox (D89), so both are accepted and change nothing. 64BitScript (0x1000) matters only to script actions, which still fail (D896). HideTarget (0x2000) keeps `CustomActionData` and the command line out of the log.
- *Asynchronous in-script actions* (0x80 with 0x400) still fail visibly: Learn forbids them for rollback actions and says nothing of the rest, and no target needs them.

**Left to the native probe.** `m11_msi_custom_action` and `ca.msi` gain deferred, rollback and commit actions, which run our own DLL entries and EXE. The checker asserts the Learn rules above and prints what Learn does not settle:
- what `MsiSetProperty` returns in a deferred action, and whether the value is readable back in that action;
- whether `UserSID` is set, and what `MsiFormatRecord`, `MsiGetActiveDatabase` and `MsiGetLanguage` give there;
- whether rollback actions run in reverse script order, and which rollback actions run after a commit action fails;
- whether the Target of a type 34 or 50 in-script action is formatted when it is scheduled or when it runs;
- what `ERROR_NO_MORE_ITEMS` from a deferred action does to the rest of the script;
- what an in-script action outside the script range, and an asynchronous deferred EXE, do;
- whether an impersonated (0x400) and a TSAware action run with the same rights as a NoImpersonate one.

The rollback of file and registry operations against rollback actions is not probed: `ca.msi` installs nothing. minwine undoes both in one stack in reverse script order, which is how Learn describes the rollback script.

**How it fits the engine.** The immediate side resolves everything an in-script action needs while scheduling it and queues one script operation. The script runner runs it through the same machine calls as slices 4a and 4b (`run_dll` with a deferred session state, `start_process`, `wait_process`), so WoW64 still plugs in behind the machine (D897). A rollback action is pushed on the script's undo stack; commit actions are kept and run after the last operation.

This rules out a separate custom-action server or account for deferred actions, and any action that sees the install's full properties from the script.
