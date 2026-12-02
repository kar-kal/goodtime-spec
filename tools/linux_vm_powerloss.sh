#!/bin/sh
# Linux guest VM power-loss check using Apple's native container runtime.
set -eu

cd "$(dirname "$0")/.."

if ! command -v container >/dev/null 2>&1; then
  echo 'linux vm powerloss: skipped (apple container CLI missing)'
  exit 0
fi
if ! container system status >/dev/null 2>&1; then
  echo 'linux vm powerloss: skipped (container service not running)'
  exit 0
fi

MKFS=$(command -v mkfs.ext4 || true)
if [ -z "$MKFS" ] && [ -x /opt/homebrew/opt/e2fsprogs/sbin/mkfs.ext4 ]; then
  MKFS=/opt/homebrew/opt/e2fsprogs/sbin/mkfs.ext4
fi
if [ -z "$MKFS" ]; then
  echo 'linux vm powerloss: skipped (mkfs.ext4 missing; brew install e2fsprogs)'
  exit 0
fi

TARGET=aarch64-unknown-linux-musl
if ! rustup target list --installed | grep -qx "$TARGET"; then
  echo "linux vm powerloss: skipped (rust target $TARGET missing)"
  exit 0
fi

CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo build --release --target "$TARGET" -p gts-store \
  --bin gts-store-crash-helper --bin gts-store-verify >/dev/null

WORK=$(mktemp -d /private/var/folders/ts/l9f_xn1d10372jp3_1vj7g340000gn/T/opencode/gts-linux-vm.XXXXXX)
IMAGE=localhost/gts-linux-fault:local
BASE=gts-vm-image-base
A=gts-vm-power-a
B=gts-vm-power-b

cleanup() {
  container stop "$BASE" "$A" "$B" >/dev/null 2>&1 || true
  container delete "$BASE" "$A" "$B" >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap cleanup EXIT INT TERM

container run -d --name "$BASE" --entrypoint /bin/sleep python:3.13-slim infinity >/dev/null
container cp target/$TARGET/release/gts-store-crash-helper \
  "$BASE:/usr/local/bin/gts-store-crash-helper" >/dev/null
container cp target/$TARGET/release/gts-store-verify \
  "$BASE:/usr/local/bin/gts-store-verify" >/dev/null
container exec "$BASE" chmod 0755 \
  /usr/local/bin/gts-store-crash-helper /usr/local/bin/gts-store-verify
container commit "$BASE" "$IMAGE" >/dev/null
container stop "$BASE" >/dev/null 2>&1 || true
container delete "$BASE" >/dev/null 2>&1 || true

mkfile 64m "$WORK/disk.img"
"$MKFS" -q -F "$WORK/disk.img"

container run -d --name "$A" --cap-add ALL -v "$WORK:/work" \
  --entrypoint /bin/sleep "$IMAGE" infinity >/dev/null
container exec "$A" sh -ec '
  losetup /dev/loop0 /work/disk.img
  mkdir -p /mnt/gts
  mount /dev/loop0 /mnt/gts
  set +e
  GTS_CRASH_POINT=after-journal GTS_HELPER_NAME=committed-after-vm-loss \
    gts-store-crash-helper /mnt/gts/root
  code=$?
  set -e
  test "$code" = 99
'
# Kill the guest without unmounting: dirty page cache dies with the VM.
container kill "$A" >/dev/null
container delete "$A" >/dev/null 2>&1 || true

container run --rm --cap-add ALL -v "$WORK:/work" \
  --entrypoint /bin/sh "$IMAGE" -ec '
  losetup /dev/loop0 /work/disk.img
  mkdir -p /mnt/gts
  mount /dev/loop0 /mnt/gts
  GTS_EXPECT_EITHER=1 \
  GTS_ORIGINAL_NAME=initial \
  GTS_COMMITTED_NAME=committed-after-vm-loss \
    gts-store-verify /mnt/gts/root
'
echo 'linux vm powerloss: ok'
