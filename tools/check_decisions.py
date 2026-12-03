#!/usr/bin/env python3
"""Validate ADR contracts and the decision register using only the stdlib."""

from __future__ import annotations

import re
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ADR_DIR = ROOT / "docs" / "adr"
REGISTER = ROOT / "docs" / "decisions" / "register.md"
REQUIRED_META = ("Status", "Date", "Validation")
REQUIRED_HEADINGS = (
    "## Context",
    "## Options",
    "## Decision",
    "## Assumptions",
    "## Consequences",
    "## Validation",
    "## Revisit triggers",
)
VALIDATIONS = {"PASS", "FAIL", "OPEN"}


def section(text: str, heading: str) -> str:
    start = text.find(heading)
    if start < 0:
        return ""
    start += len(heading)
    end = text.find("\n## ", start)
    return text[start:end if end >= 0 else len(text)]


def table_rows(text: str) -> list[list[str]]:
    rows: list[list[str]] = []
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("|") and stripped.endswith("|"):
            rows.append([cell.strip() for cell in stripped.strip("|").split("|")])
    return rows


def adr_errors(path: Path) -> tuple[str | None, list[str]]:
    text = path.read_text(encoding="utf-8")
    errors: list[str] = []
    title = re.search(r"^# ADR-(\d{4}): .+", text, re.MULTILINE)
    adr_id = f"ADR-{title.group(1)}" if title else None
    if title is None:
        errors.append("missing ADR-NNNN title")

    metadata: dict[str, str] = {}
    for key in REQUIRED_META:
        match = re.search(rf"^- {re.escape(key)}: (.+)$", text, re.MULTILINE)
        if match is None:
            errors.append(f"missing metadata: {key}")
        else:
            metadata[key] = match.group(1).strip()
    if metadata.get("Validation") not in VALIDATIONS:
        errors.append("Validation must be PASS, FAIL, or OPEN")
    if "Date" in metadata:
        try:
            date.fromisoformat(metadata["Date"])
        except ValueError:
            errors.append("Date must be ISO YYYY-MM-DD")

    for heading in REQUIRED_HEADINGS:
        if heading not in text:
            errors.append(f"missing heading: {heading}")
        elif not section(text, heading).strip():
            errors.append(f"empty section: {heading}")

    options = table_rows(section(text, "## Options"))
    if sum(1 for row in options if row and row[0] not in {"Option", "---"}) < 2:
        errors.append("Options must contain at least two alternatives")

    assumptions = section(text, "## Assumptions")
    if len(re.findall(r"^- A\d+[.:]", assumptions, re.MULTILINE)) < 2:
        errors.append("Assumptions must contain at least two falsifiable statements")

    validation = table_rows(section(text, "## Validation"))
    results = [row[-1] for row in validation if len(row) >= 2]
    if not any(result in VALIDATIONS for result in results):
        errors.append("Validation table needs at least one PASS/FAIL/OPEN row")

    return adr_id, errors


def register_entries() -> dict[str, str]:
    entries: dict[str, str] = {}
    if not REGISTER.exists():
        return entries
    for row in table_rows(REGISTER.read_text(encoding="utf-8")):
        if len(row) < 4:
            continue
        match = re.search(r"ADR-\d{4}", row[0])
        if match:
            entries[match.group(0)] = row[-1]
    return entries


def main() -> int:
    errors: list[str] = []
    adrs: dict[str, str] = {}
    for path in sorted(ADR_DIR.glob("*.md")):
        if path.name == "README.md":
            continue
        adr_id, problems = adr_errors(path)
        for problem in problems:
            errors.append(f"{path.relative_to(ROOT)}: {problem}")
        if adr_id:
            if adr_id in adrs:
                errors.append(f"duplicate {adr_id}")
            adrs[adr_id] = path.name

    register = register_entries()
    if not register:
        errors.append("decision register has no entries")
    for adr_id in sorted(set(adrs) - set(register)):
        errors.append(f"{adr_id} missing from decision register")
    for adr_id in sorted(set(register) - set(adrs)):
        errors.append(f"register references missing {adr_id}")

    for path in sorted(ADR_DIR.glob("*.md")):
        if path.name == "README.md":
            continue
        text = path.read_text(encoding="utf-8")
        match = re.search(r"^- Validation: (PASS|FAIL|OPEN)$", text, re.MULTILINE)
        title = re.search(r"^# (ADR-\d{4}):", text, re.MULTILINE)
        if match and title and title.group(1) in register:
            if register[title.group(1)] != match.group(1):
                errors.append(
                    f"{title.group(1)} validation mismatch: ADR={match.group(1)} "
                    f"register={register[title.group(1)]}"
                )

    if errors:
        for error in errors:
            print(f"DECISION: {error}", file=sys.stderr)
        return 1
    print(f"decision contracts: {len(adrs)} ADRs valid; register synchronized")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
