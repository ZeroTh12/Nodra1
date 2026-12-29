#!/usr/bin/env python3
"""Fails if the render layer hard-codes a colour.

A theme is the only source of colour: a literal `#RRGGBB` or `rgba(...)` inside a drawing
routine means the look cannot be themed and the value drifts away from the design tokens on
the next edit. This is the guard the theme rework asked for, and it runs in CI.

Allowed, and deliberately narrow:
  * `crates/render/src/custom_theme.rs` — the theme *parser*, which is where a string from a
    theme file becomes a colour. It must spell out the accepted forms.
  * comments and doc comments — they explain, they do not paint.

Everything else in the render layer must reach a colour through `Theme` / `CustomTheme`.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RENDER = ROOT / "crates" / "render" / "src"
# The parser turns theme text into colours; it is the one legitimate home for the syntax.
EXEMPT = {RENDER / "custom_theme.rs"}

# `#RRGGBB` / `#RRGGBBAA` as a literal, and `rgba(...)` / `rgb(...)` calls.
HEX = re.compile(r"#(?:[0-9A-Fa-f]{3}|[0-9A-Fa-f]{6}|[0-9A-Fa-f]{8})\b")
RGBA = re.compile(r"\brgba?\s*\(")


def is_comment(line: str) -> bool:
    stripped = line.lstrip()
    return stripped.startswith("//") or stripped.startswith("*")


def scan(path: Path) -> list[tuple[int, str]]:
    hits: list[tuple[int, str]] = []
    with path.open(encoding="utf-8") as f:
        for number, line in enumerate(f, start=1):
            if is_comment(line):
                continue
            # A colour written inside a string is still a literal colour.
            if HEX.search(line) or RGBA.search(line):
                hits.append((number, line.rstrip()))
    return hits


def main() -> int:
    if not RENDER.is_dir():
        print(f"render sources not found at {RENDER}", file=sys.stderr)
        return 2
    failures: list[str] = []
    checked = 0
    for path in sorted(RENDER.rglob("*.rs")):
        if path in EXEMPT:
            continue
        checked += 1
        for number, line in scan(path):
            relative = path.relative_to(ROOT)
            failures.append(f"{relative}:{number}: {line.strip()}")
    if failures:
        print("Hard-coded colours in the render layer:", file=sys.stderr)
        for line in failures:
            print(f"  {line}", file=sys.stderr)
        print(
            "\nTake the colour from a theme token instead: a literal here cannot be themed.",
            file=sys.stderr,
        )
        return 1
    print(f"No hard-coded colours in {checked} render source files.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
