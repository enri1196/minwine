# CNG configuration seed generator (M9 Task 39, D631 item 2, D635 item 2). Plain text in, plain
# text out; not an xtask command.
#
# Input: the stdout of native run r1 of `m9_bcrypt_config_probe`, filed unedited. Output: the keys
# and values of HKLM\SYSTEM\CurrentControlSet\Control\Cryptography\Configuration and ...\Providers
# as the run's first dump prints them (its `registry-cfg-*` and `registry-prov-*` lines; the later
# `registry-cleanup-*`, `-ctx-`, `-fn-` and `-provider-` dumps are other tags and are not read), with
# CurrentControlSet as the control set it links to (ControlSet001, as crates/registry seeds it). One
# tab-separated record per line, in the run's order (a key before its values, values in the
# registry's order):
#
#   key     <path below HKLM>
#   value   <path below HKLM> <name> <type> <data as hex>
#
# Names are the run's with its \uXXXX escapes decoded (an unnamed value is an empty field); string
# data (REG_SZ, REG_EXPAND_SZ, REG_MULTI_SZ) is UTF-16LE with the NULs the run prints. A key's
# security descriptor (the `sddl=` field) is not taken: minwine's registry has no ACLs (D305).
# The run replaces a machine SID's authority by "x" only in `sddl=`, which is not read. One
# registration is the runner's virtual-machine image's, not Windows' (D639 item 2, D607): the
# Azure Integrated HSM key storage provider. Its key `Providers\Microsoft Azure Integrated HSM Key
# Storage Provider` and everything below it are left out, and its name is taken out of every
# REG_MULTI_SZ of the Configuration tree that lists it (Local\Default\00010001\KEY_STORAGE's
# Providers), the value's length shortened to match. `-v keep_azure=1` keeps both, printing the
# run's trees whole (the registry crate's test compares the two outputs). A value whose decoded
# length is not the printed `len=`, a non-ASCII name, or a line without a field stops the
# generator (exit 1).
#
# Usage, from the repository root:
#   awk -f docs/m9-cng-config-seed.awk \
#       docs/m9-evidence/task39-bcrypt-config-r1-windows/m9_bcrypt_config_probe/m9_bcrypt_config_probe-stdout.txt \
#       > docs/m9-cng-config-seed.tsv

function fail(msg) {
    print "m9-cng-config-seed.awk: line " NR ": " msg > "/dev/stderr"
    failed = 1
    exit 1
}

# The value of "key=" in this line's fields.
function field(key,    i, p) {
    p = key "="
    for (i = 3; i <= NF; i++)
        if (index($i, p) == 1)
            return substr($i, length(p) + 1)
    fail("no " key "=")
}

# A name as the run prints it (put_name): ASCII as is, other units \uXXXX, "(empty)" for none.
function name(s,    out, c, v) {
    if (s == "(empty)")
        return ""
    out = ""
    while (s != "") {
        if (substr(s, 1, 2) == "\\u") {
            v = hexval(substr(s, 3, 4))
            if (v < 32 || v > 126 || v == 92)
                fail("a name with unit " substr(s, 3, 4))
            out = out sprintf("%c", v)
            s = substr(s, 7)
        } else {
            out = out substr(s, 1, 1)
            s = substr(s, 2)
        }
    }
    return out
}

function hexval(h,    i, v) {
    v = 0
    h = tolower(h)
    for (i = 1; i <= length(h); i++)
        v = v * 16 + index("0123456789abcdef", substr(h, i, 1)) - 1
    return v
}

# A path as the run prints it ("/" between keys, "(root)" for the dump's root) below `root`.
function path(root, p,    n, parts, i, out) {
    if (p == "(root)")
        return root
    n = split(p, parts, "/")
    out = root
    for (i = 1; i <= n; i++)
        out = out "\\" name(parts[i])
    return out
}

# String data: each unit as UTF-16LE hex.
function units(s,    out, h) {
    out = ""
    while (s != "") {
        if (substr(s, 1, 2) == "\\u") {
            h = tolower(substr(s, 3, 4))
            out = out substr(h, 3, 2) substr(h, 1, 2)
            s = substr(s, 7)
        } else {
            if (!(substr(s, 1, 1) in ord))
                fail("a unit outside ASCII")
            out = out sprintf("%02x00", ord[substr(s, 1, 1)])
            s = substr(s, 2)
        }
    }
    return out
}

BEGIN {
    azure = "Microsoft\\u0020Azure\\u0020Integrated\\u0020HSM\\u0020Key\\u0020Storage\\u0020Provider"
    for (i = 32; i < 127; i++)
        ord[sprintf("%c", i)] = i
    base = "SYSTEM\\ControlSet001\\Control\\Cryptography\\"
    print "# m9-cng-config-seed.tsv: the CNG configuration a new prefix gets (crates/registry seed level 10, D631 item 2, D635 item 2, D639 item 2). Generated; do not edit."
    print "# Source: docs/m9-evidence/task39-bcrypt-config-r1-windows/m9_bcrypt_config_probe/m9_bcrypt_config_probe-stdout.txt"
    print "# Generator: awk -f docs/m9-cng-config-seed.awk <source>"
}

{ sub(/\r$/, "") }

# The Azure HSM registration (D639 item 2): its key and everything below it.
!keep_azure && $1 == "observe" && ($2 == "registry-prov-key" || $2 == "registry-prov-value") &&
    ($3 == azure || index($3, azure "/") == 1) {
    next
}

$1 == "observe" && ($2 == "registry-cfg-key" || $2 == "registry-prov-key") {
    root = base ($2 == "registry-cfg-key" ? "Configuration" : "Providers")
    print "key\t" path(root, $3)
}

$1 == "observe" && ($2 == "registry-cfg-value" || $2 == "registry-prov-value") {
    root = base ($2 == "registry-cfg-value" ? "Configuration" : "Providers")
    ty = field("type")
    len = field("len")
    data = field("data")
    if (ty == 1 || ty == 2 || ty == 7) {
        if (data == "(empty)")
            data = ""
        # The Azure HSM provider's name out of a list (D639 item 2).
        if (!keep_azure && ty == 7 && $2 == "registry-cfg-value") {
            item = azure "\\u0000"
            while ((at = index(data, item)) > 0 && (at == 1 || substr(data, at - 6, 6) == "\\u0000")) {
                data = substr(data, 1, at - 1) substr(data, at + length(item))
                len -= 2 * (length(name(azure)) + 1)
            }
        }
        hex = units(data)
    } else {
        hex = tolower(data)
    }
    if (length(hex) != 2 * len)
        fail("data of " length(hex) / 2 " bytes, len=" len)
    print "value\t" path(root, $3) "\t" name(field("name")) "\t" ty "\t" hex
}
