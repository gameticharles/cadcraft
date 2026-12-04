//! Thematic maps (Spatial Manager's thematic maps): objects coloured by one of their attributes, closed figures
//! filled in the same colour, and a legend.
//!
//! Text values are categories, each its own colour. Numbers are put in classes of equal width or of equal count
//! (quantiles) on a light-to-dark ramp. Each object's own colour is kept in its xdata (`XPRESSTHEME`) and given
//! back by a rerun or by `clear`. Fills are solid hatches, half transparent, on C-THEME, under the legend there.

use cadcraft_color::{Color, Rgb};
use cadcraft_doc::{Common, EntityKind, Handle, Hatch, HatchLoop, RawTag, Transparency};
use cadcraft_geom::{PolyVertex, Vec2};
use serde_json::{Value, json};

use super::attrs;
use super::out::{self, OutLayer, xdata};
use super::sample::{lw_points, ring_area};
use crate::cmd::{bad, bool_or, f64_or, str_param, targets};
use crate::{Result, Session};

pub const PARAMS: &str = "{field?: the attribute to map (AREA and LENGTH are worked out when an object has none), handles? | layers?: (default: every object with the field), method?: categories | equal | quantile (categories for text, equal for numbers), classes?: for numbers (5), fill?: fill closed figures (true), transparency?: of the fills, percent (50), legend?: (true), at?: [x, y] the legend's top-left (default: right of the map), textHeight?, clear?: give the objects their own colours back and take the map away} → {classes: [{label, color, count}], mapped, skipped}";

/// The application name of the kept colours' xdata.
const APP: &str = "XPRESSTHEME";
const LAYER: &str = "C-THEME";

/// Categories' colours (distinct, and told apart by most colour-blind readers).
const CATEGORICAL: [[u8; 3]; 12] = [
    [0x4e, 0x79, 0xa7],
    [0xf2, 0x8e, 0x2b],
    [0x59, 0xa1, 0x4f],
    [0xe1, 0x57, 0x59],
    [0x76, 0xb7, 0xb2],
    [0xed, 0xc9, 0x48],
    [0xb0, 0x7a, 0xa1],
    [0xff, 0x9d, 0xa7],
    [0x9c, 0x75, 0x5f],
    [0x8c, 0xd1, 0x7d],
    [0x49, 0x98, 0x94],
    [0xba, 0xb0, 0xac],
];

/// The ramp for classes of numbers: pale yellow, orange, deep red.
const RAMP: [[u8; 3]; 3] = [[0xff, 0xf2, 0xae], [0xfd, 0x8d, 0x3c], [0xa5, 0x0f, 0x26]];

fn ramp(t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0) * 2.0;
    let (a, b, u) = if t <= 1.0 { (RAMP[0], RAMP[1], t) } else { (RAMP[1], RAMP[2], t - 1.0) };
    let mix = |i: usize| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * u).round() as u8;
    Rgb(mix(0), mix(1), mix(2))
}

fn category_color(i: usize) -> Rgb {
    let c = CATEGORICAL[i % CATEGORICAL.len()];
    // Past twelve, the same hues a shade darker each round.
    let k = 1.0 - 0.22 * (i / CATEGORICAL.len()) as f64;
    let f = |v: u8| (f64::from(v) * k.max(0.3)).round() as u8;
    Rgb(f(c[0]), f(c[1]), f(c[2]))
}

/// The object's own colour, kept when the map was made.
fn kept(tags: &[RawTag]) -> Option<Color> {
    let i = tags.iter().position(|t| t.code == 1001 && t.value == APP)?;
    tags.get(i + 1).filter(|t| t.code == 1000).and_then(|t| serde_json::from_str(&t.value).ok())
}

/// The xdata without the kept colour, and with `color` kept when given.
fn keep(tags: &[RawTag], color: Option<Color>) -> Vec<RawTag> {
    let mut out = Vec::with_capacity(tags.len() + 2);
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
    if let Some(c) = color {
        out.push(RawTag { code: 1001, value: APP.into() });
        out.push(RawTag { code: 1000, value: serde_json::to_string(&c).unwrap_or_default() });
    }
    out
}

/// Give every mapped object its own colour back and erase the fills and legend; how many were given back.
fn clear(s: &mut Session) -> Result<usize> {
    let space = s.space();
    let d = s.doc_mut()?;
    let mapped: Vec<Handle> = d.space(&space).map(|st| st.iter().filter(|e| kept(&e.common.xdata).is_some()).map(|e| e.handle).collect()).unwrap_or_default();
    let n = mapped.len();
    if let Some(store) = d.space_mut(&space) {
        for h in mapped {
            let Some(mut e) = store.get(h).map(|e| (**e).clone()) else { continue };
            if let Some(c) = kept(&e.common.xdata) {
                e.common.color = c;
            }
            e.common.xdata = keep(&e.common.xdata, None);
            store.replace(e);
        }
    }
    out::erase_made(s, "theme:")?;
    Ok(n)
}

/// A closed figure's ring and area, or a line's length, for AREA and LENGTH.
fn measures(kind: &EntityKind) -> (Option<Vec<(f64, f64)>>, Option<f64>, Option<f64>) {
    match kind {
        EntityKind::LwPolyline(pl) => {
            let (pts, closed) = lw_points(pl);
            let n = pts.len();
            let len: f64 = (0..n.saturating_sub(usize::from(!closed))).map(|i| (pts[(i + 1) % n].0 - pts[i].0).hypot(pts[(i + 1) % n].1 - pts[i].1)).sum();
            if closed && n >= 3 {
                let a = ring_area(&pts).abs();
                (Some(pts), Some(a), Some(len))
            } else {
                (None, None, Some(len))
            }
        }
        EntityKind::Circle(c) => (None, Some(std::f64::consts::PI * c.radius * c.radius), Some(std::f64::consts::TAU * c.radius)),
        EntityKind::Line(l) => (None, None, Some((l.b.x - l.a.x).hypot(l.b.y - l.a.y))),
        _ => (None, None, None),
    }
}

fn number(v: &str) -> Option<f64> {
    v.trim().replace(',', "").trim_end_matches(['%', ' ']).parse::<f64>().ok().filter(|x| x.is_finite())
}

/// Round a class break for the legend: enough figures to tell neighbours apart.
fn tidy(v: f64, step: f64) -> String {
    let d = if step <= 0.0 || !step.is_finite() { 2 } else { (-(step.log10().floor()) + 1.0).clamp(0.0, 6.0) as usize };
    format!("{v:.d$}")
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    if bool_or(p, "clear", false) {
        let n = clear(s)?;
        s.echo(format!("Thematic map taken away; {n} objects have their own colours back."));
        return Ok(json!({ "restored": n }));
    }
    let field = str_param(p, "field").ok_or_else(|| bad("thematic", "`field` is the attribute to map"))?.trim().to_string();
    // A rerun starts from the objects' own colours.
    clear(s)?;
    let layers: Option<Vec<String>> = p.get("layers").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_ascii_lowercase).collect());
    let picked = if layers.is_some() || p.get("handles").is_none() { Vec::new() } else { targets(s, p)? };
    let space = s.space();
    // Each object with the field: its value, its ring if closed.
    let mut items: Vec<(Handle, String, Option<Vec<(f64, f64)>>)> = Vec::new();
    let mut skipped = 0;
    let mut ext: Option<[f64; 4]> = None;
    {
        let d = s.doc()?;
        let store = d.space(&space).ok_or_else(|| bad("thematic", "no space to map"))?;
        for e in store.iter() {
            if !picked.is_empty() && !picked.contains(&e.handle) {
                continue;
            }
            if let Some(ls) = &layers
                && !ls.contains(&e.common.layer.to_ascii_lowercase())
            {
                continue;
            }
            if out::made_as(&e.common.xdata, "theme:") {
                continue;
            }
            let fields = attrs::read(&e.common.xdata);
            let (ring, area, length) = measures(&e.kind);
            let value = fields.iter().find(|(k, _)| k.eq_ignore_ascii_case(&field)).map(|(_, v)| v.clone()).or_else(|| match field.to_ascii_uppercase().as_str() {
                // Worked out only for objects that are mapped anyway (with attributes, or picked).
                "AREA" if !fields.is_empty() || !picked.is_empty() => area.map(|a| format!("{a:.4}")),
                "LENGTH" if !fields.is_empty() || !picked.is_empty() => length.map(|l| format!("{l:.4}")),
                _ => None,
            });
            match value {
                Some(v) if !v.trim().is_empty() => {
                    if let Some(r) = &ring {
                        for q in r {
                            let x = ext.get_or_insert([q.0, q.1, q.0, q.1]);
                            *x = [x[0].min(q.0), x[1].min(q.1), x[2].max(q.0), x[3].max(q.1)];
                        }
                    }
                    items.push((e.handle, v, ring));
                }
                _ => skipped += usize::from(!picked.is_empty()),
            }
        }
    }
    if items.is_empty() {
        return Err(bad("thematic", format!("no object has a {field} attribute")));
    }
    // Classes.
    let numbers: Vec<Option<f64>> = items.iter().map(|(_, v, _)| number(v)).collect();
    let all_numbers = numbers.iter().all(Option::is_some);
    let method = str_param(p, "method").map(str::to_ascii_lowercase).unwrap_or_else(|| if all_numbers { "equal".into() } else { "categories".into() });
    let mut classes: Vec<(String, Rgb, usize)> = Vec::new();
    let mut class_of: Vec<usize> = Vec::with_capacity(items.len());
    if method == "categories" || !all_numbers {
        let mut names: Vec<String> = Vec::new();
        for (_, v, _) in &items {
            if !names.contains(v) {
                names.push(v.clone());
            }
        }
        if names.len() > 60 {
            return Err(bad("thematic", format!("{field} has {} different values: map it as numbers (method equal or quantile), or another field", names.len())));
        }
        names.sort_by(|a, b| match (number(a), number(b)) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            _ => a.to_lowercase().cmp(&b.to_lowercase()),
        });
        for (i, n) in names.iter().enumerate() {
            classes.push((n.clone(), category_color(i), 0));
        }
        for (_, v, _) in &items {
            class_of.push(names.iter().position(|n| n == v).unwrap_or(0));
        }
    } else {
        let xs: Vec<f64> = numbers.iter().map(|x| x.unwrap_or(0.0)).collect();
        let k = p.get("classes").and_then(Value::as_u64).unwrap_or(5).clamp(2, 12) as usize;
        let (lo, hi) = (xs.iter().copied().fold(f64::INFINITY, f64::min), xs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        let breaks: Vec<f64> = if method == "quantile" {
            let mut sorted = xs.clone();
            sorted.sort_by(f64::total_cmp);
            let mut b: Vec<f64> = (1..k).map(|i| sorted[(i * sorted.len() / k).min(sorted.len() - 1)]).collect();
            b.dedup();
            b
        } else {
            (1..k).map(|i| lo + (hi - lo) * i as f64 / k as f64).collect()
        };
        let edges: Vec<f64> = std::iter::once(lo).chain(breaks.iter().copied()).chain(std::iter::once(hi)).collect();
        let n = edges.len() - 1;
        let step = (hi - lo) / k as f64;
        for i in 0..n {
            let label = format!("{} – {}", tidy(edges[i], step), tidy(edges[i + 1], step));
            classes.push((label, ramp(if n > 1 { i as f64 / (n - 1) as f64 } else { 0.5 }), 0));
        }
        for x in &xs {
            // In the class whose upper edge it doesn't pass (the top edge is in the last class).
            class_of.push(edges[1..].iter().position(|e| x <= e).unwrap_or(n - 1).min(n - 1));
        }
    }
    for c in &class_of {
        classes[*c].2 += 1;
    }

    // Colour the objects, keeping their own colours.
    {
        let d = s.doc_mut()?;
        if let Some(store) = d.space_mut(&space) {
            for ((h, _, _), c) in items.iter().zip(&class_of) {
                let Some(mut e) = store.get(*h).map(|e| (**e).clone()) else { continue };
                e.common.xdata = keep(&e.common.xdata, Some(e.common.color));
                e.common.color = Color::True(classes[*c].1);
                store.replace(e);
            }
        }
    }
    out::ensure_layer(s, &OutLayer::new(LAYER, 8))?;
    let transparency = f64_or(p, "transparency", 50.0).clamp(0.0, 90.0) as u8;
    let add = |s: &mut Session, kind: EntityKind, color: Option<Rgb>, what: &str| -> Result<Handle> {
        let common = Common {
            layer: LAYER.into(),
            color: color.map_or(Color::ByLayer, Color::True),
            transparency: if color.is_some() && what == "theme:fill" { Transparency::Percent(transparency) } else { Transparency::ByLayer },
            xdata: xdata(what, &[]),
            ..Common::default()
        };
        Ok(s.doc_mut()?.add(&space, common, kind)?)
    };
    let solid = |ring: &[(f64, f64)]| {
        EntityKind::Hatch(Hatch {
            pattern: "SOLID".into(),
            solid: true,
            loops: vec![HatchLoop { vertices: ring.iter().map(|q| PolyVertex::new(Vec2::new(q.0, q.1))).collect(), outer: true, boundary_flags: None, sources: Vec::new() }],
            scale: 1.0,
            angle: 0.0,
            associative: false,
            style: 0,
            elevation: 0.0,
            gradient: None,
            origin: Vec2::new(0.0, 0.0),
            background: None,
            pattern_lines: Vec::new(),
        })
    };
    let mut fills = 0;
    if bool_or(p, "fill", true) {
        for ((_, _, ring), c) in items.iter().zip(&class_of) {
            if let Some(r) = ring {
                add(s, solid(r), Some(classes[*c].1), "theme:fill")?;
                fills += 1;
            }
        }
    }
    // The legend: a swatch and a label a class, under the field's name.
    if bool_or(p, "legend", true) {
        let e = ext.unwrap_or([0.0, 0.0, 10.0, 10.0]);
        let span = (e[2] - e[0]).max(e[3] - e[1]).max(1e-6);
        let th = f64_or(p, "textHeight", (span / 50.0).max(1e-3));
        let (x0, y0) = match p.get("at").and_then(Value::as_array) {
            Some(a) => (a.first().and_then(Value::as_f64).unwrap_or(0.0), a.get(1).and_then(Value::as_f64).unwrap_or(0.0)),
            None => (e[2] + span * 0.08, e[3]),
        };
        add(s, out::text((x0, y0), 0.0, th * 1.2, field.clone(), 0.0, true), None, "theme:legend")?;
        for (i, (label, color, count)) in classes.iter().enumerate() {
            let y = y0 - th * 2.2 * (i as f64 + 1.0);
            let sq = [(x0, y - th * 0.6), (x0 + th * 1.6, y - th * 0.6), (x0 + th * 1.6, y + th * 0.6), (x0, y + th * 0.6)];
            add(s, solid(&sq), Some(*color), "theme:legend")?;
            add(s, out::pline(&sq, true, 0.0), None, "theme:legend")?;
            add(s, out::text((x0 + th * 2.2, y), 0.0, th, format!("{label}  ({count})"), 0.0, true), None, "theme:legend")?;
        }
    }
    s.echo(format!("Thematic map of {field}: {} objects in {} classes; {fills} figures filled.", items.len(), classes.len()));
    Ok(json!({
        "classes": classes.iter().map(|(l, c, n)| json!({ "label": l, "color": format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2), "count": n })).collect::<Vec<_>>(),
        "mapped": items.len(),
        "filled": fills,
        "skipped": skipped,
        "method": if all_numbers && method != "categories" { method } else { "categories".into() },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lot(s: &mut Session, x: f64, w: f64, zone: &str, color: Color) -> Handle {
        let tags = attrs::write(&[], &[("ZONE".into(), zone.into())]);
        let h = out::add_on(s, "0", out::pline(&[(x, 0.0), (x + w, 0.0), (x + w, 10.0), (x, 10.0)], true, 0.0), tags).unwrap();
        let space = s.space();
        let store = s.doc_mut().unwrap().space_mut(&space).unwrap();
        let mut e = (**store.get(h).unwrap()).clone();
        e.common.color = color;
        store.replace(e);
        h
    }

    fn color_of(s: &Session, h: Handle) -> Color {
        s.doc().unwrap().entity(h).unwrap().common.color
    }

    #[test]
    fn categories_colour_each_value_and_clear_gives_colours_back() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let red = Color::from_aci(1);
        let a = lot(&mut s, 0.0, 10.0, "R1", red);
        let b = lot(&mut s, 10.0, 10.0, "C2", Color::ByLayer);
        let c = lot(&mut s, 20.0, 10.0, "R1", Color::ByLayer);
        let r = run(&mut s, &json!({ "field": "zone" })).unwrap();
        assert_eq!(r["classes"].as_array().unwrap().len(), 2);
        assert_eq!(r["mapped"], 3);
        assert_eq!(r["filled"], 3);
        assert_eq!(color_of(&s, a), color_of(&s, c));
        assert_ne!(color_of(&s, a), color_of(&s, b));
        // A rerun keeps the colours each object had before any map.
        run(&mut s, &json!({ "field": "ZONE" })).unwrap();
        run(&mut s, &json!({ "clear": true })).unwrap();
        assert_eq!(color_of(&s, a), red);
        assert_eq!(color_of(&s, b), Color::ByLayer);
        let left = s.doc().unwrap().model.iter().filter(|e| out::made_as(&e.common.xdata, "theme:")).count();
        assert_eq!(left, 0);
    }

    #[test]
    fn numbers_fall_in_equal_classes_and_area_is_worked_out() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let hs: Vec<Handle> = [10.0, 20.0, 30.0, 40.0].iter().enumerate().map(|(i, w)| lot(&mut s, i as f64 * 50.0, *w, "R1", Color::ByLayer)).collect();
        // Areas 100, 200, 300, 400 in two classes: 100–250 and 250–400.
        let r = run(&mut s, &json!({ "field": "AREA", "classes": 2, "fill": false })).unwrap();
        let counts: Vec<u64> = r["classes"].as_array().unwrap().iter().map(|c| c["count"].as_u64().unwrap()).collect();
        assert_eq!(counts, vec![2, 2], "{r}");
        assert_eq!(color_of(&s, hs[0]), color_of(&s, hs[1]));
        assert_ne!(color_of(&s, hs[1]), color_of(&s, hs[2]));
        let q = run(&mut s, &json!({ "field": "AREA", "method": "quantile", "classes": 4 })).unwrap();
        assert_eq!(q["classes"].as_array().unwrap().len(), 4);
    }
}
