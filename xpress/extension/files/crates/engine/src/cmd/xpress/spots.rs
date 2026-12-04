//! SPOTHEIGHTS: the elevation written beside each point, thinned for a readable plan as Xpress Survey thins its
//! spot heights (src/survey/topo-engine.ts `thinSpotHeights`: the highs and lows first, spread out, then evenly
//! through the rest). GRIDHEIGHTS: the ground's height read from the surface at the nodes of a square grid, as a
//! cross and its elevation (Carlson's grid of spot elevations), inside a boundary or over the surface.

use serde_json::{Value, json};

use super::out::{OutLayer, add_on, ensure_layer, erase_made, pline, text, xdata};
use super::sample::{Locator, P2, inside, line_points, open_ring};
use super::surface::{self, Tin};
use crate::cmd::{bad, bool_or, f64_or, str_param};
use crate::{Result, Session};

pub const SPOT_PARAMS: &str = "{layers? | handles?: the points (default: the selection, or the whole drawing), density?: all | medium (70%) | low (50%) | sparse (20%) (default all), decimals?: (2), textHeight?: (default: the site's size / 100, as contour labels), marker?: draw a small cross at each (false: the points show themselves), layer?: (C-TOPO-SPOT), replace?: erase the spot heights drawn before (true)} → {labels, of}";
pub const GRID_PARAMS: &str = "{layers? | handles?: the ground, spacing?: grid spacing (default: about 20 nodes across), boundary?: handle of a closed polyline, decimals?: (2), textHeight?: (the site's size / 100, at most spacing / 8 so labels keep apart), layer?: (C-TOPO-GRID), replace?: (true)} → {nodes, spacing}";

/// Most labels one run writes.
const MAX_LABELS: usize = 50_000;

/// The points to label, by density: all, or a share of them, the highest and lowest first, kept apart.
pub fn thin(points: &[[f64; 3]], density: &str) -> Vec<[f64; 3]> {
    let ratio = match density {
        "sparse" => 0.2,
        "low" => 0.5,
        "medium" => 0.7,
        _ => return points.to_vec(),
    };
    let n = points.len();
    let target = ((n as f64 * ratio).round() as usize).clamp(1, n.max(1));
    if n <= 1 || target >= n {
        return points.to_vec();
    }
    let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for p in points {
        (x0, x1, y0, y1) = (x0.min(p[0]), x1.max(p[0]), y0.min(p[1]), y1.max(p[1]));
    }
    let mean = points.iter().map(|p| p[2]).sum::<f64>() / n as f64;
    let spacing = ((x1 - x0).max(1.0) * (y1 - y0).max(1.0) / n as f64).sqrt();
    let apart = spacing * if ratio == 0.2 { 1.35 } else if ratio == 0.5 { 0.8 } else { 0.5 };
    let cell = if apart > 0.0 { apart } else { 1.0 };
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| (points[b][2] - mean).abs().total_cmp(&(points[a][2] - mean).abs()));
    let mut cells: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    let mut picked = vec![false; n];
    let mut chosen = Vec::with_capacity(target);
    for i in order {
        if chosen.len() >= target {
            break;
        }
        let p = points[i];
        let (ci, cj) = (((p[0] - x0) / cell).floor() as i64, ((p[1] - y0) / cell).floor() as i64);
        let near = (-1..=1).any(|dj| {
            (-1..=1).any(|di| {
                cells.get(&(ci + di, cj + dj)).is_some_and(|b| b.iter().any(|&k| (points[k][0] - p[0]).powi(2) + (points[k][1] - p[1]).powi(2) < apart * apart))
            })
        });
        if !near {
            cells.entry((ci, cj)).or_default().push(i);
            picked[i] = true;
            chosen.push(i);
        }
    }
    // Evenly through the rest to make up the share.
    let rest: Vec<usize> = (0..n).filter(|&i| !picked[i]).collect();
    let needed = target - chosen.len();
    if needed > 0 && !rest.is_empty() {
        let step = rest.len() as f64 / needed as f64;
        for k in 0..needed.min(rest.len()) {
            chosen.push(rest[((k as f64 * step).floor() as usize).min(rest.len() - 1)]);
        }
    }
    chosen.into_iter().map(|i| points[i]).collect()
}

/// A small cross of arm `r` at `p`, as one polyline drawn there and back.
fn cross(p: P2, r: f64, z: f64) -> [cadcraft_doc::EntityKind; 2] {
    [pline(&[(p.0 - r, p.1), (p.0 + r, p.1)], false, z), pline(&[(p.0, p.1 - r), (p.0, p.1 + r)], false, z)]
}

pub fn run_spots(s: &mut Session, p: &Value) -> Result<Value> {
    let src = surface::read_source(s, p)?;
    let all = src.points;
    if all.is_empty() {
        return Err(bad("spotheights", "no points with an elevation to label"));
    }
    let density = str_param(p, "density").unwrap_or("all");
    if !["all", "medium", "low", "sparse"].contains(&density) {
        return Err(bad("spotheights", "`density` is all, medium, low or sparse"));
    }
    let chosen = thin(&all, density);
    if chosen.len() > MAX_LABELS {
        return Err(bad("spotheights", format!("more than {MAX_LABELS} labels: thin them (density) or label a part of the site")));
    }
    let decimals = f64_or(p, "decimals", 2.0).clamp(0.0, 4.0) as usize;
    let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for q in &all {
        (x0, x1, y0, y1) = (x0.min(q[0]), x1.max(q[0]), y0.min(q[1]), y1.max(q[1]));
    }
    let height = f64_or(p, "textHeight", ((x1 - x0).max(y1 - y0) / 100.0).max(1e-3));
    let marker = bool_or(p, "marker", false);
    let layer = OutLayer::new(str_param(p, "layer").unwrap_or("C-TOPO-SPOT"), 7);
    let erased = if bool_or(p, "replace", true) { erase_made(s, "spot")? } else { 0 };
    ensure_layer(s, &layer)?;
    for q in &chosen {
        let at = (q[0] + height * 0.6, q[1] + height * 0.6);
        add_on(s, &layer.name, text(at, q[2], height, format!("{:.*}", decimals, q[2]), 0.0, true), xdata("spot:label", &[q[2]]))?;
        if marker {
            for k in cross((q[0], q[1]), height * 0.4, q[2]) {
                add_on(s, &layer.name, k, xdata("spot:mark", &[q[2]]))?;
            }
        }
    }
    s.echo(format!("Spot heights: {} of {} points labelled.", chosen.len(), all.len()));
    Ok(json!({ "labels": chosen.len(), "of": all.len(), "erased": erased, "textHeight": height }))
}

/// A round spacing giving about `across` nodes over `span`: 1, 2, 2.5 or 5 × a power of ten.
pub fn round_spacing(span: f64, across: f64) -> f64 {
    let raw = (span / across).max(1e-6);
    let pow = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * pow).find(|v| *v >= raw).unwrap_or(10.0 * pow)
}

pub fn run_grid(s: &mut Session, p: &Value) -> Result<Value> {
    let tin = Tin::build(&surface::read_source(s, p)?, p.get("maxEdge").and_then(Value::as_f64))?;
    let at = Locator::new(&tin);
    let [ox, oy] = tin.origin;
    let boundary: Option<Vec<P2>> = match p.get("boundary").filter(|v| !v.is_null()) {
        Some(h) => Some(open_ring(line_points(s, h, "gridheights")?.0)).filter(|r| r.len() >= 3),
        None => None,
    };
    let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    match &boundary {
        Some(b) => {
            for q in b {
                (x0, x1, y0, y1) = (x0.min(q.0), x1.max(q.0), y0.min(q.1), y1.max(q.1));
            }
        }
        None => {
            for st in &tin.stations {
                (x0, x1, y0, y1) = (x0.min(st.x + ox), x1.max(st.x + ox), y0.min(st.y + oy), y1.max(st.y + oy));
            }
        }
    }
    let spacing = f64_or(p, "spacing", round_spacing((x1 - x0).max(y1 - y0), 20.0));
    if !(spacing.is_finite() && spacing > 0.0) {
        return Err(bad("gridheights", "`spacing` must be a positive distance"));
    }
    let (c0, c1) = ((x0 / spacing).ceil() as i64, (x1 / spacing).floor() as i64);
    let (r0, r1) = ((y0 / spacing).ceil() as i64, (y1 / spacing).floor() as i64);
    if (c1 - c0 + 1).max(0) as f64 * (r1 - r0 + 1).max(0) as f64 > MAX_LABELS as f64 {
        return Err(bad("gridheights", format!("that spacing gives more than {MAX_LABELS} nodes: use a larger one")));
    }
    let decimals = f64_or(p, "decimals", 2.0).clamp(0.0, 4.0) as usize;
    let height = f64_or(p, "textHeight", ((x1 - x0).max(y1 - y0) / 100.0).min(spacing / 8.0));
    let layer = OutLayer::new(str_param(p, "layer").unwrap_or("C-TOPO-GRID"), 4);
    let erased = if bool_or(p, "replace", true) { erase_made(s, "grid")? } else { 0 };
    ensure_layer(s, &layer)?;
    let mut nodes = 0;
    for r in r0..=r1 {
        for c in c0..=c1 {
            let q = (c as f64 * spacing, r as f64 * spacing);
            if boundary.as_ref().is_some_and(|b| !inside(q, b)) {
                continue;
            }
            let Some(z) = at.z_at(q) else { continue };
            for k in cross(q, height * 0.5, z) {
                add_on(s, &layer.name, k, xdata("grid:mark", &[z]))?;
            }
            add_on(s, &layer.name, text((q.0 + height * 0.6, q.1 + height * 0.6), z, height, format!("{z:.decimals$}"), 0.0, true), xdata("grid:label", &[z]))?;
            nodes += 1;
        }
    }
    s.echo(format!("Grid heights: {nodes} nodes every {spacing}."));
    Ok(json!({ "nodes": nodes, "spacing": spacing, "erased": erased }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn thinning_keeps_its_share_and_the_extremes() {
        let mut pts = Vec::new();
        for i in 0..10 {
            for j in 0..10 {
                pts.push([i as f64, j as f64, 100.0 + ((i * 7 + j * 3) % 5) as f64 * 0.1]);
            }
        }
        pts.push([4.5, 4.5, 120.0]);
        let t = thin(&pts, "low");
        assert_eq!(t.len(), 51);
        assert!(t.iter().any(|p| p[2] == 120.0), "the peak is labelled");
        assert_eq!(thin(&pts, "all").len(), 101);
    }

    #[test]
    fn spacings_are_round() {
        assert_eq!(round_spacing(370.0, 20.0), 20.0);
        assert_eq!(round_spacing(90.0, 20.0), 5.0);
        assert_eq!(round_spacing(1000.0, 20.0), 50.0);
        assert_eq!(round_spacing(42.0, 20.0), 2.5);
    }
}
