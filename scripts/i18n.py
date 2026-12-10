#!/usr/bin/env python3
import re, sys, glob, os

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
CYR = re.compile("[А-Яа-яЁё]")
SKIP = {"launch.rs", "i18n.rs"}

def literals(src):
    i, n, out = 0, len(src), []
    while i < n:
        c = src[i]
        if src.startswith("//", i):
            i = src.find("\n", i)
            if i < 0: break
        elif src.startswith("/*", i):
            i = src.find("*/", i) + 2
        elif m := re.compile(r'b?r(#*)"').match(src, i):
            if i and (src[i-1].isalnum() or src[i-1] == "_"):
                i += 1; continue
            end = src.find('"' + m[1], m.end())
            i = end + 1 + len(m[1])          # сырые строки: CSS, HTML, PowerShell
            out.append((src[m.end():end], True))
        elif c == '"':
            j = i + 1; b = []
            while src[j] != '"':
                if src[j] == "\\":
                    e = src[j+1]
                    if e == "\n":
                        j += 2
                        while src[j] in " \t\n": j += 1
                        continue
                    if e == "u":
                        k = src.index("}", j); b.append(chr(int(src[j+3:k], 16))); j = k + 1; continue
                    if e == "x":
                        b.append(chr(int(src[j+2:j+4], 16))); j += 4; continue
                    b.append({"n": "\n", "t": "\t", "0": "\0", "r": "\r"}.get(e, e)); j += 2
                else:
                    b.append(src[j]); j += 1
            out.append(("".join(b), False)); i = j + 1
        elif m := re.compile(r"'(\\.[^']*|[^'\\])'").match(src, i):
            i = m.end()
        else:
            i += 1
    return out

def norm(s):
    s = re.sub(r"\{[^{}]*\}", "{}", s.replace("{{", "\x01").replace("}}", "\x02"))
    s = s.replace("\x01", "{").replace("\x02", "}")
    return s.strip().replace("\\", "\\\\").replace("\n", "\\n").replace("\t", " ")

def all_strings():
    seen = {}
    for f in sorted(glob.glob(ROOT + "/src/**/*.rs", recursive=True)):
        if os.path.basename(f) in SKIP: continue
        src = re.split(r"#\[cfg\(test\)\]\s*mod ", open(f, encoding="utf-8").read())[0]
        for s, raw in literals(src):
            if not CYR.search(s): continue
            parts = re.findall(r"[^<>{}\n]*[А-Яа-яЁё][^<>{}\n]*", s) if raw else [s]
            for p in parts:
                k = norm(p)
                if CYR.search(k): seen.setdefault(k, os.path.relpath(f, ROOT))
    return seen

if __name__ == "__main__":
    p = ROOT + "/assets/lang/en.tsv"
    have = {l.split("\t")[0] for l in open(p, encoding="utf-8")} if os.path.exists(p) else set()
    miss = {k: f for k, f in all_strings().items() if k not in have}
    last = None
    for i, (k, f) in enumerate(miss.items()):
        if f != last: print("##", f); last = f
        print(f"{i}\t{k}")
    sys.exit(1 if miss else 0)
