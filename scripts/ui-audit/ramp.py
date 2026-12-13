#!/usr/bin/env python3
"""Verify the Kumo Rune surface/ink ramp from apps/kumo-rune/src/theme.rs.

Reads DARK_SURFACES, DARK_INKS, LIGHT_SURFACES, LIGHT_INKS straight out of
apps/kumo-rune/src/theme.rs (the single source of truth, shared with measure.py)
and validates:
  - K1 monotonic tonal elevation:
      dark : lum(canvas) < lum(surface) < lum(raised) < lum(overlay)
             and lum(canvas) > NEAR_BLACK_L (0.002; allows obsidian, flags void black)
      light: lum(canvas) < lum(surface) <= lum(raised) <= lum(overlay)
  - Strict WCAG ink contrast:
      text      >= 7.0 on canvas, surface, raised, overlay
      secondary >= 7.0 on canvas, surface, raised; >= 4.5 on overlay
      faint     >= 4.5 on canvas, surface, raised, overlay
      focus     >= 3.0 on canvas, surface, raised, overlay (WCAG 1.4.11)

    python scripts/ui-audit/ramp.py            # print contrast & elevation tables
    python scripts/ui-audit/ramp.py --check    # exit 1 when any constraint fails
"""

from __future__ import annotations

import argparse
import re
from pathlib import Path

THEME_RS = Path(__file__).resolve().parents[2] / "apps/kumo-rune/src/theme.rs"

AA = 4.5            # WCAG 2.1 AA, normal text (K5)
STRONG = 7.0        # primary / reading-surface secondary ink target
FOCUS_MIN = 3.0     # WCAG 2.1 1.4.11 non-text UI / focus ring
NEAR_BLACK_L = 0.002


def lin(v: float) -> float:
    v /= 255.0
    return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4


def lum(rgb) -> float:
    r, g, b = (lin(c) for c in rgb[:3])
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ratio(a, b) -> float:
    la, lb = lum(a), lum(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


def hexs(rgb) -> str:
    return "#%02x%02x%02x" % tuple(int(c) for c in rgb)


def rust(rgb) -> str:
    return "0x%02X%02X%02X" % (int(rgb[0]), int(rgb[1]), int(rgb[2]))


def read_theme_arrays(path: Path = THEME_RS) -> dict:
    if not path.exists():
        raise SystemExit(f"theme.rs not found at {path}")
    src = path.read_text(encoding="utf-8")

    def parse_array(name: str) -> list[tuple[int, int, int]]:
        m = re.search(name + r"\s*:\s*\[.*?\]\s*=\s*\[(.*?)\];", src, re.S)
        if not m:
            raise SystemExit(f"missing {name} in {path}")
        vals = [int(v, 16) for v in re.findall(r"0x[0-9A-Fa-f]{6}", m.group(1))]
        if len(vals) != 4:
            raise SystemExit(f"expected 4 entries in {name}, found {len(vals)}")
        return [((v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF) for v in vals]

    return {
        "dark_surfaces": parse_array("DARK_SURFACES"),
        "dark_inks": parse_array("DARK_INKS"),
        "light_surfaces": parse_array("LIGHT_SURFACES"),
        "light_inks": parse_array("LIGHT_INKS"),
    }


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true")
    ap.parse_args(argv)
    fails: list[str] = []

    tokens = read_theme_arrays()
    dark = tokens["dark_surfaces"]
    dark_inks = tokens["dark_inks"]
    light = tokens["light_surfaces"]
    light_inks = tokens["light_inks"]

    names = ["canvas", "surface", "raised", "overlay"]
    ink_names = ["text", "secondary", "faint", "focus"]

    def check(cond: bool, msg: str) -> None:
        if not cond:
            fails.append(msg)

    def report(tag: str, surf, inks, strict_mono: bool) -> None:
        lums = [lum(c) for c in surf]
        print("")
        print("== " + tag + " ==")
        print("  " + "  ".join("%s=%s(L=%.4f)" % (n, hexs(c), l) for n, c, l in zip(names, surf, lums)))
        for i in range(3):
            r = ratio(surf[i], surf[i + 1])
            ok = (lums[i] < lums[i + 1]) if strict_mono else (
                (lums[i] < lums[i + 1]) if i == 0 else (lums[i] <= lums[i + 1])
            )
            print("  %-24s %s -> %s  %5.3f  %s" % (
                names[i] + " -> " + names[i + 1], hexs(surf[i]), hexs(surf[i + 1]), r,
                "ok" if ok else "FAIL"))
            check(ok, f"{tag} K1 {names[i]} -> {names[i + 1]} not monotonic")
        print("  %-10s %-9s " % ("ink", "") + "  ".join("%-7s" % n for n in names))
        for nm, ink in zip(ink_names, inks):
            row = "  %-10s %-9s " % (nm, hexs(ink))
            row += "  ".join("%-7.2f" % ratio(ink, s) for s in surf)
            print(row)

    report("dark", dark, dark_inks, strict_mono=True)
    report("light", light, light_inks, strict_mono=False)

    # Dark floor: avoid pure void black (#000000), allow obsidian (#0D0E11 / #141519)
    check(lum(dark[0]) > NEAR_BLACK_L, f"dark canvas L={lum(dark[0]):.4f} <= {NEAR_BLACK_L}")
    check(lum(dark[1]) > NEAR_BLACK_L, f"dark surface L={lum(dark[1]):.4f} <= {NEAR_BLACK_L}")

    # Strict WCAG ink checks for both dark and light
    for tag, surf, inks in (("dark", dark, dark_inks), ("light", light, light_inks)):
        t_ink, sec_ink, faint_ink, focus_ink = inks
        for i, sname in enumerate(names):
            check(ratio(t_ink, surf[i]) >= STRONG, f"{tag} text < {STRONG} on {sname}")
            sec_min = STRONG if i < 3 else AA
            check(ratio(sec_ink, surf[i]) >= sec_min, f"{tag} secondary < {sec_min} on {sname}")
            check(ratio(faint_ink, surf[i]) >= AA, f"{tag} faint < {AA} on {sname}")
            check(ratio(focus_ink, surf[i]) >= FOCUS_MIN, f"{tag} focus < {FOCUS_MIN} on {sname}")

    print("")
    print("// ---- apps/kumo-rune/src/theme.rs " + "-" * 36)
    print("const DARK_SURFACES: [u32; 4] = [%s];" % ", ".join(rust(c) for c in dark))
    print("const DARK_INKS: [u32; 4] = [%s];" % ", ".join(rust(c) for c in dark_inks))
    print("const LIGHT_SURFACES: [u32; 4] = [%s];" % ", ".join(rust(c) for c in light))
    print("const LIGHT_INKS: [u32; 4] = [%s];" % ", ".join(rust(c) for c in light_inks))
    print("")
    if fails:
        print("FAILED: " + "; ".join(fails))
        return 1
    print("all constraints satisfied")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
