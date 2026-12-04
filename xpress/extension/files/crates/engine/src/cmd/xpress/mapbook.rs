//! Map books (Spatial Manager's map books, Carlson's sheet manager): the site cut into sheets at a true plan scale,
//! one layout a sheet, each with a viewport showing its part of the plan and a line naming it.
//!
//! The sheets are a grid over the area (a closed polyline, or everything on layers that are on), overlapping a
//! little, without the sheets the area misses. They are named by row and column (`Sheet A1`, `Sheet A2`…, rows from
//! the top), and drawn as an index in model space on C-MAPBOOK. A rerun deletes the book's layouts and index first.
//! The layouts are made with CADCraft's own LAYOUT.NEW, and the whole book is one step to undo.

use cadcraft_doc::{Common, EntityKind, Handle, PageSetup, Space};
use cadcraft_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::out::{self, OutLayer, add_on, xdata};
use super::sample::{P2, inside, lw_points, open_ring, ring_area};
use crate::cmd::{bad, bool_or, f64_or, str_param};
use crate::{Result, Session};

pub const PARAMS: &str = "{area?: handle of a closed polyline (default: everything on layers that are on), scale?: plan scale 1:n (500), paper?: A0 | A1 | A2 | A3 | A4 | Letter … (A3), landscape?: (true), overlap?: percent of a sheet shared with the next (5), units?: {h: metres per drawing unit} (default: the drawing is in metres), prefix?: (\"Sheet \"), index?: draw the sheets in model space (true), replace?: delete the book made before (true)} → {sheets: [{name, window}], rows, cols, sheetSize}";

const LAYER: &str = "C-MAPBOOK";
/// Most sheets in one book.
const MAX_SHEETS: usize = 400;
/// Paper kept below the viewport for the sheet's title line, in mm.
const TITLE_MM: f64 = 12.0;

/// Run another command as part of this one: the steps it would add to undo are dropped, so the book is undone
/// in one step (the command running this one records it).
fn within(s: &mut Session, id: &str, p: &Value) -> Result<Value> {
    let st = s.state_mut()?;
    let (undo, redo, ctl) = (std::mem::take(&mut st.undo), std::mem::take(&mut st.redo), st.undo_ctl.clone());
    let r = s.execute(id, p);
    if let Ok(st) = s.state_mut() {
        (st.undo, st.redo, st.undo_ctl) = (undo, redo, ctl);
    }
    r
}

/// Rows named A, B, … Z, AA, AB …
fn row_name(mut i: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    s
}

/// The ring clipped to a rectangle (Sutherland–Hodgman, edge by edge): what of the area a sheet holds.
fn clip_rect(ring: &[P2], r: [f64; 4]) -> Vec<P2> {
    let mut poly = ring.to_vec();
    let edges: [(usize, f64, f64); 4] = [(0, r[0], 1.0), (0, r[2], -1.0), (1, r[1], 1.0), (1, r[3], -1.0)];
    for (axis, at, sign) in edges {
        let f = |p: P2| sign * ((if axis == 0 { p.0 } else { p.1 }) - at);
        let n = poly.len();
        let mut out = Vec::with_capacity(n + 2);
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let (fa, fb) = (f(a), f(b));
            if fa >= 0.0 {
                out.push(a);
            }
            if (fa >= 0.0) != (fb >= 0.0) {
                let t = fa / (fa - fb);
                out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
        }
        poly = out;
        if poly.is_empty() {
            break;
        }
    }
    poly
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let prefix = str_param(p, "prefix").unwrap_or("Sheet ").to_string();
    // The area: a closed polyline, or the model's extents.
    let ring: Option<Vec<P2>> = match p.get("area") {
        Some(v) if !v.is_null() => {
            let h = v.as_str().and_then(Handle::parse_hex).or_else(|| v.as_u64().map(Handle)).ok_or_else(|| bad("mapbook", "`area` is a handle"))?;
            let d = s.doc()?;
            let e = d.entity(h).ok_or_else(|| bad("mapbook", format!("no object {}", h.hex())))?;
            let EntityKind::LwPolyline(pl) = &e.kind else { return Err(bad("mapbook", "the area is a closed polyline")) };
            let (pts, _) = lw_points(pl);
            let pts = open_ring(pts);
            if pts.len() < 3 || ring_area(&pts).abs() <= 0.0 {
                return Err(bad("mapbook", "the area is a closed polyline"));
            }
            Some(pts)
        }
        _ => None,
    };

    // The book made before goes first, so it isn't part of the extents.
    let mut deleted = 0;
    if bool_or(p, "replace", true) {
        let names: Vec<String> = {
            let d = s.doc()?;
            d.model
                .iter()
                .filter_map(|e| {
                    let i = e.common.xdata.iter().position(|t| t.code == 1001 && t.value == super::XDATA_APP)?;
                    e.common.xdata.get(i + 1)?.value.strip_prefix("book:sheet:").map(str::to_string)
                })
                .collect()
        };
        for n in names {
            if s.doc()?.layouts.iter().any(|l| l.name == n) && within(s, "layout.delete", &json!({ "name": n })).is_ok() {
                deleted += 1;
            }
        }
        out::erase_made(s, "book:")?;
    }

    let ext: [f64; 4] = match &ring {
        Some(r) => r.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |e, q| [e[0].min(q.0), e[1].min(q.1), e[2].max(q.0), e[3].max(q.1)]),
        None => {
            let b = s.doc()?.extents(&Space::Model);
            if b.is_empty() || !b.min.is_finite() || !b.max.is_finite() {
                return Err(bad("mapbook", "the drawing is empty: draw the site, or give `area`"));
            }
            [b.min.x, b.min.y, b.max.x, b.max.y]
        }
    };

    // The sheet: its paper, the viewport within its printable area, and the ground a viewport shows.
    let paper_name = str_param(p, "paper").unwrap_or("A3");
    let paper = cadcraft_render::paper_size(paper_name).ok_or_else(|| bad("mapbook", format!("no paper size {paper_name}")))?;
    let page = PageSetup {
        paper: paper.name.into(),
        width_mm: paper.width_mm,
        height_mm: paper.height_mm,
        landscape: bool_or(p, "landscape", true),
        paper_mm: Some(true),
        ..PageSetup::default()
    };
    let sheet = cadcraft_render::Sheet::from_page(&page, 1.0);
    let pr = sheet.printable;
    let vp = [pr.min.x, pr.min.y + TITLE_MM, pr.max.x, pr.max.y];
    let (vw, vh) = (vp[2] - vp[0], vp[3] - vp[1]);
    if vw <= 1.0 || vh <= 1.0 {
        return Err(bad("mapbook", "the paper leaves no room for a viewport"));
    }
    let scale = f64_or(p, "scale", 500.0);
    if !(scale.is_finite() && scale > 0.0) {
        return Err(bad("mapbook", "`scale` is the plan scale's n in 1:n"));
    }
    let m_per_unit = p.get("units").and_then(|u| u.get("h")).and_then(Value::as_f64).filter(|v| *v > 0.0).unwrap_or(1.0);
    let ground_per_mm = scale / 1000.0 / m_per_unit;
    let (tw, th) = (vw * ground_per_mm, vh * ground_per_mm);
    let overlap = f64_or(p, "overlap", 5.0).clamp(0.0, 50.0) / 100.0;
    let (sx, sy) = (tw * (1.0 - overlap), th * (1.0 - overlap));
    let (w, h) = ((ext[2] - ext[0]).max(1e-9), (ext[3] - ext[1]).max(1e-9));
    let cols = ((w - tw).max(0.0) / sx).ceil() as usize + 1;
    let rows = ((h - th).max(0.0) / sy).ceil() as usize + 1;
    if cols * rows > MAX_SHEETS {
        return Err(bad("mapbook", format!("{} sheets at 1:{scale}: a larger scale's n, or larger paper", cols * rows)));
    }
    // The grid centred on the area.
    let x0 = (ext[0] + ext[2]) / 2.0 - ((cols - 1) as f64 * sx + tw) / 2.0;
    let y1 = (ext[1] + ext[3]) / 2.0 + ((rows - 1) as f64 * sy + th) / 2.0;
    let mut tiles: Vec<(String, [f64; 4])> = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let (a, top) = (x0 + c as f64 * sx, y1 - r as f64 * sy);
            let t = [a, top - th, a + tw, top];
            let keep = match &ring {
                Some(rg) => {
                    let part = clip_rect(rg, t);
                    part.len() >= 3 && ring_area(&part).abs() > 1e-9 * tw * th || inside(((t[0] + t[2]) / 2.0, (t[1] + t[3]) / 2.0), rg)
                }
                None => true,
            };
            if keep {
                tiles.push((format!("{prefix}{}{}", row_name(r), c + 1), t));
            }
        }
    }
    let total = tiles.len();
    for (name, _) in &tiles {
        if s.doc()?.layouts.iter().any(|l| l.name.eq_ignore_ascii_case(name)) {
            return Err(bad("mapbook", format!("there is a layout {name} already: rename it, or give another `prefix`")));
        }
    }

    // A layout a sheet.
    let mut sheets = Vec::new();
    for (i, (name, t)) in tiles.iter().enumerate() {
        let made = within(s, "layout.new", &json!({ "name": name, "window": [[t[0], t[1]], [t[2], t[3]]] }))?;
        let vh_ = made["viewport"].as_str().and_then(Handle::parse_hex);
        {
            let d = s.doc_mut()?;
            if let Some(l) = d.layouts.iter_mut().find(|l| l.name == *name) {
                l.page = page.clone();
            }
            if let Some(h) = vh_ {
                d.modify_entity(h, |e| {
                    if let EntityKind::Viewport(v) = &mut e.kind {
                        v.center = Vec3::new((vp[0] + vp[2]) / 2.0, (vp[1] + vp[3]) / 2.0, 0.0);
                        (v.width, v.height) = (vw, vh);
                        v.view_center = Vec2::new((t[0] + t[2]) / 2.0, (t[1] + t[3]) / 2.0);
                        v.view_height = th;
                    }
                })?;
            }
        }
        // The sheet's title line, in paper space under the viewport.
        let title = format!("{name}  ({} of {total})    Scale 1:{}", i + 1, scale.round());
        let space = Space::Paper(name.clone());
        let common = Common { layer: "0".into(), xdata: xdata("book:title", &[]), ..Common::default() };
        s.doc_mut()?.add(&space, common, out::text((pr.min.x + 2.0, pr.min.y + TITLE_MM / 2.0), 0.0, 3.5, title, 0.0, true))?;
        sheets.push(json!({ "name": name, "window": [[t[0], t[1]], [t[2], t[3]]], "viewport": vh_.map(Handle::hex) }));
    }

    // The index: each sheet's outline and name in model space.
    if bool_or(p, "index", true) {
        out::ensure_layer(s, &OutLayer::new(LAYER, 6))?;
        let label_h = (tw.min(th) / 12.0).max(1e-6);
        for (name, t) in &tiles {
            let r = [(t[0], t[1]), (t[2], t[1]), (t[2], t[3]), (t[0], t[3])];
            add_on(s, LAYER, out::pline(&r, true, 0.0), xdata(&format!("book:sheet:{name}"), &[]))?;
            add_on(s, LAYER, out::text(((t[0] + t[2]) / 2.0, (t[1] + t[3]) / 2.0), 0.0, label_h, name.clone(), 0.0, false), xdata("book:label", &[]))?;
        }
    } else {
        // Still remember the sheets, so a rerun can find their layouts: an index on a layer that is off.
        out::ensure_layer(s, &OutLayer::new(LAYER, 6))?;
        if let Some(l) = s.doc_mut()?.layer_mut(LAYER) {
            l.on = false;
        }
        for (name, t) in &tiles {
            let r = [(t[0], t[1]), (t[2], t[1]), (t[2], t[3]), (t[0], t[3])];
            add_on(s, LAYER, out::pline(&r, true, 0.0), xdata(&format!("book:sheet:{name}"), &[]))?;
        }
    }
    s.echo(format!(
        "Map book: {total} sheets of {} {} at 1:{} ({rows} rows by {cols} columns, each {:.1} by {:.1} on the ground){}.",
        paper.name,
        if page.landscape { "landscape" } else { "portrait" },
        scale.round(),
        tw * m_per_unit,
        th * m_per_unit,
        if deleted > 0 { format!("; the {deleted} sheets made before deleted") } else { String::new() }
    ));
    Ok(json!({ "sheets": sheets, "rows": rows, "cols": cols, "sheetSize": [tw, th], "deleted": deleted }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rows_are_lettered() {
        assert_eq!(row_name(0), "A");
        assert_eq!(row_name(25), "Z");
        assert_eq!(row_name(26), "AA");
        assert_eq!(row_name(27), "AB");
    }

    #[test]
    fn a_site_becomes_sheets_at_scale_and_a_rerun_replaces_them() {
        let mut s = Session::new();
        s.execute("new.metric", &json!({})).or_else(|_| s.execute("new", &json!({}))).unwrap();
        // An L-shaped site 600 × 600 m with its upper right quarter missing.
        let site = [(0.0, 0.0), (600.0, 0.0), (600.0, 300.0), (300.0, 300.0), (300.0, 600.0), (0.0, 600.0)];
        let h = add_on(&mut s, "0", out::pline(&site, true, 0.0), Vec::new()).unwrap();
        let before = s.state().unwrap().undo.len();
        let r = s.execute("mapbook", &json!({ "area": h.hex(), "scale": 1000, "paper": "A3" })).unwrap();
        // A3 landscape: about 400 × 260 mm of viewport → about 400 × 260 m at 1:1000.
        let size = r["sheetSize"].as_array().unwrap();
        let (tw, th) = (size[0].as_f64().unwrap(), size[1].as_f64().unwrap());
        assert!(tw > 350.0 && tw < 420.0 && th > 200.0 && th < 290.0, "{tw} {th}");
        let sheets = r["sheets"].as_array().unwrap();
        assert!(!sheets.is_empty());
        // Each sheet's viewport shows exactly its window: 1 mm of paper is 1 m of ground.
        let d = s.doc().unwrap();
        for sh in sheets {
            let vh = Handle::parse_hex(sh["viewport"].as_str().unwrap()).unwrap();
            let name = sh["name"].as_str().unwrap();
            let e = d.space(&Space::Paper(name.into())).unwrap().get(vh).unwrap();
            let EntityKind::Viewport(v) = &e.kind else { panic!() };
            assert!((v.view_height / v.height - 1.0).abs() < 1e-9, "{} {}", v.view_height, v.height);
        }
        // The book is one undo step.
        assert_eq!(s.state().unwrap().undo.len(), before + 1);
        // A rerun at 1:500 replaces the sheets.
        let r2 = s.execute("mapbook", &json!({ "area": h.hex(), "scale": 500, "paper": "A3" })).unwrap();
        let n2 = r2["sheets"].as_array().unwrap().len();
        assert!(n2 > sheets.len());
        let books = s.doc().unwrap().layouts.iter().filter(|l| l.name.starts_with("Sheet ")).count();
        assert_eq!(books, n2);
        assert_eq!(r2["deleted"].as_u64().unwrap() as usize, sheets.len());
        // At 1:500 the missing quarter's sheets are left out.
        assert!(n2 < r2["rows"].as_u64().unwrap() as usize * r2["cols"].as_u64().unwrap() as usize, "{r2}");
    }
}
