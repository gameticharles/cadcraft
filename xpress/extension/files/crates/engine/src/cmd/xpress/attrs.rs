//! GIS attributes on drawing objects (Spatial Manager's object data): named text fields on any object, kept as
//! xdata under the application `XPRESSGIS` (`1000` name, `1000` value, in pairs), so they survive DXF and DWG and
//! go with the object when it is copied. Import fills them from a file's fields; export writes them back.
//!
//! - ATTRIBUTES: read the fields of objects, or set or remove some.
//! - ATTRIBUTES.SELECT: select the objects whose field compares with a value as asked (a query).
//! - ATTRIBUTES.LABEL: write a field (or a template of several) on each object: beside a point, along a line at
//!   its middle, at the middle of a closed figure.

use cadcraft_doc::{EntityKind, Handle, RawTag};
use serde_json::{Map, Value, json};

use super::out::{OutLayer, add_on, ensure_layer, erase_made, xdata};
use crate::cmd::{bad, bool_or, f64_or, str_param, targets};
use crate::{Result, Session};

/// The application name of the attributes' xdata.
pub const APP: &str = "XPRESSGIS";
/// Longest value kept (a DXF xdata string holds 255 bytes).
const MAX_VALUE: usize = 255;

/// The object's fields, in their order.
pub fn read(tags: &[RawTag]) -> Vec<(String, String)> {
    let Some(start) = tags.iter().position(|t| t.code == 1001 && t.value == APP) else { return Vec::new() };
    let body: Vec<&RawTag> = tags[start + 1..].iter().take_while(|t| t.code != 1001).filter(|t| t.code == 1000).collect();
    body.chunks(2).filter_map(|c| Some((c.first()?.value.clone(), c.get(1).map_or_else(String::new, |v| v.value.clone())))).collect()
}

fn clip(s: &str) -> String {
    if s.len() <= MAX_VALUE {
        return s.to_string();
    }
    let mut end = MAX_VALUE;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// The object's xdata with its fields replaced by `attrs` (none: the block is taken away).
pub fn write(tags: &[RawTag], attrs: &[(String, String)]) -> Vec<RawTag> {
    let mut out: Vec<RawTag> = Vec::with_capacity(tags.len() + attrs.len() * 2 + 1);
    let mut i = 0;
    while i < tags.len() {
        if tags[i].code == 1001 && tags[i].value == APP {
            i += 1;
            while i < tags.len() && tags[i].code != 1001 {
                i += 1;
            }
            continue;
        }
        out.push(tags[i].clone());
        i += 1;
    }
    if !attrs.is_empty() {
        out.push(RawTag { code: 1001, value: APP.into() });
        for (k, v) in attrs {
            out.push(RawTag { code: 1000, value: clip(k) });
            out.push(RawTag { code: 1000, value: clip(v) });
        }
    }
    out
}

/// A JSON value as a field's text.
pub fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

pub const PARAMS: &str = "{handles?: (default: the selection), set?: {field: value, …} (null removes a field)} → {objects: [{handle, type, layer, attributes: {field: value}}], fields: [names in use]}";
pub const SELECT_PARAMS: &str = "{field, op?: \"=\" | \"!=\" | \"<\" | \"<=\" | \">\" | \">=\" | \"contains\" | \"starts\" | \"exists\" (=), value?, layers?: [names], add?: add to the selection (false)} → {selected}";
pub const LABEL_PARAMS: &str = "{field? | text?: \"{NAME} {AREA}\" (fields, and AREA, LENGTH, LAYER, HANDLE worked out), handles?: (default: the selection, else every object with fields), textHeight?, decimals?: for AREA and LENGTH (2), layer?: (C-ANNO-ATTR), replace?: erase the labels drawn before (true)} → {labels}";

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let hs = targets(s, p)?;
    if hs.is_empty() {
        return Err(bad("attributes", "select objects first, or give `handles`"));
    }
    let set: Option<Map<String, Value>> = p.get("set").and_then(Value::as_object).cloned();
    let space = s.space();
    let mut objects = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let d = s.doc_mut()?;
    let store = d.space_mut(&space).ok_or_else(|| bad("attributes", "no space"))?;
    for h in hs {
        let Some(mut e) = store.get(h).map(|e| (**e).clone()) else { continue };
        let mut attrs = read(&e.common.xdata);
        if let Some(set) = &set {
            for (k, v) in set {
                let k = k.trim();
                if k.is_empty() {
                    continue;
                }
                match v {
                    Value::Null => attrs.retain(|(n, _)| n != k),
                    v => match attrs.iter_mut().find(|(n, _)| n == k) {
                        Some(slot) => slot.1 = value_text(v),
                        None => attrs.push((k.to_string(), value_text(v))),
                    },
                }
            }
            e.common.xdata = write(&e.common.xdata, &attrs);
            store.replace(e.clone());
        }
        for (k, _) in &attrs {
            if !fields.contains(k) {
                fields.push(k.clone());
            }
        }
        let map: Map<String, Value> = attrs.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
        objects.push(json!({ "handle": h.hex(), "type": e.kind.type_name(), "layer": e.common.layer, "attributes": map }));
    }
    if set.is_some() {
        s.echo(format!("Attributes set on {} objects.", objects.len()));
    }
    Ok(json!({ "objects": objects, "fields": fields }))
}

/// Whether `have` compares with `want` as `op` asks: as numbers when both are numbers, else as text (any case).
pub fn compare(have: Option<&str>, op: &str, want: &str) -> bool {
    let Some(have) = have else { return op == "!=" };
    if op == "exists" {
        return true;
    }
    let (a, b) = (have.trim(), want.trim());
    if let (Ok(x), Ok(y)) = (a.parse::<f64>(), b.parse::<f64>()) {
        return match op {
            "=" | "==" => x == y,
            "!=" | "<>" => x != y,
            "<" => x < y,
            "<=" => x <= y,
            ">" => x > y,
            ">=" => x >= y,
            "contains" => a.contains(b),
            "starts" => a.starts_with(b),
            _ => false,
        };
    }
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    match op {
        "=" | "==" => a == b,
        "!=" | "<>" => a != b,
        "<" => a < b,
        "<=" => a <= b,
        ">" => a > b,
        ">=" => a >= b,
        "contains" => a.contains(&b),
        "starts" => a.starts_with(&b),
        _ => false,
    }
}

pub fn run_select(s: &mut Session, p: &Value) -> Result<Value> {
    let field = str_param(p, "field").ok_or_else(|| bad("attributes.select", "`field` is the attribute to test"))?;
    let op = str_param(p, "op").unwrap_or("=");
    if !["=", "==", "!=", "<>", "<", "<=", ">", ">=", "contains", "starts", "exists"].contains(&op) {
        return Err(bad("attributes.select", "`op` is =, !=, <, <=, >, >=, contains, starts or exists"));
    }
    let want = p.get("value").map(value_text).unwrap_or_default();
    let layers: Option<Vec<String>> = p.get("layers").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_lowercase).collect());
    let space = s.space();
    let d = s.doc()?;
    let mut hit: Vec<Handle> = d
        .space(&space)
        .map(|st| {
            st.iter()
                .filter(|e| layers.as_ref().is_none_or(|ls| ls.contains(&e.common.layer.to_lowercase())))
                .filter(|e| {
                    let a = read(&e.common.xdata);
                    !a.is_empty() && compare(a.iter().find(|(k, _)| k.eq_ignore_ascii_case(field)).map(|(_, v)| v.as_str()), op, &want)
                })
                .map(|e| e.handle)
                .collect()
        })
        .unwrap_or_default();
    if bool_or(p, "add", false) {
        let mut sel = s.selection();
        sel.retain(|h| !hit.contains(h));
        sel.append(&mut hit);
        hit = sel;
    }
    let n = hit.len();
    s.set_selection(hit);
    s.echo(format!("{n} objects selected where {field} {op} {want}."));
    Ok(json!({ "selected": n }))
}

/// Where a label goes on an object, its rotation (radians), and the object's area and length.
fn place(kind: &EntityKind) -> Option<((f64, f64, f64), f64, Option<f64>, Option<f64>)> {
    let ring = |pts: &[(f64, f64)]| {
        let n = pts.len();
        let a2: f64 = (0..n).map(|i| pts[i].0 * pts[(i + 1) % n].1 - pts[(i + 1) % n].0 * pts[i].1).sum();
        if a2.abs() < 1e-12 {
            let c = pts.iter().fold((0.0, 0.0), |s, q| (s.0 + q.0, s.1 + q.1));
            return (c.0 / n as f64, c.1 / n as f64, 0.0);
        }
        let (mut cx, mut cy) = (0.0, 0.0);
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let w = a.0 * b.1 - b.0 * a.1;
            cx += (a.0 + b.0) * w;
            cy += (a.1 + b.1) * w;
        }
        (cx / (3.0 * a2), cy / (3.0 * a2), a2.abs() / 2.0)
    };
    let along = |pts: &[(f64, f64)]| {
        let total: f64 = pts.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
        let mut left = total / 2.0;
        for w in pts.windows(2) {
            let d = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
            if d >= left && d > 0.0 {
                let t = left / d;
                let mut rot = (w[1].1 - w[0].1).atan2(w[1].0 - w[0].0);
                if rot.abs() > std::f64::consts::FRAC_PI_2 {
                    rot += std::f64::consts::PI;
                }
                return ((w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t), rot, total);
            }
            left -= d;
        }
        (pts.first().copied().unwrap_or((0.0, 0.0)), 0.0, total)
    };
    Some(match kind {
        EntityKind::Point(pt) => ((pt.p.x, pt.p.y, pt.p.z), 0.0, None, None),
        EntityKind::Insert(i) => ((i.insert.x, i.insert.y, i.insert.z), 0.0, None, None),
        EntityKind::Circle(c) => ((c.center.x, c.center.y, c.center.z), 0.0, Some(std::f64::consts::PI * c.radius * c.radius), Some(std::f64::consts::TAU * c.radius)),
        EntityKind::Line(l) => {
            let ((x, y), r, len) = along(&[(l.a.x, l.a.y), (l.b.x, l.b.y)]);
            ((x, y, l.a.z), r, None, Some(len))
        }
        EntityKind::LwPolyline(pl) => {
            let pts: Vec<(f64, f64)> = pl.vertices.iter().map(|v| (v.p.x, v.p.y)).collect();
            if pts.is_empty() {
                return None;
            }
            if pl.closed && pts.len() >= 3 {
                let (x, y, a) = ring(&pts);
                let mut loop_pts = pts.clone();
                loop_pts.push(pts[0]);
                let len: f64 = loop_pts.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum();
                ((x, y, pl.elevation), 0.0, Some(a), Some(len))
            } else {
                let ((x, y), r, len) = along(&pts);
                ((x, y, pl.elevation), r, None, Some(len))
            }
        }
        EntityKind::Polyline3d(pl) => {
            let pts: Vec<(f64, f64)> = pl.points.iter().map(|q| (q.x, q.y)).collect();
            if pts.is_empty() {
                return None;
            }
            let ((x, y), r, len) = along(&pts);
            ((x, y, pl.points[0].z), r, None, Some(len))
        }
        _ => return None,
    })
}

/// `template` with `{FIELD}` filled from `attrs` (any case) and the worked-out AREA, LENGTH, LAYER, HANDLE.
pub fn fill(template: &str, attrs: &[(String, String)], extra: &[(&str, String)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find('}') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let key = &rest[i + 1..i + j];
        let v = attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.clone())
            .or_else(|| extra.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.clone()))
            .unwrap_or_default();
        out.push_str(&v);
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}

pub fn run_label(s: &mut Session, p: &Value) -> Result<Value> {
    let template = match (str_param(p, "text"), str_param(p, "field")) {
        (Some(t), _) => t.to_string(),
        (None, Some(f)) => format!("{{{f}}}"),
        _ => return Err(bad("attributes.label", "give `field` or a `text` like \"{NAME} {AREA}\"")),
    };
    let decimals = f64_or(p, "decimals", 2.0).clamp(0.0, 6.0) as usize;
    let mut hs = targets(s, p)?;
    let space = s.space();
    let d = s.doc()?;
    if hs.is_empty() {
        hs = d.space(&space).map(|st| st.iter().filter(|e| !read(&e.common.xdata).is_empty()).map(|e| e.handle).collect()).unwrap_or_default();
    }
    let mut todo = Vec::new();
    let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for h in &hs {
        let Some(e) = d.entity(*h) else { continue };
        if super::out::made_as(&e.common.xdata, "attrlabel") {
            continue;
        }
        let Some((at, rot, area, len)) = place(&e.kind) else { continue };
        let attrs = read(&e.common.xdata);
        let extra = [
            ("AREA", area.map_or_else(String::new, |a| format!("{a:.decimals$}"))),
            ("LENGTH", len.map_or_else(String::new, |l| format!("{l:.decimals$}"))),
            ("LAYER", e.common.layer.clone()),
            ("HANDLE", h.hex()),
        ];
        let text = fill(&template, &attrs, &extra);
        if text.trim().is_empty() {
            continue;
        }
        (x0, x1, y0, y1) = (x0.min(at.0), x1.max(at.0), y0.min(at.1), y1.max(at.1));
        todo.push((at, rot, text, matches!(e.kind, EntityKind::Point(_) | EntityKind::Insert(_))));
    }
    let span = (x1 - x0).max(y1 - y0);
    let height = f64_or(p, "textHeight", if span.is_finite() && span > 0.0 { span / 100.0 } else { 1.0 });
    let layer = OutLayer::new(str_param(p, "layer").unwrap_or("C-ANNO-ATTR"), 7);
    let erased = if bool_or(p, "replace", true) { erase_made(s, "attrlabel")? } else { 0 };
    ensure_layer(s, &layer)?;
    let n = todo.len();
    for ((x, y, z), rot, text, beside) in todo {
        let (at, left) = if beside { ((x + height * 0.6, y + height * 0.6), true) } else { ((x, y), false) };
        add_on(s, &layer.name, super::out::text(at, z, height, text, rot, left), xdata("attrlabel", &[]))?;
    }
    s.echo(format!("{n} labels written."));
    Ok(json!({ "labels": n, "erased": erased }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn fields_round_trip_beside_other_xdata() {
        let other = xdata("pt:7", &[1.0]);
        let tags = write(&other, &[("NAME".into(), "Plot 12".into()), ("AREA".into(), "450.5".into())]);
        assert_eq!(read(&tags), vec![("NAME".to_string(), "Plot 12".to_string()), ("AREA".to_string(), "450.5".to_string())]);
        assert!(super::super::out::made_as(&tags, "pt:7"), "the other application's xdata is kept");
        let cleared = write(&tags, &[]);
        assert_eq!(cleared, other);
    }

    #[test]
    fn comparisons_and_templates() {
        assert!(compare(Some("12.5"), ">", "9"));
        assert!(!compare(Some("12.5"), "<", "9"));
        assert!(compare(Some("Residential"), "=", "residential"));
        assert!(compare(Some("Plot 12"), "starts", "plot"));
        assert!(compare(None, "!=", "x"));
        assert!(!compare(None, "exists", ""));
        assert_eq!(fill("{name}: {AREA} m²", &[("NAME".into(), "Plot 12".into())], &[("AREA", "450.50".into())]), "Plot 12: 450.50 m²");
    }

    #[test]
    fn set_select_and_label_in_a_session() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let a = s.execute("pline", &json!({ "points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
        let ha = a["handle"].as_str().map(str::to_string).or_else(|| a["handles"][0].as_str().map(str::to_string)).unwrap();
        let b = s.execute("point", &json!({ "at": [20, 20] })).unwrap();
        let hb = b["handle"].as_str().map(str::to_string).or_else(|| b["handles"][0].as_str().map(str::to_string)).unwrap();
        s.execute("attributes", &json!({ "handles": [ha], "set": { "NAME": "Plot 12", "USE": "residential" } })).unwrap();
        s.execute("attributes", &json!({ "handles": [hb], "set": { "NAME": "BM 4", "USE": "control" } })).unwrap();
        let r = s.execute("attributes", &json!({ "handles": [ha] })).unwrap();
        assert_eq!(r["objects"][0]["attributes"]["USE"], "residential");
        let q = s.execute("attributes.select", &json!({ "field": "use", "value": "Residential" })).unwrap();
        assert_eq!(q["selected"], 1);
        let l = s.execute("attributes.label", &json!({ "handles": [ha, hb], "text": "{NAME} {AREA}" })).unwrap();
        assert_eq!(l["labels"], 2);
        s.execute("attributes", &json!({ "handles": [ha], "set": { "USE": null } })).unwrap();
        let r = s.execute("attributes", &json!({ "handles": [ha] })).unwrap();
        assert!(r["objects"][0]["attributes"].get("USE").is_none());
    }
}
