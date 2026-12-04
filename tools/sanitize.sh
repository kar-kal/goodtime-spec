#!/bin/sh
set -eu

if ! cargo +nightly --version >/dev/null 2>&1; then
  echo "nightly toolchain is required for AddressSanitizer" >&2
  exit 1
fi

HOST=$(rustc -vV | sed -n 's/^host: //p')
RUSTFLAGS="${RUSTFLAGS:-} -Zsanitizer=address"
ASAN_OPTIONS="${ASAN_OPTIONS:-detect_leaks=0}"
export RUSTFLAGS ASAN_OPTIONS

cargo +nightly test -p gts-model -p gts-nexus --lib --target "$HOST" "$@"
