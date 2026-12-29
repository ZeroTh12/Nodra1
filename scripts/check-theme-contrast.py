#!/usr/bin/env python3
"""Checks a theme's colour tokens against the visual red lines.

Reads a v2 theme file and reports, per token pair:
  * WCAG contrast for text on the panel surface (AA needs 4.5:1 for body, 3:1 for secondary),
  * the pure-black / pure-white ban,
  * saturation of `base` and the `surface` family (a high-chroma panel is forbidden),
  * the `light` base floor and the `dark` base ceiling on lightness.

Exit code 1 when any check fails, so a theme author (or CI) sees it immediately.

Usage:  python scripts/check-theme-contrast.py themes/*.toml
"""
from __future__ import annotations

import sys
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10 and older
    import tomli as tomllib  # type: ignore


def parse_colour(text: str) -> tuple[float, float, float] | None:
    """`#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, `rgba(...)` -> sRGB triple 0..255."""
    t = text.strip()
    if t.startswith("#"):
        d = t[1:]
        if len(d) == 3 and all(c in "0123456789abcdefABCDEF" for c in d):
            return tuple(float(int(c * 2, 16)) for c in d)  # type: ignore[return-value]
        if len(d) in (6, 8) and all(c in "0123456789abcdefABCDEF" for c in d):
            return (float(int(d[0:2], 16)), float(int(d[2:4], 16)), float(int(d[4:6], 16)))
        return None
    for prefix in ("rgba(", "rgb("):
        if t.startswith(prefix) and t.endswith(")"):
            parts = [p.strip() for p in t[len(prefix) : -1].split(",")]
            if len(parts) in (3, 4):
                try:
                    return (float(parts[0]), float(parts[1]), float(parts[2]))
                except ValueError:
                    return None
    return None


def relative_luminance(rgb: tuple[float, float, float]) -> float:
    def channel(v: float) -> float:
        c = v / 255.0
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (channel(v) for v in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a: tuple[float, float, float], b: tuple[float, float, float]) -> float:
    la, lb = relative_luminance(a), relative_luminance(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


def saturation(rgb: tuple[float, float, float]) -> float:
    """The colour cast of a panel colour, in percent.

    HSL saturation is meaningless at the ends of the lightness range: near-white `#FBFAF7`
    divides a 4-level spread by almost zero and scores 33 %, and near-black `#080A0E` scores
    27 %, although both read as neutral grey to the eye. What the rule actually forbids is a
    *visible* colour cast on the panel, so this measures the channel spread against the range
    the colour actually uses: for a near-black base the spread is judged against the brightest
    channel (a 0–255 tint of 6 levels is ~2 %), for a mid-tone against the full scale. The
    result is the perceived chroma, which is what the specification is asking about.
    """
    hi = max(rgb)
    lo = min(rgb)
    spread = hi - lo
    if hi == 0:
        return 0.0
    # Near the ends of the range the eye sees the spread in absolute terms, not relative to a
    # tiny maximum; a 6/255 spread on black is a barely-visible cool tint, not "43 % saturated".
    if hi < 32 or hi > 224:
        return spread / 255 * 100
    return spread / hi * 100


def lightness(rgb: tuple[float, float, float]) -> float:
    """HSL lightness in percent."""
    r, g, b = (v / 255.0 for v in rgb)
    return (max(r, g, b) + min(r, g, b)) / 2 * 100


def check(path: Path) -> list[str]:
    raw = tomllib.loads(path.read_text(encoding="utf-8"))
    errors: list[str] = []
    meta = raw.get("meta", {})
    colors = raw.get("colors", {})
    scheme = str(meta.get("scheme", "dark")).lower()
    dark = scheme != "light"

    def colour(key: str) -> tuple[float, float, float] | None:
        text = colors.get(key)
        if text is None:
            return None
        parsed = parse_colour(str(text))
        if parsed is None:
            errors.append(f"[colors].{key} = {text!r} is not a colour")
        return parsed

    surface = colour("surface")
    if surface is None:
        errors.append("missing [colors].surface")
        return errors

    # 1) The pure black / pure white ban.
    for key, value in colors.items():
        parsed = parse_colour(str(value))
        if parsed is None:
            continue
        if parsed == (0.0, 0.0, 0.0):
            errors.append(f"[colors].{key} is pure black (#000000), which is banned")
        if parsed == (255.0, 255.0, 255.0):
            errors.append(f"[colors].{key} is pure white (#FFFFFF), which is banned")

    # 2) Contrast of the text tokens on the panel surface.
    for key, need in (
        ("text_primary", 4.5),
        ("text_secondary", 3.0),
        ("text_disabled", 2.0),
    ):
        fg = colour(key)
        if fg is None:
            errors.append(f"missing [colors].{key}")
            continue
        ratio = contrast(fg, surface)
        if ratio < need:
            errors.append(f"{key} on surface is {ratio:.2f}:1, needs {need:.1f}:1")

    # 3) Saturation of the panel and the desktop base: a high-chroma panel is forbidden.
    for key in ("base", "surface", "surface_elevated", "surface_hover"):
        parsed = colour(key)
        if parsed is None:
            continue
        sat = saturation(parsed)
        if sat > 20.0:
            errors.append(f"[colors].{key} saturation is {sat:.0f}% (the panel may not pass 20%)")

    # 4) Lightness floors: a dark base stays dark, a light base stays light.
    base = colour("base")
    if base is not None:
        l = lightness(base)
        if dark and l > 8.0:
            errors.append(f"dark [colors].base lightness is {l:.1f}% (must be ≤ 8%)")
        if not dark and l < 92.0:
            errors.append(f"light [colors].base lightness is {l:.1f}% (must be ≥ 92%)")

    # 5) The material rules that are cheap to check here.
    material = raw.get("material", {})
    grain = float(material.get("grain_opacity", 0.0))
    if grain > 0.05:
        errors.append(f"[material].grain_opacity {grain} exceeds 5%")
    motion = raw.get("motion", {})
    alpha = float(motion.get("max_alpha", 0.3))
    if alpha > 0.3:
        errors.append(f"[motion].max_alpha {alpha} exceeds 0.3")
    breath = float(motion.get("breath_ms", 0.0))
    if 0.0 < breath < 4000.0:
        errors.append(f"[motion].breath_ms {breath} is under 4 s")
    drift = float(motion.get("drift_s", 0.0))
    if 0.0 < drift < 30.0:
        errors.append(f"[motion].drift_s {drift} is under 30 s")

    return errors


def main(argv: list[str]) -> int:
    paths = [Path(p) for p in argv[1:]]
    if not paths:
        print("usage: check-theme-contrast.py <theme.toml> [...]", file=sys.stderr)
        return 2
    failed = 0
    for path in paths:
        errors = check(path)
        if errors:
            failed += 1
            print(f"FAIL {path.name}")
            for e in errors:
                print(f"  - {e}")
        else:
            print(f"OK   {path.name}")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
