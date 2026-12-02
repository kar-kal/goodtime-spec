#!/bin/sh
set -eu

cd "$(dirname "$0")"
if [ ! -x gts ]; then
  cp ../../target/release/gts ./gts
fi
mkdir -p data/a data/b
printf 'tenant-a\n' > data/a/marker
printf 'tenant-b\n' > data/b/marker

export TENANT_UID="$(id -u)"
export TENANT_GID="$(id -g)"
cleanup() {
  docker compose -f compose.yaml down -v --remove-orphans >/dev/null 2>&1 || true
  rm -f gts
}
trap cleanup EXIT INT TERM

docker compose -f compose.yaml up -d --build --wait

docker compose -f compose.yaml exec -T tenant-a sh -eu -c '
  test "$(cat /data/tenant/marker)" = tenant-a
  test ! -e /data/tenant-b
  test ! -e /data/b
  test ! -e /host-tenants
  test ! -w /usr/local/bin
  ! touch /read-only-probe 2>/dev/null
  ! getent hosts tenant-b >/dev/null 2>&1'

docker compose -f compose.yaml exec -T tenant-b sh -eu -c '
  test "$(cat /data/tenant/marker)" = tenant-b
  test ! -e /data/tenant-a
  test ! -e /data/a
  test ! -e /host-tenants
  test ! -w /usr/local/bin
  ! touch /read-only-probe 2>/dev/null
  ! getent hosts tenant-a >/dev/null 2>&1'

echo 'tenant isolation: ok'
