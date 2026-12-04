#!/bin/sh
set -eu

rustup component add miri --toolchain nightly >/dev/null
MIRIFLAGS="${MIRIFLAGS:--Zmiri-disable-isolation}"
export MIRIFLAGS

cargo +nightly miri test -p gts-model -p gts-nexus --lib "$@"
