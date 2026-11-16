#!/usr/bin/env python3
"""Generate crates/shell/src/known_table.rs (M9 Task 22, D326).

Input: a native run of tests/guest-progs/m9_shell_probe.c (its stdout, the
FolderDescriptions entries and the kf- lines) and the FOLDERID names of the
pinned llvm-mingw knownfolders.h as "{GUID} Name" lines. Usage:

    python3 -I tools/shell/known_table.py \
        docs/m9-evidence/task22-shell-probe-r2-windows/m9_shell_probe-stdout.txt \
        KFIDS crates/shell/src/known_table.rs

where KFIDS is made from knownfolders.h by the awk line in D326.
"""
import re, sys
O = sys.argv[1]; KF = sys.argv[2]; OUT = sys.argv[3]
names = {}
for l in open(KF):
    g, n = l.split()
    names[g.upper()] = n
fd = {}
for l in open(O):
    m = re.match(r'observe fd-(\{[0-9A-Fa-f-]+\})- \[(\w+)\] (\d+) (.*)$', l.rstrip('\n'))
    if not m: continue
    g, k, t, v = m.group(1).upper(), m.group(2), int(m.group(3)), m.group(4)
    if t in (1, 2):
        v = v[1:-1]
    else:
        v = int.from_bytes(bytes.fromhex(v), 'little')
    fd.setdefault(g, {})[k] = v
# existing natively (r2 plain SHGetKnownFolderPath succeeded)
exists = set()
for l in open(O):
    m = re.match(r'observe kf-(\w+) 0x0 \[', l)
    if m: exists.add(m.group(1))
CSIDL = {0x00:'Desktop',0x02:'Programs',0x05:'Documents',0x06:'Favorites',0x07:'Startup',0x08:'Recent',0x09:'SendTo',0x0b:'StartMenu',0x0d:'Music',0x0e:'Videos',0x10:'Desktop',0x13:'NetHood',0x14:'Fonts',0x15:'Templates',0x16:'CommonStartMenu',0x17:'CommonPrograms',0x18:'CommonStartup',0x19:'PublicDesktop',0x1a:'RoamingAppData',0x1b:'PrintHood',0x1c:'LocalAppData',0x1d:'Startup',0x1e:'CommonStartup',0x1f:'Favorites',0x20:'InternetCache',0x21:'Cookies',0x22:'History',0x23:'ProgramData',0x24:'Windows',0x25:'System',0x26:'ProgramFiles',0x27:'Pictures',0x28:'Profile',0x29:'SystemX86',0x2a:'ProgramFilesX86',0x2b:'ProgramFilesCommon',0x2c:'ProgramFilesCommonX86',0x2d:'CommonTemplates',0x2e:'PublicDocuments',0x2f:'CommonAdminTools',0x30:'AdminTools',0x35:'PublicMusic',0x36:'PublicPictures',0x37:'PublicVideos',0x38:'ResourceDir',0x39:'LocalizedResourcesDir',0x3a:'CommonOEMLinks',0x3b:'CDBurning',0x01:'InternetFolder',0x03:'ControlPanelFolder',0x04:'PrintersFolder',0x0a:'RecycleBinFolder',0x11:'ComputerFolder',0x12:'NetworkFolder',0x31:'ConnectionsFolder'}
has_csidl = set(CSIDL.values())
FIXED = {'Windows':'Windows','System':'System','SystemX86':'SystemX86','Fonts':'Fonts','ResourceDir':'Resources','LocalizedResourcesDir':'LocalizedResources','ProgramFiles':'ProgramFiles','ProgramFilesX64':'ProgramFiles','ProgramFilesX86':'ProgramFilesX86','ProgramFilesCommon':'CommonFiles','ProgramFilesCommonX64':'CommonFiles','ProgramFilesCommonX86':'CommonFilesX86','ProgramData':'ProgramData','Profile':'Profile','Public':'Public','UserProfiles':'UserProfiles'}
# Folders Windows defines without a FolderDescriptions entry; run r2's
# KF_FLAG_DONT_VERIFY answers give their parent and relative path.
EXTRA = {
    'SampleMusic': ('PublicMusic', 'Sample Music'),
    'SamplePictures': ('PublicPictures', 'Sample Pictures'),
    'SampleVideos': ('PublicVideos', 'Sample Videos'),
}
byname = {n: g for g, n in names.items()}
for sym, (parent, rel) in EXTRA.items():
    g = byname[sym]
    assert g not in fd
    fd[g] = {'Name': sym, 'Category': 3, 'ParentFolder': byname[parent], 'RelativePath': rel}
rows = []
for g, v in fd.items():
    sym = names.get(g)
    if sym is None:
        continue  # not an SDK FOLDERID: left out (D326)
    rows.append((sym, g, v))
rows.sort(key=lambda r: r[0].lower())
index = {g: i for i, (s, g, v) in enumerate(rows)}
def guid_tuple(g):
    p = g[1:-1].split('-')
    d4 = bytes.fromhex(p[3] + p[4])
    return f"guid(0x{p[0].upper()}, 0x{p[1].upper()}, 0x{p[2].upper()}, [{', '.join('0x%02X' % b for b in d4)}])"
def rs(s): return '"' + s.replace('\\', '\\\\') + '"'
out = []
out.append('// Generated from native run r2 (docs/m9-evidence/task22-shell-probe-r2-windows):\n// the FolderDescriptions entries whose GUID is an SDK FOLDERID, with the\n// CSIDLs SHGetFolderPath maps to them and whether a new profile has them\n// (D326). Regenerate with tools/shell/known_table.py; do not edit by hand.\n')
out.append('use super::{Category, Fixed, Folder, NONE, guid};\n')
out.append('#[rustfmt::skip]\npub(crate) static FOLDERS: &[Folder] = &[')
for i, (sym, g, v) in enumerate(rows):
    cat = {1:'Virtual',2:'Fixed',3:'Common',4:'PerUser'}[v.get('Category', 0)]
    par = v.get('ParentFolder')
    pidx = index.get(par.upper()) if par else None
    if par and pidx is None:
        print('parent not in table', sym, par, file=sys.stderr)
    rel = v.get('RelativePath', '')
    stream = v.get('Stream', 0) == 1
    fixed = FIXED.get(sym, 'None') if cat == 'Fixed' else 'None'
    if cat == 'Fixed' and fixed == 'None':
        print('fixed without rule', sym, file=sys.stderr)
    usf = '' if cat not in ('PerUser', 'Common') else v.get('Name') if sym in has_csidl else g
    # A new profile has it: it exists natively, is a directory, and is not a third-party addition.
    new = sym in exists and not stream and cat != 'Virtual'
    out.append(f"    Folder {{ symbol: {rs(sym)}, id: {guid_tuple(g)}, name: {rs(v.get('Name',''))}, category: Category::{cat}, parent: {pidx if pidx is not None else 'NONE'}, relative: {rs(rel)}, usf: {rs(usf or '')}, fixed: Fixed::{fixed}, stream: {str(stream).lower()}, new_profile: {str(new).lower()} }},")
out.append('];\n')
out.append('/// CSIDL to folder (`NONE`: no folder; `VIRTUAL_NONE`: a virtual folder without a FOLDERID).')
out.append('#[rustfmt::skip]\npub(crate) static CSIDL: [u16; 0x40] = [')
row = []
for c in range(0x40):
    if c == 0x3d:
        row.append('super::VIRTUAL_NONE')
    elif c in CSIDL:
        sym = CSIDL[c]
        idx = next(i for i, r in enumerate(rows) if r[0] == sym)
        row.append(str(idx))
    else:
        row.append('NONE')
for k in range(0, 0x40, 8):
    out.append('    ' + ', '.join(row[k:k+8]) + ',')
out.append('];')
open(OUT, 'w').write('\n'.join(out) + '\n')
print(len(rows), 'folders')
