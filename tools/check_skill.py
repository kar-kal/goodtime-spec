#!/usr/bin/env python3
"""Validate skills/goodtime-spec/SKILL.md invariants and CLI command references."""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_SKILL = ROOT / "skills" / "goodtime-spec" / "SKILL.md"
DEFAULT_REFERENCE = ROOT / "skills" / "goodtime-spec" / "references" / "commands.md"

REQUIRED_ROLES = ("meta", "object", "review", "operator")
MULTI_WORD_COMMANDS = {
    "artifact",
    "cycle",
    "delivery",
    "effect",
    "escalation",
    "gate",
    "node",
    "plan",
    "policy",
    "req",
    "scenario",
    "scope",
    "semantic",
    "session",
    "test",
    "worktree",
}


def split_frontmatter(text: str) -> tuple[str, str]:
    if not text.startswith("---\n"):
        raise ValueError("SKILL.md must start with YAML frontmatter '---'")
    end = text.find("\n---\n", 4)
    if end < 0:
        raise ValueError("SKILL.md frontmatter closing '---' not found")
    return text[4:end], text[end + 5 :]


def extract_gts_commands(body: str) -> list[list[str]]:
    commands: list[list[str]] = []
    seen: set[tuple[str, ...]] = set()
    # Strip markdown links/HTML comments and scan backticked or fenced commands.
    for match in re.finditer(r"(?:^|\s|`)(gts\s+[a-z0-9-]+(?:\s+[a-z0-9-]+)?)", body, re.MULTILINE):
        parts = match.group(1).split()
        if len(parts) < 2:
            continue
        sub = parts[1]
        if sub.startswith("-"):
            continue
        cmd = [sub, parts[2]] if (sub in MULTI_WORD_COMMANDS and len(parts) >= 3 and not parts[2].startswith("-")) else [sub]
        key = tuple(cmd)
        if key not in seen:
            seen.add(key)
            commands.append(cmd)
    return commands


def validate_skill_text(text: str, gts_binary: str | None = None) -> list[str]:
    errors: list[str] = []
    try:
        fm, body = split_frontmatter(text)
    except ValueError as exc:
        return [str(exc)]

    if not re.search(r"^name:\s*goodtime-spec\s*$", fm, re.MULTILINE):
        errors.append("frontmatter must declare 'name: goodtime-spec'")
    if not re.search(r"^version:\s*1\.0\s*$", fm, re.MULTILINE):
        errors.append("frontmatter must declare 'version: 1.0'")
    if "description:" not in fm:
        errors.append("frontmatter must declare 'description'")

    if "gts --version" not in body:
        errors.append("skill must require 'gts --version' preflight")
    if "PLAN.md" not in body or "Never" not in body:
        errors.append("skill must forbid maintaining PLAN.md workflow state")
    for role in REQUIRED_ROLES:
        if f"`{role}`" not in body:
            errors.append(f"skill must document role `{role}`")

    commands = extract_gts_commands(body)
    if not commands:
        errors.append("skill must reference concrete gts commands")

    if gts_binary:
        for cmd in commands:
            proc = subprocess.run(
                [gts_binary, *cmd, "--help"],
                capture_output=True,
                text=True,
                check=False,
            )
            if proc.returncode != 0:
                errors.append(
                    f"skill references unknown gts command {' '.join(cmd)!r}: {proc.stderr.strip()}"
                )
        if DEFAULT_REFERENCE.is_file():
            ref_text = DEFAULT_REFERENCE.read_text(encoding="utf-8")
            for cmd in extract_gts_commands(ref_text):
                proc = subprocess.run(
                    [gts_binary, *cmd, "--help"],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                if proc.returncode != 0:
                    errors.append(
                        f"reference doc has unknown gts command {' '.join(cmd)!r}: {proc.stderr.strip()}"
                    )
    return errors


def main(argv: list[str]) -> int:
    skill_path = Path(argv[1]) if len(argv) > 1 else DEFAULT_SKILL
    if not skill_path.is_file():
        print(f"missing skill file: {skill_path}", file=sys.stderr)
        return 1
    gts_binary = os.environ.get("GTS_BINARY")
    errors = validate_skill_text(skill_path.read_text(encoding="utf-8"), gts_binary=gts_binary)
    if errors:
        for error in errors:
            print(f"skill error: {error}", file=sys.stderr)
        return 1
    count = len(extract_gts_commands(split_frontmatter(skill_path.read_text(encoding="utf-8"))[1]))
    mode = "with live GTS_BINARY" if gts_binary else "structure-only"
    print(f"skill contract: valid ({count} gts commands checked, {mode})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
