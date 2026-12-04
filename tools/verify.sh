#!/bin/sh
set -eu

MODE="${1:-full}"
case "$MODE" in
  --docs) MODE=docs ;;
  --quick) MODE=quick ;;
  ""|full|--full) MODE=full ;;
  *) echo "usage: tools/verify.sh [--docs|--quick]" >&2; exit 2 ;;
esac

if command -v python3 >/dev/null 2>&1; then
  PYTHON=python3
else
  PYTHON=python
fi

docs_checks() {
  "$PYTHON" tools/check_decisions.py
  "$PYTHON" tools/gen_decisions.py --check
  "$PYTHON" tools/check_docs.py
  "$PYTHON" tools/check_adapter_tools.py
  "$PYTHON" tools/hardening_scope.py
}

docs_checks
if [ "$MODE" = docs ]; then
  "$PYTHON" tools/check_skill.py
  exit 0
fi

if [ "$MODE" = full ]; then
  if ! command -v npm >/dev/null 2>&1; then
    echo "npm is required to verify the OpenCode adapter" >&2
    exit 1
  fi
  GTS_BINARY="$(
    cargo build -p goodtime-spec --message-format=json |
      "$PYTHON" -c 'import json, sys; print(next(item["executable"] for line in sys.stdin if (item := json.loads(line)).get("reason") == "compiler-artifact" and item.get("target", {}).get("name") == "gts" and item.get("executable")))'
  )"
  test -n "$GTS_BINARY"
  export GTS_BINARY
  "$PYTHON" -m unittest discover -s tools/tests -p 'test_release*.py'
  "$PYTHON" tools/check_skill.py
  "$PYTHON" -m unittest discover -s tools/tests -p 'test_skill*.py'
  sh tools/first_run.sh
  "$PYTHON" tools/install_smoke.py
  npm --prefix adapters/opencode ci
  npm --prefix adapters/opencode run typecheck
  npm --prefix adapters/opencode test
else
  "$PYTHON" tools/check_skill.py
fi

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --no-fail-fast
