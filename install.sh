#!/bin/sh
# Install goodtime-spec from a release archive, or bootstrap the latest release.
set -eu

REPO="${GTS_REPO:-kar-kal/goodtime-spec}"
PREFIX="${PREFIX:-$HOME/.local}"
SKILL_DIR="${AGENTS_SKILLS_DIR:-$HOME/.agents/skills/goodtime-spec}"
ADAPTER_DIR="${GTS_OPENCODE_ADAPTER_DIR:-$PREFIX/share/goodtime-spec/opencode}"
IDENTITY="https://github.com/${REPO}/.github/workflows/release.yml@refs/heads/main"
ISSUER="https://token.actions.githubusercontent.com"
SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)

# Pinned cosign bootstrap. The installer needs cosign to verify the release
# archive; these checksums bind the verifier itself to a known build.
COSIGN_VERSION="${GTS_COSIGN_VERSION:-3.1.6}"
COSIGN_BASE_URL="${GTS_COSIGN_BASE_URL:-https://github.com/sigstore/cosign/releases/download/v${COSIGN_VERSION}}"

fetch() {
  curl -fsSL --http1.1 --retry 5 --retry-all-errors --retry-delay 2 -o "$1" "$2"
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  else
    shasum -a 256 "$1" | awk '{ print $1 }'
  fi
}

install_local() {
  BIN_DIR="$PREFIX/bin"
  mkdir -p "$BIN_DIR" "$(dirname "$SKILL_DIR")" "$(dirname "$ADAPTER_DIR")"
  rm -f "$BIN_DIR/gts-worker" "$BIN_DIR/gts-worker.exe"
  cp "$SCRIPT_DIR/bin/"* "$BIN_DIR/"
  chmod 755 "$BIN_DIR"/gts* 2>/dev/null || true
  rm -rf "$SKILL_DIR"
  cp -R "$SCRIPT_DIR/share/goodtime-spec" "$SKILL_DIR"
  rm -rf "$ADAPTER_DIR"
  cp -R "$SCRIPT_DIR/share/goodtime-spec-opencode" "$ADAPTER_DIR"

  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) EXE=.exe ;;
    *) EXE= ;;
  esac
  "$BIN_DIR/gts$EXE" --version
  echo "installed gts binaries to $BIN_DIR"
  echo "installed skill to $SKILL_DIR"
  echo "installed OpenCode adapter to $ADAPTER_DIR"
  if [ "${GTS_NO_OPENCODE:-0}" != "1" ]; then
    if ! "$BIN_DIR/gts$EXE" opencode install --global --adapter "$ADAPTER_DIR" --binary "$BIN_DIR/gts$EXE" >/dev/null; then
      echo "could not register the OpenCode plugin; run: gts opencode install --global --adapter \"$ADAPTER_DIR\"" >&2
      exit 1
    fi
    echo "registered OpenCode plugin in the global config"
  fi
  case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "add to PATH: export PATH=\"$BIN_DIR:\$PATH\"" ;;
  esac
}

if [ -f "$SCRIPT_DIR/install.sh" ] &&
   { [ -f "$SCRIPT_DIR/bin/gts" ] || [ -f "$SCRIPT_DIR/bin/gts.exe" ]; }; then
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
  TAG=$(curl -fsSL --http1.1 --retry 5 --retry-all-errors --retry-delay 2 "https://api.github.com/repos/$REPO/releases/latest" |
    sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)
fi
[ -n "$TAG" ] || {
  echo "could not resolve the latest release" >&2
  exit 1
}
VERSION=${TAG#v}
ASSET="goodtime-spec-${VERSION}-${TARGET}.tar.gz"
BASE="${GTS_BASE_URL:-https://github.com/$REPO/releases/download/$TAG}"
TMP=$(mktemp -d "${TMPDIR:-/tmp}/gts-install.XXXXXX")
trap 'rm -rf "$TMP"' EXIT INT TERM

fetch "$TMP/$ASSET" "$BASE/$ASSET"
fetch "$TMP/SHA256SUMS" "$BASE/SHA256SUMS"
EXPECTED=$(awk -v name="$ASSET" '$2 == name { print $1 }' "$TMP/SHA256SUMS")
[ -n "$EXPECTED" ] || {
  echo "release checksum missing for $ASSET" >&2
  exit 1
}
ACTUAL=$(sha256_file "$TMP/$ASSET")
[ "$EXPECTED" = "$ACTUAL" ] || {
  echo "checksum mismatch for $ASSET" >&2
  exit 1
}

COSIGN_BIN=""
if [ "${GTS_ALLOW_CHECKSUM_ONLY:-0}" = "1" ]; then
  echo "warning: Sigstore disabled; verified SHA-256 only" >&2
elif command -v cosign >/dev/null 2>&1; then
  COSIGN_BIN=cosign
else
  case "$(uname -s)/$(uname -m)" in
    Darwin/arm64)
      COSIGN_ASSET=cosign-darwin-arm64
      COSIGN_SHA256=0ce6045c42e9f21427b3a8b70d54b130ca35cdd88a38358cc303fc6fec7366ba
      ;;
    Linux/x86_64|Linux/amd64)
      COSIGN_ASSET=cosign-linux-amd64
      COSIGN_SHA256=318a99ade4156a0c4113aa983b46c0a0830fa7896a096c63121ee47b610a94c6
      ;;
    *)
      echo "cosign is required for signature verification" >&2
      echo "install cosign or set GTS_ALLOW_CHECKSUM_ONLY=1" >&2
      exit 1
      ;;
  esac
  echo "cosign: provisioning ${COSIGN_VERSION}"
  fetch "$TMP/$COSIGN_ASSET" "$COSIGN_BASE_URL/$COSIGN_ASSET"
  COSIGN_ACTUAL=$(sha256_file "$TMP/$COSIGN_ASSET")
  [ "$COSIGN_ACTUAL" = "$COSIGN_SHA256" ] || {
    echo "cosign checksum mismatch" >&2
    exit 1
  }
  chmod 755 "$TMP/$COSIGN_ASSET"
  COSIGN_BIN="$TMP/$COSIGN_ASSET"
fi

if [ -n "$COSIGN_BIN" ]; then
  fetch "$TMP/$ASSET.sigstore.json" "$BASE/$ASSET.sigstore.json"
  "$COSIGN_BIN" verify-blob \
    --bundle "$TMP/$ASSET.sigstore.json" \
    --certificate-identity "$IDENTITY" \
    --certificate-oidc-issuer "$ISSUER" \
    "$TMP/$ASSET" >/dev/null
  echo "sigstore: verified"
fi

tar xzf "$TMP/$ASSET" -C "$TMP"
PREFIX="$PREFIX" AGENTS_SKILLS_DIR="$SKILL_DIR" sh "$TMP/install.sh"
