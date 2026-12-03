#!/usr/bin/env python3
"""Check that adapter app commands exist in the broker dispatch table."""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOLS = ROOT / 'adapters' / 'opencode' / 'src' / 'tools.ts'
APP = ROOT / 'crates' / 'gts-broker' / 'src' / 'app.rs'


def commands() -> list[tuple[str, str]]:
    text = TOOLS.read_text(encoding='utf-8')
    return re.findall(r'\{ name: "([^"]+)".*?command: "([^"]+)"', text, re.S)


def main() -> int:
    broker = APP.read_text(encoding='utf-8')
    pairs = commands()
    if not pairs:
        print('adapter tools: no app tool commands found', file=sys.stderr)
        return 1
    errors = [
        f'{name} -> {command}'
        for name, command in pairs
        if f'"{command}"' not in broker
    ]
    if errors:
        for error in errors:
            print(f'ADAPTER: broker does not dispatch {error}', file=sys.stderr)
        return 1
    print(f'adapter tools: {len(pairs)} commands covered by the broker')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
