#!/bin/sh
# Install goodtime-spec from a release archive, or bootstrap the latest release.
set -eu

REPO="${GTS_REPO:-kar-kal/goodtime-spec}"
PREFIX="${PREFIX:-$HOME/.local}"
SKILL_DIR="${AGENTS_SKILLS_DIR:-$HOME/.agents/skills/goodtime-spec}"
IDENTITY="https://github.com/${REPO}/.github/workflows/release.yml@refs/heads/main"
ISSUER="https://token.actions.githubusercontent.com"
SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

install_local() {
  BIN_DIR="$PREFIX/bin"
  mkdir -p "$BIN_DIR" "$(dirname "$SKILL_DIR")"
  cp "$SCRIPT_DIR/bin/"* "$BIN_DIR/"
  chmod 755 "$BIN_DIR"/gts* 2>/dev/null || true
  rm -rf "$SKILL_DIR"
  cp -R "$SCRIPT_DIR/share/goodtime-spec" "$SKILL_DIR"

  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) EXE=.exe ;;
    *) EXE= ;;
  esac
  "$BIN_DIR/gts$EXE" --version
  echo "installed gts binaries to $BIN_DIR"
  echo "installed skill to $SKILL_DIR"
  echo "installed OpenCode adapter to $SKILL_DIR/opencode"
  case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "add to PATH: export PATH=\"$BIN_DIR:\$PATH\"" ;;
  esac
}

if [ -f "$SCRIPT_DIR/bin/gts" ] || [ -f "$SCRIPT_DIR/bin/gts.exe" ]; then
  install_local
  exit 0
fi

case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) TARGET=aarch64-apple-darwin ;;
  Linux/x86_64|Linux/amd64) TARGET=x86_64-unknown-linux-gnu ;;
  *)
    echo "unsupported platform: $(uname -s) $(uname -m)" >&2
    echo "download an archive from https://github.com/$REPO/releases" >&2
    exit 1
    ;;
esac

if [ -n "${GTS_VERSION:-}" ]; then
  TAG="$GTS_VERSION"
else
  TAG=$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" |
    sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)
fi
[ -n "$TAG" ] || {
  echo "could not resolve the latest release" >&2
  exit 1
}
VERSION=${TAG#v}
ASSET="goodtime-spec-${VERSION}-${TARGET}.tar.gz"
BASE="https://github.com/${REPO}/releases/download/${TAG}"
TMP=$(mktemp -d "${TMPDIR:-/tmp}/gts-install.XXXXXX")
trap 'rm -rf "$TMP"' EXIT INT TERM

curl -fsSL -o "$TMP/$ASSET" "$BASE/$ASSET"
curl -fsSL -o "$TMP/SHA256SUMS" "$BASE/SHA256SUMS"
EXPECTED=$(awk -v name="$ASSET" '$2 == name { print $1 }' "$TMP/SHA256SUMS")
[ -n "$EXPECTED" ] || {
  echo "release checksum missing for $ASSET" >&2
  exit 1
}
if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL=$(sha256sum "$TMP/$ASSET" | awk '{ print $1 }')
else
  ACTUAL=$(shasum -a 256 "$TMP/$ASSET" | awk '{ print $1 }')
fi
[ "$EXPECTED" = "$ACTUAL" ] || {
  echo "checksum mismatch for $ASSET" >&2
  exit 1
}

if command -v cosign >/dev/null 2>&1; then
  curl -fsSL -o "$TMP/$ASSET.sigstore.json" "$BASE/$ASSET.sigstore.json"
  cosign verify-blob \
    --bundle "$TMP/$ASSET.sigstore.json" \
    --certificate-identity "$IDENTITY" \
    --certificate-oidc-issuer "$ISSUER" \
    "$TMP/$ASSET" >/dev/null
  echo "sigstore: verified"
elif [ "${GTS_ALLOW_CHECKSUM_ONLY:-0}" = "1" ]; then
  echo "warning: cosign not found; verified SHA-256 only" >&2
else
  echo "cosign is required for signature verification; install cosign or set GTS_ALLOW_CHECKSUM_ONLY=1" >&2
  exit 1
fi

tar xzf "$TMP/$ASSET" -C "$TMP"
PREFIX="$PREFIX" AGENTS_SKILLS_DIR="$SKILL_DIR" sh "$TMP/install.sh"
