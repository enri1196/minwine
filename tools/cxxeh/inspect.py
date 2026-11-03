#!/usr/bin/env python3
"""Decode and check Microsoft C++ exception metadata in an x64 PE image.

M8b Task 13 (D165, D167). This is the metadata inspection that the fixture
contract requires: it reads a PE32+ image, finds every function whose
language-specific handler resolves (through an import thunk or directly
through an import slot) to vcruntime140's `__CxxFrameHandler3` or
vcruntime140_1's `__CxxFrameHandler4`, decodes the handler data in the
layout that D165 freezes, and checks every record for internal
consistency: each RVA lies inside the image, each state lies in the
function's state range, try blocks nest, IP-to-state maps are ordered and
fall inside the function or its funclets, handler and unwind actions are
code, and type descriptors carry Microsoft-decorated names.

It also decodes ThrowInfo records. With `--map` (an lld-link or link.exe
map file) they are found by their `_TI` symbols; without one, by scanning
code for `lea rdx, [rip+x]` shortly before a call to `_CxxThrowException`.

It uses the Python standard library only, imports no runtime under test and
executes nothing from the image. Exit status is 0 when every decoded record
passes its checks, 1 when any check fails, 2 on a usage or format error.

    python3 -I tools/cxxeh/inspect.py IMAGE [--map MAP] [--summary] [--limit N]
"""

import argparse
import struct
import sys

FH3_MAGICS = {0x19930520, 0x19930521, 0x19930522}
UNW_FLAG_EHANDLER = 1
UNW_FLAG_UHANDLER = 2
UNW_FLAG_CHAININFO = 4


class Fail(Exception):
    pass


class Image:
    def __init__(self, data):
        self.data = data
        if data[:2] != b"MZ":
            raise Fail("not an MZ image")
        pe = struct.unpack_from("<I", data, 0x3C)[0]
        if data[pe : pe + 4] != b"PE\0\0":
            raise Fail("no PE signature")
        machine, nsec, _, _, _, opt_size, _ = struct.unpack_from("<HHIIIHH", data, pe + 4)
        if machine != 0x8664:
            raise Fail("not an x64 image (machine %#x)" % machine)
        opt = pe + 24
        if struct.unpack_from("<H", data, opt)[0] != 0x20B:
            raise Fail("not PE32+")
        self.image_base = struct.unpack_from("<Q", data, opt + 24)[0]
        self.size_of_image = struct.unpack_from("<I", data, opt + 56)[0]
        ndirs = struct.unpack_from("<I", data, opt + 108)[0]
        self.dirs = [struct.unpack_from("<II", data, opt + 112 + 8 * i) for i in range(min(ndirs, 16))]
        self.sections = []
        sec = opt + opt_size
        for i in range(nsec):
            name, vsize, va, rsize, rptr = struct.unpack_from("<8sIIII", data, sec + 40 * i)
            chars = struct.unpack_from("<I", data, sec + 40 * i + 36)[0]
            self.sections.append((name.rstrip(b"\0").decode("ascii", "replace"), va, max(vsize, rsize), rsize, rptr, chars))

    def section_of(self, rva):
        for s in self.sections:
            if s[1] <= rva < s[1] + s[2]:
                return s
        return None

    def is_code(self, rva):
        s = self.section_of(rva)
        return s is not None and bool(s[5] & 0x20000000)  # IMAGE_SCN_MEM_EXECUTE

    def off(self, rva, n=1):
        s = self.section_of(rva)
        if s is None or rva + n > s[1] + s[2]:
            raise Fail("RVA %#x (+%d) outside every section" % (rva, n))
        if rva - s[1] + n > s[3]:
            raise Fail("RVA %#x (+%d) in uninitialized data" % (rva, n))
        return s[4] + rva - s[1]

    def u8(self, rva):
        return self.data[self.off(rva)]

    def u16(self, rva):
        return struct.unpack_from("<H", self.data, self.off(rva, 2))[0]

    def u32(self, rva):
        return struct.unpack_from("<I", self.data, self.off(rva, 4))[0]

    def i32(self, rva):
        return struct.unpack_from("<i", self.data, self.off(rva, 4))[0]

    def u64(self, rva):
        return struct.unpack_from("<Q", self.data, self.off(rva, 8))[0]

    def cstr(self, rva, limit=4096):
        o = self.off(rva)
        end = self.data.find(b"\0", o, o + limit)
        if end < 0:
            raise Fail("unterminated string at RVA %#x" % rva)
        return self.data[o:end].decode("latin-1")

    def imports(self):
        """Import slot RVA -> (dll, name)."""
        rva, size = self.dirs[1] if len(self.dirs) > 1 else (0, 0)
        slots = {}
        if not rva:
            return slots
        while True:
            oft, _, _, name, ft = struct.unpack_from("<IIIII", self.data, self.off(rva, 20))
            if not ft:
                break
            dll = self.cstr(name).lower()
            lookup = oft or ft
            i = 0
            while True:
                entry = self.u64(lookup + 8 * i)
                if not entry:
                    break
                sym = "#%d" % (entry & 0xFFFF) if entry >> 63 else self.cstr((entry & 0x7FFFFFFF) + 2)
                slots[ft + 8 * i] = (dll, sym)
                i += 1
            rva += 20
        return slots

    def runtime_functions(self):
        rva, size = self.dirs[3] if len(self.dirs) > 3 else (0, 0)
        return [struct.unpack_from("<III", self.data, self.off(rva + 12 * i, 12)) for i in range(size // 12)]


def resolve_target(img, slots, rva):
    """The import a handler or call target reaches: a slot, or a `jmp [rip+d]` thunk."""
    if rva in slots:
        return slots[rva]
    try:
        if img.is_code(rva) and img.u8(rva) == 0xFF and img.u8(rva + 1) == 0x25:
            return slots.get(rva + 6 + img.i32(rva + 2))
    except Fail:
        return None
    return None


def unwind_handler(img, info_rva):
    """(flags, handler RVA, handler-data RVA) of an UNWIND_INFO, following chains."""
    for _ in range(32):
        b0 = img.u8(info_rva)
        version, flags = b0 & 7, b0 >> 3
        if version not in (1, 2):
            raise Fail("UNWIND_INFO %#x version %d" % (info_rva, version))
        count = img.u8(info_rva + 2)
        tail = info_rva + 4 + 2 * ((count + 1) & ~1)
        if flags & UNW_FLAG_CHAININFO:
            info_rva = img.u32(tail + 8)
            continue
        if flags & (UNW_FLAG_EHANDLER | UNW_FLAG_UHANDLER):
            return flags, img.u32(tail), tail + 4
        return flags, None, None
    raise Fail("UNWIND_INFO chain too long at %#x" % info_rva)


class Report:
    def __init__(self, limit):
        self.errors = []
        self.lines = []
        self.limit = limit

    def err(self, where, msg):
        self.errors.append("%s: %s" % (where, msg))

    def say(self, line):
        self.lines.append(line)


def type_name(img, rva, rep, where):
    """TypeDescriptor: u64 pVFTable (a VA), u64 spare, char name[]."""
    if not rva:
        return None
    vft = img.u64(rva)
    name = img.cstr(rva + 16)
    if not name:
        rep.err(where, "type descriptor %#x has an empty name" % rva)
    elif not name.startswith("."):
        # Legal: matching compares the name strings (D165). Rust's MSVC
        # panic runtime uses "rust_panic" so that no C++ type matches it.
        rep.say("  note: type descriptor %#x name %r is not a decorated C++ name" % (rva, name))
    if vft and not (img.image_base <= vft < img.image_base + img.size_of_image):
        # pVFTable is &type_info::`vftable'; it may live in another image, but
        # in every fixture it is this image's own (D167).
        rep.say("  note: type descriptor %#x vftable VA %#x outside this image" % (rva, vft))
    return name


def check_try_order(tries, rep, where):
    """Try blocks' state ranges [tryLow, catchHigh] nest or are disjoint.

    A try block nested in another's try body comes before it in the map
    (the search takes the first match, innermost first). A try block inside
    another's catch handler comes after it, and lies in its catch states
    (tryHigh+1 .. catchHigh) (D165).
    """
    for t, (lo, hi, chi, _) in enumerate(tries):
        for u, (lo2, hi2, chi2, _) in enumerate(tries[:t]):
            if chi2 < lo or chi < lo2:
                continue
            if lo <= lo2 and chi2 <= hi:
                continue  # earlier entry inside the later one's try body
            if hi2 < lo and chi <= chi2:
                continue  # later entry inside the earlier one's catch states
            rep.err(where, "try %d (%d..%d/%d) badly ordered against try %d (%d..%d/%d)" % (t, lo, hi, chi, u, lo2, hi2, chi2))


def check_funclet(parts, rva, handler_name, fi, rep, where, what):
    """A catch handler address must start a non-chained RUNTIME_FUNCTION.

    FH3 (clang and MSVC): that function part names `__CxxFrameHandler3` with
    the parent's own FuncInfo. FH4 (MSVC): it names no language handler,
    when the funclet has no exception handling of its own, or
    `__CxxFrameHandler4` with a FuncInfo4 that has `isCatch` (D165, D167).
    """
    part = parts.get(rva)
    if part is None:
        rep.err(where, "%s address %#x is no function part start" % (what, rva))
        return
    _, name, data = part
    if handler_name == "__CxxFrameHandler3":
        if name != handler_name or data != fi:
            rep.err(where, "%s funclet %#x has handler %s data %s, not FH3 with FuncInfo %#x" % (what, rva, name, data, fi))
    elif name is not None:
        if name != handler_name:
            rep.err(where, "%s funclet %#x has handler %s" % (what, rva, name))
        elif parts.img.u8(data) & 1 == 0:
            rep.err(where, "%s funclet %#x FuncInfo4 %#x lacks isCatch" % (what, rva, data))


class Parts(dict):
    """Non-chained RUNTIME_FUNCTION start -> (end, C++ handler name or None, handler data)."""

    def __init__(self, img):
        super().__init__()
        self.img = img


# ---------------------------------------------------------------- FH3 ----


def decode_fh3(img, begin, end, fi, funclets, parts, rep):
    where = "FH3 %#x FuncInfo %#x" % (begin, fi)
    magic_word = img.u32(fi)
    magic, bbt = magic_word & 0x1FFFFFFF, magic_word >> 29
    if magic not in FH3_MAGICS:
        rep.err(where, "magic %#x" % magic_word)
        return None
    max_state = img.i32(fi + 4)
    p_unwind = img.u32(fi + 8)
    n_try = img.u32(fi + 12)
    p_try = img.u32(fi + 16)
    n_ip = img.u32(fi + 20)
    p_ip = img.u32(fi + 24)
    disp_unwind_help = img.i32(fi + 28)
    p_es = img.u32(fi + 32) if magic >= 0x19930521 else 0
    eh_flags = img.u32(fi + 36) if magic >= 0x19930522 else 0
    out = {
        "magic": magic,
        "bbt": bbt,
        "maxState": max_state,
        "unwind": [],
        "try": [],
        "ip2state": [],
        "dispUnwindHelp": disp_unwind_help,
        "pESTypeList": p_es,
        "EHFlags": eh_flags,
    }
    if max_state < 0 or (max_state and not p_unwind):
        rep.err(where, "maxState %d with unwind map %#x" % (max_state, p_unwind))
    for s in range(max_state):
        to_state, action = img.i32(p_unwind + 8 * s), img.u32(p_unwind + 8 * s + 4)
        if not -1 <= to_state < s:
            rep.err(where, "state %d unwinds to %d" % (s, to_state))
        if action and not img.is_code(action):
            rep.err(where, "state %d action %#x not code" % (s, action))
        out["unwind"].append((to_state, action))
    for t in range(n_try):
        e = p_try + 20 * t
        lo, hi, chi, n_catch, p_handlers = (img.i32(e), img.i32(e + 4), img.i32(e + 8), img.i32(e + 12), img.u32(e + 16))
        if not (0 <= lo <= hi < chi < max_state):
            rep.err(where, "try %d states %d..%d catchHigh %d (maxState %d)" % (t, lo, hi, chi, max_state))
        handlers = []
        for h in range(n_catch):
            he = p_handlers + 20 * h
            adj, p_type, disp_obj, handler, disp_frame = struct.unpack_from("<IIiII", img.data, img.off(he, 20))
            if not img.is_code(handler):
                rep.err(where, "try %d handler %d address %#x not code" % (t, h, handler))
            else:
                check_funclet(parts, handler, "__CxxFrameHandler3", fi, rep, where, "try %d handler %d" % (t, h))
            handlers.append(
                {
                    "adjectives": adj,
                    "type": type_name(img, p_type, rep, where) if p_type else "...",
                    "dispCatchObj": disp_obj,
                    "handler": handler,
                    "dispFrame": disp_frame,
                }
            )
        out["try"].append((lo, hi, chi, handlers))
    check_try_order(out["try"], rep, where)
    prev = -1
    for i in range(n_ip):
        ip, state = img.u32(p_ip + 8 * i), img.i32(p_ip + 8 * i + 4)
        if ip <= prev and i:
            rep.err(where, "ip2state entry %d (%#x) not ascending" % (i, ip))
        if not (begin <= ip < end or any(f <= ip < fe for f, fe in funclets.items())):
            rep.err(where, "ip2state entry %d (%#x) outside function and funclets" % (i, ip))
        if not -1 <= state < max_state:
            rep.err(where, "ip2state entry %d state %d (maxState %d)" % (i, state, max_state))
        out["ip2state"].append((ip, state))
        prev = ip
    return out


# ---------------------------------------------------------------- FH4 ----


class Reader:
    """Sequential reader of FH4's compressed integers and 32-bit RVAs."""

    def __init__(self, img, rva):
        self.img, self.rva = img, rva

    def compressed(self):
        # The first byte's low bits give the length: xxxxxxx0 1 byte,
        # xxxxxx01 2, xxxxx011 3, xxxx0111 4, 00001111 then a 4-byte value.
        # The value is the little-endian integer of those bytes shifted
        # right by the length (D165).
        b0 = self.img.u8(self.rva)
        if b0 & 1 == 0:
            n = 1
        elif b0 & 3 == 1:
            n = 2
        elif b0 & 7 == 3:
            n = 3
        elif b0 & 15 == 7:
            n = 4
        elif b0 & 15 == 15:
            v = self.img.u32(self.rva + 1)
            self.rva += 5
            return v
        else:
            raise Fail("compressed integer prefix %#x at %#x" % (b0, self.rva))
        v = 0
        for i in range(n):
            v |= self.img.u8(self.rva + i) << (8 * i)
        self.rva += n
        return v >> n

    def rva32(self):
        v = self.img.i32(self.rva)
        self.rva += 4
        return v

    def byte(self):
        v = self.img.u8(self.rva)
        self.rva += 1
        return v


def decode_fh4(img, begin, end, fi, funclets, parts, rep):
    where = "FH4 %#x FuncInfo4 %#x" % (begin, fi)
    r = Reader(img, fi)
    hdr = r.byte()
    out = {"header": hdr, "unwind": [], "try": [], "ip2state": [], "separated": []}
    if hdr & 0x80:
        rep.err(where, "reserved header bit set (%#x)" % hdr)
    is_catch, is_separated, bbt, has_unwind, has_try, ehs, noexcept = (bool(hdr & (1 << i)) for i in range(7))
    out.update(isCatch=is_catch, isSeparated=is_separated, BBT=bbt, EHs=ehs, NoExcept=noexcept)
    # D165 supports only what authentic binaries showed (glslang, MSVC
    # 19.51's cxxeh_fh4.exe); the runtime fast-fails on the rest.
    if is_separated:
        rep.err(where, "isSeparated is unsupported (D165)")
    if bbt:
        rep.err(where, "BBT is unsupported (D165)")
        out["bbtFlags"] = r.compressed()
    p_unwind = r.rva32() if has_unwind else 0
    p_try = r.rva32() if has_try else 0
    p_ip = r.rva32()
    out["dispFrame"] = r.compressed() if is_catch else None
    # Unwind map: count, then entries whose first compressed value holds the
    # entry type in its low two bits and, above them, the backward byte
    # distance from this entry to the entry of the state it unwinds to.
    starts = []
    if p_unwind:
        u = Reader(img, p_unwind)
        n = u.compressed()
        for s in range(n):
            start = u.rva
            starts.append(start)
            word = u.compressed()
            kind, back = word & 3, word >> 2
            action = obj = None
            if kind in (1, 2):  # DtorWithObj, DtorWithPtrToObj
                action = u.rva32()
                obj = u.compressed()
            elif kind == 3:  # RVA (funclet or helper)
                action = u.rva32()
            if action is not None and not img.is_code(action):
                rep.err(where, "unwind entry %d action %#x not code" % (s, action))
            out["unwind"].append({"kind": kind, "back": back, "action": action, "obj": obj, "at": start})
        # The distance counts back from this entry's first byte. Landing on
        # the map's first byte (its count) means state -1; landing on an
        # earlier entry's first byte means that entry's state (D165).
        for s, e in enumerate(out["unwind"]):
            target = e["at"] - e["back"]
            if e["back"] == 0:
                rep.err(where, "unwind entry %d has back distance 0" % s)
                e["toState"] = None
            elif target == p_unwind:
                e["toState"] = -1
            elif target in starts[:s]:
                e["toState"] = starts.index(target)
            else:
                rep.err(where, "unwind entry %d back distance %d hits no earlier entry" % (s, e["back"]))
                e["toState"] = None
    n_states = len(out["unwind"])
    if p_try:
        t = Reader(img, p_try)
        for i in range(t.compressed()):
            lo, hi, chi = t.compressed(), t.compressed(), t.compressed()
            p_handlers = t.rva32()
            if not (0 <= lo <= hi < chi < n_states):
                rep.err(where, "try %d states %d..%d catchHigh %d (%d states)" % (i, lo, hi, chi, n_states))
            h = Reader(img, p_handlers)
            handlers = []
            for j in range(h.compressed()):
                flags = h.byte()
                if flags & 0xC0:
                    rep.err(where, "try %d handler %d reserved flags %#x" % (i, j, flags))
                adj = h.compressed() if flags & 1 else 0
                p_type = h.rva32() if flags & 2 else 0
                disp_obj = h.compressed() if flags & 4 else 0
                handler = h.rva32()
                n_cont = (flags >> 4) & 3
                if n_cont == 3:
                    rep.err(where, "try %d handler %d continuation count 3" % (i, j))
                elif n_cont == 2:
                    rep.err(where, "try %d handler %d: two continuations are unsupported (D165)" % (i, j))
                if flags & 8:
                    rep.err(where, "try %d handler %d: RVA continuations are unsupported (D165)" % (i, j))
                conts = [h.rva32() if flags & 8 else h.compressed() for _ in range(n_cont)]
                if not img.is_code(handler):
                    rep.err(where, "try %d handler %d address %#x not code" % (i, j, handler))
                else:
                    check_funclet(parts, handler, "__CxxFrameHandler4", None, rep, where, "try %d handler %d" % (i, j))
                for c in conts:
                    target = c if flags & 8 else begin + c
                    if not (begin <= target < end):
                        rep.err(where, "try %d handler %d continuation %#x outside the function" % (i, j, target))
                handlers.append(
                    {
                        "flags": flags,
                        "adjectives": adj,
                        "type": type_name(img, p_type, rep, where) if p_type else "...",
                        "dispCatchObj": disp_obj,
                        "handler": handler,
                        "continuations": conts,
                        "contIsRVA": bool(flags & 8),
                    }
                )
            out["try"].append((lo, hi, chi, handlers))
        check_try_order(out["try"], rep, where)

    def ip_map(rva, base, lo, hi):
        m = Reader(img, rva)
        ip = base
        entries = []
        for i in range(m.compressed()):
            ip += m.compressed()
            state = m.compressed() - 1
            if not (lo <= ip < hi):
                rep.err(where, "ip2state entry %d (%#x) outside %#x..%#x" % (i, ip, lo, hi))
            if not -1 <= state < n_states:
                rep.err(where, "ip2state entry %d state %d (%d states)" % (i, state, n_states))
            entries.append((ip, state))
        return entries

    if is_separated:
        # A table of (function start RVA, ip2state RVA) pairs, one per
        # function part: the parent and each separated funclet.
        s = Reader(img, p_ip)
        for _ in range(s.compressed()):
            start = s.rva32()
            m = s.rva32()
            stop = parts[start][0] if start in parts else start
            if start not in parts:
                rep.err(where, "separated ip2state part %#x is no function part start" % start)
            out["separated"].append((start, ip_map(m, start, start, stop)))
    else:
        out["ip2state"] = ip_map(p_ip, begin, begin, end)
    return out


# ----------------------------------------------------------- ThrowInfo ----


def decode_throwinfo(img, ti, rep):
    where = "ThrowInfo %#x" % ti
    attributes, p_unwind, p_compat, p_cta = img.u32(ti), img.i32(ti + 4), img.i32(ti + 8), img.i32(ti + 12)
    if attributes & ~0x1F:
        rep.err(where, "unknown attributes %#x" % attributes)
    if p_unwind and not img.is_code(p_unwind):
        rep.err(where, "destructor %#x not code" % p_unwind)
    n = img.i32(p_cta)
    if not 1 <= n <= 4096:
        rep.err(where, "catchable type count %d" % n)
        return None
    types = []
    for i in range(n):
        ct = img.i32(p_cta + 4 + 4 * i)
        props, p_type, mdisp, pdisp, vdisp, size, copy = struct.unpack_from("<IiiiiiI", img.data, img.off(ct, 28))
        if props & ~0x1F:
            rep.err(where, "catchable type %d properties %#x" % (i, props))
        if copy and not img.is_code(copy):
            rep.err(where, "catchable type %d copy function %#x not code" % (i, copy))
        types.append(
            {
                "properties": props,
                "type": type_name(img, p_type, rep, where),
                "pmd": (mdisp, pdisp, vdisp),
                "size": size,
                "copy": copy,
            }
        )
    return {"attributes": attributes, "destructor": p_unwind, "forwardCompat": p_compat, "types": types}


def throwinfo_from_map(path, img):
    found = []
    for line in open(path, encoding="latin-1"):
        parts = line.split()
        if len(parts) >= 3 and parts[1].startswith("_TI"):
            va = int(parts[2], 16)
            found.append((parts[1], va - img.image_base))
    return found


def throwinfo_from_code(img, slots):
    """`lea rdx,[rip+d]` within 32 bytes before a call reaching _CxxThrowException."""
    targets = {rva for rva, (dll, n) in slots.items() if n == "_CxxThrowException"}
    found = set()
    for name, va, size, rsize, rptr, chars in img.sections:
        if not chars & 0x20000000:
            continue
        code = img.data[rptr : rptr + rsize]
        for i in range(len(code) - 6):
            call = None
            if code[i] == 0xFF and code[i + 1] == 0x15:
                call = va + i + 6 + struct.unpack_from("<i", code, i + 2)[0]
            elif code[i] == 0xE8:
                t = va + i + 5 + struct.unpack_from("<i", code, i + 1)[0]
                r = resolve_target(img, slots, t)
                if r and r[1] == "_CxxThrowException":
                    call = next(iter(targets), None)
            if call is None or call not in targets:
                continue
            for j in range(max(0, i - 32), i - 6):
                if code[j : j + 3] == b"\x48\x8d\x15":
                    found.add(va + j + 7 + struct.unpack_from("<i", code, j + 3)[0])
    return [("lea", t) for t in sorted(found)]


# ---------------------------------------------------------------- main ----


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("image")
    ap.add_argument("--map", help="linker map file with _TI symbols")
    ap.add_argument("--summary", action="store_true", help="print counts only")
    ap.add_argument("--limit", type=int, default=0, help="print at most N decoded functions")
    args = ap.parse_args()
    try:
        img = Image(open(args.image, "rb").read())
        slots = img.imports()
        rfs = img.runtime_functions()
    except (Fail, OSError, struct.error) as e:
        print("error: %s" % e, file=sys.stderr)
        return 2
    rep = Report(args.limit)
    funclets = {}
    parts = Parts(img)
    by_handler = {}
    for begin, end, info in rfs:
        try:
            chained = bool((img.u8(info) >> 3) & UNW_FLAG_CHAININFO)
            flags, handler, data = unwind_handler(img, info)
        except Fail as e:
            rep.err("pdata %#x" % begin, str(e))
            continue
        target = resolve_target(img, slots, handler) if handler is not None else None
        name = target[1] if target else None
        cxx = name in ("__CxxFrameHandler3", "__CxxFrameHandler4")
        if not chained:
            parts[begin] = (end, name if cxx else None if handler is None else name, img.u32(data) if cxx else None)
        if cxx:
            by_handler.setdefault(name, []).append((begin, end, img.u32(data), flags))
            funclets[begin] = end
    counts = {}
    shown = 0
    for name, entries in sorted(by_handler.items()):
        decoded_infos = {}
        for begin, end, fi, flags in entries:
            try:
                key = (fi, begin) if name.endswith("4") else fi
                if key in decoded_infos:
                    continue
                d = (decode_fh3 if name.endswith("3") else decode_fh4)(img, begin, end, fi, funclets, parts, rep)
                decoded_infos[key] = d
                if d is None:
                    continue
                counts[name] = counts.get(name, 0) + 1
                if not args.summary and (not args.limit or shown < args.limit):
                    shown += 1
                    rep.say("%s function %#x..%#x unwind-flags %d FuncInfo %#x" % (name, begin, end, flags, fi))
                    for k, v in d.items():
                        rep.say("  %s: %s" % (k, v))
            except (Fail, struct.error) as e:
                rep.err("%s %#x" % (name, begin), str(e))
    if args.map:
        tis = throwinfo_from_map(args.map, img)
    else:
        tis = throwinfo_from_code(img, slots)
    n_ti = 0
    for label, ti in tis:
        try:
            d = decode_throwinfo(img, ti, rep)
        except (Fail, struct.error) as e:
            rep.err("ThrowInfo %#x" % ti, str(e))
            continue
        if d is None:
            continue
        n_ti += 1
        if not args.summary and (not args.limit or n_ti <= args.limit):
            rep.say("ThrowInfo %s %#x: %s" % (label, ti, d))
    for line in rep.lines:
        print(line)
    print("image base %#x, %d runtime functions" % (img.image_base, len(rfs)))
    for name in ("__CxxFrameHandler3", "__CxxFrameHandler4"):
        print("%s: %d function parts, %d decoded" % (name, len(by_handler.get(name, [])), counts.get(name, 0)))
    print("ThrowInfo: %d candidates, %d decoded" % (len(tis), n_ti))
    for e in rep.errors:
        print("FAIL %s" % e)
    print("checks: %s (%d failures)" % ("ok" if not rep.errors else "FAILED", len(rep.errors)))
    return 1 if rep.errors else 0


if __name__ == "__main__":
    sys.exit(main())
