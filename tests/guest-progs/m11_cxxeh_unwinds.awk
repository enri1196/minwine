# The rows of m11_cxxeh_unwinds.inc: every line that the eight probes printed on
# Windows (C4), and each one's value in the order of the files. Run it as
#
#   cd docs/m11-evidence/typed/C4 && awk -f ../../../../tests/guest-progs/m11_cxxeh_unwinds.awk \
#     m11_cxxeh_probe2-stdout.txt m11_cxxeh_probe2_async-stdout.txt \
#     m11_ucrt_eh_probe-stdout.txt m11_msvcrt_eh_probe-stdout.txt \
#     m11_wow64_cxxeh_probe2-stdout.txt m11_wow64_cxxeh_probe2_async-stdout.txt \
#     m11_wow64_ucrt_eh_probe-stdout.txt m11_wow64_msvcrt_eh_probe-stdout.txt
FNR == 1 { files++; child = "" }
{ sub(/\r$/, "") }
/^-- / { child = substr($0, 4) " "; next }
{
    name = $0; value = "1"
    if (name ~ /^exit 0x/) { value = "0x" substr(name, 8); name = "exit" }
    else if ((at = index(name, "=")) > 0) { value = substr(name, at + 1); name = substr(name, 1, at - 1) }
    name = child name
    if (!(name in seen)) { seen[name] = 1; order[++rows] = name }
    got[name, files] = value
    if ($0 ~ /^exit 0x/) child = ""
}
END {
    for (r = 1; r <= rows; r++) {
        printf "    {\"%s\", {", order[r]
        for (f = 1; f <= files; f++)
            printf "%s%s", ((order[r], f) in got) ? got[order[r], f] : "NONE", f < files ? ", " : "}},\n"
    }
}
