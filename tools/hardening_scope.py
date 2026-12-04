#!/usr/bin/env python3
"""Check that every workspace crate has an explicit hardening classification."""

from __future__ import annotations

import argparse
import json
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# Miri runs library unit tests for these crates. Feature flags in miri.sh
# disable hardware crypto so ed25519/SHA tests use portable code paths.
MIRI = [
    "gts-artifact",
    "gts-capability",
    "gts-host-protocol",
    "gts-identity",
    "gts-model",
    "gts-nexus",
    "gts-proof",
    "gts-runtime",
    "gts-verify",
    "gts-workflow",
]

# Exclusions are executable limitations, not untested code. Each reason names
# the operation Miri cannot model; the crate still runs in the normal and ASan
# suites.
MIRI_EXCLUDED = {
    "gts-broker": "lib tests spawn worker processes; Miri has no posix_spawn",
    "gts-evidence": "lib tests invoke git and capture a real workspace",
    "gts-kernel": "lib tests execute semantic commands",
    "gts-store": "lib test fsyncs a directory, which Miri rejects on Linux",
    "goodtime-spec": "binary crate; it has no library test target",
}

ASAN = "workspace"


def workspace_packages() -> dict[str, str]:
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    packages: dict[str, str] = {}
    for member in manifest["workspace"]["members"]:
        data = tomllib.loads((ROOT / member / "Cargo.toml").read_text(encoding="utf-8"))
        packages[data["package"]["name"]] = member
    return packages


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--miri-packages", action="store_true")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()

    packages = workspace_packages()
    if args.miri_packages:
        print(" ".join(f"-p {name}" for name in MIRI))
        return 0

    covered = set(MIRI)
    excluded = set(MIRI_EXCLUDED)
    errors = []
    overlap = covered & excluded
    if overlap:
        errors.append(f"both covered and excluded: {sorted(overlap)}")
    missing = set(packages) - covered - excluded
    if missing:
        errors.append(f"unclassified: {sorted(missing)}")
    unknown = (covered | excluded) - set(packages)
    if unknown:
        errors.append(f"unknown crates: {sorted(unknown)}")

    summary = {
        "workspace": len(packages),
        "miri_covered": len(covered),
        "miri_excluded": len(excluded),
        "asan": ASAN,
        "errors": errors,
    }
    if args.json:
        print(json.dumps(summary, indent=2))
    elif errors:
        for error in errors:
            print(f"hardening scope: {error}", file=sys.stderr)
    else:
        print(
            f"hardening scope: {len(packages)} crates; "
            f"Miri {len(covered)} covered, {len(excluded)} excluded; "
            "ASan full workspace"
        )
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
