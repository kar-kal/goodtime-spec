#!/bin/sh
set -eu

if ! command -v cargo-fuzz >/dev/null 2>&1; then
  echo "cargo-fuzz is required: cargo install cargo-fuzz --locked" >&2
  exit 1
fi

TARGET=${1:-nexus}
RUNS=${2:-1000}
HOST=$(rustc -vV | sed -n 's/^host: //p')
CORPUS="fuzz/corpus/$TARGET"

mkdir -p "$CORPUS"
if [ -d "fuzz/seeds/$TARGET" ]; then
  for seed in fuzz/seeds/"$TARGET"/*; do
    [ -e "$seed" ] || continue
    name=$(basename "$seed")
    if [ ! -e "$CORPUS/$name" ]; then
      cp "$seed" "$CORPUS/$name"
    fi
  done
fi

cargo +nightly fuzz run --target "$HOST" "$TARGET" "$CORPUS" -- -runs="$RUNS"
