#!/usr/bin/env python3
"""Validate documentation links, structure, and the README budget."""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
README = ROOT / 'README.md'
DOCS = ROOT / 'docs'
INDEX = DOCS / 'README.md'
MAX_README_LINES = 200
REQUIRED = (
    'concepts/architecture.md',
    'concepts/evidence.md',
    'concepts/lifecycle.md',
    'concepts/nexus.md',
    'concepts/proof.md',
    'concepts/host-protocol.md',
    'guides/usage.md',
    'guides/operations.md',
    'security/threat-model.md',
    'security/trust-anchors.md',
    'roadmap.md',
    'decisions/policy.md',
    'decisions/register.md',
)


def markdown_files() -> list[Path]:
    return [README, *sorted(DOCS.rglob('*.md'))]


def link_errors(path: Path, text: str) -> list[str]:
    errors: list[str] = []
    for target in re.findall(r'\[[^]]+\]\(([^)]+)\)', text):
        if target.startswith(('http://', 'https://', '#', 'mailto:')):
            continue
        candidate = (path.parent / target).resolve()
        if not candidate.exists():
            errors.append(f'{path.relative_to(ROOT)}: broken link {target}')
    return errors


def main() -> int:
    errors: list[str] = []
    readme = README.read_text(encoding='utf-8')
    if len(readme.splitlines()) > MAX_README_LINES:
        errors.append(f'README.md exceeds {MAX_README_LINES} lines')
    if 'releases/latest/download/install.sh' not in readme:
        errors.append('README.md is missing the shell installer command')
    if 'releases/latest/download/install.ps1' not in readme:
        errors.append('README.md is missing the PowerShell installer command')
    for stale in ('host.sandbox', 'host.collector'):
        if stale in readme:
            errors.append(f'README.md claims unsupported adapter capability {stale}')

    for name in REQUIRED:
        if not (DOCS / name).is_file():
            errors.append(f'docs/{name} is missing')

    index = INDEX.read_text(encoding='utf-8')
    for path in sorted(DOCS.rglob('*.md')):
        relative = path.relative_to(DOCS).as_posix()
        if relative == 'README.md' or relative.startswith('adr/'):
            continue
        if f'({relative})' not in index:
            errors.append(f'docs/README.md does not list {relative}')

    for path in markdown_files():
        text = path.read_text(encoding='utf-8')
        errors.extend(link_errors(path, text))
        if text.count('```') % 2:
            errors.append(f'{path.relative_to(ROOT)}: unbalanced code fences')

    if errors:
        for error in errors:
            print(f'DOCS: {error}', file=sys.stderr)
        return 1
    print(f'docs: {len(markdown_files())} files valid; README {len(readme.splitlines())} lines')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
