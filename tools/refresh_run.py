#!/usr/bin/env python3
"""Refresh one run round and produce verifiable delivery evidence.

The script automates the mechanical parts of a Run 009 round: reopen, optional
docs-only semantic exemptions, signed review, delivery, bundle export,
checkpoint creation, witness signatures, and in/out-of-tree verification.

Review and witness private keys stay outside the repository. Pass them with
--review-key and --witness-key, or use --ephemeral-keys for a local dry run.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def log(command: list[str]) -> None:
    print("+ " + " ".join(command), file=sys.stderr)


def run(command: list[str], cwd: Path | None = None, quiet: bool = False) -> str:
    log(command)
    result = subprocess.run(
        [str(item) for item in command],
        cwd=str(cwd or ROOT),
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if result.returncode != 0:
        sys.stderr.write(result.stdout)
        sys.stderr.write(result.stderr)
        raise SystemExit(f"command failed: {' '.join(str(item) for item in command)}")
    if result.stderr.strip() and not quiet:
        sys.stderr.write(result.stderr)
    return result.stdout


def run_json(command: list[str], cwd: Path | None = None) -> dict:
    return json.loads(run(command, cwd=cwd))


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def absolute(path: str) -> Path:
    candidate = Path(path)
    return candidate if candidate.is_absolute() else ROOT / candidate


def workspace_path(path: Path) -> str:
    try:
        return str(path.relative_to(ROOT))
    except ValueError:
        return str(path)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gts", default=str(ROOT / "target/debug/gts"))
    parser.add_argument("--verifier", default=str(ROOT / "target/debug/gts-verify"))
    parser.add_argument("--identity", default=str(ROOT / "target/debug/gts-identity"))
    parser.add_argument("--node", default="N-001")
    parser.add_argument("--report", default="reviews/N-001.md")
    parser.add_argument("--frs", default="FR-001,FR-002,FR-003")
    parser.add_argument("--reason", default="refresh run evidence")
    parser.add_argument(
        "--exempt-reason",
        default="docs-only round: executable evidence is unchanged",
    )
    parser.add_argument("--owner", default="review-1")
    parser.add_argument("--actor", default="operator")
    parser.add_argument("--session", default="operator-1")
    parser.add_argument("--review-session", default="review-1")
    parser.add_argument("--reviewer-principal", default="reviewer@goodtime-spec.local")
    parser.add_argument("--review-key")
    parser.add_argument("--witness-key", action="append", default=[])
    parser.add_argument("--witness-principal", action="append", default=[])
    parser.add_argument("--witness-threshold", type=int, default=2)
    parser.add_argument("--output", default="dist/proof-009-final")
    parser.add_argument("--checkpoint", default="dist/checkpoint-009-final.json")
    parser.add_argument("--docs-only", action="store_true")
    parser.add_argument("--ephemeral-keys", action="store_true")
    parser.add_argument("--keep-keys", action="store_true")
    parser.add_argument("--allow-dirty", action="store_true")
    parser.add_argument("--skip-outside-verify", action="store_true")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    gts = str(absolute(args.gts))
    verifier = str(absolute(args.verifier))
    identity = str(absolute(args.identity))
    report = absolute(args.report)
    output = absolute(args.output)
    archive = output.with_suffix(output.suffix + ".tar.gz") if output.suffix else Path(str(output) + ".tar.gz")
    checkpoint = absolute(args.checkpoint)

    for binary in (gts, verifier, identity):
        if not Path(binary).is_file():
            raise SystemExit(f"missing binary: {binary}")
    if not report.is_file():
        raise SystemExit(f"missing report: {report}")

    dirty = run(["git", "status", "--porcelain"], quiet=True).strip()
    if dirty and not args.allow_dirty:
        raise SystemExit("working tree is dirty; commit first or pass --allow-dirty")

    if args.ephemeral_keys and args.review_key:
        raise SystemExit("use either --review-key or --ephemeral-keys, not both")
    if not args.ephemeral_keys and not args.review_key:
        raise SystemExit("pass --review-key or --ephemeral-keys")
    if len(args.witness_key) < args.witness_threshold and not args.ephemeral_keys:
        raise SystemExit(
            f"need at least {args.witness_threshold} witness keys "
            f"(got {len(args.witness_key)})"
        )
    if args.witness_principal and len(args.witness_principal) != len(
        args.witness_key if not args.ephemeral_keys else range(args.witness_threshold)
    ):
        raise SystemExit("--witness-principal must match the witness key count")

    key_dir: Path | None = None
    cleanup_keys = False
    if args.ephemeral_keys:
        key_dir = Path(tempfile.mkdtemp(prefix="gts-refresh-keys-"))
        cleanup_keys = not args.keep_keys
        review_key = key_dir / "reviewer.pk8.pem"
        run([identity, "keygen", "--private", str(review_key), "--public", str(key_dir / "reviewer.spki.pem")])
        witness_keys = []
        for index in range(args.witness_threshold):
            key = key_dir / f"witness-{index + 1}.pk8.pem"
            run([identity, "keygen", "--private", str(key), "--public", str(key_dir / f"witness-{index + 1}.spki.pem")])
            witness_keys.append(key)
        witness_principals = args.witness_principal or [
            f"witness-{chr(ord('a') + index)}" for index in range(args.witness_threshold)
        ]
    else:
        review_key = Path(args.review_key)
        witness_keys = [Path(key) for key in args.witness_key]
        witness_principals = args.witness_principal or [
            f"witness-{chr(ord('a') + index)}" for index in range(len(witness_keys))
        ]

    status = run_json([gts, "status", "--json"])
    if status.get("run_status") == "delivered":
        run(
            [
                gts,
                "reopen",
                "--reason",
                args.reason,
                "--actor",
                args.actor,
                "--actor-session",
                args.session,
            ]
        )
    elif status.get("run_status") not in ("active", "reopened"):
        raise SystemExit(f"run is not deliverable: {status.get('run_status')}")

    if args.docs_only:
        run(
            [
                gts,
                "semantic",
                "exempt",
                "--frs",
                args.frs,
                "--reason",
                args.exempt_reason,
                "--owner",
                args.owner,
                "--actor",
                "review",
                "--actor-session",
                args.review_session,
            ]
        )

    status = run_json([gts, "status", "--json"])
    tree = status["tree_sha256"]
    round_number = status.get("rounds", {}).get(args.node, 1)
    claim = {
        "principal": args.reviewer_principal,
        "node": args.node,
        "round": round_number,
        "verdict": "pass",
        "report_sha256": sha256_file(report),
        "tree_sha256": tree,
        "issued_at": datetime.now(timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
    }
    with tempfile.TemporaryDirectory(prefix="gts-review-claim-") as temp:
        claim_path = Path(temp) / "claim.json"
        signed_path = Path(temp) / "review.json"
        claim_path.write_text(json.dumps(claim, indent=2) + "\n", encoding="utf-8")
        run([identity, "sign-review", "--key", str(review_key), "--claim", str(claim_path), "--out", str(signed_path)])
        run(
            [
                gts,
                "review",
                args.node,
                "--verdict",
                "pass",
                "--report",
                workspace_path(report),
                "--attestation",
                str(signed_path),
                "--actor",
                "review",
                "--actor-session",
                args.review_session,
            ]
        )

    check = run_json([gts, "check", "--json"])
    if not check.get("ok"):
        print(json.dumps(check.get("failures", []), indent=2), file=sys.stderr)
        raise SystemExit("check failed after review")

    run([gts, "deliver", "--actor", args.actor, "--actor-session", args.session])

    if output.exists():
        shutil.rmtree(output) if output.is_dir() else output.unlink()
    if archive.exists():
        archive.unlink()
    if checkpoint.exists():
        checkpoint.unlink()
    checkpoint.parent.mkdir(parents=True, exist_ok=True)

    run([gts, "export", "--output", workspace_path(output)])
    run([gts, "export", "--output", workspace_path(archive), "--compress"])
    run([gts, "checkpoint", "create", "--output", workspace_path(checkpoint)])

    suffix = checkpoint.stem.removeprefix("checkpoint-")
    witness_paths = []
    for key, principal in zip(witness_keys, witness_principals):
        witness = checkpoint.parent / f"{principal}-{suffix}.json"
        if witness.exists():
            witness.unlink()
        run(
            [
                gts,
                "checkpoint",
                "witness",
                str(checkpoint),
                "--key",
                str(key),
                "--principal",
                principal,
                "--output",
                workspace_path(witness),
            ]
        )
        witness_paths.append(witness)

    verify_base = [
        verifier,
        "--root",
        str(ROOT),
        "--json",
        "--checkpoint",
        str(checkpoint),
        "--witness-threshold",
        str(args.witness_threshold),
    ]
    for witness in witness_paths:
        verify_base += ["--witness", str(witness)]

    results = {}
    for label, bundle in (("directory", output), ("archive", archive)):
        results[label] = run_json(verify_base + [str(bundle)])

    outside_ok = None
    if not args.skip_outside_verify:
        with tempfile.TemporaryDirectory(prefix="gts-verify-outside-") as outside:
            outside_ok = run_json(verify_base + [str(archive)], cwd=Path(outside))

    for label, result in results.items():
        if not (
            result.get("ok")
            and result.get("checkpoint_ok")
            and result.get("witness_ok")
            and result.get("witness_count", 0) >= args.witness_threshold
            and not result.get("problems")
        ):
            raise SystemExit(f"{label} verification failed: {result}")
    if outside_ok is not None and not (
        outside_ok.get("ok")
        and outside_ok.get("checkpoint_ok")
        and outside_ok.get("witness_ok")
        and outside_ok.get("witness_count", 0) >= args.witness_threshold
        and not outside_ok.get("problems")
    ):
        raise SystemExit(f"outside verification failed: {outside_ok}")

    summary = {
        "run_status": "delivered",
        "tree_sha256": tree,
        "review_round": round_number,
        "directory": str(output),
        "archive": str(archive),
        "checkpoint": str(checkpoint),
        "witnesses": [str(path) for path in witness_paths],
        "directory_ok": results["directory"].get("ok"),
        "archive_ok": results["archive"].get("ok"),
        "outside_ok": outside_ok.get("ok") if outside_ok else None,
        "event_head": results["archive"].get("event_head"),
    }
    print(json.dumps(summary, indent=2))

    if cleanup_keys and key_dir is not None:
        shutil.rmtree(key_dir)
    elif key_dir is not None:
        print(f"keys kept at {key_dir}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
