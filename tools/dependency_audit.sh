#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
cargo deny check advisories bans licenses sources
