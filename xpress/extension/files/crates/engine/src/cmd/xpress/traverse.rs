//! TRAVERSE: a traverse computed and adjusted as a Ghanaian survey computation sheet does it (Carlson's Traverse
//! Adjustment). From a known station and either observed angles (clockwise from the backsight, "angle right") or
//! bearings, with horizontal distances:
//!
//! 1. bearings carried leg to leg: the next bearing is the last + 180° + the angle at the station;
//! 2. the angular misclosure, when a closing angle onto a known bearing was observed, shared equally among the
//!    angles;
//! 3. departures and latitudes (ΔE, ΔN) of every leg, and the linear misclosure against the start (a loop) or a
//!    known end station (a link traverse), with its precision as 1 in N;
//! 4. the misclosure shared out by the Bowditch (compass) rule, in proportion to the leg's length, or the transit
//!    rule, in proportion to its |ΔE| and |ΔN|;
//! 5. the adjusted coordinates, and a loop's area.
//!
//! It draws the adjusted traverse with each station and leg labelled the way plans label them (the bearing above
//! the line and the distance below), and the computation as a report.

use serde_json::{Value, json};

use super::angle::{self, norm180, norm360};
use super::out::{OutLayer, add_on, ensure_layer, erase_made, mtext, pline, xdata};
use crate::cmd::{bad, bool_or, f64_or, point_value, str_param};
use crate::{Result, Session};

pub const PARAMS: &str = "{start: [e, n], startName?, legs: [{name?: the station the leg reaches, angle? | bearing?: (a number in degrees or a string: \"070-12-30\", \"070°12'30\\\"\", \"N45-30E\"), distance}], observed?: \"angles\" (clockwise from the backsight, at the station the leg leaves) | \"bearings\" (default: angles when backsight is given), backsight?: bearing from the start to its reference object, or [e, n] of that object, close?: \"open\" | \"loop\" | [e, n] of the known end station (default open), closingAngle?: the angle observed at the last station from its backsight to the closing reference, closingBearing?: that reference's known bearing (a loop: the start's backsight), method?: \"bowditch\" | \"transit\" | \"none\" (bowditch), dotted?: read a bare decimal as DDD.MMSS (false), scale?: grid = distance × scale (1), draw?: (true), labels?: bearing and distance on each leg (true), textHeight?, at?: the report's top-left, replace?: erase the traverse drawn before (true)} → {stations: [{name, e, n}], legs: [{from, to, angle, correction, bearing, distance, dE, dN, cE, cN}], angularMisclosure, linear: {dE, dN, total, precision}, perimeter, area}";

/// How the misclosure is shared out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Bowditch,
    Transit,
    None,
}

/// Where the traverse should end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Close {
    Open,
    Loop,
    On((f64, f64)),
}

#[derive(Clone, Debug)]
pub struct Leg {
    pub to: String,
    /// The angle at the station the leg leaves, or the leg's bearing (degrees).
    pub value: f64,
    pub distance: f64,
}

#[derive(Clone, Debug)]
pub struct Traverse {
    pub start: (f64, f64),
    pub start_name: String,
    /// The bearing from the start to its reference object: legs carry angles when it is given.
    pub backsight: Option<f64>,
    pub legs: Vec<Leg>,
    pub close: Close,
    pub closing_angle: Option<f64>,
    pub closing_bearing: Option<f64>,
    pub method: Method,
    pub scale: f64,
}

#[derive(Clone, Debug, Default)]
pub struct LegOut {
    pub from: String,
    pub to: String,
    pub angle: Option<f64>,
    pub correction: f64,
    pub bearing: f64,
    pub distance: f64,
    pub de: f64,
    pub dn: f64,
    pub ce: f64,
    pub cn: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Solved {
    pub stations: Vec<(String, f64, f64)>,
    pub legs: Vec<LegOut>,
    /// Computed − known closing bearing (degrees), before it was shared out.
    pub angular: Option<f64>,
    /// The end's misclosure (computed − known), before adjustment.
    pub mis: Option<(f64, f64)>,
    pub perimeter: f64,
    pub area: Option<f64>,
}

impl Solved {
    /// 1 in N, or `None` for a traverse that closes exactly or is open.
    pub fn precision(&self) -> Option<f64> {
        let (e, n) = self.mis?;
        let total = e.hypot(n);
        (total > 1e-12).then(|| self.perimeter / total)
    }
}

pub fn solve(t: &Traverse) -> std::result::Result<Solved, String> {
    if t.legs.is_empty() {
        return Err("a traverse needs at least one leg".into());
    }
    if let Some(l) = t.legs.iter().find(|l| !(l.distance.is_finite() && l.distance > 0.0 && l.value.is_finite())) {
        return Err(format!("the leg to {} needs a bearing or angle and a positive distance", l.to));
    }
    let n = t.legs.len();
    // 1. Bearings, from angles or as given.
    let mut bearings = Vec::with_capacity(n);
    let mut angular = None;
    if let Some(bs) = t.backsight {
        let mut b = bs;
        for (i, leg) in t.legs.iter().enumerate() {
            b = norm360(if i == 0 { b + leg.value } else { b + 180.0 + leg.value });
            bearings.push(b);
        }
        // 2. The closing angle onto a known bearing: the misclosure, shared equally among the n + 1 angles.
        if let Some(ca) = t.closing_angle {
            let known = t.closing_bearing.or(if t.close == Close::Loop { Some(bs) } else { None });
            let Some(known) = known else {
                return Err("a closing angle needs the closing bearing it was observed onto".into());
            };
            let computed = norm360(b + 180.0 + ca);
            let mis = norm180(computed - known);
            let each = -mis / (n + 1) as f64;
            for (i, br) in bearings.iter_mut().enumerate() {
                *br = norm360(*br + each * (i + 1) as f64);
            }
            angular = Some(mis);
        }
    } else {
        bearings.extend(t.legs.iter().map(|l| norm360(l.value)));
    }
    let per_angle = angular.map_or(0.0, |m| -m / (n + 1) as f64);
    // 3. Departures and latitudes.
    let mut legs: Vec<LegOut> = Vec::with_capacity(n);
    let mut from = t.start_name.clone();
    for (leg, &b) in t.legs.iter().zip(&bearings) {
        let d = leg.distance * t.scale;
        let r = b.to_radians();
        legs.push(LegOut {
            from: std::mem::replace(&mut from, leg.to.clone()),
            to: leg.to.clone(),
            angle: t.backsight.map(|_| leg.value),
            correction: per_angle,
            bearing: b,
            distance: d,
            de: d * r.sin(),
            dn: d * r.cos(),
            ..LegOut::default()
        });
    }
    let perimeter: f64 = legs.iter().map(|l| l.distance).sum();
    let end = (t.start.0 + legs.iter().map(|l| l.de).sum::<f64>(), t.start.1 + legs.iter().map(|l| l.dn).sum::<f64>());
    let target = match t.close {
        Close::Open => None,
        Close::Loop => Some(t.start),
        Close::On(p) => Some(p),
    };
    let mis = target.map(|p| (end.0 - p.0, end.1 - p.1));
    // 4. Share the misclosure out.
    if let Some((me, mn)) = mis {
        let (sum_e, sum_n) = (legs.iter().map(|l| l.de.abs()).sum::<f64>(), legs.iter().map(|l| l.dn.abs()).sum::<f64>());
        for l in &mut legs {
            (l.ce, l.cn) = match t.method {
                Method::None => (0.0, 0.0),
                Method::Bowditch => (-me * l.distance / perimeter, -mn * l.distance / perimeter),
                Method::Transit => (
                    if sum_e > 0.0 { -me * l.de.abs() / sum_e } else { -me * l.distance / perimeter },
                    if sum_n > 0.0 { -mn * l.dn.abs() / sum_n } else { -mn * l.distance / perimeter },
                ),
            };
        }
    }
    // 5. Coordinates.
    let mut stations = vec![(t.start_name.clone(), t.start.0, t.start.1)];
    let (mut e, mut nn) = t.start;
    for l in &legs {
        e += l.de + l.ce;
        nn += l.dn + l.cn;
        stations.push((l.to.clone(), e, nn));
    }
    let area = (t.close == Close::Loop && n >= 3).then(|| {
        let ring = &stations[..stations.len() - 1];
        let twice: f64 = (0..ring.len())
            .map(|i| {
                let (a, b) = (&ring[i], &ring[(i + 1) % ring.len()]);
                a.1 * b.2 - b.1 * a.2
            })
            .sum();
        twice.abs() / 2.0
    });
    Ok(Solved { stations, legs, angular, mis, perimeter, area })
}

/// A bearing or angle parameter: a number in degrees, or a string as surveyors type them.
fn angle_value(v: Option<&Value>, dotted: bool) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => angle::parse(s, dotted),
        _ => None,
    }
}

pub fn read(p: &Value) -> Result<Traverse> {
    let dotted = bool_or(p, "dotted", false);
    let start = p.get("start").and_then(point_value).ok_or_else(|| bad("traverse", "`start` is the first station's [e, n]"))?;
    let backsight = match p.get("backsight") {
        None | Some(Value::Null) => None,
        Some(v) => Some(match point_value(v) {
            Some(ro) if v.is_array() => angle::between((start.x, start.y), (ro.x, ro.y)),
            _ => angle_value(Some(v), dotted).ok_or_else(|| bad("traverse", "`backsight` is a bearing or the [e, n] of the reference object"))?,
        }),
    };
    let by_angles = match str_param(p, "observed") {
        Some("angles") => true,
        Some("bearings") => false,
        Some(_) => return Err(bad("traverse", "`observed` is angles or bearings")),
        None => backsight.is_some(),
    };
    if by_angles && backsight.is_none() {
        return Err(bad("traverse", "observed angles need the `backsight` bearing at the start"));
    }
    let raw = p.get("legs").and_then(Value::as_array).ok_or_else(|| bad("traverse", "`legs` is a list of {angle | bearing, distance}"))?;
    let mut legs = Vec::with_capacity(raw.len());
    for (i, l) in raw.iter().enumerate() {
        let key = if by_angles { "angle" } else { "bearing" };
        let value = angle_value(l.get(key), dotted).ok_or_else(|| bad("traverse", format!("leg {}: `{key}` is missing or not an angle", i + 1)))?;
        let distance = l.get("distance").and_then(|d| d.as_f64().or_else(|| d.as_str().and_then(crate::units::parse_distance)));
        let distance = distance.ok_or_else(|| bad("traverse", format!("leg {}: `distance` is missing", i + 1)))?;
        let to = l.get("name").and_then(Value::as_str).map_or_else(|| format!("T{}", i + 1), str::to_string);
        legs.push(Leg { to, value, distance });
    }
    let close = match p.get("close") {
        None | Some(Value::Null) => Close::Open,
        Some(Value::String(s)) if s == "open" => Close::Open,
        Some(Value::String(s)) if s == "loop" => Close::Loop,
        Some(v) => Close::On(point_value(v).map(|q| (q.x, q.y)).ok_or_else(|| bad("traverse", "`close` is open, loop or the end station's [e, n]"))?),
    };
    if close == Close::Loop
        && let Some(last) = legs.last_mut()
        && p.get("legs").and_then(|l| l.as_array()).and_then(|l| l.last()).and_then(|l| l.get("name")).is_none()
    {
        last.to = str_param(p, "startName").unwrap_or("A").to_string();
    }
    let method = match str_param(p, "method").unwrap_or("bowditch") {
        "bowditch" | "compass" => Method::Bowditch,
        "transit" => Method::Transit,
        "none" => Method::None,
        _ => return Err(bad("traverse", "`method` is bowditch, transit or none")),
    };
    let scale = f64_or(p, "scale", 1.0);
    if !(scale.is_finite() && scale > 0.0) {
        return Err(bad("traverse", "`scale` must be positive"));
    }
    Ok(Traverse {
        start: (start.x, start.y),
        start_name: str_param(p, "startName").unwrap_or("A").to_string(),
        backsight: if by_angles { backsight } else { None },
        legs,
        close,
        closing_angle: angle_value(p.get("closingAngle"), dotted),
        closing_bearing: angle_value(p.get("closingBearing"), dotted),
        method,
        scale,
    })
}

/// The leg's two labels as plans write them: the bearing above the line and the distance below, both reading
/// from the left (turned over when the line runs right to left).
pub fn leg_labels(a: (f64, f64), b: (f64, f64), height: f64, top: String, under: String) -> [cadcraft_doc::EntityKind; 2] {
    let mut rot = (b.1 - a.1).atan2(b.0 - a.0);
    if rot > std::f64::consts::FRAC_PI_2 + 1e-9 || rot < -std::f64::consts::FRAC_PI_2 - 1e-9 {
        rot += std::f64::consts::PI;
    }
    let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let (nx, ny) = (-rot.sin(), rot.cos());
    let off = height * 0.9;
    [
        super::out::text((mid.0 + nx * off, mid.1 + ny * off), 0.0, height, top, rot, false),
        super::out::text((mid.0 - nx * off, mid.1 - ny * off), 0.0, height, under, rot, false),
    ]
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let t = read(p)?;
    let sol = solve(&t).map_err(|e| bad("traverse", e))?;
    let decimals = 3;
    let mut lines = vec![format!("TRAVERSE  from {}  {}", t.start_name, match t.method {
        Method::Bowditch => "adjusted by Bowditch's rule",
        Method::Transit => "adjusted by the transit rule",
        Method::None => "not adjusted",
    })];
    lines.push("From  To  Angle  Corr.  Bearing  Distance  dE  dN  cE  cN".into());
    for l in &sol.legs {
        lines.push(format!(
            "{}  {}  {}  {}  {}  {:.3}  {:+.3}  {:+.3}  {:+.3}  {:+.3}",
            l.from,
            l.to,
            l.angle.map_or_else(|| "-".into(), |a| angle::bearing(a, true, 0, "°")),
            angle::signed(l.correction, 1),
            angle::bearing(l.bearing, true, 0, "°"),
            l.distance,
            l.de,
            l.dn,
            l.ce,
            l.cn
        ));
    }
    if let Some(a) = sol.angular {
        lines.push(format!("Angular misclosure {} over {} angles ({} each)", angle::signed(a, 1), t.legs.len() + 1, angle::signed(-a / (t.legs.len() + 1) as f64, 1)));
    }
    match sol.mis {
        Some((me, mn)) => {
            lines.push(format!("Linear misclosure dE {me:+.3}  dN {mn:+.3}  total {:.3} in {:.3}", me.hypot(mn), sol.perimeter));
            lines.push(match sol.precision() {
                Some(r) => format!("Precision 1 in {:.0}", r),
                None => "Closes exactly".into(),
            });
        }
        None => lines.push(format!("Open traverse, {:.3} long: no check on the end", sol.perimeter)),
    }
    lines.push("Station  Easting  Northing".into());
    for (name, e, n) in &sol.stations {
        lines.push(format!("{name}  {e:.decimals$}  {n:.decimals$}"));
    }
    if let Some(a) = sol.area {
        lines.push(format!("Area {a:.3}"));
    }
    let mut erased = 0;
    if bool_or(p, "draw", true) {
        erased = if bool_or(p, "replace", true) { erase_made(s, "traverse:")? } else { 0 };
        let (mut x0, mut x1, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for (_, e, n) in &sol.stations {
            (x0, x1, y1) = (x0.min(*e), x1.max(*e), y1.max(*n));
        }
        let span = (x1 - x0).max(sol.perimeter / 4.0).max(1.0);
        let height = f64_or(p, "textHeight", span / 80.0);
        let (line, pts, text, report) =
            (OutLayer::new("C-TRAV-LINE", 1), OutLayer::new("C-TRAV-PNTS", 2), OutLayer::new("C-TRAV-TEXT", 7), OutLayer::new("C-TRAV-RPRT", 7));
        for l in [&line, &pts, &text, &report] {
            ensure_layer(s, l)?;
        }
        let path: Vec<(f64, f64)> = sol.stations.iter().map(|(_, e, n)| (*e, *n)).collect();
        add_on(s, &line.name, pline(&path, false, 0.0), xdata("traverse:line", &[]))?;
        let looped = t.close == Close::Loop;
        for (i, (name, e, n)) in sol.stations.iter().enumerate() {
            if looped && i == sol.stations.len() - 1 {
                break;
            }
            let kind = cadcraft_doc::EntityKind::Point(cadcraft_doc::Point { p: cadcraft_geom::Vec3::new(*e, *n, 0.0), angle: 0.0 });
            add_on(s, &pts.name, kind, xdata("traverse:station", &[*e, *n]))?;
            add_on(s, &text.name, super::out::text((e + height * 0.6, n + height * 0.6), 0.0, height, name.clone(), 0.0, true), xdata("traverse:name", &[]))?;
        }
        if bool_or(p, "labels", true) {
            // The adjusted bearing and distance, as the plan shows them.
            for w in path.windows(2) {
                let (a, b) = (w[0], w[1]);
                let [top, under] = leg_labels(a, b, height * 0.8, angle::bearing(angle::between(a, b), true, 0, "%%d"), format!("{:.2}", (b.0 - a.0).hypot(b.1 - a.1)));
                add_on(s, &text.name, top, xdata("traverse:bearing", &[]))?;
                add_on(s, &text.name, under, xdata("traverse:distance", &[]))?;
            }
        }
        let wide = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * height * 0.75;
        let at = p.get("at").and_then(point_value).map_or((x0 - span * 0.05 - wide, y1), |v| (v.x, v.y));
        add_on(s, &report.name, mtext(at, height, &lines), xdata("traverse:report", &[]))?;
    }
    s.echo(lines.iter().skip(2 + sol.legs.len()).cloned().collect::<Vec<_>>().join("\n"));
    Ok(json!({
        "stations": sol.stations.iter().map(|(name, e, n)| json!({ "name": name, "e": e, "n": n })).collect::<Vec<_>>(),
        "legs": sol.legs.iter().map(|l| json!({
            "from": l.from, "to": l.to, "angle": l.angle, "correction": l.correction, "bearing": l.bearing,
            "bearingText": angle::bearing(l.bearing, true, 0, "°"), "distance": l.distance,
            "dE": l.de, "dN": l.dn, "cE": l.ce, "cN": l.cn,
        })).collect::<Vec<_>>(),
        "angularMisclosure": sol.angular,
        "linear": sol.mis.map(|(e, n)| json!({ "dE": e, "dN": n, "total": e.hypot(n), "precision": sol.precision() })),
        "perimeter": sol.perimeter,
        "area": sol.area,
        "report": lines,
        "erased": erased,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The angles and distances of a true traverse through `pts`, from a backsight bearing at the first.
    fn observe(pts: &[(f64, f64)], backsight: f64) -> Vec<Leg> {
        let mut legs = Vec::new();
        let mut back = backsight;
        for i in 0..pts.len() - 1 {
            let fore = angle::between(pts[i], pts[i + 1]);
            legs.push(Leg { to: format!("P{}", i + 1), value: norm360(fore - back), distance: (pts[i + 1].0 - pts[i].0).hypot(pts[i + 1].1 - pts[i].1) });
            back = norm360(fore + 180.0);
        }
        legs
    }

    fn near(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() < tol, "{a} vs {b}");
    }

    #[test]
    fn an_exact_loop_closes_with_its_area() {
        let pts = [(1000.0, 1000.0), (1100.0, 1000.0), (1100.0, 1080.0), (1000.0, 1080.0), (1000.0, 1000.0)];
        let legs = observe(&pts, 0.0);
        let t = Traverse {
            start: pts[0],
            start_name: "A".into(),
            backsight: Some(0.0),
            closing_angle: Some(norm360(0.0 - angle::between(pts[4], pts[3]))),
            closing_bearing: None,
            legs,
            close: Close::Loop,
            method: Method::Bowditch,
            scale: 1.0,
        };
        let s = solve(&t).unwrap();
        near(s.angular.unwrap(), 0.0, 1e-9);
        let (me, mn) = s.mis.unwrap();
        near(me.hypot(mn), 0.0, 1e-9);
        near(s.area.unwrap(), 8000.0, 1e-6);
        near(s.perimeter, 360.0, 1e-9);
        near(s.stations[2].1, 1100.0, 1e-9);
        near(s.stations[2].2, 1080.0, 1e-9);
    }

    #[test]
    fn angular_misclosure_is_shared_equally_and_bowditch_closes_the_rest() {
        let pts = [(0.0, 0.0), (300.0, 40.0), (520.0, 260.0), (260.0, 480.0), (-40.0, 300.0), (0.0, 0.0)];
        let mut legs = observe(&pts, 225.0);
        let closing = norm360(225.0 - angle::between(pts[5], pts[4]));
        // 25" too much on one angle, and 0.05 too long on a leg.
        legs[2].value += 25.0 / 3600.0;
        legs[1].distance += 0.05;
        let t = Traverse {
            start: pts[0],
            start_name: "A".into(),
            backsight: Some(225.0),
            legs,
            close: Close::Loop,
            closing_angle: Some(closing),
            closing_bearing: None,
            method: Method::Bowditch,
            scale: 1.0,
        };
        let s = solve(&t).unwrap();
        near(s.angular.unwrap() * 3600.0, 25.0, 1e-6);
        near(s.legs[0].correction * 3600.0, -25.0 / 6.0, 1e-6);
        // Adjusted, the loop closes on its start, and the corrections sum to minus the misclosure.
        let last = s.stations.last().unwrap();
        near(last.1, 0.0, 1e-9);
        near(last.2, 0.0, 1e-9);
        let (me, mn) = s.mis.unwrap();
        near(s.legs.iter().map(|l| l.ce).sum::<f64>(), -me, 1e-12);
        near(s.legs.iter().map(|l| l.cn).sum::<f64>(), -mn, 1e-12);
        // Bowditch: each correction in proportion to the leg's length.
        for l in &s.legs {
            near(l.ce / l.distance, -me / s.perimeter, 1e-12);
        }
        assert!(s.precision().unwrap() > 1000.0);
        // Within a few centimetres of the truth.
        for (i, (_, e, n)) in s.stations.iter().enumerate() {
            assert!((e - pts[i].0).hypot(n - pts[i].1) < 0.06, "station {i}");
        }
    }

    #[test]
    fn a_link_traverse_by_bearings_and_the_transit_rule() {
        let t = Traverse {
            start: (0.0, 0.0),
            start_name: "A".into(),
            backsight: None,
            legs: vec![Leg { to: "B".into(), value: 90.0, distance: 100.0 }, Leg { to: "C".into(), value: 0.0, distance: 50.0 }],
            close: Close::On((100.2, 49.9)),
            closing_angle: None,
            closing_bearing: None,
            method: Method::Transit,
            scale: 1.0,
        };
        let s = solve(&t).unwrap();
        let (me, mn) = s.mis.unwrap();
        near(me, -0.2, 1e-9);
        near(mn, 0.1, 1e-9);
        // The transit rule: E goes all on the east leg, N all on the north leg.
        near(s.legs[0].ce, 0.2, 1e-9);
        near(s.legs[1].ce, 0.0, 1e-9);
        near(s.legs[1].cn, -0.1, 1e-9);
        let c = s.stations.last().unwrap();
        near(c.1, 100.2, 1e-9);
        near(c.2, 49.9, 1e-9);
        assert_eq!(s.area, None);
    }

    #[test]
    fn reads_its_parameters() {
        let p = json!({
            "start": [0, 0], "backsight": [0, 100],
            "legs": [{ "angle": "90-00-00", "distance": 100 }, { "angle": "90 00 00", "distance": "50" }],
            "close": [100, 50],
        });
        let t = read(&p).unwrap();
        assert_eq!(t.backsight, Some(0.0));
        let s = solve(&t).unwrap();
        near(s.legs[1].bearing, 0.0, 1e-9);
        near(s.stations[2].1, 100.0, 1e-9);
        near(s.stations[2].2, 50.0, 1e-9);
        assert!(read(&json!({ "start": [0, 0], "observed": "angles", "legs": [] })).is_err());
    }
}
