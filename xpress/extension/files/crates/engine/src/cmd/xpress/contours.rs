//! CONTOURS: contour lines from the drawing's points, as Xpress Survey draws them for a job
//! (src/survey/topo-engine.ts `generateContours`), here inside CAD Studio.
//!
//! Each level is cut through the surface's triangles. A corner exactly at a level is lifted a micrometre above it
//! (simulation of simplicity), so a level never runs along a triangle edge or through a corner and every crossing
//! belongs to one edge; the pieces are joined by the edges they share. Lines are polylines at their elevation on
//! the minor and major contour layers, optionally smoothed (Chaikin corner cutting, which never overshoots), with
//! the major levels labelled along the line. Each carries `XPRESS` xdata: `contour:minor|major` and its elevation.
//! Running it again replaces the contours and labels it drew before (`replace`, on by default).

use std::collections::HashMap;

use cadcraft_doc::{EntityKind, HAlign, Handle, LwPolyline, Text, VAlign};
use cadcraft_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::out::{OutLayer, add_on, ensure_layer, made_as, xdata};
use super::surface::{self, Tin};
use crate::cmd::{bad, bool_or, f64_or, str_param};
use crate::{Result, Session};

pub const PARAMS: &str = "{handles?: objects to read (default: the selection, or the whole drawing when nothing is selected), layers?: [names] to read, interval?: minor interval (default: recommended from the relief), major?: major interval (default: 5 × minor), smooth?: 0 (off)…4 (default 2), labels?: label the major contours (default true), labelHeight?: (default: the site's size / 100, about 3 mm on paper at 1:500 for a 150 m site), labelEvery?: distance between labels along a line (default: 1–5 labels by its length), maxEdge?: longest edge kept at the edge of the site, minorLayer?: (default C-TOPO-MINR), majorLayer?: (default C-TOPO-MAJR), labelLayer?: (default C-TOPO-TEXT), replace?: erase the contours made before (default true)} → {minor, major, levels, contours, labels, erased, minZ, maxZ, handles}";

/// Points of a line closer than this are one point: a corner lifted off a level leaves wiggles (and loops) about a
/// hundred-thousandth of a unit across round it, which are not part of the ground's shape.
const TIDY: f64 = 1e-3;
/// Most levels one run draws.
const MAX_LEVELS: usize = 1000;
/// How far a corner at a level is lifted above it.
const LIFT: f64 = 1e-6;

fn z_at(z: f64, level: f64) -> f64 {
    if (z - level).abs() < LIFT { level + LIFT } else { z }
}

/// Where `level` crosses the edge `a`–`b`, worked from the lower-numbered corner so both triangles of an edge
/// find the same point.
fn crossing(tin: &Tin, a: usize, b: usize, level: f64) -> Option<(f64, f64)> {
    let (lo, hi) = if a < b { (a, b) } else { (b, a) };
    let (p, q) = (tin.stations.get(lo)?, tin.stations.get(hi)?);
    let (z1, z2) = (z_at(p.z, level), z_at(q.z, level));
    if (z1 < level && z2 < level) || (z1 > level && z2 > level) {
        return None;
    }
    let dz = z2 - z1;
    if dz.abs() < 1e-12 {
        return None;
    }
    let t = (level - z1) / dz;
    Some((p.x + t * (q.x - p.x), p.y + t * (q.y - p.y)))
}

type Edge = (usize, usize);

fn edge(a: usize, b: usize) -> Edge {
    if a < b { (a, b) } else { (b, a) }
}

/// The level's lines through the surface, each a list of points and whether it closes on itself.
pub fn trace(tin: &Tin, level: f64) -> Vec<(Vec<(f64, f64)>, bool)> {
    // Each crossed triangle gives one piece between two of its edges.
    let mut pieces: Vec<[(Edge, (f64, f64)); 2]> = Vec::new();
    for tri in &tin.triangles {
        let zs = tri.map(|i| tin.stations[i].z);
        let (lo, hi) = (zs.iter().copied().fold(f64::INFINITY, f64::min), zs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        if level < lo - 2.0 * LIFT || level > hi + 2.0 * LIFT {
            continue;
        }
        let mut found = Vec::with_capacity(3);
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            if let Some(p) = crossing(tin, a, b, level) {
                found.push((edge(a, b), p));
            }
        }
        if let [first, second] = found[..]
            && (first.1.0 - second.1.0).hypot(first.1.1 - second.1.1) > 1e-9
        {
            pieces.push([first, second]);
        }
    }
    let mut by_edge: HashMap<Edge, Vec<usize>> = HashMap::new();
    for (i, piece) in pieces.iter().enumerate() {
        for (e, _) in piece {
            by_edge.entry(*e).or_default().push(i);
        }
    }
    let mut used = vec![false; pieces.len()];
    // The next unused piece across edge `e`, and the edge and point it leaves by.
    let next = |used: &[bool], e: Edge| -> Option<(usize, Edge, (f64, f64))> {
        let i = by_edge.get(&e)?.iter().copied().find(|&i| !used[i])?;
        let [a, b] = pieces[i];
        Some(if a.0 == e { (i, b.0, b.1) } else { (i, a.0, a.1) })
    };
    let mut lines = Vec::new();
    for start in 0..pieces.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let [first, second] = pieces[start];
        let mut forward = vec![first.1, second.1];
        let mut tail = second.0;
        let mut closed = false;
        while let Some((i, e, p)) = next(&used, tail) {
            used[i] = true;
            if e == first.0 {
                closed = true;
                forward.push(first.1);
                break;
            }
            forward.push(p);
            tail = e;
        }
        if !closed {
            let mut head = first.0;
            let mut back = Vec::new();
            while let Some((i, e, p)) = next(&used, head) {
                used[i] = true;
                back.push(p);
                head = e;
            }
            back.reverse();
            back.extend(forward);
            forward = back;
        }
        lines.push((forward, closed));
    }
    lines
}

/// The line without the lift's wiggles: points within [`TIDY`] of the last kept one go (an open line keeps its
/// last point). `None` when nothing of a line is left: a loop round a corner at the level.
pub fn tidy(pts: &[(f64, f64)], closed: bool) -> Option<Vec<(f64, f64)>> {
    let near = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).hypot(p.1 - q.1) < TIDY;
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(pts.len());
    for &p in pts {
        if out.last().is_none_or(|&q| !near(p, q)) {
            out.push(p);
        }
    }
    if !closed && let (Some(&last), Some(end)) = (pts.last(), out.last_mut()) {
        *end = last;
    }
    if closed {
        // The ring's closing point is its first; a last point near it is that point.
        while out.len() > 1 && out.last().is_some_and(|&q| near(q, out[0])) {
            out.pop();
        }
        if out.len() < 3 {
            return None;
        }
        out.push(out[0]);
        return Some(out);
    }
    (out.len() >= 2 && !near(out[0], out[out.len() - 1]) || out.len() >= 3).then_some(out)
}

/// Chaikin corner cutting, `passes` times (1…4), keeping an open line's ends (Xpress Survey's `smoothPolyline`).
pub fn smooth(pts: &[(f64, f64)], closed: bool, passes: u32) -> Vec<(f64, f64)> {
    if passes == 0 || pts.len() < 3 {
        return pts.to_vec();
    }
    let level = passes.clamp(1, 4);
    let cut = match level {
        1 => 0.18,
        4 => 0.28,
        _ => 0.25,
    };
    let keep = 1.0 - cut;
    let limit = if closed { pts.len() - 1 } else { pts.len() };
    let mut clean: Vec<(f64, f64)> = Vec::with_capacity(limit);
    for &p in &pts[..limit] {
        if clean.last().is_none_or(|q: &(f64, f64)| (p.0 - q.0).hypot(p.1 - q.1) > 1e-4) {
            clean.push(p);
        }
    }
    if clean.len() < 3 {
        return pts.to_vec();
    }
    let mix = |p: (f64, f64), q: (f64, f64), w: f64| (w * p.0 + (1.0 - w) * q.0, w * p.1 + (1.0 - w) * q.1);
    let mut line = clean;
    for _ in 0..level {
        let m = line.len();
        let mut out = Vec::with_capacity(2 * m + 2);
        if closed {
            for i in 0..m {
                let (p, q) = (line[i], line[(i + 1) % m]);
                out.push(mix(p, q, keep));
                out.push(mix(p, q, cut));
            }
        } else {
            out.push(line[0]);
            for w in line.windows(2) {
                out.push(mix(w[0], w[1], keep));
                out.push(mix(w[0], w[1], cut));
            }
            out.push(line[m - 1]);
        }
        line = out;
    }
    if closed && let Some(&first) = line.first() {
        line.push(first);
    }
    line
}

/// Label places along a line: every `every` units, centred, or 1–5 by the line's length against the site's span.
/// Each is a point and an angle that reads upright.
fn label_places(pts: &[(f64, f64)], span: f64, every: Option<f64>) -> Vec<((f64, f64), f64)> {
    let mut cum = vec![0.0];
    for w in pts.windows(2) {
        let d = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        cum.push(cum.last().copied().unwrap_or(0.0) + d);
    }
    let total = cum.last().copied().unwrap_or(0.0);
    if pts.len() < 2 || total <= 1e-3 {
        return Vec::new();
    }
    let at = |dist: f64| {
        let i = cum.windows(2).position(|w| w[1] >= dist).unwrap_or(pts.len() - 2);
        let (p, q) = (pts[i], pts[i + 1]);
        let t = ((dist - cum[i]) / (cum[i + 1] - cum[i]).max(1e-9)).clamp(0.0, 1.0);
        let (a, b) = (pts[i.saturating_sub(1)], pts[(i + 2).min(pts.len() - 1)]);
        let (mut dx, mut dy) = (b.0 - a.0, b.1 - a.1);
        if dx == 0.0 && dy == 0.0 {
            (dx, dy) = (q.0 - p.0, q.1 - p.1);
        }
        let mut angle = dy.atan2(dx);
        if angle > std::f64::consts::FRAC_PI_2 {
            angle -= std::f64::consts::PI;
        } else if angle < -std::f64::consts::FRAC_PI_2 {
            angle += std::f64::consts::PI;
        }
        ((p.0 + t * (q.0 - p.0), p.1 + t * (q.1 - p.1)), angle)
    };
    if let Some(step) = every.filter(|s| s.is_finite() && *s > 0.0) {
        if total < step {
            return vec![at(total * 0.5)];
        }
        let count = ((total / step).floor() as usize).clamp(1, 50);
        let start = (total - (count - 1) as f64 * step) * 0.5;
        return (0..count).map(|k| at(start + k as f64 * step)).collect();
    }
    let reference = span.max(10.0);
    let count = if total < reference * 0.45 {
        1
    } else if total < reference * 0.95 {
        2
    } else if total < reference * 1.55 {
        3
    } else {
        ((total / (reference * 0.45)).floor() as usize + 1).min(5)
    };
    (1..=count).map(|k| at(total * k as f64 / (count + 1) as f64)).collect()
}

/// The elevation as a label: no more decimals than the interval has.
pub fn level_text(level: f64, minor: f64) -> String {
    let mut decimals = 0;
    while decimals < 4 && ((minor * 10f64.powi(decimals)).round() - minor * 10f64.powi(decimals)).abs() > 1e-6 {
        decimals += 1;
    }
    format!("{level:.*}", decimals as usize)
}

pub fn run_info(s: &mut Session, p: &Value) -> Result<Value> {
    surface::info(s, p)
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let src = surface::read_source(s, p)?;
    let tin = Tin::build(&src, p.get("maxEdge").and_then(Value::as_f64))?;
    let st = tin.stats();
    let range = st.max_z - st.min_z;
    if range.is_nan() || range <= 1e-6 {
        return Err(bad("contours", "the points are all at one elevation: there is nothing to contour"));
    }
    let (rec_minor, _) = surface::recommend_intervals(range);
    let mut minor = f64_or(p, "interval", rec_minor);
    if !(minor.is_finite() && minor > 0.0) {
        return Err(bad("contours", "`interval` must be a positive distance"));
    }
    minor = minor.max(0.001);
    let major = f64_or(p, "major", minor * 5.0).max(minor);
    let first = (st.min_z / minor).ceil();
    let last = (st.max_z / minor).floor();
    if last < first {
        return Err(bad("contours", format!("no {minor} level between {:.3} and {:.3}: use a smaller interval", st.min_z, st.max_z)));
    }
    if last - first + 1.0 > MAX_LEVELS as f64 {
        return Err(bad("contours", format!("that interval gives more than {MAX_LEVELS} levels: use a larger one")));
    }
    let passes = f64_or(p, "smooth", 2.0).round().clamp(0.0, 4.0) as u32;
    let labels = bool_or(p, "labels", true);
    let span = st.area2d.sqrt().max(1.0);
    let bounds_span = {
        let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for s in &tin.stations {
            (x0, x1, y0, y1) = (x0.min(s.x), x1.max(s.x), y0.min(s.y), y1.max(s.y));
        }
        (x1 - x0).max(y1 - y0).max(span)
    };
    let height = f64_or(p, "labelHeight", bounds_span / 100.0);
    if !(height.is_finite() && height > 0.0) {
        return Err(bad("contours", "`labelHeight` must be a positive size"));
    }
    let every = p.get("labelEvery").and_then(Value::as_f64);
    let minor_layer = OutLayer::new(str_param(p, "minorLayer").unwrap_or("C-TOPO-MINR"), 8);
    let major_layer = OutLayer::new(str_param(p, "majorLayer").unwrap_or("C-TOPO-MAJR"), 30);
    let label_layer = OutLayer::new(str_param(p, "labelLayer").unwrap_or("C-TOPO-TEXT"), 30);

    let mut erased = 0;
    if bool_or(p, "replace", true) {
        let space = s.space();
        let old: Vec<Handle> = s
            .doc()?
            .space(&space)
            .map(|st| st.iter().map(|e| e.handle).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .filter(|&h| s.doc().ok().and_then(|d| d.entity(h)).is_some_and(|e| made_as(&e.common.xdata, "contour")))
            .collect();
        let d = s.doc_mut()?;
        if let Some(store) = d.space_mut(&space) {
            for h in old {
                erased += usize::from(store.remove(h).is_some());
            }
        }
    }
    for layer in [&minor_layer, &major_layer] {
        ensure_layer(s, layer)?;
    }
    if labels {
        ensure_layer(s, &label_layer)?;
    }

    let [ox, oy] = tin.origin;
    let (mut contours, mut label_count, mut levels) = (0usize, 0usize, 0usize);
    let mut handles = Vec::new();
    let mut k = first;
    while k <= last {
        let level = ((k * minor) * 10_000.0).round() / 10_000.0;
        k += 1.0;
        let is_major = ((level / major).round() * major - level).abs() < (minor * 1e-2).max(1e-4);
        let lines = trace(&tin, level);
        if !lines.is_empty() {
            levels += 1;
        }
        for (pts, closed) in lines {
            let Some(pts) = tidy(&pts, closed) else { continue };
            let pts = smooth(&pts, closed, passes);
            let mut vertices: Vec<PolyVertex> = pts.iter().map(|&(x, y)| PolyVertex::new(Vec2::new(x + ox, y + oy))).collect();
            if closed && vertices.len() > 3 {
                vertices.pop();
            }
            let layer = if is_major { &major_layer } else { &minor_layer };
            let kind = EntityKind::LwPolyline(LwPolyline { vertices, closed, const_width: 0.0, elevation: level, plinegen: true });
            let what = if is_major { "contour:major" } else { "contour:minor" };
            handles.push(add_on(s, &layer.name, kind, xdata(what, &[level]))?.hex());
            contours += 1;
            if labels && is_major {
                for ((x, y), angle) in label_places(&pts, bounds_span, every) {
                    let at = Vec3::new(x + ox, y + oy, level);
                    let text = Text {
                        insert: at,
                        align_pt: Some(at),
                        height,
                        value: level_text(level, minor),
                        rotation: angle,
                        width_factor: 1.0,
                        oblique: 0.0,
                        style: "Standard".into(),
                        halign: HAlign::Center,
                        valign: VAlign::Middle,
                    };
                    add_on(s, &label_layer.name, EntityKind::Text(text), xdata("contour:label", &[level]))?;
                    label_count += 1;
                }
            }
        }
    }
    s.echo(format!(
        "Contours: {contours} lines at {levels} levels ({} to {}, every {minor}, major {major}){}.",
        level_text(first * minor, minor),
        level_text(last * minor, minor),
        if erased > 0 { format!(", {erased} earlier contour objects replaced") } else { String::new() }
    ));
    Ok(json!({
        "minor": minor, "major": major, "levels": levels, "contours": contours, "labels": label_count, "erased": erased,
        "minZ": st.min_z, "maxZ": st.max_z, "points": st.points, "triangles": st.triangles, "handles": handles,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::cmd::xpress::surface::Source;

    /// A cone: z = 10 − distance from the middle, on a 21 × 21 grid.
    fn cone() -> Source {
        let mut points = Vec::new();
        for i in 0..21 {
            for j in 0..21 {
                let (x, y) = (i as f64 * 5.0 + 500_000.0, j as f64 * 5.0 + 700_000.0);
                let r = (x - 500_050.0).hypot(y - 700_050.0);
                points.push([x, y, 100.0 - r / 10.0]);
            }
        }
        Source { points, breaklines: Vec::new() }
    }

    #[test]
    fn intervals_follow_xpress_survey() {
        assert_eq!(surface::recommend_intervals(9.0), (0.5, 2.5));
        // The same as src/survey/topo-engine.ts gives for these reliefs.
        assert_eq!(surface::recommend_intervals(4.0), (0.2, 1.0));
        assert_eq!(surface::recommend_intervals(40.0), (2.0, 10.0));
        assert_eq!(surface::recommend_intervals(0.0), (0.25, 1.0));
        assert_eq!(surface::recommend_intervals(0.3), (0.05, 0.25));
        assert_eq!(surface::recommend_intervals(120.0), (5.0, 25.0));
    }

    #[test]
    fn a_cone_gives_closed_rings_about_its_top() {
        let tin = Tin::build(&cone(), None).unwrap();
        // Level 97: radius 30 about the middle (local 50, 50), well inside the grid.
        let lines = trace(&tin, 97.0);
        assert_eq!(lines.len(), 1);
        let (pts, closed) = &lines[0];
        assert!(closed);
        for &(x, y) in pts {
            let r = (x - 50.0).hypot(y - 50.0);
            assert!((r - 30.0).abs() < 1.0, "point {x},{y} is {r} from the top");
        }
    }

    #[test]
    fn a_level_through_corners_is_one_line() {
        // A plane rising east: level 2 passes through a column of grid points.
        let mut points = Vec::new();
        for i in 0..5 {
            for j in 0..5 {
                points.push([i as f64, j as f64, i as f64]);
            }
        }
        let tin = Tin::build(&Source { points, breaklines: Vec::new() }, None).unwrap();
        let lines = trace(&tin, 2.0);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(!lines[0].1);
        assert!(lines[0].0.len() >= 5);
    }

    #[test]
    fn a_peak_at_a_level_leaves_no_loop() {
        // A pyramid whose top is exactly at 10: level 10 only touches it.
        let mut points = vec![[50.0, 50.0, 10.0]];
        for i in 0..=10 {
            for j in 0..=10 {
                let (x, y) = (i as f64 * 10.0, j as f64 * 10.0);
                if (x, y) != (50.0, 50.0) {
                    points.push([x, y, 10.0 - ((x - 50.0).abs().max((y - 50.0).abs())) / 10.0]);
                }
            }
        }
        let tin = Tin::build(&Source { points, breaklines: Vec::new() }, None).unwrap();
        let left: Vec<_> = trace(&tin, 10.0).into_iter().filter_map(|(p, c)| tidy(&p, c)).collect();
        assert!(left.is_empty(), "{left:?}");
        // A level a little lower is one ring.
        assert_eq!(trace(&tin, 9.5).into_iter().filter_map(|(p, c)| tidy(&p, c)).count(), 1);
    }

    #[test]
    fn tidying_takes_the_wiggle_out_of_a_line() {
        let line = [(0.0, 0.0), (5.0, 0.0), (5.000_01, 0.000_01), (5.0, 0.000_02), (10.0, 0.0)];
        assert_eq!(tidy(&line, false).unwrap(), vec![(0.0, 0.0), (5.0, 0.0), (10.0, 0.0)]);
    }

    #[test]
    fn smoothing_keeps_open_ends_and_closes_rings() {
        let open = [(0.0, 0.0), (1.0, 1.0), (2.0, 0.0), (3.0, 1.0)];
        let s = smooth(&open, false, 2);
        assert_eq!(s.first(), Some(&(0.0, 0.0)));
        assert_eq!(s.last(), Some(&(3.0, 1.0)));
        let ring = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)];
        let r = smooth(&ring, true, 3);
        assert_eq!(r.first(), r.last());
        assert!(r.len() > ring.len());
    }

    #[test]
    fn labels_show_the_interval_decimals() {
        assert_eq!(level_text(100.0, 1.0), "100");
        assert_eq!(level_text(100.5, 0.5), "100.5");
        assert_eq!(level_text(100.25, 0.25), "100.25");
    }

    #[test]
    fn breaklines_are_kept_as_edges() {
        let mut src = cone();
        src.breaklines.push(vec![[500_012.5, 700_012.5, 94.0], [500_087.5, 700_087.5, 94.0]]);
        let tin = Tin::build(&src, None).unwrap();
        assert_eq!(tin.breaklines, 1);
    }

    #[test]
    fn contours_are_drawn_on_their_layers_and_replaced() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let pts: Vec<Value> = cone().points.iter().map(|q| json!([q[0], q[1], q[2]])).collect();
        for q in &pts {
            s.execute("point", &json!({ "at": q })).unwrap();
        }
        // POINT takes a 2D point: give the points their heights.
        let space = s.space();
        let hs: Vec<Handle> = s.doc().unwrap().space(&space).unwrap().iter().map(|e| e.handle).collect();
        let src = cone();
        {
            let d = s.doc_mut().unwrap();
            for (h, q) in hs.iter().zip(&src.points) {
                let st = d.space_mut(&space).unwrap();
                let mut e = (**st.get(*h).unwrap()).clone();
                if let EntityKind::Point(p) = &mut e.kind {
                    p.p.z = q[2];
                }
                st.replace(e);
            }
        }
        let r = s.execute("contours", &json!({ "interval": 1.0, "major": 5.0 })).unwrap();
        let n = r["contours"].as_u64().unwrap();
        assert!(n >= 8, "{r}");
        assert!(r["labels"].as_u64().unwrap() >= 1);
        let d = s.doc().unwrap();
        assert!(d.layer("C-TOPO-MAJR").is_some() && d.layer("C-TOPO-MINR").is_some());
        let again = s.execute("contours", &json!({ "interval": 1.0, "major": 5.0 })).unwrap();
        assert_eq!(again["contours"], r["contours"]);
        assert_eq!(again["erased"].as_u64().unwrap(), n + r["labels"].as_u64().unwrap());
        let info = s.execute("surface.info", &json!({})).unwrap();
        assert_eq!(info["points"], 441);
    }
}
