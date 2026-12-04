//! VOLUMES: cut and fill between the ground and a design, inside a boundary or over the whole surface.
//!
//! The design is a level (or sloped) pad, as Xpress Survey's earthwork report has it (src/survey/topo-3d.ts
//! `computeCutFillVolume`), or a second surface read from other layers (Carlson's and Civil 3D's surface to
//! surface). Either way the depth (ground − design) is made a surface that is flat on each of its triangles: the
//! ground's own triangles against a pad, or both surfaces' triangles overlaid (a triangulation holding every edge
//! of each) against a second surface. Each triangle, cut to the boundary and split where the depth is zero, is an
//! exact prism, so the volumes are exact for the surfaces as triangulated, with no grid. (Xpress Survey splits a
//! triangle that is part cut, part fill in proportion to its corners' depths; this splits it on the zero line.)
//! The daylight line, where the design meets the ground, is the depth surface's zero contour.

use std::collections::HashMap;

use serde_json::{Value, json};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

use super::contours::{tidy, trace};
use super::out::{OutLayer, add_on, ensure_layer, erase_made, mtext, pline, xdata};
use super::sample::{Locator, P2, inside, line_points, open_ring, ring_area};
use super::surface::{self, Station, Tin};
use crate::cmd::{bad, bool_or, f64_or};
use crate::{Result, Session};

pub const PARAMS: &str = "{layers? | handles?: the ground (default: the selection, or the whole drawing), design: one of {datum: level of the pad, grade?: percent (0), fallAzimuth?: degrees the pad falls toward (180, south), pivot?: [x, y] the datum is at (the boundary's or surface's middle)} or {designLayers: [layers] of a second surface}, boundary?: handle of a closed polyline (default: the whole surface), compaction?: fill factor (1), units?: {h: metres per grid unit, v: metres per height unit} (areas and volumes in m², m³; default: drawing units), balance?: also find the pad level where cut = fill × compaction, report?: draw the report (true), at?: [x, y] its top-left (default: left of the surface), textHeight?, daylight?: draw the daylight line (true), replace?: erase the report and daylight lines drawn before (true)} → {planArea, cut, fill, net, adjustedFill, cutArea, fillArea, maxCut, maxFill, balancedDatum?, ...}";

/// The pad: a plane through `datum` at `pivot`, falling `grade` percent toward `fall` (degrees from north).
#[derive(Clone, Copy, Debug)]
pub struct Pad {
    pub datum: f64,
    pub grade: f64,
    pub fall: f64,
    pub pivot: P2,
    /// Grid units over height units: the fall is a distance on the grid, the drop a height.
    pub h_over_v: f64,
}

impl Pad {
    pub fn z(&self, p: P2) -> f64 {
        if self.grade.abs() < 1e-9 {
            return self.datum;
        }
        let a = self.fall.to_radians();
        let along = ((p.0 - self.pivot.0) * a.sin() + (p.1 - self.pivot.1) * a.cos()) * self.h_over_v;
        self.datum - self.grade / 100.0 * along
    }
}

/// The depth surface against a pad: the ground's triangles, each corner's height made its depth.
pub fn depth_to_pad(ground: &Tin, pad: &Pad) -> Tin {
    let [ox, oy] = ground.origin;
    let stations = ground.stations.iter().map(|s| Station { x: s.x, y: s.y, z: s.z - pad.z((s.x + ox, s.y + oy)) }).collect();
    Tin { origin: ground.origin, stations, triangles: ground.triangles.clone(), breaklines: 0 }
}

/// The depth surface between two surfaces: both overlaid (every edge of each kept), each corner's depth the
/// ground's height less the design's there. Only where both surfaces are.
pub fn depth_between(ground: &Tin, design: &Tin) -> Result<Tin> {
    let origin = ground.origin;
    let (ga, da) = (Locator::new(ground), Locator::new(design));
    let mut cdt: ConstrainedDelaunayTriangulation<Station> = ConstrainedDelaunayTriangulation::new();
    let put = |cdt: &mut ConstrainedDelaunayTriangulation<Station>, p: P2| {
        cdt.insert(Station { x: p.0 - origin[0], y: p.1 - origin[1], z: 0.0 }).ok()
    };
    let mut edges = Vec::new();
    for tin in [ground, design] {
        let [tx, ty] = tin.origin;
        let hs: Vec<_> = tin.stations.iter().map(|s| put(&mut cdt, (s.x + tx, s.y + ty))).collect();
        let mut seen = std::collections::HashSet::new();
        for tri in &tin.triangles {
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                if seen.insert((a.min(b), a.max(b)))
                    && let (Some(Some(ha)), Some(Some(hb))) = (hs.get(a), hs.get(b))
                    && ha != hb
                {
                    edges.push((*ha, *hb));
                }
            }
        }
    }
    for (a, b) in edges {
        cdt.add_constraint_and_split(a, b, |at: Point2<f64>| Station { x: at.x, y: at.y, z: 0.0 });
    }
    let world = |s: &Station| (s.x + origin[0], s.y + origin[1]);
    let index: HashMap<_, usize> = cdt.vertices().enumerate().map(|(i, v)| (v.fix(), i)).collect();
    let mut stations: Vec<Station> = cdt.vertices().map(|v| *v.data()).collect();
    let depth: Vec<Option<f64>> = stations.iter().map(|s| Some(ga.z_at(world(s))? - da.z_at(world(s))?)).collect();
    let mut triangles = Vec::new();
    for f in cdt.inner_faces() {
        let tri = f.vertices().map(|v| index.get(&v.fix()).copied().unwrap_or(0));
        if tri.iter().any(|&i| depth[i].is_none()) {
            continue;
        }
        // A triangle across a bay of either surface's edge has its corners on both, its middle off one.
        let c = tri.iter().fold((0.0, 0.0), |acc, &i| (acc.0 + world(&stations[i]).0 / 3.0, acc.1 + world(&stations[i]).1 / 3.0));
        if ga.z_at(c).is_some() && da.z_at(c).is_some() {
            triangles.push(tri);
        }
    }
    for (s, d) in stations.iter_mut().zip(&depth) {
        s.z = d.unwrap_or(0.0);
    }
    if triangles.is_empty() {
        return Err(bad("volumes", "the ground and the design surface do not overlap"));
    }
    Ok(Tin { origin, stations, triangles, breaklines: 0 })
}

/// Keep the part of `poly` where `f` ≥ 0 (`f` linear, so its zero is found exactly on each side).
fn clip(poly: &[(P2, f64)], f: impl Fn(P2, f64) -> f64) -> Vec<(P2, f64)> {
    let n = poly.len();
    let mut out = Vec::with_capacity(n + 2);
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let (fa, fb) = (f(a.0, a.1), f(b.0, b.1));
        if fa >= 0.0 {
            out.push(a);
        }
        if (fa >= 0.0) != (fb >= 0.0) {
            let t = fa / (fa - fb);
            out.push((((a.0).0 + t * ((b.0).0 - (a.0).0), (a.0).1 + t * ((b.0).1 - (a.0).1)), a.1 + t * (b.1 - a.1)));
        }
    }
    out
}

/// Area and integral of the depth over a polygon (each corner with its depth), from a fan.
fn area_and_volume(poly: &[(P2, f64)]) -> (f64, f64) {
    let (mut area, mut vol) = (0.0, 0.0);
    for i in 1..poly.len().saturating_sub(1) {
        let (a, b, c) = (poly[0], poly[i], poly[i + 1]);
        let s = (((b.0).0 - (a.0).0) * ((c.0).1 - (a.0).1) - ((b.0).1 - (a.0).1) * ((c.0).0 - (a.0).0)) / 2.0;
        area += s;
        vol += s * (a.1 + b.1 + c.1) / 3.0;
    }
    (area, vol)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Figures {
    pub plan_area: f64,
    pub cut: f64,
    pub fill: f64,
    pub cut_area: f64,
    pub fill_area: f64,
    pub max_cut: f64,
    pub max_fill: f64,
}

/// Cut and fill of a depth surface, inside `boundary` (local coordinates, counter-clockwise) when given.
pub fn integrate(depth: &Tin, boundary: Option<&[P2]>) -> Figures {
    let mut f = Figures::default();
    let bbox = boundary.map(|b| {
        b.iter().fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.0), a.1.min(p.1), a.2.max(p.0), a.3.max(p.1)))
    });
    for tri in &depth.triangles {
        let ps = tri.map(|i| depth.stations[i]);
        let ccw = (ps[1].x - ps[0].x) * (ps[2].y - ps[0].y) - (ps[1].y - ps[0].y) * (ps[2].x - ps[0].x);
        if ccw.abs() < 1e-14 {
            continue;
        }
        let ps = if ccw > 0.0 { ps } else { [ps[0], ps[2], ps[1]] };
        let poly: Vec<(P2, f64)> = match (boundary, bbox) {
            (Some(b), Some((x0, y0, x1, y1))) => {
                if ps.iter().all(|p| p.x < x0) || ps.iter().all(|p| p.x > x1) || ps.iter().all(|p| p.y < y0) || ps.iter().all(|p| p.y > y1) {
                    continue;
                }
                // The boundary inside the triangle: clipped by its three sides, the depth taken from the triangle.
                let depth_at = |q: P2| {
                    let d = (ps[1].y - ps[2].y) * (ps[0].x - ps[2].x) + (ps[2].x - ps[1].x) * (ps[0].y - ps[2].y);
                    let wa = ((ps[1].y - ps[2].y) * (q.0 - ps[2].x) + (ps[2].x - ps[1].x) * (q.1 - ps[2].y)) / d;
                    let wb = ((ps[2].y - ps[0].y) * (q.0 - ps[2].x) + (ps[0].x - ps[2].x) * (q.1 - ps[2].y)) / d;
                    wa * ps[0].z + wb * ps[1].z + (1.0 - wa - wb) * ps[2].z
                };
                let mut poly: Vec<(P2, f64)> = b.iter().map(|&q| (q, depth_at(q))).collect();
                for k in 0..3 {
                    let (p, q) = (ps[k], ps[(k + 1) % 3]);
                    poly = clip(&poly, |x, _| (q.x - p.x) * (x.1 - p.y) - (q.y - p.y) * (x.0 - p.x));
                    if poly.len() < 3 {
                        break;
                    }
                }
                if poly.len() < 3 {
                    continue;
                }
                poly
            }
            _ => ps.iter().map(|p| ((p.x, p.y), p.z)).collect(),
        };
        let (area, _) = area_and_volume(&poly);
        f.plan_area += area;
        let (cut_area, cut) = area_and_volume(&clip(&poly, |_, d| d));
        let (fill_area, fill) = area_and_volume(&clip(&poly, |_, d| -d));
        f.cut += cut;
        f.fill -= fill;
        f.cut_area += cut_area;
        f.fill_area += fill_area;
        for (_, d) in &poly {
            f.max_cut = f.max_cut.max(*d);
            f.max_fill = f.max_fill.max(-*d);
        }
    }
    f
}

fn units(p: &Value) -> Option<(f64, f64)> {
    let u = p.get("units")?;
    let (h, v) = (u.get("h")?.as_f64()?, u.get("v")?.as_f64()?);
    (h > 0.0 && v > 0.0 && h.is_finite() && v.is_finite()).then_some((h, v))
}

/// Thousands separated, three decimals.
pub fn amount(v: f64) -> String {
    let s = format!("{:.3}", v.abs());
    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{}{grouped}.{frac}", if v < 0.0 { "-" } else { "" })
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let ground = Tin::build(&surface::read_source(s, p)?, p.get("maxEdge").and_then(Value::as_f64))?;
    let [ox, oy] = ground.origin;
    let boundary: Option<Vec<P2>> = match p.get("boundary").filter(|v| !v.is_null()) {
        Some(h) => {
            let (pts, closed) = line_points(s, h, "volumes")?;
            let mut ring = open_ring(pts);
            if !closed && ring.len() < 3 {
                return Err(bad("volumes", "the boundary must be a closed polyline"));
            }
            if ring.len() < 3 {
                return Err(bad("volumes", "the boundary has fewer than 3 corners"));
            }
            if ring_area(&ring) < 0.0 {
                ring.reverse();
            }
            Some(ring)
        }
        None => None,
    };
    let local: Option<Vec<P2>> = boundary.as_ref().map(|b| b.iter().map(|q| (q.0 - ox, q.1 - oy)).collect());
    let (hm, vm) = units(p).unwrap_or((1.0, 1.0));
    let in_metres = units(p).is_some();
    let compaction = f64_or(p, "compaction", 1.0);
    if !(compaction.is_finite() && compaction > 0.0) {
        return Err(bad("volumes", "`compaction` must be a positive factor"));
    }
    let middle = match &boundary {
        Some(b) => b.iter().fold((0.0, 0.0), |a, q| (a.0 + q.0 / b.len() as f64, a.1 + q.1 / b.len() as f64)),
        None => {
            let st = &ground.stations;
            let (x0, x1) = (st.iter().map(|q| q.x).fold(f64::INFINITY, f64::min), st.iter().map(|q| q.x).fold(f64::NEG_INFINITY, f64::max));
            let (y0, y1) = (st.iter().map(|q| q.y).fold(f64::INFINITY, f64::min), st.iter().map(|q| q.y).fold(f64::NEG_INFINITY, f64::max));
            ((x0 + x1) / 2.0 + ox, (y0 + y1) / 2.0 + oy)
        }
    };
    let design_layers = p.get("designLayers").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
    let (depth, pad, design_text) = if design_layers {
        let design = Tin::build(&surface::read_layers(s, p, "designLayers")?, None)?;
        let names: Vec<&str> = p["designLayers"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        (depth_between(&ground, &design)?, None, format!("Design: the surface on {}", names.join(", ")))
    } else {
        let datum = p.get("datum").and_then(Value::as_f64).ok_or_else(|| bad("volumes", "give a pad level (`datum`) or a design surface (`designLayers`)"))?;
        let pivot = p.get("pivot").and_then(crate::cmd::point_value).map_or(middle, |v| (v.x, v.y));
        let pad = Pad { datum, grade: f64_or(p, "grade", 0.0), fall: f64_or(p, "fallAzimuth", 180.0), pivot, h_over_v: hm / vm };
        let text = if pad.grade.abs() < 1e-9 {
            format!("Design: level pad at {datum:.3}")
        } else {
            format!("Design: pad at {datum:.3}, falling {}% toward {:.1}°", pad.grade, pad.fall)
        };
        (depth_to_pad(&ground, &pad), Some(pad), text)
    };
    let f = integrate(&depth, local.as_deref());
    if f.plan_area <= 0.0 {
        return Err(bad("volumes", "the boundary does not cover the surface"));
    }
    let (m2, m3) = (hm * hm, hm * hm * vm);
    let (cut, fill) = (f.cut * m3, f.fill * m3);
    let adjusted = fill * compaction;
    let net = cut - adjusted;
    // The pad level where cut and fill balance: net falls as the pad rises.
    let balanced = match (pad, bool_or(p, "balance", false)) {
        (Some(pad), true) => {
            let st = ground.stats();
            let span = (st.max_z - st.min_z).max(1.0);
            let (mut lo, mut hi) = (st.min_z - span * 0.25, st.max_z + span * 0.25);
            for _ in 0..48 {
                let mid = (lo + hi) / 2.0;
                let g = integrate(&depth_to_pad(&ground, &Pad { datum: mid, ..pad }), local.as_deref());
                let n = (g.cut - g.fill * compaction) * m3;
                if n > 0.0 { lo = mid } else { hi = mid }
            }
            Some((lo + hi) / 2.0)
        }
        _ => None,
    };
    let (area_unit, vol_unit) = if in_metres { ("m²", "m³") } else { ("sq. units", "cu. units") };

    let mut erased = 0;
    if bool_or(p, "replace", true) {
        erased = erase_made(s, "volume")?;
    }
    let mut daylight = 0;
    if bool_or(p, "daylight", true) {
        let layer = OutLayer::new("C-TOPO-DAYL", 6);
        ensure_layer(s, &layer)?;
        for (pts, closed) in trace(&depth, 0.0) {
            let Some(pts) = tidy(&pts, closed) else { continue };
            // Inside the boundary only: a line leaving it is broken there.
            let mut runs: Vec<Vec<P2>> = vec![Vec::new()];
            for q in pts {
                let w = (q.0 + ox, q.1 + oy);
                if boundary.as_ref().is_none_or(|b| inside(w, b)) {
                    if let Some(r) = runs.last_mut() {
                        r.push(w);
                    }
                } else if runs.last().is_some_and(|r| !r.is_empty()) {
                    runs.push(Vec::new());
                }
            }
            for run in runs.into_iter().filter(|r| r.len() >= 2) {
                let ring = closed && boundary.is_none();
                let run = if ring { run[..run.len() - 1].to_vec() } else { run };
                add_on(s, &layer.name, pline(&run, ring, 0.0), xdata("volume:daylight", &[]))?;
                daylight += 1;
            }
        }
    }
    let report = bool_or(p, "report", true);
    if report {
        let layer = OutLayer::new("C-TOPO-VOLS", 7);
        ensure_layer(s, &layer)?;
        // Left of the surface, clear of it (profiles go to its right, sections below it).
        let (x0, x1, y1) = ground.stations.iter().fold((f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |a, q| (a.0.min(q.x + ox), a.1.max(q.x + ox), a.2.max(q.y + oy)));
        let span = (x1 - x0).max(1.0);
        let height = f64_or(p, "textHeight", span / 80.0);
        let mut lines = vec![
            "EARTHWORK VOLUMES".to_string(),
            design_text.clone(),
            format!("Area: {}", if boundary.is_some() { "inside the boundary" } else { "the whole surface" }),
            format!("Plan area: {} {area_unit}", amount(f.plan_area * m2)),
            format!("Cut: {} {vol_unit} over {} {area_unit}", amount(cut), amount(f.cut_area * m2)),
            format!("Fill: {} {vol_unit} over {} {area_unit}", amount(fill), amount(f.fill_area * m2)),
        ];
        if (compaction - 1.0).abs() > 1e-9 {
            lines.push(format!("Fill × {compaction}: {} {vol_unit}", amount(adjusted)));
        }
        lines.push(format!("Net: {} {vol_unit} ({})", amount(net.abs()), if net >= 0.0 { "surplus to remove" } else { "shortfall to bring in" }));
        lines.push(format!("Deepest cut {:.3}, deepest fill {:.3}", f.max_cut, f.max_fill));
        if let Some(b) = balanced {
            lines.push(format!("Balanced pad level: {b:.3}"));
        }
        lines.push("Exact prisms on the triangulated surfaces".to_string());
        let wide = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * height * 0.75;
        let at = p.get("at").and_then(crate::cmd::point_value).map_or((x0 - span * 0.05 - wide, y1), |v| (v.x, v.y));
        add_on(s, &layer.name, mtext(at, height, &lines), xdata("volume:report", &[cut, fill]))?;
    }
    s.echo(format!("Volumes: cut {} {vol_unit}, fill {} {vol_unit}, net {} {vol_unit}.", amount(cut), amount(fill), amount(net)));
    let mut out = json!({
        "planArea": f.plan_area * m2, "cut": cut, "fill": fill, "adjustedFill": adjusted, "net": net, "compaction": compaction,
        "cutArea": f.cut_area * m2, "fillArea": f.fill_area * m2, "maxCut": f.max_cut, "maxFill": f.max_fill,
        "units": if in_metres { "m" } else { "drawing" }, "design": design_text, "daylight": daylight, "erased": erased,
        "triangles": depth.triangles.len(),
    });
    if let Some(b) = balanced {
        out["balancedDatum"] = json!(b);
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::cmd::xpress::surface::Source;

    /// A plane z = 10 + x/10 over a 100 × 100 square of points 10 apart.
    fn slope() -> Tin {
        let mut points = Vec::new();
        for i in 0..=10 {
            for j in 0..=10 {
                points.push([i as f64 * 10.0, j as f64 * 10.0, 10.0 + i as f64]);
            }
        }
        Tin::build(&Source { points, breaklines: Vec::new() }, None).unwrap()
    }

    fn flat(z: f64) -> Pad {
        Pad { datum: z, grade: 0.0, fall: 180.0, pivot: (0.0, 0.0), h_over_v: 1.0 }
    }

    #[test]
    fn a_slope_against_a_level_pad_is_two_wedges() {
        // Ground 10…20 over x 0…100; a pad at 15 cuts the east half (a wedge 50 × 100, 5 deep) and fills the west.
        let f = integrate(&depth_to_pad(&slope(), &flat(15.0)), None);
        assert!((f.plan_area - 10_000.0).abs() < 1e-6);
        assert!((f.cut - 12_500.0).abs() < 1e-6, "{f:?}");
        assert!((f.fill - 12_500.0).abs() < 1e-6);
        assert!((f.cut_area - 5_000.0).abs() < 1e-6);
        assert!((f.max_cut - 5.0).abs() < 1e-9 && (f.max_fill - 5.0).abs() < 1e-9);
    }

    #[test]
    fn a_boundary_takes_only_its_part() {
        // The square x 60…80, y 20…40: all cut, depth 1…3 (mean 2) over 400.
        let b = [(60.0, 20.0), (80.0, 20.0), (80.0, 40.0), (60.0, 40.0)];
        let f = integrate(&depth_to_pad(&slope(), &flat(15.0)), Some(&b));
        assert!((f.plan_area - 400.0).abs() < 1e-6);
        assert!((f.cut - 800.0).abs() < 1e-6, "{f:?}");
        assert!(f.fill.abs() < 1e-9);
        // A boundary not square to the triangles: a triangle (60,20) (80,20) (70,40), area 200, mean x 70 → depth 2.
        let t = [(60.0, 20.0), (80.0, 20.0), (70.0, 40.0)];
        let g = integrate(&depth_to_pad(&slope(), &flat(15.0)), Some(&t));
        assert!((g.plan_area - 200.0).abs() < 1e-6 && (g.cut - 400.0).abs() < 1e-6, "{g:?}");
    }

    #[test]
    fn a_sloped_pad_parallel_to_the_ground_is_a_slab() {
        // The pad falls 10% to the west (270°) from 14 at x = 50: 1 below the ground everywhere.
        let pad = Pad { datum: 14.0, grade: 10.0, fall: 270.0, pivot: (50.0, 50.0), h_over_v: 1.0 };
        let f = integrate(&depth_to_pad(&slope(), &pad), None);
        assert!((f.cut - 10_000.0).abs() < 1e-6 && f.fill.abs() < 1e-9, "{f:?}");
    }

    #[test]
    fn two_surfaces_overlaid_give_the_volume_between_them() {
        // The design: level at 12 over an offset grid (its triangles cross the ground's).
        let mut points = Vec::new();
        for i in 0..=7 {
            for j in 0..=7 {
                points.push([5.0 + i as f64 * 13.0, 3.0 + j as f64 * 13.0, 12.0]);
            }
        }
        let design = Tin::build(&Source { points, breaklines: Vec::new() }, None).unwrap();
        let depth = depth_between(&slope(), &design).unwrap();
        let f = integrate(&depth, None);
        // Over the overlap x 5…96, y 3…94: depth x/10 − 2, cut where x > 20.
        let (x0, x1, h): (f64, f64, f64) = (5.0, 96.0, 91.0);
        let cut = h * ((x1 / 10.0 - 2.0).powi(2) * 5.0);
        let fill = h * ((2.0 - x0 / 10.0).powi(2) * 5.0);
        assert!((f.plan_area - h * (x1 - x0)).abs() < 1e-6, "{f:?}");
        assert!((f.cut - cut).abs() < 1e-6 && (f.fill - fill).abs() < 1e-6, "{f:?} {cut} {fill}");
    }

    #[test]
    fn amounts_are_grouped() {
        assert_eq!(amount(1_234_567.891_2), "1,234,567.891");
        assert_eq!(amount(-12.5), "-12.500");
        assert_eq!(amount(0.0), "0.000");
    }
}
