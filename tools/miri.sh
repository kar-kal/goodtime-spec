#!/bin/sh
set -eu

rustup component add miri --toolchain nightly >/dev/null
MIRIFLAGS="${MIRIFLAGS:--Zmiri-disable-isolation}"

HOST=$(rustc -vV | sed -n 's/^host: //p')
RUSTFLAGS="${RUSTFLAGS:-}"
case "$HOST" in
  aarch64-*)
    RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=-sha2"
    ;;
  x86_64-*)
    RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=-sha,-avx2"
    ;;
esac
export MIRIFLAGS RUSTFLAGS

PACKAGES=$(python3 tools/hardening_scope.py --miri-packages)
# Intentional word splitting: the helper returns "-p crate -p crate".
# shellcheck disable=SC2086
cargo +nightly miri test $PACKAGES --lib "$@"
