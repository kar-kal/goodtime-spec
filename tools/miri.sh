#!/bin/sh
set -eu

rustup component add miri --toolchain nightly >/dev/null
MIRIFLAGS="${MIRIFLAGS:--Zmiri-disable-isolation}" cargo +nightly miri test -p gts-nexus
