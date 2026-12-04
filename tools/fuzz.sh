#!/bin/sh
set -eu

if ! command -v cargo-fuzz >/dev/null 2>&1; then
  echo "cargo-fuzz is required: cargo install cargo-fuzz --locked" >&2
  exit 1
fi

TARGET=${1:-nexus}
RUNS=${2:-1000}
HOST=$(rustc -vV | sed -n 's/^host: //p')

cargo +nightly fuzz run --target "$HOST" "$TARGET" -- -runs="$RUNS"
