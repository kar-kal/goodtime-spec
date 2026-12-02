#!/bin/sh
set -eu

cd "$(dirname "$0")"
if ! command -v container >/dev/null 2>&1; then
  echo 'apple container isolation: skipped (container CLI missing)'
  exit 0
fi

if [ ! -x gts ]; then
  cp ../../target/release/gts ./gts
fi
mkdir -p data/a data/b
printf 'tenant-a\n' > data/a/marker
printf 'tenant-b\n' > data/b/marker

UID_VALUE=$(id -u)
GID_VALUE=$(id -g)
IMAGE=localhost/gts-tenant:local

cleanup() {
  container stop tenant-a tenant-b >/dev/null 2>&1 || true
  container delete tenant-a tenant-b >/dev/null 2>&1 || true
  container network delete tenant-a-net tenant-b-net >/dev/null 2>&1 || true
  rm -f gts
}
trap cleanup EXIT INT TERM

container build -f Dockerfile.apple -t "$IMAGE" . >/dev/null
container network create --internal tenant-a-net >/dev/null 2>&1 || true
container network create --internal tenant-b-net >/dev/null 2>&1 || true
container run -d --name tenant-a --network tenant-a-net --read-only \
  --user "$UID_VALUE:$GID_VALUE" --entrypoint /bin/sleep \
  -v "$PWD/data/a:/data/tenant" "$IMAGE" infinity >/dev/null
container run -d --name tenant-b --network tenant-b-net --read-only \
  --user "$UID_VALUE:$GID_VALUE" --entrypoint /bin/sleep \
  -v "$PWD/data/b:/data/tenant" "$IMAGE" infinity >/dev/null

container exec tenant-a sh -eu -c '
  test "$(cat /data/tenant/marker)" = tenant-a
  test ! -e /data/tenant-b
  test ! -e /data/b
  test ! -e /host-tenants
  test ! -w /usr/local/bin
  ! touch /read-only-probe 2>/dev/null'
container exec tenant-b sh -eu -c '
  test "$(cat /data/tenant/marker)" = tenant-b
  test ! -e /data/tenant-a
  test ! -e /data/a
  test ! -e /host-tenants
  test ! -w /usr/local/bin
  ! touch /read-only-probe 2>/dev/null'

if container exec tenant-a python3 -c "import socket; socket.gethostbyname('tenant-b')" >/dev/null 2>&1; then
  echo 'tenant-a resolved tenant-b; network isolation broken' >&2
  exit 1
fi
if container exec tenant-b python3 -c "import socket; socket.gethostbyname('tenant-a')" >/dev/null 2>&1; then
  echo 'tenant-b resolved tenant-a; network isolation broken' >&2
  exit 1
fi

echo 'apple container isolation: ok'
