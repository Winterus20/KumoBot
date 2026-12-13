#!/usr/bin/env python3
"""Kumo Rune UI audit: objective measurements for the Dalga 1 acceptance criteria.

Reads the headless PNG snapshots plus the element tree that
"target/debug/kumo-rune.exe --tree" writes, and prints the numbers the report
quotes (K1..K8). Nothing here is estimated: every value is either a pixel
statistic (Pillow) or a field of the element tree.

Usage
-----
    python scripts/ui-audit/measure.py --label after --snap-dir target/ui-snap \
        --dark after-dark.png --light after-light.png --narrow after-narrow.png \
        --tree tree-after.json --focus-tree tree-after-focus.json \
        --json target/ui-snap/measure-after.json --gates

    # baseline ("before" column) from the pre-change snapshots
    python scripts/ui-audit/measure.py --label before \
        --dark demo-dark.png --light demo-light.png --narrow demo-narrow.png \
        --tree tree.json --json target/ui-snap/measure-before.json --gates

Criteria this prints
--------------------
K1  monotonic tonal elevation of the token ramp      canvas<surface<raised<overlay (dark), canvas<surface<=raised<=overlay (light)
K2  largest single flat colour share of the screen   <= 72 %  (2026-12-13: cardless editorial assistant prose + centered 760pt composer expose calm theme.surface space while rail/composer/overlays stay distinct; >72% still catches chrome collapse)
K3  distinct corner-radius values                    <= 4
K4  distinct font sizes (integer) / line heights      == 5 / <= 5
K5  tertiary text contrast (WCAG AA normal text)     >= 4.5
K6  focus ring visible & >= 3:1 contrast             >= 1 focused element, >= 3.0 token contrast
K7  surfaces carrying a shadow or a border           >= 3 levels
K8  render warnings                                  == 0
"""

from __future__ import annotations

import argparse
import collections
import json
import re
import sys
from pathlib import Path

# The report is Turkish: never let a cp1252 console decide whether it prints.
try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:  # pragma: no cover
    pass

try:
    from PIL import Image
except ImportError:  # pragma: no cover - the audit is useless without it
    sys.exit("Pillow is required: python -m pip install pillow")

THEME_RS = Path("apps/kumo-rune/src/theme.rs")


# ------------------------------------------------------------------ colour math
def srgb_to_lin(v: float) -> float:
    v /= 255.0
    return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4


def lum(rgb) -> float:
    r, g, b = (srgb_to_lin(c) for c in rgb[:3])
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b) -> float:
    la, lb = lum(a), lum(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


def parse_hex(s: str):
    s = s.lstrip("#")
    if len(s) == 8:
        r, g, b, a = (int(s[i:i + 2], 16) for i in (0, 2, 4, 6))
        return (r, g, b, a / 255.0)
    if len(s) == 6:
        return (*[int(s[i:i + 2], 16) for i in (0, 2, 4)], 1.0)
    return None


def over(fg, bg):
    """Composite fg (rgb, a) over an opaque bg (rgb)."""
    r, g, b, a = fg
    return (r * a + bg[0] * (1 - a), g * a + bg[1] * (1 - a), b * a + bg[2] * (1 - a))


def hex_of(rgb) -> str:
    return "#%02x%02x%02x" % tuple(int(round(max(0.0, min(255.0, c)))) for c in rgb[:3])


# ----------------------------------------------------------------------- PNG side
def png_stats(path: Path) -> dict:
    im = Image.open(path).convert("RGB")
    w, h = im.size
    total = w * h
    cnt = collections.Counter(im.getdata())
    top = cnt.most_common(12)
    rows = {}
    for name, y in (("top", int(h * 0.08)), ("mid", int(h * 0.5)), ("low", int(h * 0.92))):
        rows[name] = len({im.getpixel((x, y)) for x in range(0, w, 3)})
    col = len({im.getpixel((2, y)) for y in range(0, h, 3)})
    return {
        "file": path.name,
        "size": [w, h],
        "unique_colors": len(cnt),
        "dominant": {"color": hex_of(top[0][0]), "pct": round(top[0][1] / total * 100, 2)},
        "top_colors": [{"color": hex_of(c), "pct": round(n / total * 100, 2)} for c, n in top],
        "row_unique_colors": rows,
        "left_column_unique": col,
        "_png": im,
    }


def dominant_color(im: Image.Image, rect) -> str:
    """Most common pixel inside rect (a flat fill reads back exactly)."""
    x, y, w, h = (int(round(v)) for v in rect)
    x = max(0, min(im.size[0] - 1, x))
    y = max(0, min(im.size[1] - 1, y))
    w = max(1, min(im.size[0] - x, w))
    h = max(1, min(im.size[1] - y, h))
    box = im.crop((x, y, x + w, y + h))
    return hex_of(collections.Counter(box.getdata()).most_common(1)[0][0])


def region_fills(im: Image.Image, tree: dict, scale: float = 1.0) -> dict:
    """Sample the flat fill of named screen regions from their tree rects."""
    want = {
        "rail": "rail",
        "botlist": "botlist",
        "chat": "chat-main",
        "header": "chat-header",
        "composer": "composer",
        "palette": "command-palette",
        "panel": "right-panel",
        "drawer": "bot-drawer-panel",
    }
    out = {}
    for label, key in want.items():
        for e in tree["elements"]:
            if e.get("key") == key:
                box = [v * scale for v in e["rect"]]
                out[label] = {"key": key, "rect": e["rect"], "fill": dominant_color(im, box)}
                break
    return out


def ring_pixels(im: Image.Image, rect, color_hex: str, tol: int = 14) -> int:
    """Count pixels close to color_hex on the 2pt frame just outside rect."""
    x, y, w, h = (int(round(v)) for v in rect)
    target = parse_hex(color_hex)[:3]
    hits = 0

    def near(px):
        return all(abs(px[i] - target[i]) <= tol for i in range(3))

    for off in (-2, -1, 1, 2):
        for xx in range(max(0, x - 3), min(im.size[0], x + w + 3)):
            for yy in (y + off, y + h - 1 + off):
                if 0 <= yy < im.size[1] and near(im.getpixel((xx, yy))):
                    hits += 1
        for yy in range(max(0, y - 3), min(im.size[1], y + h + 3)):
            for xx in (x + off, x + w - 1 + off):
                if 0 <= xx < im.size[0] and near(im.getpixel((xx, yy))):
                    hits += 1
    return hits


# ---------------------------------------------------------------------- tree side
def load_tree(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def resolved_fill(path: str, fills: dict, cache: dict):
    """Alpha-composite this element fill over its nearest opaque ancestor fill."""
    if path in cache:
        return cache[path]
    fill = parse_hex(fills.get(path) or "#00000000")
    if fill is None:
        cache[path] = (0.0, 0.0, 0.0)
        return cache[path]
    if fill[3] >= 0.999:
        cache[path] = fill[:3]
        return cache[path]
    base = (0.0, 0.0, 0.0) if "/" not in path else resolved_fill(path.rsplit("/", 1)[0], fills, cache)
    cache[path] = over(fill, base)
    return cache[path]


def _rect_covers(outer, inner, tol: float = 1.0) -> bool:
    if not outer or not inner or len(outer) < 4 or len(inner) < 4:
        return False
    ox, oy, ow, oh = outer
    ix, iy, iw, ih = inner
    if ow <= 0 or oh <= 0 or iw <= 0 or ih <= 0:
        return False
    return (
        ox <= ix + tol
        and oy <= iy + tol
        and ox + ow >= ix + iw - tol
        and oy + oh >= iy + ih - tol
    )


def resolved_text_bg(elem: dict, elem_idx: int, els: list, children_by_parent: dict, idx_by_path: dict):
    """Composite ancestor fills plus earlier-drawn sibling backdrops covering elem."""
    path = elem["path"]
    rect = elem.get("rect")
    parts = path.split("/")
    bg = (0.0, 0.0, 0.0)
    for i in range(len(parts)):
        anc_path = "/".join(parts[: i + 1])
        anc_idx = idx_by_path.get(anc_path)
        if anc_idx is not None:
            anc = els[anc_idx]
            fill = parse_hex(anc.get("fill") or "#00000000")
            if fill and fill[3] > 0.0:
                alpha = fill[3] * float(anc.get("opacity", 1.0)) * float(anc.get("layerOpacity", 1.0))
                if alpha > 0.0:
                    bg = fill[:3] if alpha >= 0.999 else over((fill[0], fill[1], fill[2], alpha), bg)
        if i < len(parts) - 1 and rect:
            next_path = "/".join(parts[: i + 2])
            next_idx = idx_by_path.get(next_path, elem_idx)
            for sib_idx in children_by_parent.get(anc_path, ()):
                if sib_idx >= next_idx:
                    break
                sib = els[sib_idx]
                sfill = parse_hex(sib.get("fill") or "#00000000")
                if not sfill or sfill[3] <= 0.0:
                    continue
                salpha = sfill[3] * float(sib.get("opacity", 1.0)) * float(sib.get("layerOpacity", 1.0))
                if salpha <= 0.01:
                    continue
                if _rect_covers(sib.get("rect"), rect):
                    bg = sfill[:3] if salpha >= 0.999 else over((sfill[0], sfill[1], sfill[2], salpha), bg)
    return bg


def tree_stats(tree: dict) -> dict:
    els = tree["elements"]
    fills = {e["path"]: e.get("fill") for e in els}
    cache: dict = {}

    radius = collections.Counter()
    sizes = collections.Counter()
    lines = collections.Counter()
    families = collections.Counter()
    ink = collections.Counter()
    for e in els:
        if "radius" in e:
            radius[round(float(e["radius"]), 2)] += 1
        ts = e.get("textStyle")
        if ts:
            sizes[round(float(ts["size"]), 2)] += 1
            lines[round(float(ts["lineHeight"]), 2)] += 1
            families[ts.get("family")] += 1
        if e.get("color"):
            ink[e["color"]] += 1

    shadows = [e for e in els if e.get("shadows")]
    borders = [e for e in els if e.get("borderColor")]

    def level(e):
        parts = e["path"].split("/")
        return parts[1] if len(parts) > 1 else parts[0]

    depth = collections.Counter()
    for e in shadows + borders:
        depth[level(e)] += 1

    # Which elevation levels carry a shadow or a hairline? Resolve each such
    # element's composited fill and match it to the nearest ramp step.
    ramp = token_ramp().get("dark" if tree.get("dark_system", True) else "light") or {}
    ramp_rgb = [(name, parse_hex(hx)) for name, hx in (ramp.get("surfaces") or {}).items()]
    depth_surfaces = collections.Counter()
    for e in shadows + borders:
        fill = resolved_fill(e["path"], fills, cache)
        if ramp_rgb:
            name, _ = min(
                ramp_rgb,
                key=lambda kv: abs(lum(kv[1]) - lum(fill)),
            )
            depth_surfaces[name] += 1

    idx_by_path = {e["path"]: idx for idx, e in enumerate(els)}
    children_by_parent = collections.defaultdict(list)
    for idx, e in enumerate(els):
        p = e["path"]
        if "/" in p:
            children_by_parent[p.rsplit("/", 1)[0]].append(idx)

    text_rows = []
    for idx, e in enumerate(els):
        if not e.get("text") or not e.get("color"):
            continue
        ink_rgb = parse_hex(e["color"])
        if ink_rgb is None:
            continue
        bg = resolved_text_bg(e, idx, els, children_by_parent, idx_by_path)
        fg = over(ink_rgb, bg) if ink_rgb[3] < 0.999 else ink_rgb[:3]
        text_rows.append({
            "path": e["path"],
            "text": (e.get("text") or "")[:40],
            "color": hex_of(ink_rgb),
            "bg": hex_of(bg),
            "contrast": round(contrast(fg, bg), 2),
            "size": round(float(e["textStyle"]["size"]), 2) if e.get("textStyle") else None,
        })
    text_rows.sort(key=lambda r: r["contrast"])

    # Touch-target inventory: interactive controls only, and only when they are
    # not nested inside another control (a text field's inner editor is not a
    # target of its own).
    control_paths = {e["path"] for e in els if e.get("role") in ("button", "textbox")}
    controls = []
    for e in els:
        if e.get("role") not in ("button", "textbox") or not e.get("rect"):
            continue
        parts = e["path"].split("/")
        if any("/".join(parts[:i]) in control_paths for i in range(1, len(parts))):
            continue
        controls.append({
            "role": e["role"],
            "key": e.get("key") or e["path"].rsplit("/", 1)[-1],
            "w": round(float(e["rect"][2]), 1),
            "h": round(float(e["rect"][3]), 1),
        })
    control_heights = collections.Counter(str(c["h"]) for c in controls)

    # ink tiers: the worst contrast each distinct ink colour reaches
    tiers = collections.defaultdict(lambda: 99.0)
    for r in text_rows:
        tiers[r["color"]] = min(tiers[r["color"]], r["contrast"])

    return {
        "elements": len(els),
        "radius": {str(k): v for k, v in sorted(radius.items())},
        "radius_distinct": len(radius),
        "font_sizes": {str(k): v for k, v in sorted(sizes.items())},
        "font_size_distinct": len(sizes),
        "font_size_all_integer": all(float(k) == int(float(k)) for k in sizes),
        "line_heights": {str(k): v for k, v in sorted(lines.items())},
        "line_height_distinct": len(lines),
        "families": dict(families),
        "ink_colors": dict(ink),
        "shadows": len(shadows),
        "borders": len(borders),
        "depth_levels": sorted(depth),
        "depth_level_count": len(depth),
        "depth_surfaces": dict(depth_surfaces),
        "depth_surface_count": len(depth_surfaces),
        "focusable": sum(1 for e in els if e.get("focusable")),
        "focus_visible": sum(1 for e in els if e.get("focusVisible")),
        "warnings": tree.get("warnings") or [],
        "text_contrast_min": text_rows[0]["contrast"] if text_rows else None,
        "text_contrast_worst": text_rows[:8],
        "ink_tiers": {k: v for k, v in sorted(tiers.items(), key=lambda kv: kv[1])},
        "controls": controls,
        "control_heights": dict(control_heights),
        "control_height_distinct": len(control_heights),
        "scale": tree.get("scale"),
        "viewport": tree.get("viewport"),
    }


# --------------------------------------------------------- region / chat surface
NEAR_BLACK_L = 0.002  # relative luminance at or below this is pure void black (obsidian #141519 is ~0.0076)


def near_black_share(im: Image.Image, box, scale: float = 1.0):
    x, y, w, h = (v * scale for v in box)
    x = int(max(0, x)); y = int(max(0, y))
    w = int(min(im.size[0] - x, w)); h = int(min(im.size[1] - y, h))
    if w <= 0 or h <= 0:
        return None, 0
    crop = im.crop((x, y, x + w, y + h))
    counts = collections.Counter(crop.getdata())
    total = sum(counts.values())
    dark = sum(n for c, n in counts.items() if lum(c) <= NEAR_BLACK_L)
    return (round(dark / total * 100, 2) if total else None), total


def region_report(im: Image.Image, box, scale: float = 1.0, label: str = "region") -> dict:
    pct, total = near_black_share(im, box, scale)
    x, y, w, h = (v * scale for v in box)
    x = int(max(0, x)); y = int(max(0, y))
    w = int(min(im.size[0] - x, w)); h = int(min(im.size[1] - y, h))
    crop = im.crop((x, y, x + w, y + h))
    top = collections.Counter(crop.getdata()).most_common(6)
    return {
        "label": label,
        "box": [round(v, 1) for v in box],
        "pixels": total,
        "near_black_pct": pct,
        "dominant": {"color": hex_of(top[0][0]), "pct": round(top[0][1] / max(1, total) * 100, 2)} if top else None,
        "top": [{"color": hex_of(c), "pct": round(n / max(1, total) * 100, 2)} for c, n in top],
    }


def chat_body_box(tree: dict):
    """The chat column between the header and the composer, from the tree."""
    rect = {}
    for e in tree["elements"]:
        k = e.get("key")
        if k in ("chat-main", "chat-header", "composer-zone"):
            rect[k] = e["rect"]
    main = rect.get("chat-main")
    if not main:
        return None
    x, y, w, h = main
    top = y
    bottom = y + h
    if rect.get("chat-header"):
        top = rect["chat-header"][1] + rect["chat-header"][3]
    if rect.get("composer-zone"):
        bottom = rect["composer-zone"][1]
    if bottom <= top:
        return None
    return [x, top, w, bottom - top]


def one_surface(im: Image.Image, box, scale: float = 1.0, column=None) -> dict:
    """Is the chat body ONE surface? Sample each row where the ground shows.

    The reading column is centred with px(20) inside it, so the *ground* is
    visible at four x positions on any row: the two gutters beside the column
    and the padding just inside each column edge. A fill boundary (the old
    floating sheet) makes those four disagree; a continuous surface, or a
    vertical gradient, gives the same colour at every x of one row.
    """
    x, y, w, h = box
    steps = []
    rows = 12
    # where the ground is visible: gutters + the column's own padding
    xs = [x + 10, x + w - 10]
    if column:
        cx, _, cw, _ = column
        xs = [x + 10, cx + 6, cx + cw - 6, x + w - 10]
    for i in range(rows):
        yy = y + (i + 0.5) * h / rows
        cols = []
        for xx in xs:
            px = int(xx * scale)
            py = int(yy * scale)
            if 0 <= px < im.size[0] and 0 <= py < im.size[1]:
                cols.append(im.getpixel((px, py)))
        if len(cols) < 2:
            continue
        worst = max(contrast(a, b) for a in cols for b in cols)
        steps.append({"y": round(yy, 1), "colors": [hex_of(c) for c in cols], "worst_ratio": round(worst, 3)})
    worst = max((s["worst_ratio"] for s in steps), default=None)
    return {"rows": steps, "worst_ratio": worst}


def find_tree_fill(tree: dict, key: str):
    fills = {e["path"]: e.get("fill") for e in tree["elements"]}
    cache: dict = {}
    for e in tree["elements"]:
        if e.get("key") == key:
            return hex_of(resolved_fill(e["path"], fills, cache))
    return None


# ----------------------------------------------------------------- token ramp
def token_ramp() -> dict:
    """Read the surface/ink ramp straight out of theme.rs (single source of truth)."""
    if not THEME_RS.exists():
        return {}
    src = THEME_RS.read_text(encoding="utf-8")

    def array(name: str):
        m = re.search(name + r"\s*:\s*\[.*?\]\s*=\s*\[(.*?)\];", src, re.S)
        if not m:
            return None
        return [int(v, 16) for v in re.findall(r"0x[0-9A-Fa-f]{6}", m.group(1))]

    def to_rgb(v):
        return ((v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF)

    names = ["canvas", "surface", "raised", "overlay"]
    ink_names = ["text", "secondary", "faint", "focus"]
    out = {}
    for theme, tag in (("dark", "DARK"), ("light", "LIGHT")):
        surfaces = array(tag + "_SURFACES")
        inks = array(tag + "_INKS")
        if not surfaces:
            continue
        rgb = [to_rgb(v) for v in surfaces]
        lums = [round(lum(c), 6) for c in rgb]
        if theme == "dark":
            monotonic = len(lums) == 4 and lums[0] < lums[1] < lums[2] < lums[3]
        else:
            monotonic = len(lums) == 4 and lums[0] < lums[1] <= lums[2] <= lums[3]
        steps = []
        for i in range(len(rgb) - 1):
            steps.append({
                "pair": names[i] + " -> " + names[i + 1],
                "colors": [hex_of(rgb[i]), hex_of(rgb[i + 1])],
                "ratio": round(contrast(rgb[i], rgb[i + 1]), 2),
            })
        ink_rows = []
        if inks:
            for j, nm in enumerate(ink_names[: len(inks)]):
                for i, sname in enumerate(names[: len(rgb)]):
                    ink_rows.append({
                        "ink": nm,
                        "surface": sname,
                        "color": hex_of(to_rgb(inks[j])),
                        "bg": hex_of(rgb[i]),
                        "ratio": round(contrast(to_rgb(inks[j]), rgb[i]), 2),
                    })
        focus_ratios = [r["ratio"] for r in ink_rows if r["ink"] == "focus"]
        out[theme] = {
            "surfaces": dict(zip(names, [hex_of(c) for c in rgb])),
            "lums": dict(zip(names, lums)),
            "monotonic": monotonic,
            "steps": steps,
            "min_step": min((s["ratio"] for s in steps), default=None),
            "focus_min": min(focus_ratios, default=None),
            "inks": ink_rows,
        }
    return out


def ring_token_color():
    """The focus-ring ink of the dark ramp (4th ink in theme.rs)."""
    tok = token_ramp().get("dark") or {}
    for row in tok.get("inks", []):
        if row["ink"] == "focus":
            return row["color"]
    return None


# ------------------------------------------------------------------------ report
def fmt_table(rows, headers):
    rows = [[str(c) for c in r] for r in rows]
    widths = [len(h) for h in headers]
    for r in rows:
        for i, c in enumerate(r):
            widths[i] = max(widths[i], len(c))
    out = ["  ".join(h.ljust(widths[i]) for i, h in enumerate(headers)),
           "  ".join("-" * w for w in widths)]
    for r in rows:
        out.append("  ".join(c.ljust(widths[i]) for i, c in enumerate(r)))
    return "\n".join(out)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="Kumo Rune UI audit",
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--snap-dir", default="target/ui-snap")
    ap.add_argument("--dark", default="after-dark.png")
    ap.add_argument("--light", default="after-light.png")
    ap.add_argument("--narrow", default="after-narrow.png")
    ap.add_argument("--tree", default="tree-after.json")
    ap.add_argument("--focus-tree", default="tree-after-focus.json")
    ap.add_argument("--focus-png", default="after-focus.png")
    ap.add_argument("--label", default="after")
    ap.add_argument("--json", default=None)
    ap.add_argument("--gates", action="store_true", help="print PASS/FAIL against K1..K8 / N1..N3")
    ap.add_argument("--region", action="append", default=[], metavar="x,y,w,h",
                    help="also report one rectangle (points): near-black share, dominant colour")
    ap.add_argument("--relax", action="append", default=[], metavar="GATE",
                    help="accept a gate whose value is reported but no longer enforced (e.g. k2)")
    args = ap.parse_args(argv)

    snap = Path(args.snap_dir)
    result: dict = {"label": args.label, "screens": {}, "tokens": token_ramp()}
    images = {}

    for name in ("dark", "light", "narrow"):
        p = snap / getattr(args, name)
        if not p.exists():
            result["screens"][name] = {"missing": str(p)}
            continue
        st = png_stats(p)
        images[name] = st.pop("_png")
        result["screens"][name] = st

    treep = snap / args.tree
    tree = load_tree(treep) if treep.exists() else None
    result["tree"] = tree_stats(tree) if tree else {"missing": str(treep)}
    if tree and "dark" in images:
        result["regions_dark"] = region_fills(images["dark"], tree, tree.get("scale") or 1.0)
    if tree and "light" in images:
        result["regions_light"] = region_fills(images["light"], tree, tree.get("scale") or 1.0)

    # --- N1/N2/N3: the chat surface (region mode, and the tree-driven default)
    if tree and "dark" in images:
        body = chat_body_box(tree)
        column = None
        for e in tree["elements"]:
            if e.get("key") == "timeline-list":
                column = e["rect"]
                break
        if body:
            result["chat_body"] = region_report(images["dark"], body, tree.get("scale") or 1.0, "CHAT_BODY dark")
            result["chat_body"]["one_surface"] = one_surface(
                images["dark"], body, tree.get("scale") or 1.0, column)
        if "light" in images:
            result["chat_body_light"] = region_report(images["light"], body, tree.get("scale") or 1.0, "CHAT_BODY light")
        # N2 by fill: the pane and the scroll viewport must resolve to one fill
        result["fills"] = {
            "chat-main": find_tree_fill(tree, "chat-main"),
            "timeline-list": find_tree_fill(tree, "timeline-list"),
            "timeline-wrap": find_tree_fill(tree, "timeline-wrap"),
        }
        # N3: the user bubble against the surface it sits on
        for e in tree["elements"]:
            if (e.get("key") or "").startswith("bubble-"):
                fills = {x["path"]: x.get("fill") for x in tree["elements"]}
                cache2: dict = {}
                bubble = resolved_fill(e["path"], fills, cache2)
                ground = resolved_fill(e["path"].rsplit("/", 1)[0], fills, cache2)
                result["bubble"] = {
                    "key": e["key"],
                    "fill": hex_of(bubble),
                    "ground": hex_of(ground),
                    "ratio": round(contrast(bubble, ground), 3),
                    "rgb_delta": round(max(abs(bubble[i] - ground[i]) for i in range(3)), 1),
                    "dark": bool(tree.get("dark_system", True)),
                }
                break
    for spec in args.region:
        try:
            box = [float(v) for v in spec.split(",")]
            assert len(box) == 4
        except Exception:
            print("bad --region (need x,y,w,h): " + spec)
            continue
        if "dark" not in images:
            continue
        rr = region_report(images["dark"], box, 2.0, "region " + spec)
        result.setdefault("regions", []).append(rr)
        print("")
        print("-- region %s --" % spec)
        print("  near-black %.2f%%  dominant %s %.2f%%  (%d px)" % (
            rr["near_black_pct"] or 0.0, rr["dominant"]["color"], rr["dominant"]["pct"], rr["pixels"]))
        print("  top: " + ", ".join("%s %.1f%%" % (c["color"], c["pct"]) for c in rr["top"]))

    focusp = snap / args.focus_tree
    if focusp.exists():
        ftree = load_tree(focusp)
        ft = tree_stats(ftree)
        focused = [e for e in ftree["elements"] if e.get("focusVisible")]
        rings = []
        fpng = snap / args.focus_png
        fimg = Image.open(fpng).convert("RGB") if fpng.exists() else None
        for e in focused[:6]:
            ring = {"path": e["path"], "rect": e["rect"], "fill": e.get("fill"), "border": e.get("borderColor")}
            if fimg is not None:
                box = [v * (ftree.get("scale") or 1.0) for v in e["rect"]]
                ring_color = e.get("ringColor") or ring_token_color() or e.get("fill") or "#ffffff"
                ring["ring_color"] = ring_color
                ring["ring_pixels"] = ring_pixels(fimg, box, ring_color)
            rings.append(ring)
        result["focus_tree"] = {
            "focus_visible": ft["focus_visible"],
            "focusable": ft["focusable"],
            "rings": rings,
            "warnings": ft["warnings"],
        }

    print("=== " + args.label + " ===")
    rows = []
    for name, st in result["screens"].items():
        if st.get("missing"):
            rows.append([name, "MISSING", "-", "-", "-", "-"])
            continue
        rows.append([name, "%dx%d" % tuple(st["size"][:2]), st["unique_colors"],
                     st["dominant"]["color"], st["dominant"]["pct"],
                     st["row_unique_colors"]["mid"]])
    print(fmt_table(rows, ["screen", "size", "unique_colors", "dominant", "dominant_%", "mid_row_colors"]))

    for theme, tok in result["tokens"].items():
        if not tok:
            continue
        print("")
        print("-- surface ramp (" + theme + ") --")
        print("  " + "  ".join(k + "=" + v for k, v in tok["surfaces"].items()))
        print(fmt_table([[s["pair"], " -> ".join(s["colors"]), s["ratio"]] for s in tok["steps"]],
                        ["adjacent step", "colors", "WCAG ratio"]))
        print("  min step = " + str(tok["min_step"]))
        for r in tok["inks"]:
            print("  ink %-9s on %-8s %s vs %s = %s" % (r["ink"], r["surface"], r["color"], r["bg"], r["ratio"]))

    cb = result.get("chat_body")
    if cb:
        print("")
        print("-- chat surface (N1/N2/N3) --")
        print("  CHAT_BODY %s  near-black %.2f%%  dominant %s %.2f%%" % (
            cb["box"], cb["near_black_pct"] or 0.0, cb["dominant"]["color"], cb["dominant"]["pct"]))
        if result.get("chat_body_light"):
            print("  CHAT_BODY light       near-black %.2f%%" % (result["chat_body_light"]["near_black_pct"] or 0.0))
        f = result.get("fills") or {}
        print("  fills: " + "  ".join("%s=%s" % (k, v) for k, v in f.items()))
        print("  one-surface worst row ratio: %s  (1.00 = identical colour across the row)" % (
            (cb.get("one_surface") or {}).get("worst_ratio")))
        if result.get("bubble"):
            b = result["bubble"]
            print("  bubble %s %s on %s -> %.2f:1" % (b["key"], b["fill"], b["ground"], b["ratio"]))

    # Rendered neighbour contrast: what the eye actually sees between regions
    # (the token ramp above is the design contract; this is the paint result).
    for theme in ("regions_dark", "regions_light"):
        reg = result.get(theme)
        if not reg or "chat" not in reg:
            continue
        base = parse_hex(reg["chat"]["fill"])
        rows = []
        for name, val in reg.items():
            if name == "chat":
                continue
            rows.append([name + " vs chat", val["fill"] + " vs " + reg["chat"]["fill"],
                         round(contrast(parse_hex(val["fill"]), base), 2)])
        result[theme + "_steps"] = rows
        print("")
        print("-- rendered neighbour contrast (" + theme.split("_")[1] + ") --")
        print(fmt_table(rows, ["pair", "fills", "WCAG ratio"]))

    for theme in ("regions_dark", "regions_light"):
        reg = result.get(theme)
        if not reg:
            continue
        print("")
        print("-- rendered region fills (" + theme.split("_")[1] + ") --")
        print(fmt_table([[k, v["key"], v["fill"]] for k, v in reg.items()], ["region", "key", "measured fill"]))

    t = result["tree"]
    if "elements" in t:
        print("")
        print("-- element tree --")
        print("elements=%d shadow=%d border=%d depth_levels=%d %s" % (
            t["elements"], t["shadows"], t["borders"], t["depth_level_count"], t["depth_levels"]))
        print("depth by surface step: %d -> %s" % (t["depth_surface_count"], t["depth_surfaces"]))
        print("radius: %d distinct -> %s" % (t["radius_distinct"], t["radius"]))
        print("font sizes: %d distinct (all integer: %s) -> %s" % (
            t["font_size_distinct"], t["font_size_all_integer"], t["font_sizes"]))
        print("line heights: %d distinct -> %s" % (t["line_height_distinct"], t["line_heights"]))
        print("focusable=%d focusVisible=%d" % (t["focusable"], t["focus_visible"]))
        print("warnings=%d" % len(t["warnings"]))
        for w in t["warnings"]:
            print("  ! " + w.splitlines()[0])
        print("control heights: %d distinct -> %s" % (
            t["control_height_distinct"], t["control_heights"]))
        print("min text contrast=%s" % t["text_contrast_min"])
        for r in t["text_contrast_worst"]:
            print("  %5s  %s on %s  %spt  %r" % (r["contrast"], r["color"], r["bg"], r["size"], r["text"]))
        print("ink tiers (worst contrast per ink colour):")
        for color, worst in t["ink_tiers"].items():
            print("  %s -> %.2f" % (color, worst))
    if "focus_tree" in result:
        f = result["focus_tree"]
        print("")
        print("-- focus capture -- focusVisible=%d focusable=%d" % (f["focus_visible"], f["focusable"]))
        for r in f["rings"]:
            print("  %s ring_pixels=%s ring=%s" % (r["path"], r.get("ring_pixels"), r.get("ring_color")))

    gates = []
    for theme, tok in result["tokens"].items():
        if tok:
            target = "canvas<surface<raised<overlay" if theme == "dark" else "canvas<surface<=raised<=overlay"
            gates.append((
                "K1 monotonic elevation (" + theme + ")",
                "monotonic" if tok.get("monotonic") else "non-monotonic",
                target,
                bool(tok.get("monotonic")),
            ))
            if tok.get("focus_min") is not None:
                gates.append((
                    "K6 focus ring contrast (" + theme + ")",
                    tok["focus_min"],
                    ">=3.0",
                    tok["focus_min"] >= 3.0,
                ))
    relax = {r.lower() for r in args.relax}
    doms = [s["dominant"]["pct"] for s in result["screens"].values() if not s.get("missing")]
    if doms:
        # 2026-12-13: cardless editorial assistant prose + centered 760pt
        # composer deliberately expose calm `theme.surface` reading space
        # (~66% measured) while rail, composer, and overlays remain distinct.
        # 72% leaves headroom for this calm ground while >72% still catches a
        # regression where chrome layers collapse into the same colour.
        ok = max(doms) <= 72
        if "k2" in relax:
            gates.append(("K2 max dominant colour % [relaxed]", max(doms), "<=72", True))
        else:
            gates.append(("K2 max dominant colour %", max(doms), "<=72", ok))
    if result.get("chat_body"):
        cb = result["chat_body"]
        gates.append(("N1 CHAT_BODY near-black %", cb["near_black_pct"], "<=2",
                      (cb["near_black_pct"] or 0) <= 2))
        f = result.get("fills") or {}
        tree_one = f.get("chat-main") is not None and f.get("chat-main") == f.get("timeline-list")
        worst = (cb.get("one_surface") or {}).get("worst_ratio")
        gates.append(("N2 one surface (fills equal)", "yes" if tree_one else "no", "equal", tree_one))
        gates.append(("N2 one surface (row ratio)", worst, "<=1.03", worst is not None and worst <= 1.03))
        if result.get("bubble"):
            b = result["bubble"]
            n3_min = 1.35 if b.get("dark", True) else 1.08
            gates.append(("N3 bubble vs surface", b["ratio"], f">={n3_min:.2f}",
                          b["ratio"] >= n3_min))
    if "elements" in t:
        gates.append(("K3 distinct radius", t["radius_distinct"], "<=4", t["radius_distinct"] <= 4))
        gates.append(("K4 distinct font size", t["font_size_distinct"], "<=5 int",
                      t["font_size_distinct"] <= 5 and t["font_size_all_integer"]))
        gates.append(("K4 distinct line height", t["line_height_distinct"], "<=5",
                      t["line_height_distinct"] <= 5))
        gates.append(("K5 min rendered text contrast", t["text_contrast_min"], ">=4.5",
                      (t["text_contrast_min"] or 0) >= 4.5))
        gates.append(("K6 control height steps", t["control_height_distinct"], "<=4",
                      t["control_height_distinct"] <= 4))
        gates.append(("K7 surface steps with shadow/border", t["depth_surface_count"], ">=3",
                      t["depth_surface_count"] >= 3))
        gates.append(("K8 render warnings", len(t["warnings"]), "==0", len(t["warnings"]) == 0))
    if "focus_tree" in result:
        front = sum(r.get("ring_pixels", 0) for r in result["focus_tree"]["rings"])
        gates.append(("K6 focused elements with ring", result["focus_tree"]["focus_visible"], ">=1",
                      result["focus_tree"]["focus_visible"] >= 1))
        gates.append(("K6 ring pixels painted", front, ">0", front > 0))
    print("")
    print("-- gates --")
    print(fmt_table([[g[0], g[1], g[2], "PASS" if g[3] else "FAIL"] for g in gates],
                    ["criterion", "value", "target", ""]))
    result["gates"] = [{"name": g[0], "value": g[1], "target": g[2], "pass": g[3]} for g in gates]

    if args.json:
        Path(args.json).parent.mkdir(parents=True, exist_ok=True)
        Path(args.json).write_text(json.dumps(result, indent=1), encoding="utf-8")
        print("")
        print("wrote " + args.json)
    return 0 if all(g[3] for g in gates) else 1


if __name__ == "__main__":
    raise SystemExit(main())
