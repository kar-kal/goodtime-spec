#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
ROOT=$(pwd)
TARGET="${1:-target/reproducible}"
A="$TARGET/a"
B="$TARGET/b"
rm -rf "$A" "$B"

export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-0}"
export RUSTFLAGS="--remap-path-prefix=$ROOT=/build/goodtime-spec ${RUSTFLAGS:-}"

cargo build --release -p goodtime-spec --bin gts --target-dir "$A" >/dev/null
cargo build --release -p goodtime-spec --bin gts --target-dir "$B" >/dev/null

EXE=gts
if [ -f "$A/release/gts.exe" ]; then
  EXE=gts.exe
fi
python3 - "$A/release/$EXE" "$B/release/$EXE" <<'PY'
import hashlib
import sys
from pathlib import Path

a = Path(sys.argv[1])
b = Path(sys.argv[2])
left = hashlib.sha256(a.read_bytes()).hexdigest()
right = hashlib.sha256(b.read_bytes()).hexdigest()
print(f"first:  {left}")
print(f"second: {right}")
if left != right:
    raise SystemExit("release binary is not reproducible")
print("reproducible: yes")
PY
