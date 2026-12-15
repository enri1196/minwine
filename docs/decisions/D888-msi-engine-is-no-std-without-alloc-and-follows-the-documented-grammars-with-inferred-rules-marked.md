# D888. msi-engine is no_std without alloc and follows the documented grammars, with inferred rules marked

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `crates/msi-engine`, sub-slice 3b of D887, is `no_std` without an allocator, like `rtl`, `inet` and `shell`. The guest msi.dll owns the package's rows, the properties and the feature and component states, in its own collections over the process heap (D682). The engine reads them through one trait, `Env` (properties, environment variables, state symbols, file paths and component directories). It writes text to a `Sink` and states into slices that the caller provides. Each grammar follows Microsoft's documentation of it. A rule the documentation does not state is marked *inferred* in the module that applies it, and is listed below so that 3c's conformance case and 3d's native probe can confirm or correct it.

**Why no allocator.** D887 places the engine as guest DLLs use `pe-core` and `rtl`, and the shared crates are all `no_std` without `alloc`. A crate that allocated would need an allocator parameter on every type, or a global allocator, which D682 item 3 forbids outside bcrypt. Working over borrowed rows keeps the engine free of either. The costs are small:
- directory paths are written on demand by walking up the parents, not stored;
- a nested `[[name]]` resolves into a fixed 255-byte buffer;
- sequence order is an insertion sort into the caller's index slice.

**The modules** (all in `crates/msi-engine/src`):
- `condition`: conditional statements and `MsiEvaluateCondition`'s four results;
- `format`: the Formatted type, including record fields for `MsiFormatRecord`;
- `command_line`: msiexec's arguments and `PROPERTY=VALUE` pairs;
- `directory`: target and source paths, and the table checks;
- `cost`: feature and component request and action states;
- `sequence`: run order, termination actions, and whether a step runs.

**Sources.** The pages, read on 2026-12-15:
- "Conditional Statement Syntax" and "Examples of Conditional Statement Syntax";
- "Formatted";
- "InstallExecuteSequence Table";
- "Directory Table", "Feature Table", "Condition Table" and "Component Table";
- "Command-Line Options" and "Public Properties";
- "INSTALLLEVEL" and "ADDLOCAL".

The `MsiEvaluateCondition` and `MsiFormatRecord` reference pages answered 404. The `MSICONDITION` values (0 to 3) are the SDK header's.

**Inferred rules** (each marked where it is applied):
1. Conditions:
   - A value alone is true when it is a property or environment variable with a non-empty value (so a property set to `0` is true), a non-empty literal, or a non-zero integer or state.
   - A property or environment value is an integer when it is an optional `-` and decimal digits within 32 bits. A quoted literal is always a string.
   - An integer literal must fit in 32 bits.
   - Strings order by code point, and `~` folds case with Unicode lowercase.
   - Blanks are spaces, tabs and line breaks.
   - A state symbol for a key the tables lack is `INSTALLSTATE_UNKNOWN`.
2. Formatted text:
   - A brace group with a blank property is removed whole.
   - Only `[name]` references and record fields count as property names in a group.
   - `[n]` is a record field, and is blank with no record.
   - Brackets nest at most 16 deep.
3. Command line:
   - Blanks outside quotation marks separate arguments.
   - A quotation mark left open is an error.
   - An argument is a property when the text before its first `=` is an unquoted property name.
4. Directories:
   - A path ends with `\`, and a property value without one gets it.
   - A root without `TARGETDIR` or `ROOTDRIVE` (target), or without `SourceDir` (source), is an error.
5. Costing:
   - A feature already installed keeps its state unless a request property names it.
   - When several Condition rows for one feature are true, the last wins.
   - A child that an add request names by key raises its parent to its own state, unless `REMOVE` names the parent. `ALL`, and selection by level, raise no parent.
   - A component takes local over source when its features differ, and Attributes 3 counts as "either".
   - An `INSTALLLEVEL` outside 1 to 32,767 is 1.
   - A component condition reads `$component` as no action.
6. Sequences: equal Sequence numbers run in table order.

**Rules the engine does not apply yet, and refuses.** `REINSTALL`, `COMPADD*` and `FILEADD*` are `CostError::Unsupported`, so an install that sets one fails visibly (CLAUDE.md invariant 5). `NeverOverwrite` components need the files on disk, and are 3d's.

**A difference with D886.** `msi-package`'s host reader inferred that a root's own name (`SourceDir`) starts its target path. The Directory table page says the root's target is `TARGETDIR`, or `ROOTDRIVE` when `TARGETDIR` is undefined. The engine follows the page. The reader's rule stays in the reader, which only the evidence checker uses, and is not the install's.

**What this rules out.** The engine does not allocate, own state or call the host. It does not take rules from Wine's msi (D1). It does not guess silently: every inferred rule is listed here and marked in the code.
