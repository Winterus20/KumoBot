#!/usr/bin/env python3
"""Compute the Kumo Rune surface/ink ramp from WCAG constraints (no guessing).

Solves the four elevation levels (canvas -> surface -> raised -> overlay) so that
every adjacent pair reaches at least MIN_STEP contrast, then solves the three ink
tiers against the surfaces they are actually painted on. Prints the Rust const
block that apps/kumo-rune/src/theme.rs holds (measure.py reads it back out of the
source, so the report cannot drift from the code) plus the full contrast table.

    python scripts/ui-audit/ramp.py            # solve + print
    python scripts/ui-audit/ramp.py --check    # exit 1 when a constraint fails

Why the ramps look like this
----------------------------
WCAG contrast is (Lhi + 0.05) / (Llo + 0.05), so a 1.35 step costs a fixed slice
of the 0.05..1.05 luminance budget: (L + 0.05) has to be multiplied by 1.35 at
every level. Four levels need 1.35**3 = 2.46x, which forces the dark ramp to span
near-black to #505054 and the light ramp to span a mid stone tone to off-white.
A #1A1A1A -> #212121 -> #2A2A2A -> #333333 ramp only reaches 1.08-1.16 and cannot
be fixed by nudging: that is why the levels here are further apart.
"""

from __future__ import annotations

import argparse

MIN_STEP = 1.35   # K1: adjacent surface contrast
AA = 4.5          # WCAG 2.1 AA, normal text (K5)
STRONG = 7.0      # secondary ink target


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


def tinted(v: float, tint) -> tuple:
    return tuple(max(0, min(255, int(round(v + t)))) for t in tint)


def nearest(prev, tint, min_ratio: float, direction: int) -> tuple:
    """Nearest tone from prev (walking direction +1 lighter / -1 darker) that
    reaches min_ratio against prev. Scans one channel value at a time, so the
    result is the smallest step that satisfies the constraint."""
    base = prev[0] - tint[0] - tint[1] / 3.0 - tint[2] / 6.0
    v = base
    for _ in range(256):
        v += direction
        if v < 0 or v > 255:
            raise SystemExit("ramp overflow at " + str(prev))
        cand = tinted(v, tint)
        if ratio(prev, cand) >= min_ratio:
            return cand
    raise SystemExit("no tone within 255 steps of " + str(prev))


def hexs(rgb) -> str:
    return "#%02x%02x%02x" % tuple(int(c) for c in rgb)


def rust(rgb) -> str:
    return "0x%02X%02X%02X" % (int(rgb[0]), int(rgb[1]), int(rgb[2]))


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args(argv)
    fails = []

    # ---- dark: near-black page, graphite tint, elevation grows lighter
    d_tint = (0, 1, 3)
    d_canvas = tinted(7, d_tint)
    d_surface = nearest(d_canvas, d_tint, MIN_STEP, +1)
    d_raised = nearest(d_surface, d_tint, MIN_STEP, +1)
    d_overlay = nearest(d_raised, d_tint, MIN_STEP, +1)
    dark = [d_canvas, d_surface, d_raised, d_overlay]
    # inks: faint must clear 4.5 on the lightest surface that carries it (raised),
    # secondary 7 on that same surface, primary 7 on overlay (the palette card).
    d_text = nearest(d_overlay, d_tint, STRONG, +1)
    d_secondary = nearest(d_raised, d_tint, STRONG, +1)
    d_faint = nearest(d_raised, d_tint, AA, +1)
    d_focus = nearest(d_raised, d_tint, AA, +1)
    dark_inks = [d_text, d_secondary, d_faint, d_focus]

    # ---- light: warm stone, elevation grows lighter; solve downward from the top
    l_tint = (5, 3, -6)
    l_overlay = tinted(247, l_tint)
    l_raised = nearest(l_overlay, l_tint, MIN_STEP, -1)
    l_surface = nearest(l_raised, l_tint, MIN_STEP, -1)
    l_canvas = nearest(l_surface, l_tint, MIN_STEP, -1)
    light = [l_canvas, l_surface, l_raised, l_overlay]
    # dark ink: the worst ground is the darkest one (canvas)
    # (a mid stone canvas tops out near 8:1 for black ink, so text targets 7.2 there)
    l_text = nearest(l_canvas, l_tint, 7.2, -1)
    l_secondary = nearest(l_surface, l_tint, STRONG, -1)
    l_faint = nearest(l_canvas, l_tint, AA, -1)
    l_focus = nearest(l_canvas, l_tint, STRONG, -1)
    light_inks = [l_text, l_secondary, l_faint, l_focus]

    names = ["canvas", "surface", "raised", "overlay"]
    ink_names = ["text", "secondary", "faint", "focus"]

    def report(tag, surf, inks):
        print("")
        print("== " + tag + " ==")
        print("  " + "  ".join("%s=%s" % (n, hexs(c)) for n, c in zip(names, surf)))
        for i in range(3):
            r = ratio(surf[i], surf[i + 1])
            print("  %-24s %s -> %s  %5.3f  %s" % (
                names[i] + " -> " + names[i + 1], hexs(surf[i]), hexs(surf[i + 1]), r,
                "ok" if r >= MIN_STEP else "FAIL"))
            if r < MIN_STEP:
                fails.append(tag + " K1 " + names[i])
        print("  %-10s %-9s " % ("ink", "") + "  ".join("%s" % n for n in names))
        for nm, ink in zip(ink_names, inks):
            row = "  %-10s %-9s " % (nm, hexs(ink))
            row += "  ".join("%.2f" % ratio(ink, s) for s in surf)
            print(row)

    report("dark", dark, dark_inks)
    report("light", light, light_inks)

    def check(cond, msg):
        if not cond:
            fails.append(msg)

    for i in range(3):
        check(ratio(dark[i], dark[i + 1]) >= MIN_STEP, "dark K1 step %d" % i)
        check(ratio(light[i], light[i + 1]) >= MIN_STEP, "light K1 step %d" % i)
    # dark ink usage: faint/secondary on canvas, surface, raised; text everywhere
    for i in range(3):
        check(ratio(d_secondary, dark[i]) >= STRONG, "dark secondary >= 7 on " + names[i])
        check(ratio(d_faint, dark[i]) >= AA, "dark faint >= 4.5 on " + names[i])
        check(ratio(d_text, dark[i]) >= STRONG, "dark text >= 7 on " + names[i])
    check(ratio(d_text, d_overlay) >= STRONG, "dark text >= 7 on overlay")
    check(ratio(d_focus, d_surface) >= 3.0, "dark focus >= 3 on surface (WCAG 1.4.11)")
    # light ink usage
    for i in range(3):
        check(ratio(l_secondary, light[i]) >= AA, "light secondary >= 4.5 on " + names[i])
        check(ratio(l_faint, light[i]) >= AA, "light faint >= 4.5 on " + names[i])
        check(ratio(l_text, light[i]) >= STRONG, "light text >= 7 on " + names[i])
    check(ratio(l_secondary, light[1]) >= STRONG, "light secondary >= 7 on surface")
    check(ratio(l_secondary, light[2]) >= STRONG, "light secondary >= 7 on raised")
    check(ratio(l_focus, light[0]) >= 3.0, "light focus >= 3 on canvas (WCAG 1.4.11)")

    print("")
    print("// ---- paste into apps/kumo-rune/src/theme.rs " + "-" * 28)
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
