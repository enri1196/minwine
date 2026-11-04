# Expanded file-mapping probe, Server 2025 run 41902627214

Run: https://github.com/enri1196/minwine/actions/runs/41902627214

Artifact `file-mapping-probe-windows-2025-41902627214`, ID 13359107053,
57485 bytes. Manual dispatch at `953f2a89f42dc1d1d9baefb57f33481a937aaf9c`,
started 2026-11-04 20:01:46 UTC. The job, MSVC build and all 33 probe groups
completed successfully. This is the first real-Windows format-2 capture.

| OS | runner image | ntdll | compiler | result |
|---|---|---|---|---|
| Windows Server 2025 Datacenter 24H2, 26100.33674 | win25-vs2026 20261030.294.1 | 10.0.26100.33648 | cl 19.51.36260 | exit 0; empty stderr; 1061 stdout lines |

Source SHA-256 (the runner's CRLF source):
`6F6C6100B75424F8FF7C58F5418BA36ED422E18444F01A772D36DF76B30CA458`.
It matches the local committed probe after CRLF conversion. Stdout starts
`INFO probe=file_mapping format=2 groups=33` and ends
`END groups=33 nonzero=0`. There are no setup failures or compiler
warning/error diagnostics; cleanup reports no leftover files and rmdir=1.

All nine uploaded file hashes were verified, including `probe.exe`.
`windows-2025/` retains the eight hashed text files and original SHA256SUMS
byte for byte, with native line endings. The executable remains only under
`target/m8b/task17/run-41902627214/`; it is not copied into the repository.
Consequently a hash check of this text-only archive reports that one file
missing. No downloaded system DLL enters minwine.

## What the new observations establish

Line references below apply to both raw stdout and `normalised/windows-2025.txt`.
These are Server 2025 observations, not conformance goldens or Windows 10 evidence.

| Lines | Observation |
|---|---|
| 751 | Corrected p2_free: pre.state=MEM_FREE and outside_view=1; NtUnmapViewOfSection returns NOT_MAPPED_VIEW; the original view remains MEM_COMMIT/MEM_MAPPED |
| 828-932 | 49 native and 49 Win32 file access/protection combinations. R/WC need FILE_READ_DATA; RW needs READ+WRITE; X needs FILE_EXECUTE only; XR/XWC need READ+EXECUTE; XRW needs all three. Missing rights give ACCESS_DENIED. Win32 refuses PAGE_EXECUTE with error 87 regardless of file rights |
| 934-945 | Native/Win32 RW and XRW extend 0x1000 to 0x3000, with zero at the first and last extended byte. R and WC refuse the extension (SECTION_TOO_BIG / error 8). Every call preserves file position 9 |
| 947-962,967 | Direct NtOpenSection: access 0, 0x20, SYNCHRONIZE and READ\|SYNCHRONIZE give ACCESS_DENIED on the default named section. QUERY/READ/WRITE/EXECUTE, generic mappings and MAXIMUM_ALLOWED open with recorded grants. Missing name gives OBJECT_PATH_SYNTAX_BAD, missing attributes INVALID_PARAMETER, missing object OBJECT_NAME_NOT_FOUND, and event name OBJECT_TYPE_MISMATCH |
| 963 | CreateFileMappingW with an existing name and bogus file handle fails with error 6. This contradicts treating every existing-name call as ignoring its file handle. It does not establish direct NtCreateSection's validation order |
| 964-966 | Closing the last section handle removes its name while its view survives and still contains byte 0x5A; open fails with OBJECT_NAME_NOT_FOUND / error 2 before and after unmapping |
| 969-975 | NULL/bogus/stale section handles give INVALID_HANDLE; process/thread pseudo handles, file handles and event handles give OBJECT_TYPE_MISMATCH; map base/size outputs remain as supplied |
| 977-1024 | On file and pagefile RW sections, NOACCESS/R/WC views require SECTION_MAP_READ. SECTION_MAP_WRITE alone permits RW but rejects NOACCESS/R/WC with ACCESS_DENIED. QUERY, EXECUTE and zero alone permit none of those four views |
| 1026-1027 | Occupied private base gives CONFLICTING_ADDRESSES / Win32 error 487; original allocation and byte 0xA5 survive |
| 1029-1042 | A flush crossing two adjacent separate views fails with NOT_MAPPED_VIEW / error 487 for same-file and different-file backing. NT rounds the failed call's base from first+0xF800 to first+0xF000, preserves size 0x1000, and writes the failure into IO status. Size-zero flushes succeed with size 0 and Information 0 |
| 1044-1058 | An independent section/view and ReadFile see shared writes. COW byte 0x43 stays out of shared views and file (0x41). Position remains 9 across mapping/flush. Views survive all creating handle closures; shared/late writes and second/third-page markers are present after unmap and reopening the file |

The access observations expose two additional differences from D170's
current NT code: PAGE_EXECUTE file access should not also require read;
and a MAP_WRITE-only section handle must not be treated as MAP_READ.
The existing-name invalid-file result and failure-time flush base copy-out
also need explicit implementation dispositions. D173's format-2 addendum
recorded proposed amendments at review time. The user subsequently approved
D173, including items 24-28, on 2026-11-04. D176 and Task 17's execution
record document the implementation and validation; the captured evidence is unchanged.

## Comparison and remaining limits

`normalised/windows-2025.txt` replaces absolute pointer fields at or above
0x100000 with P and nonzero Win32 section handles with H, using the previous
normalization plus the new numeric target field. `normalised/summary.json`
derives matrices, direct-open rows, raw-relative adjacent flush offsets and
file-byte observations with source line references. It is analysis, not a
runtime table or golden.

`normalised/legacy-comparison.diff` is empty: the old groups repeat run
41898703427's Server 2025 results after excluding the intentionally corrected
p2_free row, format/group-count header and new groups, and ignoring object
counters and free-region sizes. Existing K1/K2/K3 and protection results
therefore reproduce. This run adds 224 CHECK records in eight new groups.

Unobserved gaps remain: disk-full, Windows 10, direct NtProtectVirtualMemory
statuses, image unmap, executable view access with restricted section handles,
and direct NtCreateSection's existing-name validation order. The existing-size
view check was not reached because the bogus-file call failed, so this run
does not establish that size rule. ReadFile seeing mapped writes was observed;
WriteFile-to-an-already-live-view coherence and an actual write fault on a RO
view were not added here. File reads may be satisfied from cache: disk durability
and the physical writeback range of size-zero flush remain unobserved.

## Retrieval and checks

```sh
timeout 30s gh run view 41902627214 --repo enri1196/minwine --json headSha,status,conclusion,createdAt,updatedAt,jobs,url
timeout 120s gh run download 41902627214 --repo enri1196/minwine -n file-mapping-probe-windows-2025-41902627214 -D target/m8b/task17/run-41902627214
timeout 30s gh api repos/enri1196/minwine/actions/runs/41902627214/artifacts --jq '.artifacts[] | {id,name,size_in_bytes,expired}'
```

All exit 0. Python SHA-256, source hash, group completion, matrix counts,
adjacent-relative-base and legacy comparison checks exit 0. No runtime,
probe source, expected output, API status or generated API file changed
while reviewing this artifact. No cargo build/CI pass is claimed here.
