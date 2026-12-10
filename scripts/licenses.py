#!/usr/bin/env python3
import glob, json, os, re, subprocess, sys

targets = sys.argv[1:]
run = lambda *a: subprocess.run(a, capture_output=True, text=True, check=True).stdout
used = set()
for t in targets:
    out = run("cargo", "tree", "-e", "normal", "--target", t, "--prefix", "none", "-f", "{p}")
    used |= {tuple(l.split()[:2]) for l in out.splitlines() if l.strip()}
meta = json.loads(run("cargo", "metadata", "--format-version", "1"))
pk = [p for p in meta["packages"] if (p["name"], "v" + p["version"]) in used and p["name"] != "iris"]
pk.sort(key=lambda p: p["name"])

NAME = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright|ofl|ufl)", re.I)
texts, missing = {}, []
seen = {}
def add(body, name):
    key = seen.setdefault(" ".join(body.split()), body)
    texts.setdefault(key, []).append(name)

for p in pk:
    d = os.path.dirname(p["manifest_path"])
    n = 0
    for root, dirs, files in os.walk(d):
        if root[len(d):].count(os.sep) > 2:
            dirs[:] = []
        for f in files:
            if NAME.match(f) and os.path.splitext(f)[1].lower() in ("", ".txt", ".md", ".rst") or NAME.match(f) and not f.endswith((".rs", ".py")):
                try:
                    body = open(os.path.join(root, f), encoding="utf-8").read().strip()
                except (UnicodeDecodeError, OSError):
                    continue
                add(body, f"{p['name']} {p['version']}")
                n += 1
    if not n:
        missing.append(p)

root = run("rustc", "--print", "sysroot").strip()
extra = glob.glob(root + "/share/doc/rust*/COPYRIGHT*") + glob.glob(root + "/share/doc/rust*/LICENSE-*")
for f in sorted(extra):
    if f.endswith(".html"):
        continue
    texts.setdefault(open(f, encoding="utf-8").read().strip(), []).append("Rust standard library")
if any("windows" in t for t in targets):
    m = glob.glob("/opt/homebrew/Cellar/mingw-w64/*/**/COPYING.MinGW-w64-runtime.txt", recursive=True)
    m += glob.glob("/usr/local/Cellar/mingw-w64/*/**/COPYING.MinGW-w64-runtime.txt", recursive=True)
    for f in m[:1]:
        texts.setdefault(open(f, encoding="utf-8").read().strip(), []).append("MinGW-w64 runtime")
if not extra:
    print("нет лицензии Rust", file=sys.stderr)

print("Iris использует эти библиотеки. Их лицензии действуют только на них.")
print("Iris uses these libraries. Their licenses apply to them only.\n")
for p in pk:
    print(f"{p['name']} {p['version']}  {p['license'] or 'see text'}  https://crates.io/crates/{p['name']}")
print("Rust standard library  MIT OR Apache-2.0  https://www.rust-lang.org")
if any("windows" in t for t in targets):
    print("MinGW-w64 runtime  https://www.mingw-w64.org")
    print("GCC runtime  GPL-3.0 with GCC Runtime Library Exception  https://gcc.gnu.org")
if missing:
    print("\nБез файла лицензии в пакете, тексты MIT, Apache-2.0 и BSL-1.0 приведены ниже:")
for p in missing:
    print(f"{p['name']} {p['version']}  {p['license']}  Copyright (c) {', '.join(re.sub(r' *<.*?>', '', a) for a in p['authors'])}")
for body, names in sorted(texts.items(), key=lambda x: x[1][0]):
    print("\n" + "=" * 72 + "\n" + ", ".join(dict.fromkeys(names)) + "\n" + "=" * 72 + "\n")
    print(body)
