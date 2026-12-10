#!/bin/sh
set -e
cd "$(dirname "$0")/.."
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export RUSTFLAGS="--remap-path-prefix=$HOME=~"
export CARGO_PROFILE_RELEASE_STRIP=debuginfo
cargo build --release --target x86_64-pc-windows-gnu
mkdir -p dist
cp target/x86_64-pc-windows-gnu/release/iris.exe dist/Iris.exe
x86_64-w64-mingw32-strip -w -N "*Users_*" dist/Iris.exe
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
rm -f dist/Iris-*-windows-x64.zip
python3 scripts/licenses.py x86_64-pc-windows-gnu > target/THIRD-PARTY.txt
python3 - "$VER" <<'PY'
import sys, zipfile
v = sys.argv[1]
with zipfile.ZipFile(f"dist/Iris-{v}-windows-x64.zip", "w", zipfile.ZIP_DEFLATED) as z:
    z.write("dist/Iris.exe", "Iris/Iris.exe")
    z.write("scripts/Прочти.txt", "Iris/Прочти.txt")
    z.write("scripts/Readme.txt", "Iris/Readme.txt")
    for src, name in (("LICENSE", "LICENSE.txt"), ("target/THIRD-PARTY.txt", "THIRD-PARTY.txt")):
        t = open(src, encoding="utf-8").read().replace("\n", "\r\n")
        z.writestr(f"Iris/{name}", t.encode("utf-8-sig"))
PY
rm -f dist/debug.bat
echo "Готово: dist/Iris-$VER-windows-x64.zip"
