#!/usr/bin/env python3
"""Text map of a Rune snapshot, for visual review without an image-capable model.

Downsamples the PNG to a coarse grid and turns each cell into one symbol, so a
design fault that is obvious to a human eye (a black gutter beside a grey page, a
black blob on a header, a missing seam) shows up as a run of symbols. Born from
the 2026-12-10 feedback "the black parts stayed empty; the whole black area should
be the chat screen", where the fault was invisible in numbers but plain in a map.

    python scripts/ui-audit/mapview.py target/ui-snap/chat-dark.png \
        --tree target/ui-snap/chat-tree.json --cols 96 --rows 40

Symbols: .  near-black (canvas)   o  inset (surface 40 % toward canvas)
         :  surface band         ~  chip / kit fill on the surface
         =  raised band          #  bright ink   a  accent   d  danger
         s  success              -  brighter than any step

The check the report quotes: inside the chat column (chat-main, from the tree) a
row must not hold a run of near-black longer than --max-run cells (default 6).
"""

from __future__ import annotations

import argparse
import collections
import json
import sys
from pathlib import Path

try:
    from PIL import Image
except ImportError:  # pragma: no cover
    sys.exit("Pillow is required: python -m pip install pillow")


def srgb_to_lin(v: float) -> float:
    v /= 255.0
    return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4


def lum(c) -> float:
    r, g, b = (srgb_to_lin(x) for x in c[:3])
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def relative_ratio(a, b) -> float:
    la, lb = lum(a), lum(b)
    return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)


THEME_RS = Path("apps/kumo-rune/src/theme.rs")
INSET_DEPTH = 0.40  # theme.rs: inset sits this far below surface toward the canvas


def _ramp(dark: bool):
    """The four surface tones and the inset tone, straight out of theme.rs."""
    import re
    src = THEME_RS.read_text(encoding="utf-8")
    tag = "DARK_SURFACES" if dark else "LIGHT_SURFACES"
    m = re.search(tag + r"\s*:\s*\[[^\]]*\]\s*=\s*\[(.*?)\];", src, re.S)
    if not m:
        return None
    vals = [int(v, 16) for v in re.findall(r"0x[0-9A-Fa-f]{6}", m.group(1))]
    rgb = [((v >> 16) & 255, (v >> 8) & 255, v & 255) for v in vals]
    if len(rgb) < 4:
        return None
    canvas, surface = rgb[0], rgb[1]
    inset = tuple(
        round(255 * (v / 255 + (w / 255 - v / 255) * INSET_DEPTH)) for v, w in zip(surface, canvas))
    return {".": canvas, ":": surface, "=": rgb[2], "-": rgb[3], "o": inset}


def symbol(c, tones) -> str:
    """Hue first (accent/danger/success), then the nearest ramp step by luminance."""
    r, g, b = c
    if max(c) >= 200 and tones and lum(c) > lum(tones[":"]):
        return "#"                       # bright ink
    if b > r + 20 and not (tones and _close(c, tones["."])):
        return "a"                       # accent wash (the user bubble)
    if r > g + 20:
        return "d"
    if g > r + 20:
        return "s"
    if not tones:
        return "." if lum(c) <= 0.012 else "-"
    best, name = 1e9, "-"
    for sym, tone in tones.items():
        d = abs(lum(c) - lum(tone))
        if d < best:
            best, name = d, sym
    # a step is only named when the cell really lands on it (2 % of the luminance)
    return name if best <= 0.02 else "-"


def _close(a, b) -> bool:
    return abs(lum(a) - lum(b)) <= 0.004

def chat_column(tree_path, fallback):
    if not tree_path:
        return fallback
    tree = json.loads(Path(tree_path).read_text(encoding="utf-8"))
    for e in tree["elements"]:
        if e.get("key") == "chat-main":
            x, y, w, h = e["rect"]
            return (x, w, tree.get("scale") or 1.0)
    return fallback


def longest_run(row: str, start_cell: int) -> int:
    best = cur = 0
    for ch in row[start_cell:]:
        if ch == ".":
            cur += 1
            best = max(best, cur)
        else:
            cur = 0
    return best


def main(argv=None) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("png")
    ap.add_argument("--tree", default=None)
    ap.add_argument("--cols", type=int, default=96)
    ap.add_argument("--rows", type=int, default=40)
    ap.add_argument("--chat-left", type=float, default=336.0, help="points, only without --tree")
    ap.add_argument("--max-run", type=int, default=6)
    ap.add_argument("--light", action="store_true", help="use the light appearance ramp")
    args = ap.parse_args(argv)

    tones = _ramp(not args.light)
    im = Image.open(args.png).convert("RGB")
    W, H = im.size
    left_pt, col_w_pt, scale = chat_column(args.tree, (args.chat_left, W / 2.0, 2.0))
    cw, chh = W // args.cols, H // args.rows

    rows = []
    for ry in range(args.rows):
        cells = []
        for rx in range(args.cols):
            crop = im.crop((rx * cw, ry * chh, (rx + 1) * cw, (ry + 1) * chh))
            cells.append(symbol(collections.Counter(crop.getdata()).most_common(1)[0][0], tones))
        rows.append("".join(cells))

    start = max(0, int((left_pt * scale) / cw))
    print("map %s  %dx%d  cols=%d rows=%d  chat column from cell %d" % (
        Path(args.png).name, W, H, args.cols, args.rows, start))
    tone = "near-black (dark canvas)" if not args.light else "light canvas (the stone page)"
    print("legend: . %s  o inset  : surface  = raised  # ink  a accent  d danger  s success  - between steps" % tone)
    worst = 0
    for i, row in enumerate(rows):
        run = longest_run(row, start)
        worst = max(worst, run)
        flag = "  <- run %d" % run if run > args.max_run else ""
        print("%3dpt %s%s" % (int(i * H / args.rows / scale), row, flag))
    print("")
    if args.light:
        print("longest canvas-step run in the chat column: %d cells. The near-black rule" % worst)
        print("belongs to the DARK appearance; in the light appearance the canvas is the")
        print("stone page, so a run of it is the chrome, not a void: verdict n/a.")
        return 0
    print("longest near-black run in the chat column: %d cells (limit %d) -> %s" % (
        worst, args.max_run, "PASS" if worst <= args.max_run else "FAIL"))
    return 0 if worst <= args.max_run else 1


if __name__ == "__main__":
    raise SystemExit(main())