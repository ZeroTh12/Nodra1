#!/usr/bin/env python3
"""Write the GitHub Release notes for a version from CHANGELOG.md.

The section under `## <version>` (until the next `## ` heading) becomes a markdown body
starting with `## Nodra v<version>`, matching the release title used by the project.

Usage:
    python scripts/release-notes.py --version 0.5.0 --out release-notes.md
    python scripts/release-notes.py --out release-notes.md   # version from Cargo.toml
"""
from __future__ import annotations

import argparse
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def workspace_version() -> str:
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    return cargo["workspace"]["package"]["version"]


def extract_section(changelog: str, version: str) -> str:
    pattern = re.compile(rf"^##\s+v?{re.escape(version)}\s*$", re.M)
    match = pattern.search(changelog)
    if not match:
        raise SystemExit(f"CHANGELOG.md has no section for version {version}")
    after = changelog[match.end() :]
    next_heading = re.search(r"^##\s", after, re.M)
    body = after[: next_heading.start()] if next_heading else after
    body = body.strip()
    if not body:
        raise SystemExit(f"CHANGELOG.md section for {version} is empty")
    return body


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default="", help="version without the tag prefix (default: Cargo.toml)")
    parser.add_argument("--changelog", type=Path, default=ROOT / "CHANGELOG.md")
    parser.add_argument("--out", type=Path, help="write the notes here instead of stdout")
    args = parser.parse_args(argv)
    version = args.version.strip().removeprefix("v") or workspace_version()
    changelog = args.changelog.read_text(encoding="utf-8-sig")
    body = f"## Nodra v{version}\n\n{extract_section(changelog, version)}\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(body, encoding="utf-8", newline="\n")
        print(f"wrote {args.out} ({len(body)} bytes)")
    else:
        sys.stdout.write(body)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
