//! PROFILE: the ground (and a design surface) along a line, drawn as a long section: a gridded frame at a vertical
//! exaggeration, the ground line, and the chainage and level bands under it, as Ghanaian road and drain drawings
//! have them. XSECTIONS: cross sections square to the line at a regular chainage, each drawn in a sheet of
//! sections, and the section lines on the plan.
//!
//! The ground is read where the line enters and leaves each triangle of the surface ([`Locator::along`]): the ground
//! is straight between those points, so the line drawn is the surface's own, not a sampling of it.

use serde_json::{Value, json};

use super::out::{OutLayer, add_on, ensure_layer, erase_made, pline, text, xdata};
use super::sample::{Locator, P2, chainage, line_points};
use super::spots::round_spacing;
use super::surface::{self, Tin};
use crate::cmd::{bad, bool_or, f64_or, point_value};
use crate::{Result, Session};

pub const PROFILE_PARAMS: &str = "{alignment: handle of a polyline or line, layers? | handles?: the ground (default: the whole drawing), designLayers?: [layers] of a design surface drawn too, vexag?: vertical exaggeration (10), every?: chainage between grid lines (round, about 10 along), start?: chainage at the line's start (0), at?: [x, y] the frame's lower-left (default: beside the surface), textHeight?, replace?: erase this line's profile drawn before (true)} → {length, minZ, maxZ, datum, points, origin}";
pub const SECTIONS_PARAMS: &str = "{alignment: handle of a polyline or line, every?: chainage between sections (20), left?: width to the left (15), right?: width to the right (15), layers? | handles?: the ground, designLayers?: a design surface drawn too, vexag?: (1), columns?: sections across the sheet (3), start?: chainage at the line's start (0), at?: [x, y] the sheet's top-left (default: below the surface), textHeight?, replace?: (true)} → {sections, length}";

/// The ground along a polyline: runs of (chainage, height), a run broken where the line is off the surface.
pub fn ground_along(at: &Locator, line: &[P2]) -> Vec<Vec<(f64, f64)>> {
    let mut runs: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut ch = 0.0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        for run in at.along(a, b) {
            let pts: Vec<(f64, f64)> = run.into_iter().map(|(t, z)| (ch + t * len, z)).collect();
            match (runs.last_mut(), pts.first()) {
                (Some(last), Some(first)) if last.last().is_some_and(|q| (q.0 - first.0).abs() < 1e-6) => last.extend(pts.into_iter().skip(1)),
                _ => runs.push(pts),
            }
        }
        ch += len;
    }
    runs
}

/// The point and direction `ch` along a polyline.
fn point_on(line: &[P2], ch: f64) -> Option<(P2, P2)> {
    let mut at = 0.0;
    for w in line.windows(2) {
        let len = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        if len <= 0.0 {
            continue;
        }
        if ch <= at + len + 1e-9 {
            let t = ((ch - at) / len).clamp(0.0, 1.0);
            let dir = ((w[1].0 - w[0].0) / len, (w[1].1 - w[0].1) / len);
            return Some(((w[0].0 + t * (w[1].0 - w[0].0), w[0].1 + t * (w[1].1 - w[0].1)), dir));
        }
        at += len;
    }
    None
}

fn length(line: &[P2]) -> f64 {
    line.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()
}

/// Height of a run at `x` along it, by straight-line interpolation.
fn height_at(runs: &[Vec<(f64, f64)>], x: f64) -> Option<f64> {
    runs.iter().find_map(|run| {
        run.windows(2).find(|w| w[0].0 <= x + 1e-9 && x <= w[1].0 + 1e-9).map(|w| {
            let t = if w[1].0 > w[0].0 { (x - w[0].0) / (w[1].0 - w[0].0) } else { 0.0 };
            w[0].1 + t * (w[1].1 - w[0].1)
        })
    })
}

fn z_range(series: &[&Vec<Vec<(f64, f64)>>]) -> Option<(f64, f64)> {
    let zs = series.iter().flat_map(|r| r.iter().flatten().map(|q| q.1));
    let (lo, hi) = zs.fold((f64::INFINITY, f64::NEG_INFINITY), |a, z| (a.0.min(z), a.1.max(z)));
    (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
}

/// The layers a profile or section is drawn on.
struct Layers {
    grid: OutLayer,
    ground: OutLayer,
    design: OutLayer,
    text: OutLayer,
}

impl Layers {
    fn new(prefix: &str) -> Self {
        Self {
            grid: OutLayer::new(format!("{prefix}-GRID"), 8),
            ground: OutLayer::new(format!("{prefix}-GRND"), 3),
            design: OutLayer::new(format!("{prefix}-DSGN"), 1),
            text: OutLayer::new(format!("{prefix}-TEXT"), 7),
        }
    }
    fn ensure(&self, s: &mut Session) -> Result<()> {
        for l in [&self.grid, &self.ground, &self.design, &self.text] {
            ensure_layer(s, l)?;
        }
        Ok(())
    }
}

/// The ground's extent in drawing coordinates.
fn extent(tin: &Tin) -> (f64, f64, f64, f64) {
    let [ox, oy] = tin.origin;
    tin.stations.iter().fold((f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY), |a, q| {
        (a.0.min(q.x + ox), a.1.min(q.y + oy), a.2.max(q.x + ox), a.3.max(q.y + oy))
    })
}

fn alignment(s: &Session, p: &Value, what: &str) -> Result<(Vec<P2>, String)> {
    let h = p.get("alignment").filter(|v| !v.is_null()).ok_or_else(|| bad(what, "`alignment`: the handle of the polyline or line to follow"))?;
    let (mut pts, closed) = line_points(s, h, what)?;
    if closed && let Some(&first) = pts.first() {
        pts.push(first);
    }
    if pts.len() < 2 || length(&pts) <= 0.0 {
        return Err(bad(what, "the alignment has no length"));
    }
    let tag = h.as_str().map(str::to_ascii_uppercase).unwrap_or_else(|| h.to_string());
    Ok((pts, tag))
}

fn design_surface(s: &Session, p: &Value) -> Result<Option<Tin>> {
    if p.get("designLayers").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
        Ok(Some(Tin::build(&surface::read_layers(s, p, "designLayers")?, None)?))
    } else {
        Ok(None)
    }
}

/// Read the ground (all layers when none are named, not the selection: the alignment is what is selected).
fn ground(s: &Session, p: &Value) -> Result<Tin> {
    let mut q = p.clone();
    if q.get("layers").is_none() && q.get("handles").is_none() {
        q["handles"] = json!(Vec::<String>::new());
    }
    Tin::build(&surface::read_source(s, &q)?, p.get("maxEdge").and_then(Value::as_f64))
}

pub fn run_profile(s: &mut Session, p: &Value) -> Result<Value> {
    let (line, tag) = alignment(s, p, "profile")?;
    let tin = ground(s, p)?;
    let design = design_surface(s, p)?;
    let at = Locator::new(&tin);
    let runs = ground_along(&at, &line);
    if runs.is_empty() {
        return Err(bad("profile", "the line does not cross the surface"));
    }
    let design_runs = design.as_ref().map(|d| ground_along(&Locator::new(d), &line));
    let len = length(&line);
    let start = f64_or(p, "start", 0.0);
    let vexag = f64_or(p, "vexag", 10.0);
    if !(vexag.is_finite() && vexag > 0.0) {
        return Err(bad("profile", "`vexag` must be a positive factor"));
    }
    let mut series = vec![&runs];
    if let Some(d) = &design_runs {
        series.push(d);
    }
    let (zlo, zhi) = z_range(&series).ok_or_else(|| bad("profile", "no heights along the line"))?;
    let zstep = round_spacing(((zhi - zlo) * vexag).max(len / 20.0) / vexag, 6.0);
    let datum = (zlo / zstep).floor() * zstep - if (zlo / zstep).fract().abs() < 1e-9 { zstep } else { 0.0 };
    let top = (zhi / zstep).ceil() * zstep;
    let every = f64_or(p, "every", round_spacing(len, 10.0));
    if !(every.is_finite() && every > 0.0) {
        return Err(bad("profile", "`every` must be a positive distance"));
    }
    let th = f64_or(p, "textHeight", (len / 90.0).max(1e-3));
    let (_, ey0, ex1, _) = extent(&tin);
    let origin = p.get("at").and_then(point_value).map_or((ex1 + len * 0.1, ey0), |v| (v.x, v.y));
    let x = |ch: f64| origin.0 + ch;
    let y = |z: f64| origin.1 + (z - datum) * vexag;
    let what = |part: &str| format!("profile@{tag}:{part}");

    let erased = if bool_or(p, "replace", true) { erase_made(s, &format!("profile@{tag}:"))? } else { 0 };
    let layers = Layers::new("C-PROF");
    layers.ensure(s)?;
    // The frame and its level lines, each labelled at the left.
    add_on(s, &layers.grid.name, pline(&[(x(0.0), y(datum)), (x(len), y(datum)), (x(len), y(top)), (x(0.0), y(top))], true, 0.0), xdata(&what("grid"), &[]))?;
    let mut z = datum + zstep;
    while z < top - zstep * 1e-6 {
        add_on(s, &layers.grid.name, pline(&[(x(0.0), y(z)), (x(len), y(z))], false, 0.0), xdata(&what("grid"), &[z]))?;
        z += zstep;
    }
    let mut z = datum;
    while z <= top + zstep * 1e-6 {
        add_on(s, &layers.text.name, text((x(0.0) - th * 4.0, y(z)), 0.0, th, format!("{z:.2}"), 0.0, false), xdata(&what("text"), &[z]))?;
        z += zstep;
    }
    // Chainage lines, with the bands under the frame: chainage, ground level, design level.
    let band = |row: f64| origin.1 - th * (2.0 + row * 7.0);
    let mut rows = vec!["CHAINAGE", "GROUND LEVEL"];
    if design_runs.is_some() {
        rows.push("DESIGN LEVEL");
    }
    for (i, name) in rows.iter().enumerate() {
        add_on(s, &layers.text.name, text((x(0.0) - th * 12.0, band(i as f64) - th * 2.5), 0.0, th, (*name).to_string(), 0.0, true), xdata(&what("text"), &[]))?;
        add_on(s, &layers.grid.name, pline(&[(x(0.0), band(i as f64 + 1.0) + th * 1.5), (x(len), band(i as f64 + 1.0) + th * 1.5)], false, 0.0), xdata(&what("grid"), &[]))?;
    }
    let mut stations: Vec<f64> = Vec::new();
    let first = ((start / every).ceil() * every - start).max(0.0);
    let mut c = first;
    while c < len - 1e-9 {
        stations.push(c);
        c += every;
    }
    if stations.first().is_none_or(|&f| f > 1e-9) {
        stations.insert(0, 0.0);
    }
    stations.push(len);
    let upright = std::f64::consts::FRAC_PI_2;
    for &c in &stations {
        if c > 1e-9 && c < len - 1e-9 {
            add_on(s, &layers.grid.name, pline(&[(x(c), y(datum)), (x(c), y(top))], false, 0.0), xdata(&what("grid"), &[c]))?;
        }
        add_on(s, &layers.text.name, text((x(c), band(0.0) - th * 2.5), 0.0, th, chainage(start + c, 0), upright, false), xdata(&what("text"), &[c]))?;
        if let Some(g) = height_at(&runs, c) {
            add_on(s, &layers.text.name, text((x(c), band(1.0) - th * 2.5), 0.0, th, format!("{g:.2}"), upright, false), xdata(&what("text"), &[g]))?;
        }
        if let Some(d) = design_runs.as_ref().and_then(|r| height_at(r, c)) {
            add_on(s, &layers.text.name, text((x(c), band(2.0) - th * 2.5), 0.0, th, format!("{d:.2}"), upright, false), xdata(&what("text"), &[d]))?;
        }
    }
    let mut drawn = 0;
    for run in &runs {
        let pts: Vec<P2> = run.iter().map(|&(c, z)| (x(c), y(z))).collect();
        add_on(s, &layers.ground.name, pline(&pts, false, 0.0), xdata(&what("ground"), &[]))?;
        drawn += pts.len();
    }
    if let Some(d) = &design_runs {
        for run in d {
            let pts: Vec<P2> = run.iter().map(|&(c, z)| (x(c), y(z))).collect();
            add_on(s, &layers.design.name, pline(&pts, false, 0.0), xdata(&what("design"), &[]))?;
        }
    }
    let title = format!("LONGITUDINAL PROFILE   Horizontal 1 : 1   Vertical × {vexag}   Datum {datum:.2}");
    add_on(s, &layers.text.name, text((x(0.0), y(top) + th * 2.5), 0.0, th * 1.4, title, 0.0, true), xdata(&what("text"), &[]))?;
    s.echo(format!("Profile: {:.3} long, ground {zlo:.3} to {zhi:.3}, drawn at ({:.3}, {:.3}).", len, origin.0, origin.1));
    Ok(json!({
        "length": len, "minZ": zlo, "maxZ": zhi, "datum": datum, "levelStep": zstep, "points": drawn,
        "origin": [origin.0, origin.1], "erased": erased,
        "ground": runs.iter().map(|r| r.iter().map(|q| [q.0, q.1]).collect::<Vec<_>>()).collect::<Vec<_>>(),
    }))
}

pub fn run_sections(s: &mut Session, p: &Value) -> Result<Value> {
    let (line, tag) = alignment(s, p, "xsections")?;
    let tin = ground(s, p)?;
    let design = design_surface(s, p)?;
    let at = Locator::new(&tin);
    let dat = design.as_ref().map(Locator::new);
    let len = length(&line);
    let every = f64_or(p, "every", 20.0);
    let (left, right) = (f64_or(p, "left", 15.0), f64_or(p, "right", 15.0));
    let vexag = f64_or(p, "vexag", 1.0);
    let columns = (f64_or(p, "columns", 3.0).round() as usize).clamp(1, 20);
    let start = f64_or(p, "start", 0.0);
    if !(every > 0.0 && left >= 0.0 && right >= 0.0 && left + right > 0.0 && vexag > 0.0) {
        return Err(bad("xsections", "`every`, `left` + `right` and `vexag` must be positive"));
    }
    if len / every > 2000.0 {
        return Err(bad("xsections", "more than 2000 sections: use a larger `every`"));
    }
    // The stations: on the round chainages, and the line's ends.
    let mut stations = vec![0.0];
    let mut c = ((start / every).floor() + 1.0) * every - start;
    while c < len - 1e-9 {
        stations.push(c);
        c += every;
    }
    stations.push(len);
    struct Cut {
        ch: f64,
        centre: P2,
        a: P2,
        b: P2,
        ground: Vec<Vec<(f64, f64)>>,
        design: Option<Vec<Vec<(f64, f64)>>>,
    }
    let width = left + right;
    let mut cuts = Vec::new();
    for &ch in &stations {
        let Some((centre, dir)) = point_on(&line, ch) else { continue };
        let normal = (-dir.1, dir.0);
        let a = (centre.0 + normal.0 * left, centre.1 + normal.1 * left);
        let b = (centre.0 - normal.0 * right, centre.1 - normal.1 * right);
        let offsets = |runs: Vec<Vec<(f64, f64)>>| -> Vec<Vec<(f64, f64)>> { runs.into_iter().map(|r| r.into_iter().map(|(t, z)| (t * width - left, z)).collect()).collect() };
        let ground = offsets(at.along(a, b));
        if ground.is_empty() {
            continue;
        }
        let design = dat.as_ref().map(|d| offsets(d.along(a, b)));
        cuts.push(Cut { ch, centre, a, b, ground, design });
    }
    if cuts.is_empty() {
        return Err(bad("xsections", "no section crosses the surface"));
    }
    // One cell size for the sheet: the most relief of any section.
    let relief = cuts
        .iter()
        .filter_map(|c| {
            let mut series = vec![&c.ground];
            if let Some(d) = &c.design {
                series.push(d);
            }
            z_range(&series).map(|(lo, hi)| hi - lo)
        })
        .fold(0.0, f64::max);
    let zstep = round_spacing((relief * vexag).max(width / 6.0) / vexag, 3.0);
    let rows_z = ((relief / zstep).ceil() + 2.0) * zstep;
    let th = f64_or(p, "textHeight", (width / 30.0).max(1e-3));
    let (cell_w, cell_h) = (width + th * 14.0, rows_z * vexag + th * 7.0);
    let (ex0, ey0, _, _) = extent(&tin);
    let origin = p.get("at").and_then(point_value).map_or((ex0, ey0 - width - th * 4.0), |v| (v.x, v.y));
    let what = |part: &str| format!("section@{tag}:{part}");
    let erased = if bool_or(p, "replace", true) { erase_made(s, &format!("section@{tag}:"))? } else { 0 };
    let layers = Layers::new("C-SECT");
    layers.ensure(s)?;
    let plan = OutLayer::new("C-SECT-LINE", 5);
    ensure_layer(s, &plan)?;
    for (i, cut) in cuts.iter().enumerate() {
        let label = chainage(start + cut.ch, if (every.fract()).abs() > 1e-9 { 2 } else { 0 });
        // On the plan: the section line and its chainage at the left end.
        add_on(s, &plan.name, pline(&[cut.a, cut.b], false, 0.0), xdata(&what("line"), &[cut.ch]))?;
        let ang = (cut.b.1 - cut.a.1).atan2(cut.b.0 - cut.a.0);
        let ang = if ang.abs() > std::f64::consts::FRAC_PI_2 { ang - std::f64::consts::PI.copysign(ang) } else { ang };
        add_on(s, &plan.name, text(cut.a, 0.0, th, label.clone(), ang, false), xdata(&what("text"), &[cut.ch]))?;
        // In the sheet: row by row, left to right.
        let (col, row) = (i % columns, i / columns);
        let lo = cut.ground.iter().flatten().map(|q| q.1).chain(cut.design.iter().flatten().flatten().map(|q| q.1)).fold(f64::INFINITY, f64::min);
        let datum = (lo / zstep).floor() * zstep - zstep;
        let ox = origin.0 + col as f64 * cell_w + th * 8.0;
        let oy = origin.1 - (row as f64 + 1.0) * cell_h + th * 4.0;
        let x = |o: f64| ox + o + left;
        let y = |z: f64| oy + (z - datum) * vexag;
        let top = datum + rows_z;
        add_on(s, &layers.grid.name, pline(&[(x(-left), y(datum)), (x(right), y(datum)), (x(right), y(top)), (x(-left), y(top))], true, 0.0), xdata(&what("grid"), &[]))?;
        add_on(s, &layers.grid.name, pline(&[(x(0.0), y(datum)), (x(0.0), y(top))], false, 0.0), xdata(&what("grid"), &[]))?;
        for run in &cut.ground {
            let pts: Vec<P2> = run.iter().map(|&(o, z)| (x(o), y(z))).collect();
            add_on(s, &layers.ground.name, pline(&pts, false, 0.0), xdata(&what("ground"), &[cut.ch]))?;
        }
        for run in cut.design.iter().flatten() {
            let pts: Vec<P2> = run.iter().map(|&(o, z)| (x(o), y(z))).collect();
            add_on(s, &layers.design.name, pline(&pts, false, 0.0), xdata(&what("design"), &[cut.ch]))?;
        }
        let gl = height_at(&cut.ground, 0.0);
        let mut under = format!("CH {label}");
        if let Some(g) = gl {
            under.push_str(&format!("   GL {g:.2}"));
        }
        if let Some(d) = cut.design.as_ref().and_then(|r| height_at(r, 0.0)) {
            under.push_str(&format!("   DL {d:.2}"));
        }
        add_on(s, &layers.text.name, text((x(0.0), y(datum) - th * 2.0), 0.0, th, under, 0.0, false), xdata(&what("text"), &[cut.ch]))?;
        add_on(s, &layers.text.name, text((x(-left) - th * 4.0, y(datum)), 0.0, th * 0.8, format!("{datum:.2}"), 0.0, false), xdata(&what("text"), &[datum]))?;
        let _ = cut.centre;
    }
    let title = format!("CROSS SECTIONS   every {every}   {left} left, {right} right   Vertical × {vexag}");
    add_on(s, &layers.text.name, text((origin.0, origin.1 + th * 2.0), 0.0, th * 1.4, title, 0.0, true), xdata(&what("text"), &[]))?;
    s.echo(format!("Cross sections: {} along {:.3}.", cuts.len(), len));
    Ok(json!({ "sections": cuts.len(), "length": len, "erased": erased, "origin": [origin.0, origin.1], "cell": [cell_w, cell_h] }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::cmd::xpress::surface::Source;

    #[test]
    fn the_ground_along_a_bent_line_runs_on_across_the_bend() {
        let mut points = Vec::new();
        for i in 0..=10 {
            for j in 0..=10 {
                points.push([i as f64 * 10.0, j as f64 * 10.0, 50.0 + i as f64]);
            }
        }
        let tin = Tin::build(&Source { points, breaklines: Vec::new() }, None).unwrap();
        let at = Locator::new(&tin);
        let runs = ground_along(&at, &[(5.0, 5.0), (95.0, 5.0), (95.0, 95.0)]);
        assert_eq!(runs.len(), 1);
        let run = &runs[0];
        assert!((run[0].1 - 50.5).abs() < 1e-9);
        // At the bend (chainage 90) the ground is 59.5, and it stays there going north.
        assert!((height_at(&runs, 90.0).unwrap() - 59.5).abs() < 1e-9);
        assert!((height_at(&runs, 180.0).unwrap() - 59.5).abs() < 1e-9);
    }

    #[test]
    fn points_along_a_line() {
        let line = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        let (p, d) = point_on(&line, 15.0).unwrap();
        assert_eq!(p, (10.0, 5.0));
        assert_eq!(d, (0.0, 1.0));
        assert_eq!(length(&line), 20.0);
    }

    #[test]
    fn profile_and_sections_are_drawn_and_replaced() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        for i in 0..=10 {
            for j in 0..=10 {
                s.execute("point", &json!({ "at": [i as f64 * 10.0, j as f64 * 10.0] })).unwrap();
            }
        }
        let space = s.space();
        let d = s.doc_mut().unwrap();
        let st = d.space_mut(&space).unwrap();
        let hs: Vec<_> = st.iter().map(|e| e.handle).collect();
        for h in hs {
            let mut e = (**st.get(h).unwrap()).clone();
            if let cadcraft_doc::EntityKind::Point(pt) = &mut e.kind {
                pt.p.z = 50.0 + pt.p.x / 10.0 + (pt.p.y / 20.0).sin();
            }
            st.replace(e);
        }
        let line = s.execute("pline", &json!({ "points": [[5, 50], [95, 50]] })).unwrap();
        let h = line["handle"].as_str().or_else(|| line["handles"][0].as_str()).unwrap().to_string();
        let r = s.execute("profile", &json!({ "alignment": h })).unwrap();
        assert!((r["length"].as_f64().unwrap() - 90.0).abs() < 1e-9, "{r}");
        let again = s.execute("profile", &json!({ "alignment": h })).unwrap();
        assert!(again["erased"].as_u64().unwrap() > 10);
        let x = s.execute("xsections", &json!({ "alignment": h, "every": 20, "left": 10, "right": 10 })).unwrap();
        // 0, 20, 40, 60, 80 and the end at 90.
        assert_eq!(x["sections"], 6, "{x}");
        // The tools' drawings are not ground: a second profile reads the same surface.
        let third = s.execute("profile", &json!({ "alignment": h })).unwrap();
        assert_eq!(third["points"], r["points"]);
    }
}
