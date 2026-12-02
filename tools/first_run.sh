#!/bin/sh
# End-to-end product acceptance: declare, produce, review, deliver, export, verify.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) EXE=.exe ;;
  *) EXE= ;;
esac
GTS=${GTS_BINARY:-$ROOT/target/debug/gts$EXE}
VERIFY=${GTS_VERIFY_BINARY:-$ROOT/target/debug/gts-verify$EXE}

if [ ! -x "$GTS" ]; then
  echo "first run: gts binary not found at $GTS" >&2
  exit 1
fi
if [ ! -x "$VERIFY" ]; then
  (cd "$ROOT" && cargo build -p gts-verify --quiet)
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/gts-first-run.XXXXXX")
trap 'rm -rf "$WORK"' EXIT INT TERM
cd "$WORK"

"$GTS" init --name "first run" --kind docs
"$GTS" req add --text "The guide SHALL exist" --priority P1 \
  --actor meta --actor-session meta-1
"$GTS" req clarify FR-001 --question "What is the artifact?" \
  --answer "GUIDE.md is the final artifact" \
  --actor meta --actor-session meta-1
"$GTS" scenario add --requirement FR-001 --given "a new user" \
  --when "reads the guide" --then "setup is clear" \
  --actor meta --actor-session meta-1
"$GTS" node add --text "Write guide" --implements FR-001 --artifact GUIDE.md \
  --actor meta --actor-session meta-1
"$GTS" delivery set --final-artifacts GUIDE.md --global-acceptance "guide reviewed" \
  --actor meta --actor-session meta-1

"$GTS" start N-001 --actor object --actor-session object-1
printf '# Guide\n\nRun the first-run check.\n' > GUIDE.md
"$GTS" produce N-001 --actor object --actor-session object-1

mkdir -p reviews
printf '节点: N-001\n结论: PASS\n' > reviews/N-001.md
"$GTS" review N-001 --verdict pass --report reviews/N-001.md \
  --actor review --actor-session review-1
"$GTS" semantic exempt --frs FR-001 \
  --reason "documentation-only first-run example" --owner docs-owner \
  --actor review --actor-session review-1
"$GTS" check --json >/dev/null
"$GTS" deliver --actor operator --actor-session operator-1
"$GTS" export --output bundle >/dev/null
"$VERIFY" bundle --root .

echo "first run: ok"
