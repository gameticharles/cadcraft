//! Lot split (Carlson's Lot Divide, Spatial Manager's split by area): a closed parcel cut into lots of given
//! areas, or into equal parts, by lines on a bearing (sliding side) or swung from a corner (hinge).
//!
//! The area on one side of a cut grows steadily as the cut moves across the parcel (or turns about the corner),
//! so each cut is found by bisection to well under a square millimetre. Lots are drawn as closed polylines on
//! C-LOTS with their name and area; the cuts on C-LOTS-LINE. A rerun on the same parcel replaces its lots.

use cadcraft_doc::{EntityKind, Handle};
use serde_json::{Value, json};

use super::angle;
use super::cogo::angle_param;
use super::out::{self, OutLayer, add_on, xdata};
use super::sample::{P2, lw_points, open_ring, ring_area};
use crate::cmd::{bad, bool_or, f64_or, str_param};
use crate::{Result, Session};

pub const PARAMS: &str = "{parcel: handle of a closed polyline, areas?: [area, …] of the first lots (the rest of the parcel is the last), parts?: n equal lots (2), bearing?: of the cuts (degrees or \"070-12-30\"; default square to the parcel's longest side), hinge?: [e, n] a corner of the parcel the cuts swing from instead, fromEnd?: take the first lot from the other side (false), units?: {h: metres per drawing unit} (areas given and shown in m², ha and acres), names?: first lot's name or number (\"1\"), prefix?: (\"Lot \"), label?: (true), textHeight?, replace?: (true)} → {lots: [{name, area, handle}], cuts: [{from, to, length, bearing}], parcelArea}";

const LAYER: &str = "C-LOTS";
const CUT_LAYER: &str = "C-LOTS-LINE";
/// Square metres in an acre.
const ACRE: f64 = 4_046.856_422_4;

/// The ring clipped to the half-plane where `f(p) <= 0` (Sutherland–Hodgman). The area of the result is exact
/// for any simple ring; a concave ring cut into pieces comes back joined along the cut.
fn clip(ring: &[P2], f: &dyn Fn(P2) -> f64) -> Vec<P2> {
    let n = ring.len();
    let mut out = Vec::with_capacity(n + 4);
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let (fa, fb) = (f(a), f(b));
        if fa <= 0.0 {
            out.push(a);
        }
        if (fa < 0.0 && fb > 0.0) || (fa > 0.0 && fb < 0.0) {
            let t = fa / (fa - fb);
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    out
}

fn area(ring: &[P2]) -> f64 {
    if ring.len() < 3 { 0.0 } else { ring_area(ring).abs() }
}

/// Where the line `f(p) = 0` crosses the ring, ordered along it.
fn crossings(ring: &[P2], f: &dyn Fn(P2) -> f64, along: (f64, f64)) -> Vec<P2> {
    let n = ring.len();
    let mut pts = Vec::new();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let (fa, fb) = (f(a), f(b));
        if fa == 0.0 {
            pts.push(a);
        } else if (fa < 0.0 && fb > 0.0) || (fa > 0.0 && fb < 0.0) {
            let t = fa / (fa - fb);
            pts.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    pts.sort_by(|p, q| (p.0 * along.0 + p.1 * along.1).total_cmp(&(q.0 * along.0 + q.1 * along.1)));
    pts.dedup_by(|p, q| (p.0 - q.0).hypot(p.1 - q.1) < 1e-9);
    pts
}

/// The value of `x` in [lo, hi] where `g(x)` reaches `target` (g increasing), by bisection.
fn solve(g: &dyn Fn(f64) -> f64, target: f64, mut lo: f64, mut hi: f64) -> f64 {
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if g(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= 1e-13 * (1.0 + lo.abs().max(hi.abs())) {
            break;
        }
    }
    0.5 * (lo + hi)
}

/// How the cuts move: a family of half-planes `f_x(p) <= 0` whose area grows with `x` over [lo, hi].
enum Sweep {
    /// Lines square to `normal` at offset x.
    Slide { normal: (f64, f64), along: (f64, f64) },
    /// Lines through `hinge` at bearing x (radians, measured from `start`).
    Hinge { at: P2 },
}

impl Sweep {
    fn side(&self, x: f64) -> impl Fn(P2) -> f64 + '_ {
        move |p: P2| match self {
            Sweep::Slide { normal, .. } => p.0 * normal.0 + p.1 * normal.1 - x,
            // The ray from the hinge at angle x (counter-clockwise from east): its right side is kept.
            Sweep::Hinge { at } => {
                let (dx, dy) = (x.cos(), x.sin());
                -((p.0 - at.0) * dy - (p.1 - at.1) * dx)
            }
        }
    }
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let handle = p.get("parcel").ok_or_else(|| bad("lotsplit", "`parcel` is the handle of a closed polyline"))?;
    let h = handle.as_str().and_then(Handle::parse_hex).or_else(|| handle.as_u64().map(Handle)).ok_or_else(|| bad("lotsplit", "`parcel` is a handle"))?;
    let (ring, closed, z) = {
        let d = s.doc()?;
        let e = d.entity(h).ok_or_else(|| bad("lotsplit", format!("no object {}", h.hex())))?;
        match &e.kind {
            EntityKind::LwPolyline(pl) => {
                let (pts, closed) = lw_points(pl);
                (pts, closed, pl.elevation)
            }
            EntityKind::Polyline3d(pl) => (pl.points.iter().map(|q| (q.x, q.y)).collect(), pl.closed, 0.0),
            _ => return Err(bad("lotsplit", "the parcel is a closed polyline")),
        }
    };
    // An unclosed polyline whose last point is its first counts as closed.
    let ends_meet = ring.len() >= 4 && ring.first().zip(ring.last()).is_some_and(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) < 1e-9);
    let ring = open_ring(ring);
    if !(closed || ends_meet) || ring.len() < 3 {
        return Err(bad("lotsplit", "the parcel is a closed polyline"));
    }
    let total = area(&ring);
    if total <= 0.0 {
        return Err(bad("lotsplit", "the parcel has no area"));
    }
    // Areas as given and shown: m² when the drawing's unit in metres is known.
    let m_per_unit = p.get("units").and_then(|u| u.get("h")).and_then(Value::as_f64).filter(|v| *v > 0.0);
    let to_drawing = m_per_unit.map_or(1.0, |m| 1.0 / (m * m));
    let shown = |a: f64| a / to_drawing;

    // The lots' areas in drawing units: the given ones, then the rest; or equal parts.
    let mut wants: Vec<f64> = match p.get("areas").and_then(Value::as_array) {
        Some(a) => a.iter().filter_map(Value::as_f64).map(|v| v * to_drawing).collect(),
        None => {
            let n = p.get("parts").and_then(Value::as_u64).unwrap_or(2).clamp(2, 1000) as usize;
            vec![total / n as f64; n - 1]
        }
    };
    if wants.iter().any(|a| *a <= 0.0) {
        return Err(bad("lotsplit", "each area is more than nothing"));
    }
    let given: f64 = wants.iter().sum();
    if given >= total * (1.0 - 1e-9) {
        return Err(bad("lotsplit", format!("the lots given ({:.3}) leave nothing of the parcel ({:.3})", shown(given), shown(total))));
    }
    wants.push(total - given);

    // How the cuts run.
    let sweep;
    let (lo, hi);
    let mut cut_bearing = None;
    if let Some(hinge) = p.get("hinge").and_then(Value::as_array) {
        let hp = (hinge.first().and_then(Value::as_f64).unwrap_or(f64::NAN), hinge.get(1).and_then(Value::as_f64).unwrap_or(f64::NAN));
        // The parcel's corner nearest the point given.
        let (i, _) = ring
            .iter()
            .enumerate()
            .map(|(i, q)| (i, (q.0 - hp.0).hypot(q.1 - hp.1)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or_else(|| bad("lotsplit", "`hinge` is [e, n]"))?;
        let at = ring[i];
        let n = ring.len();
        let (next, prev) = (ring[(i + 1) % n], ring[(i + n - 1) % n]);
        // Turn from the side to the next corner to the side to the previous one, through the parcel.
        let a0 = (next.1 - at.1).atan2(next.0 - at.0);
        let a1 = (prev.1 - at.1).atan2(prev.0 - at.0);
        let ccw = ring_area(&ring) > 0.0;
        let mut sweep_to = if ccw { a1 - a0 } else { a0 - a1 };
        while sweep_to <= 0.0 {
            sweep_to += std::f64::consts::TAU;
        }
        if sweep_to >= std::f64::consts::PI - 1e-9 {
            return Err(bad("lotsplit", "the hinge corner turns inward (a reflex corner): swing from another corner"));
        }
        sweep = Sweep::Hinge { at };
        // The area right of the ray grows from nothing to the whole parcel as x turns over [lo, hi]: counter-
        // clockwise from the side to the next corner (a counter-clockwise parcel), or clockwise up to it.
        (lo, hi) = if ccw { (a0, a0 + sweep_to) } else { (a0 - sweep_to, a0) };
    } else {
        // The cuts' bearing: given, or square to the longest side (lots side by side along it).
        let brg = match angle_param(p, "bearing") {
            Some(b) => b,
            None => {
                let n = ring.len();
                let (a, b) = (0..n).map(|i| (ring[i], ring[(i + 1) % n])).max_by(|x, y| (x.0.0 - x.1.0).hypot(x.0.1 - x.1.1).total_cmp(&(y.0.0 - y.1.0).hypot(y.0.1 - y.1.1))).unwrap_or((ring[0], ring[1]));
                angle::norm360(angle::between(a, b) + 90.0)
            }
        };
        cut_bearing = Some(brg);
        let r = brg.to_radians();
        let along = (r.sin(), r.cos());
        let mut normal = (along.1, -along.0);
        if bool_or(p, "fromEnd", false) {
            normal = (-normal.0, -normal.1);
        }
        let ts = ring.iter().map(|q| q.0 * normal.0 + q.1 * normal.1);
        lo = ts.clone().fold(f64::INFINITY, f64::min);
        hi = ts.fold(f64::NEG_INFINITY, f64::max);
        sweep = Sweep::Slide { normal, along };
    }
    let hinge = matches!(sweep, Sweep::Hinge { .. });
    // From the other end: a sliding cut's direction was turned round above; a hinge takes the lots in reverse.
    let reversed = hinge && bool_or(p, "fromEnd", false);
    let order: Vec<f64> = if reversed { wants.iter().rev().copied().collect() } else { wants.clone() };
    // The area kept by the cut at x grows with x.
    let area_to = |x: f64| area(&clip(&ring, &sweep.side(x)));

    // The cuts: where the area before them reaches each running total.
    let mut cuts_x = Vec::new();
    let mut run_total = 0.0;
    for w in &order[..order.len() - 1] {
        run_total += w;
        cuts_x.push(solve(&area_to, run_total, lo, hi));
    }

    if bool_or(p, "replace", true) {
        out::erase_made(s, &format!("lot@{}", h.hex()))?;
    }
    out::ensure_layer(s, &OutLayer::new(LAYER, 3))?;
    out::ensure_layer(s, &OutLayer::new(CUT_LAYER, 1))?;
    let tag = |what: &str| xdata(&format!("lot@{}:{what}", h.hex()), &[]);

    // Each lot: the parcel between the cut before it and the cut after it.
    let mut xs: Vec<Option<f64>> = vec![None];
    xs.extend(cuts_x.iter().map(|x| Some(*x)));
    xs.push(None);
    // Between cut `a` (kept side out) and cut `b` (kept side in).
    let in_strip = |a: Option<f64>, b: Option<f64>| -> Vec<P2> {
        let mut r = ring.clone();
        if let Some(b) = b {
            r = clip(&r, &sweep.side(b));
        }
        if let Some(a) = a {
            let f = sweep.side(a);
            r = clip(&r, &|q| -f(q));
        }
        r
    };
    let span = {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for q in &ring {
            (x0, y0, x1, y1) = (x0.min(q.0), y0.min(q.1), x1.max(q.0), y1.max(q.1));
        }
        (x1 - x0).max(y1 - y0)
    };
    let th = f64_or(p, "textHeight", (span / 60.0).max(1e-3));
    let prefix = str_param(p, "prefix").unwrap_or("Lot ").to_string();
    let first = p.get("names").map(super::attrs::value_text).unwrap_or_else(|| "1".into());
    let name_of = |k: usize| -> String {
        match first.parse::<i64>() {
            Ok(n) => format!("{prefix}{}", n + k as i64),
            // A letter or a name ending in one counts on: A, B, C…
            Err(_) => {
                let mut chars: Vec<char> = first.chars().collect();
                if let Some(c) = chars.last_mut()
                    && c.is_ascii_alphabetic()
                {
                    *c = (*c as u8 + k as u8) as char;
                }
                format!("{prefix}{}", chars.into_iter().collect::<String>())
            }
        }
    };
    let mut pieces: Vec<Vec<P2>> = (0..wants.len()).map(|k| in_strip(xs[k], xs[k + 1])).collect();
    if reversed {
        pieces.reverse();
    }
    let area_text = |a_drawing: f64| match m_per_unit {
        Some(_) => {
            let m2 = shown(a_drawing);
            vec![format!("{m2:.2} m²"), format!("{:.4} ha  {:.3} ac", m2 / 10_000.0, m2 / ACRE)]
        }
        None => vec![format!("{a_drawing:.3}")],
    };
    let label = bool_or(p, "label", true);
    let mut lots = Vec::new();
    for (k, piece) in pieces.iter().enumerate() {
        let a = area(piece);
        let name = name_of(k);
        let hl = add_on(s, LAYER, out::pline(piece, true, z), {
            let t = tag("lot");
            super::attrs::write(&t, &[("NAME".into(), name.clone()), ("AREA".into(), format!("{:.4}", shown(a)))])
        })?;
        if label {
            let c = label_point(piece);
            // Name, then the area a line a unit, stacked about the label point and no wider than the lot.
            let mut lines = vec![(name.clone(), 1.0)];
            lines.extend(area_text(a).into_iter().map(|t| (t, 0.8)));
            let widest = lines.iter().map(|(t, k)| t.chars().count() as f64 * 0.8 * k).fold(0.0, f64::max);
            let h = th.min(run_width(piece, c) * 0.9 / widest.max(1.0));
            let step = h * 1.4;
            let top = c.1 + step * (lines.len() as f64 - 1.0) / 2.0;
            for (i, (t, k)) in lines.into_iter().enumerate() {
                add_on(s, LAYER, out::text((c.0, top - step * i as f64), z, h * k, t, 0.0, false), tag("label"))?;
            }
        }
        lots.push(json!({ "name": name, "area": shown(a), "handle": hl.hex() }));
    }
    // The cuts, drawn across the parcel, with their bearing and length.
    let mut cuts = Vec::new();
    for x in &cuts_x {
        let f = sweep.side(*x);
        let along = match &sweep {
            Sweep::Slide { along, .. } => *along,
            Sweep::Hinge { .. } => (x.cos(), x.sin()),
        };
        let pts = crossings(&ring, &f, along);
        if pts.len() < 2 {
            continue;
        }
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        add_on(s, CUT_LAYER, out::pline(&[a, b], false, z), tag("cut"))?;
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let brg = angle::between(a, b);
        cuts.push(json!({ "from": [a.0, a.1], "to": [b.0, b.1], "length": len * m_per_unit.unwrap_or(1.0), "bearing": brg, "bearingText": angle::bearing(brg, true, 0, "°"), "pieces": pts.len() / 2 }));
    }
    let sum: f64 = lots.iter().filter_map(|l| l["area"].as_f64()).sum();
    s.echo(format!(
        "Lot split: {} lots of {} ({}); {}.",
        lots.len(),
        area_text(total).join("  "),
        lots.iter().map(|l| format!("{} {:.3}", l["name"].as_str().unwrap_or(""), l["area"].as_f64().unwrap_or(0.0))).collect::<Vec<_>>().join(", "),
        match cut_bearing {
            Some(b) => format!("cuts on {}", angle::bearing(b, true, 0, "°")),
            None => "cuts swung from the corner".into(),
        }
    ));
    Ok(json!({ "lots": lots, "cuts": cuts, "parcelArea": shown(total), "sum": sum }))
}

/// Where a lot's label goes: its centroid, or (for a lot whose centroid falls outside it) the middle of its
/// widest row.
/// The width of the figure along the horizontal through `c`: the inside run that holds it.
fn run_width(ring: &[P2], c: P2) -> f64 {
    let n = ring.len();
    let mut xs: Vec<f64> = (0..n)
        .filter_map(|i| {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            ((p.1 <= c.1) != (q.1 <= c.1)).then(|| p.0 + (c.1 - p.1) / (q.1 - p.1) * (q.0 - p.0))
        })
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.chunks(2).filter(|w| w.len() == 2 && w[0] <= c.0 && c.0 <= w[1]).map(|w| w[1] - w[0]).next().unwrap_or(f64::INFINITY)
}

fn label_point(ring: &[P2]) -> P2 {
    let a = ring_area(ring);
    let n = ring.len();
    if a.abs() > 1e-12 {
        let (mut cx, mut cy) = (0.0, 0.0);
        for i in 0..n {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            let c = p.0 * q.1 - q.0 * p.1;
            cx += (p.0 + q.0) * c;
            cy += (p.1 + q.1) * c;
        }
        let c = (cx / (6.0 * a), cy / (6.0 * a));
        if super::sample::inside(c, ring) {
            return c;
        }
        // Across the middle height, the longest inside run.
        let y = ring.iter().map(|q| q.1).sum::<f64>() / n as f64;
        let mut xs: Vec<f64> = (0..n)
            .filter_map(|i| {
                let (p, q) = (ring[i], ring[(i + 1) % n]);
                ((p.1 <= y) != (q.1 <= y)).then(|| p.0 + (y - p.1) / (q.1 - p.1) * (q.0 - p.0))
            })
            .collect();
        xs.sort_by(f64::total_cmp);
        if let Some(w) = xs.chunks(2).filter(|w| w.len() == 2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0]))) {
            return ((w[0] + w[1]) / 2.0, y);
        }
        return c;
    }
    ring.first().copied().unwrap_or((0.0, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parcel(s: &mut Session, pts: &[(f64, f64)]) -> String {
        s.execute("new", &json!({})).unwrap();
        let h = add_on(s, "0", out::pline(pts, true, 0.0), Vec::new()).unwrap();
        h.hex()
    }

    #[test]
    fn equal_parts_square_to_the_long_side() {
        let mut s = Session::new();
        let h = parcel(&mut s, &[(0.0, 0.0), (100.0, 0.0), (100.0, 40.0), (0.0, 40.0)]);
        let r = run(&mut s, &json!({ "parcel": h, "parts": 4 })).unwrap();
        let areas: Vec<f64> = r["lots"].as_array().unwrap().iter().map(|l| l["area"].as_f64().unwrap()).collect();
        assert_eq!(areas.len(), 4);
        assert!(areas.iter().all(|a| (a - 1000.0).abs() < 1e-6), "{areas:?}");
        // Cuts run north–south (square to the 100 m side), each 40 long.
        for c in r["cuts"].as_array().unwrap() {
            assert!((c["length"].as_f64().unwrap() - 40.0).abs() < 1e-6);
            let b = c["bearing"].as_f64().unwrap();
            assert!(b.abs() < 1e-6 || (b - 180.0).abs() < 1e-6 || (b - 360.0).abs() < 1e-6, "{b}");
        }
    }

    #[test]
    fn given_areas_on_a_bearing_in_square_metres_of_a_triangle() {
        let mut s = Session::new();
        // A right triangle in Gold Coast feet; areas in m².
        let ft = 0.304_799_710_181_508_8;
        let h = parcel(&mut s, &[(0.0, 0.0), (300.0, 0.0), (0.0, 300.0)]);
        let total_m2 = 45_000.0 * ft * ft;
        let r = run(&mut s, &json!({ "parcel": h, "areas": [1000.0, 1500.0], "bearing": "000-00-00", "units": { "h": ft } })).unwrap();
        let lots = r["lots"].as_array().unwrap();
        assert!((lots[0]["area"].as_f64().unwrap() - 1000.0).abs() < 1e-6);
        assert!((lots[1]["area"].as_f64().unwrap() - 1500.0).abs() < 1e-6);
        assert!((lots[2]["area"].as_f64().unwrap() - (total_m2 - 2500.0)).abs() < 1e-6);
        assert!((r["sum"].as_f64().unwrap() - total_m2).abs() < 1e-6);
    }

    #[test]
    fn a_hinge_swings_cuts_from_a_corner() {
        let mut s = Session::new();
        let h = parcel(&mut s, &[(0.0, 0.0), (60.0, 0.0), (60.0, 60.0), (0.0, 60.0)]);
        let r = run(&mut s, &json!({ "parcel": h, "parts": 3, "hinge": [0.0, 0.0] })).unwrap();
        let lots = r["lots"].as_array().unwrap();
        assert!(lots.iter().all(|l| (l["area"].as_f64().unwrap() - 1200.0).abs() < 1e-6), "{lots:?}");
        // Every cut starts at the hinge.
        for c in r["cuts"].as_array().unwrap() {
            let f = c["from"].as_array().unwrap();
            let t = c["to"].as_array().unwrap();
            let at0 = |v: &Vec<Value>| v[0].as_f64().unwrap().hypot(v[1].as_f64().unwrap()) < 1e-6;
            assert!(at0(f) || at0(t), "{c}");
        }
    }

    #[test]
    fn from_the_other_end_and_a_rerun_replaces() {
        let mut s = Session::new();
        let h = parcel(&mut s, &[(0.0, 0.0), (100.0, 0.0), (100.0, 40.0), (0.0, 40.0)]);
        let a = run(&mut s, &json!({ "parcel": h, "areas": [800.0], "bearing": 0.0 })).unwrap();
        let b = run(&mut s, &json!({ "parcel": h, "areas": [800.0], "bearing": 0.0, "fromEnd": true })).unwrap();
        let x = |r: &Value| r["cuts"][0]["from"][0].as_f64().unwrap();
        assert!((x(&a) - 20.0).abs() < 1e-6 && (x(&b) - 80.0).abs() < 1e-6, "{} {}", x(&a), x(&b));
        let d = s.doc().unwrap();
        let lots = d.model.iter().filter(|e| out::made_as(&e.common.xdata, &format!("lot@{h}:lot"))).count();
        assert_eq!(lots, 2, "the rerun replaced the first split");
        assert!((b["lots"][0]["area"].as_f64().unwrap() - 800.0).abs() < 1e-6);
    }

    #[test]
    fn too_much_asked_is_refused() {
        let mut s = Session::new();
        let h = parcel(&mut s, &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        assert!(run(&mut s, &json!({ "parcel": h, "areas": [60.0, 50.0] })).is_err());
    }
}
