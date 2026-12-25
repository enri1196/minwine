# D1200. Tree calls set only what stands in a container held open (amends D1176)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`TreeSetNamedSecurityInfo` and `TreeResetNamedSecurityInfo` hold each container
open while they set what it holds, and set an object only when it stands in that
open container. This closes a gap D1176 left. The entry also corrects D1176 in the
points a second review found. Decided by the agent that built the package P08, and
flagged for review in the pull request. *Inferred* means that no source states the
rule.

## A container replaced during the walk

D1176 asked whether the last part of an object's name is the object itself. It
asked by path, so a directory replaced by a link during the walk was followed: its
children's own names were good, and files outside the tree were set.

- **Files.** `FSCTL_MINWINE_OWN_NAME` now takes a handle to a directory and looks
  the name up in that open directory, not in what its path names by now
  (`docs/abi.md`). The object is opened first and the parts are set through that
  same handle, so a later change of the name does not matter. The names still come
  from a listing by path; a wrong list only gives names that fail the question.
- **Keys** are opened relative to the handle of the key above, which refers to the
  key and not to its path.
- What a child inherits is read from the held container too.

What remains:

- The root is opened by its name twice, once to be set and once to be held. A root
  replaced by a link between the two is followed, as a root that is a link is.
- An object moved out of the tree after it was opened is still set.
- Whether an object is a directory is read by its name. It decides only which
  entries it inherits.
- A bind mount or another host mount in the tree is a directory like any other, and
  is walked.

## Names a Win32 path cannot say

A Win32 path loses the dots and spaces at the end of a name (Learn, "Naming Files,
Paths, and Namespaces"). A file named `...` was therefore opened as its own
directory, which was set again as its own child. A name that ends so is now the
object's failure, `ERROR_INVALID_NAME` (inferred), and is not touched. When the
root's name starts with `\\?\`, names are taken as they are, and it is set.

## The progress function

The setting that a call before the operation leaves is the one in force after it.
`ProgressInvokeNever` there means no more calls.

## `FSCTL_MINWINE_OWN_NAME`

A host error is the call's status. D1176's code answered it as "a link". Objects
that no directory holds, such as HID collections and the TPM, are
`STATUS_INVALID_DEVICE_REQUEST`.

## An access list with an unreadable SID

`AccessCheck` refuses a list in which an entry that grants or denies has no valid
SID: `STATUS_INVALID_ACL` (inferred), as `GetEffectiveRightsFromAcl` does. Before,
such an entry matched nobody, so a deny entry denied nobody.

## `SetFileSecurity` and host symlinks

D1176 says that `SetFileSecurity` does not follow a symbolic link. That is so for
the links programs can see. A host symlink without minwine's mark is transparent
(D97, D833): the call follows it and sets its target, as every other open does.
Only the tree calls stop at one, because they reach files nobody named.
