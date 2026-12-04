//! Survey tables (Carlson's point and line tables, Spatial Manager's tables from object data), as CADCraft TABLE
//! objects, so they stay editable:
//!
//! - coordinates: the stations of the parcels and points chosen (Station, Easting, Northing, and Height when any
//!   has one). A beacon shared by two parcels is one station. Polyline corners are named in order (`P1`, `P2`…)
//!   unless a point with a NAME attribute stands on them, and the names are written beside the corners.
//! - lines: each side of the chosen polylines, From, To, Bearing (as plans print it) and Distance; an arc side
//!   also gives its radius and arc length.
//! - attributes: one row an object, a column for each of the objects' fields (as lots, imported GIS data or F2F
//!   shots carry them).
//!
//! Tables go on C-TABLE, right of what they list; a rerun of the same kind replaces the table it drew before.

use cadcraft_doc::{EntityKind, Handle};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::angle;
use super::attrs;
use super::out::{self, OutLayer, add_on, xdata};
use crate::cmd::{bad, bool_or, f64_or, str_param, targets};
use crate::{Result, Session};

pub const PARAMS: &str = "{kind?: coordinates | lines | attributes (coordinates), handles?: (default: the selection), at?: [x, y] the table's top-left (default: right of what it lists), textHeight?, decimals?: for coordinates and distances (3), prefix?: for corner names (\"P\"), label?: write the station names beside the corners (true), title?, replace?: erase this kind's table drawn before (true)} → {handle, rows, kind}";

const LAYER: &str = "C-TABLE";
const NAME_LAYER: &str = "C-TABLE-NAME";

/// A corner or point, with its name.
struct Station {
    name: String,
    at: [f64; 3],
    /// Named by a point's NAME attribute (else numbered here).
    named: bool,
}

/// What the table lists: the polylines' corners (rings, each a list of station indices with the bulge of the
/// side leaving each), and lone points.
#[derive(Default)]
struct Gathered {
    stations: Vec<Station>,
    rings: Vec<(Vec<(usize, f64)>, bool)>,
    rows_of_attrs: Vec<(String, Vec<(String, String)>)>,
    extent: Option<[f64; 4]>,
}

impl Gathered {
    fn grow(&mut self, x: f64, y: f64) {
        let e = self.extent.get_or_insert([x, y, x, y]);
        *e = [e[0].min(x), e[1].min(y), e[2].max(x), e[3].max(y)];
    }

    /// The station at `at` (one there already within a millimetre's thousandth, else a new one).
    fn station(&mut self, at: [f64; 3], name: Option<String>) -> usize {
        self.grow(at[0], at[1]);
        if let Some(i) = self.stations.iter().position(|s| (s.at[0] - at[0]).hypot(s.at[1] - at[1]) < 1e-6) {
            let st = &mut self.stations[i];
            if let Some(n) = name
                && !st.named
            {
                (st.name, st.named) = (n, true);
            }
            if !st.at[2].is_finite() && at[2].is_finite() {
                st.at[2] = at[2];
            }
            return i;
        }
        let named = name.is_some();
        self.stations.push(Station { name: name.unwrap_or_default(), at, named });
        self.stations.len() - 1
    }
}

fn gather(s: &Session, handles: &[Handle]) -> Result<Gathered> {
    let d = s.doc()?;
    let mut g = Gathered::default();
    // Named points first, so corners on them take their names.
    for pass in 0..2 {
        for h in handles {
            let Some(e) = d.entity(*h) else { continue };
            let fields = attrs::read(&e.common.xdata);
            let name = fields.iter().find(|(k, _)| k.eq_ignore_ascii_case("NAME")).map(|(_, v)| v.clone()).filter(|v| !v.is_empty());
            match (&e.kind, pass) {
                (EntityKind::Point(pt), 0) => {
                    g.station([pt.p.x, pt.p.y, pt.p.z], name.clone());
                }
                (EntityKind::Insert(i), 0) => {
                    g.station([i.insert.x, i.insert.y, i.insert.z], name.clone());
                }
                (EntityKind::LwPolyline(pl), 1) => {
                    let mut ring = Vec::new();
                    for v in &pl.vertices {
                        ring.push((g.station([v.p.x, v.p.y, f64::NAN], None), v.bulge));
                    }
                    ring.dedup_by(|a, b| a.0 == b.0);
                    let closed = pl.closed || (ring.len() > 2 && ring.first().map(|r| r.0) == ring.last().map(|r| r.0));
                    if ring.len() > 2 && ring.first().map(|r| r.0) == ring.last().map(|r| r.0) {
                        ring.pop();
                    }
                    g.rings.push((ring, closed));
                }
                (EntityKind::Polyline3d(pl), 1) => {
                    let mut ring: Vec<(usize, f64)> = pl.points.iter().map(|q| (g.station([q.x, q.y, q.z], None), 0.0)).collect();
                    ring.dedup_by(|a, b| a.0 == b.0);
                    g.rings.push((ring, pl.closed));
                }
                (EntityKind::Line(l), 1) => {
                    let a = g.station([l.a.x, l.a.y, l.a.z], None);
                    let b = g.station([l.b.x, l.b.y, l.b.z], None);
                    g.rings.push((vec![(a, 0.0), (b, 0.0)], false));
                }
                _ => {}
            }
            if pass == 1 && !fields.is_empty() {
                let label = name.clone().unwrap_or_else(|| h.hex());
                g.rows_of_attrs.push((label, fields));
            }
        }
    }
    Ok(g)
}

fn fmt(v: f64, decimals: usize) -> String {
    if v.is_finite() { format!("{v:.decimals$}") } else { String::new() }
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = str_param(p, "kind").unwrap_or("coordinates").to_ascii_lowercase();
    let handles = targets(s, p)?;
    if handles.is_empty() {
        return Err(bad("surveytable", "select the parcels, lines or points to list"));
    }
    let mut g = gather(s, &handles)?;
    let decimals = p.get("decimals").and_then(Value::as_u64).unwrap_or(3).min(8) as usize;
    let prefix = str_param(p, "prefix").unwrap_or("P").to_string();
    // Number the corners no point names, in the order met.
    let mut n = 0;
    for st in &mut g.stations {
        if !st.named {
            n += 1;
            st.name = format!("{prefix}{n}");
        }
    }
    let Some(ext) = g.extent else { return Err(bad("surveytable", "nothing to list in what is selected")) };
    let span = (ext[2] - ext[0]).max(ext[3] - ext[1]).max(1e-6);
    let th = f64_or(p, "textHeight", (span / 70.0).max(1e-3));

    let (title, header, rows): (String, Vec<String>, Vec<Vec<String>>) = match kind.as_str() {
        "coordinates" | "points" => {
            let with_z = g.stations.iter().any(|s| s.at[2].is_finite());
            let mut header = vec!["Station".to_string(), "Easting".into(), "Northing".into()];
            if with_z {
                header.push("Height".into());
            }
            let rows = g
                .stations
                .iter()
                .map(|st| {
                    let mut r = vec![st.name.clone(), fmt(st.at[0], decimals), fmt(st.at[1], decimals)];
                    if with_z {
                        r.push(fmt(st.at[2], decimals.min(3)));
                    }
                    r
                })
                .collect();
            ("Coordinates".into(), header, rows)
        }
        "lines" | "bearings" => {
            let mut rows = Vec::new();
            let mut any_arc = false;
            for (ring, closed) in &g.rings {
                let m = ring.len();
                let sides = if *closed { m } else { m.saturating_sub(1) };
                for i in 0..sides {
                    let (a, bulge) = ring[i];
                    let (b, _) = ring[(i + 1) % m];
                    let (pa, pb) = (g.stations[a].at, g.stations[b].at);
                    let chord = (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
                    let brg = angle::between((pa[0], pa[1]), (pb[0], pb[1]));
                    let mut r = vec![g.stations[a].name.clone(), g.stations[b].name.clone(), angle::bearing(brg, true, 0, "°"), fmt(chord, decimals)];
                    if bulge.abs() > 1e-9 {
                        any_arc = true;
                        let theta = 4.0 * bulge.atan();
                        let radius = chord / (2.0 * (theta / 2.0).sin().abs());
                        r.push(fmt(radius, decimals));
                        r.push(fmt(radius * theta.abs(), decimals));
                    } else {
                        r.extend([String::new(), String::new()]);
                    }
                    rows.push(r);
                }
            }
            let mut header: Vec<String> = ["From", "To", "Bearing", "Distance"].map(String::from).to_vec();
            if any_arc {
                header.extend(["Radius".to_string(), "Arc length".to_string()]);
            } else {
                for r in &mut rows {
                    r.truncate(4);
                }
            }
            (if any_arc { "Bearings, distances and curves" } else { "Bearings and distances" }.into(), header, rows)
        }
        "attributes" | "data" => {
            let mut fields: Vec<String> = Vec::new();
            for (_, f) in &g.rows_of_attrs {
                for (k, _) in f {
                    if !k.eq_ignore_ascii_case("NAME") && !fields.iter().any(|x| x.eq_ignore_ascii_case(k)) {
                        fields.push(k.clone());
                    }
                }
            }
            let mut header = vec!["Name".to_string()];
            header.extend(fields.iter().cloned());
            let rows = g
                .rows_of_attrs
                .iter()
                .map(|(name, f)| {
                    let mut r = vec![name.clone()];
                    for k in &fields {
                        r.push(f.iter().find(|(x, _)| x.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone()).unwrap_or_default());
                    }
                    r
                })
                .collect();
            ("Attributes".into(), header, rows)
        }
        other => return Err(bad("surveytable", format!("`kind` {other}: coordinates, lines or attributes"))),
    };
    if rows.is_empty() {
        return Err(bad("surveytable", format!("nothing for a {kind} table in what is selected")));
    }
    if rows.len() > 5000 {
        return Err(bad("surveytable", "more than 5000 rows: select fewer objects"));
    }
    let tag = format!("table:{}", kind_key(&kind));
    if bool_or(p, "replace", true) {
        out::erase_made(s, &tag)?;
        if kind_key(&kind) == "coordinates" {
            out::erase_made(s, "table:name")?;
        }
    }
    out::ensure_layer(s, &OutLayer::new(LAYER, 7))?;
    let at = match p.get("at").and_then(Value::as_array) {
        Some(a) => Vec2::new(a.first().and_then(Value::as_f64).unwrap_or(0.0), a.get(1).and_then(Value::as_f64).unwrap_or(0.0)),
        None => {
            // Right of what it lists, and of the other kinds' tables already there.
            let gap = span * 0.08;
            let beside = s
                .doc()?
                .model
                .iter()
                .filter(|e| out::made_as(&e.common.xdata, "table:"))
                .filter_map(|e| if let EntityKind::Table(t) = &e.kind { Some(t.insert.x + t.col_widths.iter().sum::<f64>()) } else { None })
                .fold(ext[2], f64::max);
            Vec2::new(beside + gap, ext[3])
        }
    };
    let title = str_param(p, "title").map(str::to_string).unwrap_or(title);
    let mut style = table_style(s);
    let scale = th / style.text_height.max(1e-9);
    style.text_height = th;
    style.margin *= scale;
    let mut t = crate::cmd::table::make_table(&style, at, rows.len(), header.len(), None, None, Some(&title), Some(header.clone()), &rows);
    // Each column as wide as its longest entry.
    let char_w = th * 0.8;
    for (c, w) in t.col_widths.iter_mut().enumerate() {
        let longest = std::iter::once(&header[c]).chain(rows.iter().filter_map(|r| r.get(c))).map(|v| v.chars().count()).max().unwrap_or(4);
        *w = longest.max(4) as f64 * char_w + 2.0 * style.margin + th;
    }
    let h = add_on(s, LAYER, EntityKind::Table(t), xdata(&tag, &[]))?;
    // The station names beside the corners, so plan and table agree.
    let mut named = 0;
    if kind_key(&kind) == "coordinates" && bool_or(p, "label", true) {
        out::ensure_layer(s, &OutLayer::new(NAME_LAYER, 2))?;
        for st in g.stations.iter().filter(|st| !st.named) {
            let z = if st.at[2].is_finite() { st.at[2] } else { 0.0 };
            add_on(s, NAME_LAYER, out::text((st.at[0] + th * 0.6, st.at[1] + th * 0.6), z, th, st.name.clone(), 0.0, true), xdata("table:name", &[]))?;
            named += 1;
        }
    }
    s.echo(format!("{title}: a table of {} rows{}.", rows.len(), if named > 0 { format!("; {named} corners named on the plan") } else { String::new() }));
    Ok(json!({ "handle": h.hex(), "rows": rows.len(), "kind": kind_key(&kind), "header": header }))
}

fn kind_key(kind: &str) -> &'static str {
    match kind {
        "lines" | "bearings" => "lines",
        "attributes" | "data" => "attributes",
        _ => "coordinates",
    }
}

/// The drawing's current table style (CTABLESTYLE), else its first, else the standard one.
fn table_style(s: &Session) -> cadcraft_doc::TableStyle {
    let Ok(d) = s.doc() else { return Default::default() };
    let cur = d.header.str("CTABLESTYLE", "Standard");
    d.table_styles.iter().find(|t| t.name.eq_ignore_ascii_case(&cur)).or(d.table_styles.first()).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cells(s: &Session, h: &str) -> Vec<Vec<String>> {
        let d = s.doc().unwrap();
        let e = d.entity(Handle::parse_hex(h).unwrap()).unwrap();
        let EntityKind::Table(t) = &e.kind else { panic!("not a table") };
        t.cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect()
    }

    #[test]
    fn two_parcels_share_their_beacons_and_list_their_sides() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let a = add_on(&mut s, "0", out::pline(&[(0.0, 0.0), (30.0, 0.0), (30.0, 40.0), (0.0, 40.0)], true, 0.0), Vec::new()).unwrap();
        let b = add_on(&mut s, "0", out::pline(&[(30.0, 0.0), (60.0, 0.0), (60.0, 40.0), (30.0, 40.0)], true, 0.0), Vec::new()).unwrap();
        // A point named on a corner names it.
        let bm = add_on(&mut s, "0", EntityKind::Point(cadcraft_doc::Point { p: cadcraft_geom::Vec3::new(0.0, 0.0, 101.5), angle: 0.0 }), attrs::write(&[], &[("NAME".into(), "SGA 123".into())])).unwrap();
        let hs = json!([a.hex(), b.hex(), bm.hex()]);
        let r = run(&mut s, &json!({ "kind": "coordinates", "handles": hs })).unwrap();
        assert_eq!(r["rows"], 6, "six beacons, the shared two once");
        let c = cells(&s, r["handle"].as_str().unwrap());
        assert!(c.iter().any(|row| row.first().is_some_and(|n| n == "SGA 123") && row.get(3).is_some_and(|z| z == "101.500")), "{c:?}");
        let l = run(&mut s, &json!({ "kind": "lines", "handles": hs })).unwrap();
        let d = s.doc().unwrap();
        let at = |h: &Value| match &d.entity(Handle::parse_hex(h.as_str().unwrap()).unwrap()).unwrap().kind {
            EntityKind::Table(t) => (t.insert.x, t.insert.x + t.col_widths.iter().sum::<f64>()),
            _ => unreachable!(),
        };
        assert!(at(&l["handle"]).0 > at(&r["handle"]).1, "the second table is beside the first, not on it");
        assert_eq!(l["rows"], 8);
        let c = cells(&s, l["handle"].as_str().unwrap());
        assert!(c.iter().any(|row| row.get(2).is_some_and(|b| b == "090°00'00\"") && row.get(3).is_some_and(|d| d == "30.000")), "{c:?}");
        assert!(c.iter().any(|row| row.get(2).is_some_and(|b| b == "000°00'00\"") && row.get(3).is_some_and(|d| d == "40.000")), "{c:?}");
    }

    #[test]
    fn an_arc_side_gives_its_radius_and_length() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        // A half circle of radius 10 from (0,0) to (20,0) (bulge 1), closed by the chord.
        let mut pl = cadcraft_doc::LwPolyline { vertices: vec![], closed: true, const_width: 0.0, elevation: 0.0, plinegen: false };
        let mut v0 = cadcraft_geom::PolyVertex::new(Vec2::new(0.0, 0.0));
        v0.bulge = 1.0;
        pl.vertices = vec![v0, cadcraft_geom::PolyVertex::new(Vec2::new(20.0, 0.0))];
        let h = add_on(&mut s, "0", EntityKind::LwPolyline(pl), Vec::new()).unwrap();
        let r = run(&mut s, &json!({ "kind": "lines", "handles": [h.hex()] })).unwrap();
        let c = cells(&s, r["handle"].as_str().unwrap());
        assert!(c.iter().any(|row| row.get(4).is_some_and(|v| v == "10.000") && row.get(5).is_some_and(|v| v == &format!("{:.3}", 10.0 * std::f64::consts::PI))), "{c:?}");
    }

    #[test]
    fn attributes_make_a_column_each_and_a_rerun_replaces() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let mut hs = Vec::new();
        for (name, area, zone) in [("Lot 1", "450.00", "R1"), ("Lot 2", "512.25", "C2")] {
            let x = attrs::write(&[], &[("NAME".into(), name.into()), ("AREA".into(), area.into()), ("ZONE".into(), zone.into())]);
            hs.push(add_on(&mut s, "0", out::pline(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)], true, 0.0), x).unwrap().hex());
        }
        let r = run(&mut s, &json!({ "kind": "attributes", "handles": hs })).unwrap();
        assert_eq!(r["header"], json!(["Name", "AREA", "ZONE"]));
        run(&mut s, &json!({ "kind": "attributes", "handles": hs })).unwrap();
        let tables = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Table(_))).count();
        assert_eq!(tables, 1);
    }
}
