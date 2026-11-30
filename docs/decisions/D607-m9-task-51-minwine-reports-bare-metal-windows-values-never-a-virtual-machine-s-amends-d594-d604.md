# D607. M9 Task 51: minwine reports bare-metal Windows values, never a virtual machine's (amends D594, D604)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Native evidence comes from virtual machines: the
`windows-2025` runners are Azure guests, and the user's Windows 11 client
(D604) is a KVM guest. minwine copies no value that describes a hypervisor
or a virtual machine into what it reports. Where a native run shows such a
value, minwine reports what the same Windows edition reports on bare
metal, and the entry that applies the run says so. The user set this rule
on 2026-11-30 during Task 51: "Values come from a VM but we cannot report
stuff like if we were a VM".

**What counts.** A value is a VM's when a hypervisor sets it or when it
exists only in a guest. Examples: `KUSER_SHARED_DATA.VirtualizationFlags`;
the hypervisor-present CPUID bit and the leaves at 0x40000000 and above;
the hypervisor information classes of `NtQuerySystemInformation`; the
QPC and TSC data a hypervisor provides; virtual devices, their drivers and
their registry keys; a firmware or SMBIOS vendor that names a hypervisor.
Edition values (product type, suite masks, `ProductName`, `EditionID`) and
the build, update revision and system-file versions are not a VM's: the
same image reports them on bare metal, and Task 51's runs take them.

**Applied in Task 51.** `VirtualizationFlags` stays 0. Both runs show 1;
D604 kept 0 because no evidence told an edition value from the
hypervisor's. This entry gives the reason: 1 is the hypervisor's, and 0 is
bare metal's. Nothing else Task 51 applied is a VM's: the audit of r1 and
the client run found no reported value that names or depends on the
hypervisor (the processor count, page counts and `CyclesPerYield` were
already the machine's and are not taken, D604).

**Amends.** D594 (every native run it names is a VM; this rule filters
what they give). D604 ("Not moved": `VirtualizationFlags` stays 0 because
it is the hypervisor's, not only because it is unproven).

**Rules out.** Reporting a hypervisor's presence, vendor or interface;
copying a guest-only device or registry key; treating "the native run
shows it" as enough when a VM sets the value.
