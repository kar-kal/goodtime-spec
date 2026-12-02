#!/bin/sh
set -eu

if [ "$(uname)" != Darwin ]; then
  echo 'powerloss image check: skipped (requires macOS hdiutil)'
  exit 0
fi

cd "$(dirname "$0")/.."
WORK=$(mktemp -d /private/var/folders/ts/l9f_xn1d10372jp3_1vj7g340000gn/T/opencode/gts-powerloss.XXXXXX)
IMG="$WORK/disk.sparseimage"
MOUNT="$WORK/mnt"
mkdir -p "$MOUNT"
hdiutil create -size 32m -fs APFS -volname GTS "$IMG" >/dev/null
attach() {
  hdiutil attach -nobrowse -mountpoint "$MOUNT" "$IMG" |
    awk '/^\/dev\/disk/ { print $1; exit }'
}
DEV=$(attach)
cleanup() {
  hdiutil detach -force "$DEV" >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT INT TERM

cargo build -p gts-store --bin gts-store-crash-helper --bin gts-store-verify >/dev/null
set +e
GTS_CRASH_POINT=after-journal GTS_HELPER_NAME=committed-after-block-loss \
  target/debug/gts-store-crash-helper "$MOUNT/root"
STATUS=$?
set -e
if [ "$STATUS" != 99 ]; then
  echo "unexpected crash status $STATUS" >&2
  exit 1
fi

hdiutil detach -force "$DEV" >/dev/null
DEV=$(attach)
GTS_EXPECT_EITHER=1 \
GTS_ORIGINAL_NAME=initial \
GTS_COMMITTED_NAME=committed-after-block-loss \
  target/debug/gts-store-verify "$MOUNT/root"
echo 'block image reattach: ok'
