//! SVG path data parser and flattener for avatar body silhouettes.
//!
//! Turns a vendor-gallery `body.path` (100x100 viewBox space) into
//! polyline subpaths `Vec<Vec<Pt>>` so the renderer can project the
//! silhouette itself (see render.rs contour projection) instead of
//! rasterising the flat SVG and turning the whole frame. All absolute
//! and relative commands are supported (`M L H V C S Q T A Z`) with
//! implicit argument repetition; malformed or unsupported data yields
//! `None` so callers fall back to the `fill_svg`/`stroke_svg` path.

use crate::avatar::eyes::Pt;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Curve flatness tolerance in viewBox units for subdivision.
const FLAT_TOL: f64 = 0.15;
/// Recursion cap for curve subdivision (at most 256 leaves per curve).
const MAX_DEPTH: u32 = 8;

type Pt64 = [f64; 2];

fn to64(p: Pt) -> Pt64 {
    [p[0] as f64, p[1] as f64]
}

fn to32(p: Pt64) -> Pt {
    [p[0] as f32, p[1] as f32]
}

fn mid(a: Pt64, b: Pt64) -> Pt64 {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// Append `pt` unless it duplicates the current last point.
fn push_pt(sub: &mut Vec<Pt>, pt: Pt) {
    if sub.last() != Some(&pt) {
        sub.push(pt);
    }
}

/// Move the in-progress subpath into `out`, leaving an empty one behind.
fn finish_sub(out: &mut Vec<Vec<Pt>>, sub: &mut Vec<Pt>) {
    if !sub.is_empty() {
        out.push(core::mem::take(sub));
    }
}

/// After `Z` flushed the subpath, a continuing segment restarts at `cur`.
fn ensure_open(sub: &mut Vec<Pt>, cur: Pt) {
    if sub.is_empty() {
        sub.push(cur);
    }
}

/// Distance from `p` to the chord `a`-`b` (to `a` for a degenerate chord).
fn dist_to_chord(p: Pt64, a: Pt64, b: Pt64) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len < 1e-9 {
        (p[0] - a[0]).hypot(p[1] - a[1])
    } else {
        ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len
    }
}

fn cubic_flat(p0: Pt64, p1: Pt64, p2: Pt64, p3: Pt64) -> bool {
    dist_to_chord(p1, p0, p3) <= FLAT_TOL && dist_to_chord(p2, p0, p3) <= FLAT_TOL
}

fn flatten_cubic_rec(out: &mut Vec<Pt>, p0: Pt64, p1: Pt64, p2: Pt64, p3: Pt64, depth: u32) {
    if depth == 0 || cubic_flat(p0, p1, p2, p3) {
        push_pt(out, to32(p3));
        return;
    }
    let q0 = mid(p0, p1);
    let q1 = mid(p1, p2);
    let q2 = mid(p2, p3);
    let r0 = mid(q0, q1);
    let r1 = mid(q1, q2);
    let m = mid(r0, r1);
    flatten_cubic_rec(out, p0, q0, r0, m, depth - 1);
    flatten_cubic_rec(out, m, r1, q2, p3, depth - 1);
}

/// Flatten a cubic Bezier from `p0` (already the subpath tail) to `p3`.
fn flatten_cubic(out: &mut Vec<Pt>, p0: Pt, p1: Pt, p2: Pt, p3: Pt) {
    flatten_cubic_rec(out, to64(p0), to64(p1), to64(p2), to64(p3), MAX_DEPTH);
}

fn flatten_quad_rec(out: &mut Vec<Pt>, p0: Pt64, p1: Pt64, p2: Pt64, depth: u32) {
    if depth == 0 || dist_to_chord(p1, p0, p2) <= FLAT_TOL {
        push_pt(out, to32(p2));
        return;
    }
    let q0 = mid(p0, p1);
    let q1 = mid(p1, p2);
    let m = mid(q0, q1);
    flatten_quad_rec(out, p0, q0, m, depth - 1);
    flatten_quad_rec(out, m, q1, p2, depth - 1);
}

/// Flatten a quadratic Bezier from `p0` (already the subpath tail) to `p2`.
fn flatten_quad(out: &mut Vec<Pt>, p0: Pt, p1: Pt, p2: Pt) {
    flatten_quad_rec(out, to64(p0), to64(p1), to64(p2), MAX_DEPTH);
}

/// Flatten an elliptical arc (SVG F.6.5 endpoint-to-centre conversion).
/// `rx`/`ry` may differ, the x-axis rotation is applied, and the
/// large-arc/sweep flags select centre and direction. Radii that are
/// too small for the chord are scaled up per spec; a zero radius
/// degenerates to a straight line.
/// Elliptical-arc parameters as parsed from one `A` argument group.
struct ArcSpec {
    rx: f64,
    ry: f64,
    rot_deg: f64,
    large: bool,
    sweep: bool,
}

fn flatten_arc(out: &mut Vec<Pt>, from: Pt, to: Pt, arc: ArcSpec) {
    let ArcSpec {
        rx,
        ry,
        rot_deg,
        large,
        sweep,
    } = arc;
    let (x1, y1) = (from[0] as f64, from[1] as f64);
    let (x2, y2) = (to[0] as f64, to[1] as f64);
    if (x1 - x2).abs() < f64::EPSILON && (y1 - y2).abs() < f64::EPSILON {
        return; // identical endpoints: the arc is omitted per spec
    }
    let mut rx = rx.abs();
    let mut ry = ry.abs();
    if rx < f64::EPSILON || ry < f64::EPSILON {
        push_pt(out, to);
        return;
    }
    let phi = rot_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx = (x1 - x2) / 2.0;
    let dy = (y1 - y2) / 2.0;
    // Step 1: (x1', y1') in the rotated ellipse frame.
    let x1p = cos_phi * dx + sin_phi * dy;
    let y1p = -sin_phi * dx + cos_phi * dy;
    // Step 2: scale radii up when the ellipse cannot reach both ends.
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    // Step 3: centre in the rotated frame. Sign is +1 when the flags
    // differ, -1 when they match (F.6.5.2).
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let sign = if large != sweep { 1.0 } else { -1.0 };
    let coef = sign * (num.max(0.0) / den).sqrt();
    let cxp = coef * rx * y1p / ry;
    let cyp = coef * (-ry * x1p / rx);
    // Step 4: centre back in the user frame.
    let cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) / 2.0;
    // Step 5: start angle and sweep angle (normalised to the flag direction).
    let theta1 = ((y1p - cyp) / ry).atan2((x1p - cxp) / rx);
    let theta2 = ((-y1p - cyp) / ry).atan2((-x1p - cxp) / rx);
    let tau = core::f64::consts::TAU;
    let mut dtheta = (theta2 - theta1).rem_euclid(tau);
    if !sweep {
        dtheta -= tau;
    }
    // Sample at roughly 1.25 viewBox units of arc length per segment.
    let steps = (((dtheta.abs() * rx.max(ry)) / 1.25).ceil() as usize).clamp(2, 72);
    for i in 1..=steps {
        let th = theta1 + dtheta * (i as f64 / steps as f64);
        let ex = rx * th.cos();
        let ey = ry * th.sin();
        push_pt(
            out,
            to32([
                cos_phi * ex - sin_phi * ey + cx,
                sin_phi * ex + cos_phi * ey + cy,
            ]),
        );
    }
    // Land exactly on the endpoint (kills float drift at the seam).
    if let Some(last) = out.last_mut() {
        *last = to;
    } else {
        push_pt(out, to);
    }
}

/// Minimal scanner over path data: separators are whitespace/commas,
/// numbers follow the SVG grammar (sign, fraction, exponent), and arc
/// flags are read as single `0`/`1` characters so packed forms like
/// `A4 4 0 0116 45` parse correctly.
struct Scanner {
    chars: Vec<char>,
    pos: usize,
}

impl Scanner {
    fn new(d: &str) -> Scanner {
        Scanner {
            chars: d.chars().collect(),
            pos: 0,
        }
    }

    fn skip_sep(&mut self) {
        while self.pos < self.chars.len()
            && matches!(self.chars[self.pos], ' ' | '\t' | '\n' | '\r' | ',')
        {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_sep();
        self.chars.get(self.pos).copied()
    }

    fn at_end(&mut self) -> bool {
        self.peek().is_none()
    }

    fn next_cmd(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn number(&mut self) -> Option<f64> {
        self.skip_sep();
        let start = self.pos;
        if matches!(self.chars.get(self.pos), Some('+' | '-')) {
            self.pos += 1;
        }
        let mut digits = 0usize;
        while matches!(self.chars.get(self.pos), Some(c) if c.is_ascii_digit()) {
            self.pos += 1;
            digits += 1;
        }
        if self.chars.get(self.pos) == Some(&'.') {
            self.pos += 1;
            while matches!(self.chars.get(self.pos), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return None;
        }
        // Optional exponent; roll back a bare trailing `e` with no digits.
        if matches!(self.chars.get(self.pos), Some('e' | 'E')) {
            let save = self.pos;
            self.pos += 1;
            if matches!(self.chars.get(self.pos), Some('+' | '-')) {
                self.pos += 1;
            }
            let mut exp_digits = 0usize;
            while matches!(self.chars.get(self.pos), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
                exp_digits += 1;
            }
            if exp_digits == 0 {
                self.pos = save;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let v: f64 = text.parse().ok()?;
        if v.is_finite() {
            Some(v)
        } else {
            None
        }
    }

    fn flag(&mut self) -> Option<bool> {
        self.skip_sep();
        match self.chars.get(self.pos) {
            Some('0') => {
                self.pos += 1;
                Some(false)
            }
            Some('1') => {
                self.pos += 1;
                Some(true)
            }
            _ => None,
        }
    }
}

/// Read one coordinate pair, resolved against `cur` when relative.
fn read_point(sc: &mut Scanner, rel: bool, cur: Pt) -> Option<Pt> {
    let x = sc.number()?;
    let y = sc.number()?;
    if rel {
        Some([(cur[0] as f64 + x) as f32, (cur[1] as f64 + y) as f32])
    } else {
        Some([x as f32, y as f32])
    }
}

/// Parse SVG path data into flattened polyline subpaths (viewBox units).
/// Closed subpaths (`Z`) end with a point equal to their first point.
/// Returns `None` for empty, malformed, unsupported, or non-finite data.
pub fn parse_path(d: &str) -> Option<Vec<Vec<Pt>>> {
    let mut sc = Scanner::new(d);
    let mut out: Vec<Vec<Pt>> = Vec::new();
    let mut sub: Vec<Pt> = Vec::new();
    let mut cur: Pt = [0.0, 0.0];
    let mut start: Pt = [0.0, 0.0];
    let mut started = false;
    let mut cmd: Option<char> = None;
    let mut prev_cubic_ctrl: Option<Pt> = None;
    let mut prev_quad_ctrl: Option<Pt> = None;
    while !sc.at_end() {
        let ch = sc.peek()?;
        if ch.is_ascii_alphabetic() {
            cmd = Some(sc.next_cmd()?);
        } else {
            let c = cmd?; // numbers before any command letter
                          // Implicit repetition; moveto pairs degrade to lineto.
            cmd = Some(match c {
                'M' => 'L',
                'm' => 'l',
                other => other,
            });
        }
        let c = cmd?;
        let rel = c.is_ascii_lowercase();
        match c.to_ascii_uppercase() {
            'M' => {
                let pt = read_point(&mut sc, rel, cur)?;
                finish_sub(&mut out, &mut sub);
                sub.push(pt);
                start = pt;
                cur = pt;
                started = true;
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
            }
            'L' => {
                if !started {
                    return None;
                }
                ensure_open(&mut sub, cur);
                let pt = read_point(&mut sc, rel, cur)?;
                push_pt(&mut sub, pt);
                cur = pt;
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
            }
            'H' => {
                if !started {
                    return None;
                }
                ensure_open(&mut sub, cur);
                let v = sc.number()? as f32;
                let pt = if rel {
                    [cur[0] + v, cur[1]]
                } else {
                    [v, cur[1]]
                };
                push_pt(&mut sub, pt);
                cur = pt;
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
            }
            'V' => {
                if !started {
                    return None;
                }
                ensure_open(&mut sub, cur);
                let v = sc.number()? as f32;
                let pt = if rel {
                    [cur[0], cur[1] + v]
                } else {
                    [cur[0], v]
                };
                push_pt(&mut sub, pt);
                cur = pt;
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
            }
            'C' => {
                if !started {
                    return None;
                }
                ensure_open(&mut sub, cur);
                let c1 = read_point(&mut sc, rel, cur)?;
                let c2 = read_point(&mut sc, rel, cur)?;
                let end = read_point(&mut sc, rel, cur)?;
                flatten_cubic(&mut sub, cur, c1, c2, end);
                prev_cubic_ctrl = Some(c2);
                prev_quad_ctrl = None;
                cur = end;
            }
            'S' => {
                if !started {
                    return None;
                }
                ensure_open(&mut sub, cur);
                let c1 = match prev_cubic_ctrl {
                    Some(p) => [2.0 * cur[0] - p[0], 2.0 * cur[1] - p[1]],
                    None => cur,
                };
                let c2 = read_point(&mut sc, rel, cur)?;
                let end = read_point(&mut sc, rel, cur)?;
                flatten_cubic(&mut sub, cur, c1, c2, end);
                prev_cubic_ctrl = Some(c2);
                prev_quad_ctrl = None;
                cur = end;
            }
            'Q' => {
                if !started {
                    return None;
                }
                ensure_open(&mut sub, cur);
                let ctrl = read_point(&mut sc, rel, cur)?;
                let end = read_point(&mut sc, rel, cur)?;
                flatten_quad(&mut sub, cur, ctrl, end);
                prev_quad_ctrl = Some(ctrl);
                prev_cubic_ctrl = None;
                cur = end;
            }
            'T' => {
                if !started {
                    return None;
                }
                ensure_open(&mut sub, cur);
                let ctrl = match prev_quad_ctrl {
                    Some(p) => [2.0 * cur[0] - p[0], 2.0 * cur[1] - p[1]],
                    None => cur,
                };
                let end = read_point(&mut sc, rel, cur)?;
                flatten_quad(&mut sub, cur, ctrl, end);
                prev_quad_ctrl = Some(ctrl);
                prev_cubic_ctrl = None;
                cur = end;
            }
            'A' => {
                if !started {
                    return None;
                }
                ensure_open(&mut sub, cur);
                let rx = sc.number()?;
                let ry = sc.number()?;
                let rot = sc.number()?;
                let large = sc.flag()?;
                let sweep = sc.flag()?;
                let end = read_point(&mut sc, rel, cur)?;
                flatten_arc(
                    &mut sub,
                    cur,
                    end,
                    ArcSpec {
                        rx,
                        ry,
                        rot_deg: rot,
                        large,
                        sweep,
                    },
                );
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
                cur = end;
            }
            'Z' => {
                if !started {
                    return None;
                }
                if !sub.is_empty() {
                    push_pt(&mut sub, start);
                }
                finish_sub(&mut out, &mut sub);
                cur = start;
                prev_cubic_ctrl = None;
                prev_quad_ctrl = None;
                cmd = None; // Z takes no arguments; a bare number here is invalid
            }
            _ => return None,
        }
    }
    finish_sub(&mut out, &mut sub);
    if out.is_empty() {
        return None;
    }
    if out
        .iter()
        .flatten()
        .any(|p| !p[0].is_finite() || !p[1].is_finite())
    {
        return None;
    }
    Some(out)
}

/// Shared flattened subpaths for one body (see cached_subpaths).
pub(crate) type CachedSubpaths = Arc<Vec<Vec<Pt>>>;

/// Per-body-path parse cache for the render loop: a live avatar that turns
/// used to re-run the full scanner and curve flattening on every frame.
/// Bodies are static definitions, so the flattened subpaths for a given
/// path string never change; misses (including parse failures) are kept so
/// a broken body also pays the parse only once. Bounded by the finite
/// gallery of body definitions.
fn parse_cache() -> &'static Mutex<HashMap<String, Option<CachedSubpaths>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<CachedSubpaths>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

// Actual parses performed through cached_subpaths (cache misses) on this
// thread. Per-thread so tests can assert hit/miss counts deterministically
// while other tests parse on their own threads; the render loop runs on
// one thread, where this is the frame-thread total.
thread_local! {
    static PARSE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many real parses cached_subpaths has run; used by tests to prove
/// repeat frames hit the cache instead of reparsing.
#[cfg(test)]
pub(crate) fn parse_call_count() -> usize {
    PARSE_CALLS.with(|c| c.get())
}

/// Cached parse_path: identical result, shared allocation after the first
/// call for a given path string.
pub fn cached_subpaths(d: &str) -> Option<CachedSubpaths> {
    let mut cache = parse_cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(hit) = cache.get(d) {
        return hit.clone();
    }
    PARSE_CALLS.with(|c| c.set(c.get() + 1));
    let parsed = parse_path(d).map(Arc::new);
    cache.insert(d.to_string(), parsed.clone());
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::definition::{gallery_body, parse_definition_json};

    /// Parse one gallery body from its embedded JSON and check the shared
    /// invariants: subpaths exist, every point is finite and roughly inside
    /// the [0, 100] box, and the first point lands on the first `M`.
    fn gallery_subpaths(json: &str, first_m: Pt) -> Vec<Vec<Pt>> {
        let def = parse_definition_json(json).expect("gallery json parses");
        let subs = parse_path(&def.body_path).expect("body path parses");
        assert!(!subs.is_empty(), "at least one subpath");
        for sub in &subs {
            assert!(!sub.is_empty());
            for p in sub {
                assert!(p[0].is_finite() && p[1].is_finite(), "finite point: {p:?}");
                assert!(
                    p[0] >= -1.0 && p[0] <= 101.0 && p[1] >= -1.0 && p[1] <= 101.0,
                    "point {p:?} roughly inside [0, 100]"
                );
            }
        }
        let first = subs[0][0];
        assert!(
            (first[0] - first_m[0]).abs() < 0.01 && (first[1] - first_m[1]).abs() < 0.01,
            "first point {first:?} near first M {first_m:?}"
        );
        subs
    }

    #[test]
    fn barbell_gallery_parses() {
        // Dense small arcs (A commands) around seven plates.
        let subs = gallery_subpaths(
            include_str!("../../assets/open-bot-avatar/gallery/barbell.json"),
            [12.0, 41.0],
        );
        assert_eq!(subs.len(), 7, "one subpath per plate");
        let total: usize = subs.iter().map(Vec::len).sum();
        assert!(total > 100, "arc flattening emits many points, got {total}");
    }

    #[test]
    fn shield_gallery_parses() {
        // Mixed C and Q curves.
        let subs = gallery_subpaths(
            include_str!("../../assets/open-bot-avatar/gallery/shield.json"),
            [50.0, 14.0],
        );
        assert_eq!(subs.len(), 1);
    }

    #[test]
    fn star_gallery_parses() {
        // L and Q segments, fractional coordinates.
        let subs = gallery_subpaths(
            include_str!("../../assets/open-bot-avatar/gallery/star.json"),
            [53.7, 17.95],
        );
        assert_eq!(subs.len(), 1);
    }

    #[test]
    fn mug_gallery_parses() {
        // Body + handle outline + handle hole (three closed subpaths).
        let subs = gallery_subpaths(
            include_str!("../../assets/open-bot-avatar/gallery/mug.json"),
            [22.0, 20.0],
        );
        assert_eq!(subs.len(), 3);
        for sub in &subs {
            assert_eq!(sub.first(), sub.last(), "each subpath closed by Z");
        }
    }

    #[test]
    fn every_gallery_body_parses() {
        const ALL_BODY_IDS: [&str; 30] = [
            "barbell",
            "blob",
            "book",
            "brain",
            "bull",
            "bunny",
            "camera",
            "capsule",
            "cat",
            "chat",
            "circle",
            "cloud",
            "controller",
            "diamond",
            "drop",
            "egg",
            "ghost",
            "hexagon",
            "lightbulb",
            "magnifier",
            "mug",
            "paint-brush",
            "palette",
            "rocket",
            "shield",
            "sprout",
            "squircle",
            "star",
            "watering-can",
            "witch-hat",
        ];
        for id in ALL_BODY_IDS {
            let def = gallery_body(id).unwrap_or_else(|| panic!("gallery body {id}"));
            let subs = parse_path(&def.body_path)
                .unwrap_or_else(|| panic!("parse {id}: {}", def.body_path));
            assert!(!subs.is_empty(), "{id} has subpaths");
            for p in subs.iter().flatten() {
                assert!(p[0].is_finite() && p[1].is_finite(), "{id} finite: {p:?}");
            }
        }
    }

    #[test]
    fn cached_subpaths_parses_once_per_body() {
        // Unique path string: no other test parses it through the cache.
        let d = "M13 17 L29 17 L29 31 L13 31 Z";
        let first = cached_subpaths(d).expect("unique test path parses");
        let calls_after_first = parse_call_count();
        let second = cached_subpaths(d).expect("still parses");
        assert!(
            Arc::ptr_eq(&first, &second),
            "second call shares the cached allocation"
        );
        assert_eq!(parse_call_count(), calls_after_first, "no reparse on hit");
        assert_eq!(*first, parse_path(d).expect("direct parse agrees"));
    }

    #[test]
    fn relative_hv_and_smooth_quad() {
        // (10,10) -> l/h/v -> (30,20); q bulges down-right, t reflects the
        // control across (40,20) so it bulges up-right; z closes the ring.
        let subs = parse_path("M10 10 l10 0 h10 v10 q5 5 10 0 t10 0 z").expect("parses");
        assert_eq!(subs.len(), 1);
        let sub = &subs[0];
        assert_eq!(sub.first(), Some(&[10.0, 10.0]));
        assert_eq!(sub.last(), Some(&[10.0, 10.0]), "Z returns to the start");
        assert!(sub.contains(&[30.0, 20.0]), "hv endpoint present: {sub:?}");
        assert!(
            sub.iter().any(|p| p[1] > 21.0),
            "q bulges below its chord: {sub:?}"
        );
        assert!(
            sub.iter().any(|p| p[0] > 40.0 && p[1] < 20.0),
            "t reflection bulges above: {sub:?}"
        );
    }

    #[test]
    fn smooth_cubic_reflects_previous_control() {
        let subs = parse_path("M0 0 C10 0 10 10 20 10 S40 20 40 10").expect("parses");
        let sub = &subs[0];
        assert_eq!(sub.last(), Some(&[40.0, 10.0]));
        assert!(
            sub.iter().all(|p| p[0].is_finite() && p[1].is_finite()),
            "finite points: {sub:?}"
        );
        // Reflected control (30, 10) keeps the S tangent horizontal at
        // (20, 10), and the specified control (40, 20) bulges the tail down.
        assert!(
            sub.iter().any(|p| p[0] > 24.0 && p[1] < 10.6),
            "horizontal S start: {sub:?}"
        );
        assert!(
            sub.iter().any(|p| p[1] > 12.0),
            "S bulges toward its control: {sub:?}"
        );
    }

    #[test]
    fn implicit_repeats_and_tight_numbers() {
        // Moveto pairs after the first degrade to lineto.
        let subs = parse_path("M0 0 10 0 10 10").expect("parses");
        assert_eq!(subs, vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]]);
        // Sign and dot start new numbers without separators.
        let subs = parse_path("M10-20L30.5.5").expect("parses");
        assert_eq!(subs, vec![vec![[10.0, -20.0], [30.5, 0.5]]]);
        // Comma separators and exponents.
        let subs = parse_path("M1e1,2.5 4,5").expect("parses");
        assert_eq!(subs[0][0], [10.0, 2.5]);
        assert_eq!(subs[0][1], [4.0, 5.0]);
    }

    #[test]
    fn packed_arc_flags() {
        // "A4 4 0 0116 45": rotation 0, flag 0, flag 1, then (16, 45).
        // The quarter arc bulges north-east of centre (12, 45).
        let subs = parse_path("M12 41A4 4 0 0116 45").expect("parses");
        let sub = &subs[0];
        assert_eq!(sub.last(), Some(&[16.0, 45.0]));
        assert!(
            sub.iter().any(|p| p[0] > 14.5 && p[1] < 42.5),
            "arc bulges toward the corner: {sub:?}"
        );
    }

    #[test]
    fn ellipse_arc_rotation_and_radius_scaling() {
        // rx != ry with x-axis rotation: endpoint lands exactly.
        let subs = parse_path("M10 50 A30 10 30 0 1 90 50").expect("parses");
        let sub = &subs[0];
        assert_eq!(sub.last(), Some(&[90.0, 50.0]));
        assert!(sub.len() > 4);
        // Radii too small for the chord scale up per F.6.5.
        let subs = parse_path("M10 10 A2 2 0 0 1 90 90").expect("parses");
        assert_eq!(subs[0].last(), Some(&[90.0, 90.0]));
        assert!(subs[0].iter().all(|p| p[0].is_finite() && p[1].is_finite()));
    }

    #[test]
    fn invalid_paths_return_none() {
        assert!(parse_path("").is_none());
        assert!(parse_path("L10 10").is_none(), "must start with M");
        assert!(parse_path("M10").is_none(), "dangling coordinate");
        assert!(parse_path("M10 10 X5 5").is_none(), "unknown command");
        assert!(parse_path("M10 10 Z5 5").is_none(), "numbers after Z");
    }
}
