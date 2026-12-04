//! Coordinate geometry as a surveyor works it at the drawing (Carlson's COGO): bearings are whole-circle grid
//! bearings from grid north, and distances are horizontal in the drawing's unit.
//!
//! - INVERSE: the bearing and distance between points, picked one after another as a chain (ΔE, ΔN, ΔZ, slope
//!   distance and grade too), with the chain's length and a closed figure's area; legs labelled if asked.
//! - SIDESHOT: a point at a bearing and distance from an occupied point, drawn as a point with the line to it.
//!   On the command line it keeps asking from the same point, and Move occupies the last point set (a traverse).
//! - COGOINTERSECT: the points where two bearings, a bearing and a distance, or two distances from two known
//!   points meet.
//! - XPRESS.PICKPOINT: a point picked on the canvas for the Xpress Survey panel's fields.

use std::sync::Mutex;

use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::angle::{self, ahead, between};
use super::out::{OutLayer, add_on, ensure_layer, pline, xdata};
use super::traverse::leg_labels;
use crate::cmd::{bad, bool_or, f64_or, point_value, str_param};
use crate::prompt::{Accept, Input, Interactive, Prompt, Step};
use crate::{Result, Session};

pub const INVERSE_PARAMS: &str = "{points: [[e, n, z?], …] (two or more), close?: back to the first, with the area (false), label?: write the bearing and distance on each leg (false), textHeight?} → {legs: [{bearing, bearingText, distance, dE, dN, dZ, slope, grade}], length, area}";
pub const SIDESHOT_PARAMS: &str = "{from: [e, n, z?], bearing: degrees or \"070-12-30\" | \"N45-30E\", distance, dz?: rise to the new point, name?: written beside it, line?: draw the line from the occupied point (true), dotted?: read a bare decimal as DDD.MMSS} → {e, n, z}";
pub const INTERSECT_PARAMS: &str = "{a: [e, n], b: [e, n], bearingA? | distanceA?, bearingB? | distanceB? (one of each), near?: [e, n] keep the solution nearest it, draw?: (true), dotted?} → {points: [[e, n], …]}";

/// Labels on legs: the text height when none is given (a share of the leg's length).
fn label_height(p: &Value, length: f64) -> f64 {
    f64_or(p, "textHeight", (length / 25.0).clamp(0.1, 5.0))
}

fn point3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    let x = a.first()?.as_f64()?;
    let y = a.get(1)?.as_f64()?;
    let z = a.get(2).and_then(Value::as_f64).unwrap_or(f64::NAN);
    Some([x, y, z])
}

/// One leg between two points.
pub fn leg(a: [f64; 3], b: [f64; 3]) -> Value {
    let (de, dn) = (b[0] - a[0], b[1] - a[1]);
    let d = de.hypot(dn);
    let dz = b[2] - a[2];
    let brg = between((a[0], a[1]), (b[0], b[1]));
    json!({
        "bearing": brg,
        "bearingText": angle::bearing(brg, true, 0, "°"),
        "distance": d,
        "dE": de,
        "dN": dn,
        "dZ": dz.is_finite().then_some(dz),
        "slope": dz.is_finite().then(|| d.hypot(dz)),
        "grade": (dz.is_finite() && d > 0.0).then(|| dz / d * 100.0),
    })
}

fn leg_line(a: [f64; 3], b: [f64; 3]) -> String {
    let (de, dn) = (b[0] - a[0], b[1] - a[1]);
    let d = de.hypot(dn);
    let mut out = format!("{}  {:.3}   dE {de:+.3}  dN {dn:+.3}", angle::bearing(between((a[0], a[1]), (b[0], b[1])), true, 0, "°"), d);
    let dz = b[2] - a[2];
    if dz.is_finite() {
        out.push_str(&format!("  dZ {dz:+.3}  slope {:.3}", d.hypot(dz)));
        if d > 0.0 {
            out.push_str(&format!("  grade {:+.2}%", dz / d * 100.0));
        }
    }
    out
}

fn ring_area(pts: &[[f64; 3]]) -> f64 {
    let n = pts.len();
    ((0..n).map(|i| pts[i][0] * pts[(i + 1) % n][1] - pts[(i + 1) % n][0] * pts[i][1]).sum::<f64>() / 2.0).abs()
}

fn label_leg(s: &mut Session, a: [f64; 3], b: [f64; 3], height: f64) -> Result<()> {
    let layer = OutLayer::new("C-COGO-TEXT", 7);
    ensure_layer(s, &layer)?;
    let (pa, pb) = ((a[0], a[1]), (b[0], b[1]));
    let d = (pb.0 - pa.0).hypot(pb.1 - pa.1);
    for k in leg_labels(pa, pb, height, angle::bearing(between(pa, pb), true, 0, "%%d"), format!("{d:.2}")) {
        add_on(s, &layer.name, k, xdata("cogo:label", &[]))?;
    }
    Ok(())
}

pub fn run_inverse(s: &mut Session, p: &Value) -> Result<Value> {
    let pts: Vec<[f64; 3]> = p
        .get("points")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(point3).collect())
        .ok_or_else(|| bad("inverse", "`points` is a list of [e, n] or [e, n, z]"))?;
    if pts.len() < 2 {
        return Err(bad("inverse", "give two points or more"));
    }
    let close = bool_or(p, "close", false) && pts.len() >= 3;
    let mut chain = pts.clone();
    if close {
        chain.push(pts[0]);
    }
    let legs: Vec<Value> = chain.windows(2).map(|w| leg(w[0], w[1])).collect();
    let length: f64 = chain.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    for w in chain.windows(2) {
        s.echo(leg_line(w[0], w[1]));
    }
    let area = close.then(|| ring_area(&pts));
    s.echo(match area {
        Some(a) => format!("Perimeter {length:.3}, area {a:.3}"),
        None => format!("Length {length:.3}"),
    });
    if bool_or(p, "label", false) {
        for w in chain.windows(2) {
            let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            label_leg(s, w[0], w[1], label_height(p, d))?;
        }
    }
    Ok(json!({ "legs": legs, "length": length, "area": area }))
}

/// INVERSE on the command line: a chain of picked points.
#[derive(Default)]
pub struct InverseM {
    pts: Vec<[f64; 3]>,
    label: bool,
}

impl InverseM {
    fn finish(&mut self, s: &mut Session, close: bool) -> Step {
        if self.pts.len() >= 2 {
            let length: f64 = self.pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
            if close && self.pts.len() >= 3 {
                let (a, b) = (self.pts[self.pts.len() - 1], self.pts[0]);
                s.echo(leg_line(a, b));
                if self.label {
                    let _ = label_leg(s, a, b, (length / self.pts.len() as f64 / 25.0).clamp(0.1, 5.0));
                }
                let all = length + (b[0] - a[0]).hypot(b[1] - a[1]);
                s.echo(format!("Perimeter {all:.3}, area {:.3}", ring_area(&self.pts)));
            } else {
                s.echo(format!("Length {length:.3} over {} legs", self.pts.len() - 1));
            }
        }
        Step::Done
    }
}

impl Interactive for InverseM {
    fn name(&self) -> &'static str {
        "INVERSE"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let label = if self.label { "Label off" } else { "Label" };
        match self.pts.last() {
            None => Prompt::new("Specify first point", Accept::POINT).kw(&[label]),
            Some(l) if self.pts.len() < 3 => Prompt::new("Specify next point", Accept::POINT).kw(&[label, "Undo"]).base(Vec2::new(l[0], l[1])),
            Some(l) => Prompt::new("Specify next point", Accept::POINT).kw(&[label, "Close", "Undo"]).base(Vec2::new(l[0], l[1])),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Point(q) => {
                let here = [q.x, q.y, crate::cmd::inquiry::z_at(s, q)];
                if let Some(&last) = self.pts.last() {
                    s.echo(leg_line(last, here));
                    if self.label {
                        let d = (here[0] - last[0]).hypot(here[1] - last[1]);
                        label_leg(s, last, here, (d / 25.0).clamp(0.1, 5.0))?;
                    }
                } else {
                    s.echo(format!("E {:.3}  N {:.3}  Z {:.3}", here[0], here[1], here[2]));
                }
                self.pts.push(here);
                Ok(Step::Continue)
            }
            Input::Keyword(k) | Input::Text(k) => {
                let k = k.to_ascii_lowercase();
                if k.starts_with("label") {
                    self.label = !k.ends_with("off");
                } else if k.starts_with('c') {
                    return Ok(self.finish(s, true));
                } else if k.starts_with('u') {
                    self.pts.pop();
                }
                Ok(Step::Continue)
            }
            Input::Enter => Ok(self.finish(s, false)),
            Input::Cancel => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<cadcraft_doc::EntityKind> {
        self.pts.last().map_or_else(Vec::new, |l| vec![pline(&[(l[0], l[1]), (cursor.x, cursor.y)], false, 0.0)])
    }
    fn live_value(&self, _s: &Session, cursor: Vec2) -> Option<String> {
        let l = self.pts.last()?;
        let (a, b) = ((l[0], l[1]), (cursor.x, cursor.y));
        Some(format!("{}  {:.3}", angle::bearing(between(a, b), true, 0, "°"), (b.0 - a.0).hypot(b.1 - a.1)))
    }
}

/// A point set by COGO: a point object (with its name beside it), the line to it from where it was set from.
fn set_point(s: &mut Session, from: [f64; 3], at: [f64; 3], name: Option<&str>, line: bool) -> Result<()> {
    let (pts, lines, text) = (OutLayer::new("C-COGO-PNTS", 2), OutLayer::new("C-COGO-LINE", 3), OutLayer::new("C-COGO-TEXT", 7));
    ensure_layer(s, &pts)?;
    let z = if at[2].is_finite() { at[2] } else { 0.0 };
    // A point with a height is a survey point (read into surfaces); one without is construction only.
    let what = if at[2].is_finite() { "pt:cogo" } else { "cogo:point" };
    let kind = cadcraft_doc::EntityKind::Point(cadcraft_doc::Point { p: cadcraft_geom::Vec3::new(at[0], at[1], z), angle: 0.0 });
    add_on(s, &pts.name, kind, xdata(what, &[]))?;
    if line {
        ensure_layer(s, &lines)?;
        add_on(s, &lines.name, pline(&[(from[0], from[1]), (at[0], at[1])], false, 0.0), xdata("cogo:line", &[]))?;
    }
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        ensure_layer(s, &text)?;
        let d = (at[0] - from[0]).hypot(at[1] - from[1]);
        let h = (d / 40.0).clamp(0.1, 5.0);
        add_on(s, &text.name, super::out::text((at[0] + h * 0.6, at[1] + h * 0.6), z, h, name.to_string(), 0.0, true), xdata("cogo:name", &[]))?;
    }
    Ok(())
}

pub(super) fn angle_param(p: &Value, key: &str) -> Option<f64> {
    match p.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(t) => angle::parse(t, bool_or(p, "dotted", false)),
        _ => None,
    }
}

pub fn run_sideshot(s: &mut Session, p: &Value) -> Result<Value> {
    let from = p.get("from").and_then(point3).ok_or_else(|| bad("sideshot", "`from` is the occupied point [e, n] or [e, n, z]"))?;
    let brg = angle_param(p, "bearing").ok_or_else(|| bad("sideshot", "`bearing` is missing or not a bearing"))?;
    let d = f64_or(p, "distance", f64::NAN);
    if !(d.is_finite() && d >= 0.0) {
        return Err(bad("sideshot", "`distance` must be a distance"));
    }
    let (e, n) = ahead((from[0], from[1]), brg, d);
    let dz = f64_or(p, "dz", f64::NAN);
    let base = if from[2].is_finite() { from[2] } else { 0.0 };
    let z = if dz.is_finite() { base + dz } else { f64::NAN };
    set_point(s, from, [e, n, z], str_param(p, "name"), bool_or(p, "line", true))?;
    s.echo(format!("{} {:.3} → E {e:.3}  N {n:.3}", angle::bearing(brg, true, 0, "°"), d));
    Ok(json!({ "e": e, "n": n, "z": z.is_finite().then_some(z) }))
}

/// SIDESHOT on the command line.
#[derive(Default)]
pub struct SideshotM {
    from: Option<[f64; 3]>,
    bearing: Option<f64>,
    last: Option<[f64; 3]>,
    count: usize,
}

impl Interactive for SideshotM {
    fn name(&self) -> &'static str {
        "SIDESHOT"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match (self.from, self.bearing) {
            (None, _) => Prompt::new("Specify occupied point", Accept::POINT),
            (Some(f), None) => {
                let kw: &[&str] = if self.last.is_some() { &["Move", "Occupy"] } else { &["Occupy"] };
                Prompt::new("Enter bearing (070-12-30, 070°12'30\", N45-30E)", Accept::TEXT).kw(kw).base(Vec2::new(f[0], f[1]))
            }
            (Some(f), Some(_)) => Prompt::new("Enter horizontal distance", Accept::TEXT).base(Vec2::new(f[0], f[1])),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match (self.from, self.bearing, i) {
            (_, _, Input::Cancel) => Ok(Step::Cancel),
            (None, _, Input::Point(q)) => {
                self.from = Some([q.x, q.y, crate::cmd::inquiry::z_at(s, q)]);
                Ok(Step::Continue)
            }
            (Some(_), None, Input::Enter) | (None, _, Input::Enter) => {
                if self.count > 0 {
                    s.echo(format!("{} points set.", self.count));
                }
                Ok(Step::Done)
            }
            (Some(_), None, Input::Keyword(k) | Input::Text(k)) => {
                let lower = k.trim().to_ascii_lowercase();
                if lower == "move" || lower == "m" {
                    self.from = self.last;
                } else if lower == "occupy" || lower == "o" {
                    self.from = None;
                } else {
                    match angle::parse(&k, false) {
                        Some(b) if (0.0..360.0).contains(&b) => self.bearing = Some(b),
                        _ => return Err(crate::EngineError::Other("Requires a bearing: 070-12-30, 070°12'30\" or N45-30E.".into())),
                    }
                }
                Ok(Step::Continue)
            }
            (Some(f), Some(b), Input::Text(t)) => {
                let d = crate::units::parse_distance(&t).filter(|d| d.is_finite() && *d >= 0.0);
                let Some(d) = d else { return Err(crate::EngineError::Other("Requires a distance.".into())) };
                let (e, n) = ahead((f[0], f[1]), b, d);
                let at = [e, n, f64::NAN];
                set_point(s, f, at, None, true)?;
                s.echo(format!("{} {d:.3} → E {e:.3}  N {n:.3}", angle::bearing(b, true, 0, "°")));
                self.last = Some(at);
                self.bearing = None;
                self.count += 1;
                Ok(Step::Continue)
            }
            (Some(_), Some(_), Input::Enter) => {
                self.bearing = None;
                Ok(Step::Continue)
            }
            _ => Ok(Step::Continue),
        }
    }
}

/// The points where a line through `a` on bearing `ba` meets a line through `b` on bearing `bb` (at most one).
pub fn bearing_bearing(a: (f64, f64), ba: f64, b: (f64, f64), bb: f64) -> Vec<(f64, f64)> {
    let (ua, ub) = ((ba.to_radians().sin(), ba.to_radians().cos()), (bb.to_radians().sin(), bb.to_radians().cos()));
    let den = ua.0 * ub.1 - ua.1 * ub.0;
    if den.abs() < 1e-12 {
        return Vec::new();
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (dx * ub.1 - dy * ub.0) / den;
    vec![(a.0 + ua.0 * t, a.1 + ua.1 * t)]
}

/// The points where the line through `a` on bearing `ba` meets the circle of radius `r` about `b` (0, 1 or 2).
pub fn bearing_distance(a: (f64, f64), ba: f64, b: (f64, f64), r: f64) -> Vec<(f64, f64)> {
    let u = (ba.to_radians().sin(), ba.to_radians().cos());
    let (fx, fy) = (a.0 - b.0, a.1 - b.1);
    let half_b = fx * u.0 + fy * u.1;
    let c = fx * fx + fy * fy - r * r;
    let disc = half_b * half_b - c;
    if disc < -1e-12 {
        return Vec::new();
    }
    let root = disc.max(0.0).sqrt();
    let ts: Vec<f64> = if root < 1e-12 { vec![-half_b] } else { vec![-half_b - root, -half_b + root] };
    ts.into_iter().map(|t| (a.0 + u.0 * t, a.1 + u.1 * t)).collect()
}

/// The points where circles of radius `ra` about `a` and `rb` about `b` meet (0, 1 or 2).
pub fn distance_distance(a: (f64, f64), ra: f64, b: (f64, f64), rb: f64) -> Vec<(f64, f64)> {
    let d = (b.0 - a.0).hypot(b.1 - a.1);
    if d < 1e-12 || d > ra + rb + 1e-9 || d < (ra - rb).abs() - 1e-9 {
        return Vec::new();
    }
    let x = (d * d + ra * ra - rb * rb) / (2.0 * d);
    let h2 = ra * ra - x * x;
    let (ux, uy) = ((b.0 - a.0) / d, (b.1 - a.1) / d);
    let m = (a.0 + ux * x, a.1 + uy * x);
    if h2 <= 1e-12 {
        return vec![m];
    }
    let h = h2.sqrt();
    vec![(m.0 - uy * h, m.1 + ux * h), (m.0 + uy * h, m.1 - ux * h)]
}

pub fn run_intersect(s: &mut Session, p: &Value) -> Result<Value> {
    let get = |k: &str| p.get(k).and_then(point_value).map(|v| (v.x, v.y));
    let (a, b) = (get("a"), get("b"));
    let (Some(a), Some(b)) = (a, b) else { return Err(bad("cogointersect", "`a` and `b` are the two known points [e, n]")) };
    let dist = |k: &str| p.get(k).and_then(Value::as_f64).filter(|d| d.is_finite() && *d >= 0.0);
    let sols = match (angle_param(p, "bearingA"), dist("distanceA"), angle_param(p, "bearingB"), dist("distanceB")) {
        (Some(ba), _, Some(bb), _) => bearing_bearing(a, ba, b, bb),
        (Some(ba), _, None, Some(rb)) => bearing_distance(a, ba, b, rb),
        (None, Some(ra), Some(bb), _) => bearing_distance(b, bb, a, ra),
        (None, Some(ra), None, Some(rb)) => distance_distance(a, ra, b, rb),
        _ => return Err(bad("cogointersect", "give a bearing or a distance from each point (bearingA | distanceA, bearingB | distanceB)")),
    };
    let mut sols = sols;
    if let Some(q) = get("near") {
        sols.sort_by(|x, y| (x.0 - q.0).hypot(x.1 - q.1).total_cmp(&(y.0 - q.0).hypot(y.1 - q.1)));
        sols.truncate(1);
    }
    if sols.is_empty() {
        s.echo("No intersection: the bearings are parallel or the distances do not reach.");
    }
    if bool_or(p, "draw", true) {
        for q in &sols {
            set_point(s, [a.0, a.1, f64::NAN], [q.0, q.1, f64::NAN], None, false)?;
            let lines = OutLayer::new("C-COGO-LINE", 3);
            ensure_layer(s, &lines)?;
            add_on(s, &lines.name, pline(&[a, *q, b], false, 0.0), xdata("cogo:line", &[]))?;
        }
    }
    for q in &sols {
        s.echo(format!("Intersection E {:.3}  N {:.3}", q.0, q.1));
    }
    Ok(json!({ "points": sols.iter().map(|q| [q.0, q.1]).collect::<Vec<_>>() }))
}

/// The last point XPRESS.PICKPOINT picked, for the panel to take.
static PICKED: Mutex<Option<[f64; 3]>> = Mutex::new(None);

/// The point picked for the panel, once.
pub fn take_pick() -> Option<[f64; 3]> {
    PICKED.lock().ok().and_then(|mut p| p.take())
}

pub fn run_pickpoint(_s: &mut Session, p: &Value) -> Result<Value> {
    let at = p.get("at").and_then(point3).ok_or_else(|| bad("xpress.pickpoint", "`at` is [e, n] or [e, n, z]"))?;
    if let Ok(mut g) = PICKED.lock() {
        *g = Some(at);
    }
    Ok(json!({ "at": at }))
}

#[derive(Default)]
pub struct PickM;

impl Interactive for PickM {
    fn name(&self) -> &'static str {
        "XPRESS.PICKPOINT"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Specify point for the Xpress Survey panel", Accept::POINT)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        match i {
            Input::Point(q) => {
                if let Ok(mut g) = PICKED.lock() {
                    *g = Some([q.x, q.y, crate::cmd::inquiry::z_at(s, q)]);
                }
                Ok(Step::Done)
            }
            Input::Cancel | Input::Enter => Ok(Step::Cancel),
            _ => Ok(Step::Continue),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn near(a: (f64, f64), b: (f64, f64)) {
        assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{a:?} vs {b:?}");
    }

    #[test]
    fn intersections() {
        near(bearing_bearing((0.0, 0.0), 45.0, (10.0, 0.0), 315.0)[0], (5.0, 5.0));
        assert!(bearing_bearing((0.0, 0.0), 45.0, (10.0, 0.0), 45.0).is_empty());
        let bd = bearing_distance((0.0, 0.0), 90.0, (10.0, 0.0), 3.0);
        near(bd[0], (7.0, 0.0));
        near(bd[1], (13.0, 0.0));
        let dd = distance_distance((0.0, 0.0), 5.0, (8.0, 0.0), 5.0);
        near(dd[0], (4.0, 3.0));
        near(dd[1], (4.0, -3.0));
        assert!(distance_distance((0.0, 0.0), 1.0, (8.0, 0.0), 1.0).is_empty());
    }

    #[test]
    fn inverse_and_sideshot_in_a_session() {
        let mut s = Session::new();
        s.execute("new", &json!({})).ok();
        let v = s.execute("inverse", &json!({ "points": [[0, 0, 100], [30, 40, 103], [30, 0]], "close": true })).unwrap();
        let legs = v["legs"].as_array().unwrap();
        assert_eq!(legs.len(), 3);
        assert!((legs[0]["distance"].as_f64().unwrap() - 50.0).abs() < 1e-9);
        assert_eq!(legs[0]["bearingText"], "036°52'12\"");
        assert!((legs[0]["grade"].as_f64().unwrap() - 6.0).abs() < 1e-9);
        assert!((v["area"].as_f64().unwrap() - 600.0).abs() < 1e-9);
        let pt = s.execute("sideshot", &json!({ "from": [100, 100], "bearing": "N45-00E", "distance": 2f64.sqrt() * 10.0, "name": "P1" })).unwrap();
        assert!((pt["e"].as_f64().unwrap() - 110.0).abs() < 1e-9 && (pt["n"].as_f64().unwrap() - 110.0).abs() < 1e-9);
        let x = s.execute("cogointersect", &json!({ "a": [0, 0], "b": [8, 0], "distanceA": 5, "distanceB": 5, "near": [4, 10] })).unwrap();
        assert_eq!(x["points"], json!([[4.0, 3.0]]));
    }
}
