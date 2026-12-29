#!/usr/bin/env python3
"""WCAG contrast guard for the settings page's base and seasonal palettes.

Parses the CSS custom properties in ui/src/styles/{tokens,seasonal}.css and checks:
  * --text / --text2 / --text3 on the glass card composited over --sheet and each ambient
    colour (what the user actually reads the page against),
  * --season-accent / --season-accent-hover against --season-on-accent for the buttons and
    selected chips of every season in both dark and light modes.

Exit code 1 when any pair falls below its threshold.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STYLES = ROOT / "ui" / "src" / "styles"
PROP = re.compile(r"--([a-z0-9-]+)\s*:\s*([^;]+);", re.I)
BLOCK = re.compile(r"([^{}]+)\{([^{}]*)\}", re.S)

# Body text, secondary text and tertiary text thresholds against the card surface.
TEXT_RULES = (("text", 4.5), ("text2", 4.5), ("text3", 4.5))
ACCENT_RULES = (("season-accent", 4.5), ("season-accent-hover", 4.5))
SEASONS = ("spring", "summer", "autumn", "winter")


def parse_block(body: str) -> dict[str, str]:
    return {m.group(1).lower(): m.group(2).strip() for m in PROP.finditer(body)}


def parse_file(name: str) -> list[tuple[str, dict[str, str]]]:
    text = (STYLES / name).read_text(encoding="utf-8")
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    return [(selector.strip(), parse_block(body)) for selector, body in BLOCK.findall(text)]


def parse_color(value: str) -> tuple[float, float, float, float]:
    t = value.strip()
    if t.startswith("#"):
        d = t[1:]
        if len(d) in (3, 6):
            if len(d) == 3:
                d = "".join(c * 2 for c in d)
            return (int(d[0:2], 16), int(d[2:4], 16), int(d[4:6], 16), 1.0)
        if len(d) == 8:
            return (int(d[0:2], 16), int(d[2:4], 16), int(d[4:6], 16), int(d[6:8], 16) / 255)
    if t.startswith(("rgb(", "rgba(")):
        parts = [p.strip() for p in t[t.index("(") + 1 : -1].split(",")]
        r, g, b = (float(x) for x in parts[:3])
        a = float(parts[3]) if len(parts) == 4 else 1.0
        return (r, g, b, a)
    raise ValueError(f"not a colour: {value!r}")


def blend(fg: tuple[float, float, float, float], bg: tuple[float, float, float]) -> tuple[float, float, float]:
    r, g, b, a = fg
    return (r * a + bg[0] * (1 - a), g * a + bg[1] * (1 - a), b * a + bg[2] * (1 - a))


def luminance(rgb: tuple[float, float, float]) -> float:
    def channel(v: float) -> float:
        c = v / 255.0
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (channel(v) for v in rgb[:3])
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a: tuple[float, float, float], b: tuple[float, float, float]) -> float:
    la, lb = luminance(a), luminance(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


def main() -> int:
    base: dict[str, dict[str, str]] = {}
    for selector, props in parse_file("tokens.css"):
        if selector == ":root":
            base["dark"] = {**base.get("dark", {}), **props}
        elif selector == ":root.light":
            base["light"] = {**base.get("light", {}), **props}
    seasonal: dict[tuple[str, str], dict[str, str]] = {}
    for selector, props in parse_file("seasonal.css"):
        m = re.fullmatch(r':root\[data-season="([a-z]+)"\](\.light)?', selector)
        if not m:
            continue
        mode = "light" if m.group(2) else "dark"
        seasonal[(m.group(1), mode)] = props
    if not base.get("dark") or not base.get("light"):
        print("tokens.css must define :root and :root.light", file=sys.stderr)
        return 2

    failures: list[str] = []

    def check_text(label: str, tokens: dict[str, str], extra: dict[str, str]) -> None:
        merged = {**tokens, **extra}
        sheet = parse_color(merged["sheet"])[:3]
        card = parse_color(merged["card"])
        ambients = [merged["ambient-1"], merged["ambient-2"], merged["ambient-3"]]
        opacity = float(merged.get("ambient-opacity", "0.35"))
        backgrounds = [blend(card, sheet)]
        for ambient in ambients:
            bg = blend((*parse_color(ambient)[:3], opacity), sheet)
            backgrounds.append(blend(card, bg))
        for name, need in TEXT_RULES:
            fg = parse_color(merged[name])[:3]
            worst = min(contrast(fg, bg) for bg in backgrounds)
            if worst < need:
                failures.append(f"{label}: --{name} contrast {worst:.2f}:1 < {need:.1f}:1")

    for mode in ("dark", "light"):
        check_text(f"base/{mode}", base[mode], {})
        for season in SEASONS:
            extra = seasonal.get((season, mode), {})
            check_text(f"{season}/{mode}", base[mode], extra)
            merged = {**base[mode], **extra}
            for key, need in ACCENT_RULES:
                fg = parse_color(merged[key])[:3]
                on = parse_color(merged["season-on-accent"])[:3]
                ratio = contrast(fg, on)
                if ratio < need:
                    failures.append(f"{season}/{mode}: --{key} on --season-on-accent is {ratio:.2f}:1 < {need:.1f}:1")

    if failures:
        print("Settings palette contrast failures:", file=sys.stderr)
        for failure in failures:
            print("  -", failure, file=sys.stderr)
        return 1
    checked = 2 + len(SEASONS) * 2
    print(f"OK: {checked} settings palette variants meet the text and accent contrast rules")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
