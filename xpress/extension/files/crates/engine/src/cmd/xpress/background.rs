//! Background maps (Spatial Manager's background maps): a web map (street map, aerial imagery, topographic map,
//! or a tile service of the user's own) under the drawing, in the drawing's coordinate system.
//!
//! The engine doesn't go online. A call without `tiles` answers which tiles the area needs (Web Mercator
//! `{z}/{x}/{y}`, with their addresses); the panel, or a host, fetches them and calls again with their bytes. The
//! tiles are then joined and warped into one image in the drawing's system (each pixel taken from where its
//! ground point falls in the tiles, so a UTM or Ghana grid drawing gets a true picture, not a skewed square), and
//! placed on C-BACKGROUND behind everything, with the source's credit under it.
//!
//! Like any raster image, its pixels are kept with the open drawing, not in the file: a reopened drawing shows a
//! frame, and `refresh` lists the same tiles again. A rerun replaces the background made before.

use std::sync::Arc;

use cadcraft_doc::{EntityKind, Handle, Image, Raster, Space};
use cadcraft_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::attrs;
use super::crs::{self, Xform};
use super::out::{self, OutLayer, add_on, xdata};
use crate::cmd::{bad, bool_or, str_param};
use crate::{Result, Session};

pub const PARAMS: &str = "{source?: osm | imagery | topo | a tile address with {z}, {x}, {y} (or {q}, a quadkey) (osm), attribution?: for an address of your own, window?: [[x1, y1], [x2, y2]] | area?: a closed polyline's handle (default: the drawing's extents), zoom?: (fitted to about `pixels` across), pixels?: (2048), tiles?: [{z, x, y, data: base64 PNG or JPEG} | {z, x, y, width, height, rgba: base64}] (none: the tiles needed are listed), refresh?: list the tiles of the background drawn before, clear?: take the background away} → without tiles {zoom, need: [{z, x, y, url}], attribution, window}; with tiles {handle, pixels, missing}";

const LAYER: &str = "C-BACKGROUND";
/// Most tiles one background takes.
const MAX_TILES: usize = 64;
/// Largest side of the warped image, in pixels.
const MAX_SIDE: usize = 4096;
/// Where the ground point is worked out exactly; between, it is interpolated.
const STEP: usize = 16;

/// A tile service: its address, the most it zooms in, and the credit it asks for.
struct Source {
    url: String,
    max_zoom: u32,
    credit: String,
}

fn source(name: &str, credit: Option<&str>) -> Result<Source> {
    let s = |url: &str, max_zoom, credit: &str| Source { url: url.into(), max_zoom, credit: credit.into() };
    Ok(match name.trim().to_ascii_lowercase().as_str() {
        "" | "osm" | "openstreetmap" | "street" | "streets" => s("https://tile.openstreetmap.org/{z}/{x}/{y}.png", 19, "© OpenStreetMap contributors"),
        "imagery" | "aerial" | "satellite" | "esri" => s(
            "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
            19,
            "Imagery © Esri, Maxar, Earthstar Geographics, and the GIS user community",
        ),
        "topo" | "opentopomap" | "topographic" => s(
            "https://tile.opentopomap.org/{z}/{x}/{y}.png",
            17,
            "© OpenStreetMap contributors, SRTM; map style © OpenTopoMap (CC-BY-SA)",
        ),
        _ => {
            let url = name.trim();
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("https://") || lower.starts_with("http://")) || !(url.contains("{q}") || (url.contains("{z}") && url.contains("{x}") && url.contains("{y}"))) {
                return Err(bad("backgroundmap", "`source` is osm, imagery, topo, or a tile address with {z}, {x} and {y} in it"));
            }
            Source { url: url.into(), max_zoom: 22, credit: credit.unwrap_or("Background map: the source named in its address").into() }
        }
    })
}

fn quadkey(z: u32, x: u32, y: u32) -> String {
    (1..=z)
        .rev()
        .map(|i| {
            let m = 1 << (i - 1);
            char::from(b'0' + u8::from(x & m != 0) + 2 * u8::from(y & m != 0))
        })
        .collect()
}

fn tile_url(t: &str, z: u32, x: u32, y: u32) -> String {
    t.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string()).replace("{s}", "a").replace("{q}", &quadkey(z, x, y))
}

/// Longitude and latitude (degrees) as Web Mercator's world fractions, x east and y south, 0 to 1.
fn mercator(lon: f64, lat: f64) -> (f64, f64) {
    let lat = lat.clamp(-85.051_128, 85.051_128).to_radians();
    ((lon + 180.0) / 360.0, (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0)
}

/// The window to cover: given, a polyline's box, or the drawing's extents without the background.
fn window(s: &Session, p: &Value) -> Result<[f64; 4]> {
    if let Some(w) = p.get("window").and_then(Value::as_array) {
        let c = |i: usize, j: usize| w.get(i).and_then(|v| v.get(j)).and_then(Value::as_f64);
        if let (Some(a), Some(b), Some(c2), Some(d)) = (c(0, 0), c(0, 1), c(1, 0), c(1, 1)) {
            let r = [a.min(c2), b.min(d), a.max(c2), b.max(d)];
            if r[2] - r[0] > 0.0 && r[3] - r[1] > 0.0 && r.iter().all(|v| v.is_finite()) {
                return Ok(r);
            }
        }
        return Err(bad("backgroundmap", "`window` is two corners [[x1, y1], [x2, y2]] with a width and a height"));
    }
    let d = s.doc()?;
    let mut b = cadcraft_geom::Bounds2::EMPTY;
    let only: Option<Handle> = p.get("area").and_then(|v| v.as_str().and_then(Handle::parse_hex).or_else(|| v.as_u64().map(Handle)));
    if let Some(store) = d.space(&Space::Model) {
        for e in store.iter() {
            if only.is_some_and(|h| h != e.handle) || (only.is_none() && !d.in_extents(e)) || out::made_as(&e.common.xdata, "bg:") {
                continue;
            }
            b = b.union(&cadcraft_doc::extent_bounds(d, e));
        }
    }
    if b.is_empty() || !b.min.is_finite() || !b.max.is_finite() || b.width() <= 0.0 || b.height() <= 0.0 {
        return Err(bad("backgroundmap", if only.is_some() { "no such area" } else { "the drawing is empty: draw the site, or give `window`" }));
    }
    // A little round the site.
    let m = b.width().max(b.height()) * 0.05;
    Ok([b.min.x - m, b.min.y - m, b.max.x + m, b.max.y + m])
}

/// What the window needs: the drawing's system → WGS 84, the window's box in world fractions, the zoom, the tiles.
struct Plan {
    to_geo: Xform,
    zoom: u32,
    tiles: Vec<(u32, u32)>,
}

fn plan(s: &Session, w: [f64; 4], src: &Source, p: &Value) -> Result<Plan> {
    let drawing = crs::drawing_crs(s).ok_or_else(|| bad("backgroundmap", "the drawing has no coordinate system: set one (CRS) so the map can be put in place"))?;
    let wgs = crs::lookup("EPSG:4326").ok_or_else(|| bad("backgroundmap", "WGS 84 is missing"))?;
    let to_geo = Xform::new(&drawing, &wgs).map_err(|e| bad("backgroundmap", e))?;
    // The window's edge, sampled, in world fractions.
    let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    for i in 0..=8 {
        let t = f64::from(i) / 8.0;
        for (x, y) in [(w[0] + (w[2] - w[0]) * t, w[1]), (w[0] + (w[2] - w[0]) * t, w[3]), (w[0], w[1] + (w[3] - w[1]) * t), (w[2], w[1] + (w[3] - w[1]) * t)] {
            let g = to_geo.apply([x, y, 0.0]).ok_or_else(|| bad("backgroundmap", "the window is off the earth in the drawing's system"))?;
            if !(-180.0..=180.0).contains(&g[0]) || !(-90.0..=90.0).contains(&g[1]) {
                return Err(bad("backgroundmap", "the window is off the earth in the drawing's system: is the drawing's system right?"));
            }
            let m = mercator(g[0], g[1]);
            (lo, hi) = ((lo.0.min(m.0), lo.1.min(m.1)), (hi.0.max(m.0), hi.1.max(m.1)));
        }
    }
    let span = (hi.0 - lo.0).max(1e-12);
    let pixels = p.get("pixels").and_then(Value::as_f64).unwrap_or(2048.0).clamp(256.0, MAX_SIDE as f64);
    let fitted = (pixels / (span * 256.0)).log2().floor().clamp(0.0, f64::from(src.max_zoom)) as u32;
    let mut zoom = p.get("zoom").and_then(Value::as_u64).map_or(fitted, |z| (z as u32).min(src.max_zoom));
    loop {
        let n = f64::from(1u32 << zoom);
        let (x0, x1) = ((lo.0 * n).floor() as u32, ((hi.0 * n).floor() as u32).min((1 << zoom) - 1));
        let (y0, y1) = ((lo.1 * n).floor() as u32, ((hi.1 * n).floor() as u32).min((1 << zoom) - 1));
        let count = (x1 - x0 + 1) as usize * (y1 - y0 + 1) as usize;
        if count <= MAX_TILES || zoom == 0 {
            let tiles = (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y))).collect();
            return Ok(Plan { to_geo, zoom, tiles });
        }
        zoom -= 1;
    }
}

/// The tiles' pixels, by `(x, y)`.
fn decoded(p: &Value) -> Result<Vec<((u32, u32, u32), Arc<Raster>)>> {
    let mut out = Vec::new();
    for t in p.get("tiles").and_then(Value::as_array).into_iter().flatten() {
        let n = |k: &str| t.get(k).and_then(Value::as_u64).map(|v| v as u32);
        let (Some(z), Some(x), Some(y)) = (n("z"), n("x"), n("y")) else { return Err(bad("backgroundmap", "each tile has z, x and y")) };
        let raster = if let Some(rgba) = t.get("rgba").and_then(Value::as_str) {
            let bytes = crate::cmd::file::base64_decode(rgba).ok_or_else(|| bad("backgroundmap", "a tile's `rgba` is not base64"))?;
            Raster::new(n("width").unwrap_or(256), n("height").unwrap_or(256), bytes).ok_or_else(|| bad("backgroundmap", "a tile's `rgba` doesn't fit its size"))?
        } else if let Some(data) = t.get("data").and_then(Value::as_str) {
            let bytes = crate::cmd::file::base64_decode(data).ok_or_else(|| bad("backgroundmap", "a tile's `data` is not base64"))?;
            let hook = crate::cmd::file::image_decoder().ok_or_else(|| bad("backgroundmap", "images can't be read in this build"))?;
            match std::panic::catch_unwind(|| hook(&bytes)) {
                Ok(Ok(r)) => r,
                // A tile the service couldn't give (an error page): left out, like a missing one.
                _ => continue,
            }
        } else {
            continue;
        };
        out.push(((z, x, y), Arc::new(raster)));
    }
    Ok(out)
}

/// The tiles warped into one image over the window: its pixels, size, and the size of one pixel.
fn warp(w: [f64; 4], pl: &Plan, tiles: &[((u32, u32, u32), Arc<Raster>)], pixels: f64) -> (Raster, usize, usize, f64) {
    let (ww, wh) = (w[2] - w[0], w[3] - w[1]);
    let pix = (ww.max(wh) / pixels.min(MAX_SIDE as f64)).max(1e-12);
    let (cols, rows) = (((ww / pix).round() as usize).clamp(1, MAX_SIDE), ((wh / pix).round() as usize).clamp(1, MAX_SIDE));
    let n = f64::from(1u32 << pl.zoom) * 256.0;
    // The ground point's place in the tiles' pixels, worked out every STEP pixels.
    let (gc, gr) = (cols.div_ceil(STEP) + 1, rows.div_ceil(STEP) + 1);
    let mut grid = vec![(f64::NAN, f64::NAN); gc * gr];
    for j in 0..gr {
        for i in 0..gc {
            let (x, y) = (w[0] + (i * STEP).min(cols) as f64 * pix, w[3] - (j * STEP).min(rows) as f64 * pix);
            if let Some(g) = pl.to_geo.apply([x, y, 0.0]) {
                let m = mercator(g[0], g[1]);
                grid[j * gc + i] = (m.0 * n, m.1 * n);
            }
        }
    }
    let at = |i: usize, j: usize| grid[j.min(gr - 1) * gc + i.min(gc - 1)];
    let mut rgba = vec![0u8; cols * rows * 4];
    for r in 0..rows {
        let (j, fy) = (r / STEP, ((r % STEP) as f64 + 0.5) / STEP as f64);
        for c in 0..cols {
            let (i, fx) = (c / STEP, ((c % STEP) as f64 + 0.5) / STEP as f64);
            let (a, b, cc, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
            let lerp = |p: f64, q: f64, t: f64| p + (q - p) * t;
            let gx = lerp(lerp(a.0, b.0, fx), lerp(cc.0, d.0, fx), fy);
            let gy = lerp(lerp(a.1, b.1, fx), lerp(cc.1, d.1, fx), fy);
            if !(gx.is_finite() && gy.is_finite()) || gx < 0.0 || gy < 0.0 {
                continue;
            }
            let (tx, ty) = ((gx / 256.0) as u32, (gy / 256.0) as u32);
            let Some((_, t)) = tiles.iter().find(|((z, x, y), _)| *z == pl.zoom && *x == tx && *y == ty) else { continue };
            let (u, v) = ((gx - f64::from(tx) * 256.0) / 256.0, (gy - f64::from(ty) * 256.0) / 256.0);
            let (px, py) = ((u * f64::from(t.width())) as u32, (v * f64::from(t.height())) as u32);
            if let Some(q) = t.pixel(px.min(t.width() - 1), py.min(t.height() - 1)) {
                rgba[(r * cols + c) * 4..(r * cols + c) * 4 + 4].copy_from_slice(&q);
            }
        }
    }
    (Raster::new(cols as u32, rows as u32, rgba).unwrap_or_else(|| Raster::new(1, 1, vec![0; 4]).expect("1 × 1")), cols, rows, pix)
}

/// Erase the background drawn before, and its pixels.
fn clear(s: &mut Session) -> Result<usize> {
    let paths: Vec<String> = s
        .doc()?
        .model
        .iter()
        .filter(|e| out::made_as(&e.common.xdata, "bg:map"))
        .filter_map(|e| if let EntityKind::Image(i) = &e.kind { Some(i.path.clone()) } else { None })
        .collect();
    let n = out::erase_made(s, "bg:")?;
    let d = s.doc_mut()?;
    for p in &paths {
        d.rasters.remove(p);
    }
    Ok(n)
}

/// The settings of the background drawn before (to list its tiles again).
fn before(s: &Session) -> Option<Value> {
    let d = s.doc().ok()?;
    let e = d.model.iter().find(|e| out::made_as(&e.common.xdata, "bg:map"))?;
    let f = attrs::read(&e.common.xdata);
    let get = |k: &str| f.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
    let win: Vec<f64> = get("WINDOW")?.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    (win.len() == 4).then(|| {
        json!({ "source": get("SOURCE"), "attribution": get("CREDIT"), "zoom": get("ZOOM").and_then(|z| z.parse::<u64>().ok()), "window": [[win[0], win[1]], [win[2], win[3]]] })
    })
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    if bool_or(p, "clear", false) {
        let n = clear(s)?;
        s.echo(if n > 0 { "Background map taken away." } else { "There was no background map." });
        return Ok(json!({ "cleared": n > 0 }));
    }
    let owned;
    let p = if bool_or(p, "refresh", false) {
        let mut b = before(s).ok_or_else(|| bad("backgroundmap", "there is no background map to fetch again"))?;
        if let (Some(t), Some(o)) = (p.get("tiles"), b.as_object_mut()) {
            o.insert("tiles".into(), t.clone());
        }
        owned = b;
        &owned
    } else {
        p
    };
    let src = source(str_param(p, "source").unwrap_or("osm"), str_param(p, "attribution"))?;
    let w = window(s, p)?;
    let pl = plan(s, w, &src, p)?;
    let pixels = p.get("pixels").and_then(Value::as_f64).unwrap_or(2048.0).clamp(256.0, MAX_SIDE as f64);
    let window_json = json!([[w[0], w[1]], [w[2], w[3]]]);
    if p.get("tiles").is_none() {
        let need: Vec<Value> = pl.tiles.iter().map(|(x, y)| json!({ "z": pl.zoom, "x": x, "y": y, "url": tile_url(&src.url, pl.zoom, *x, *y) })).collect();
        return Ok(json!({ "zoom": pl.zoom, "need": need, "attribution": src.credit, "window": window_json, "source": src.url }));
    }
    let tiles = decoded(p)?;
    let missing = pl.tiles.iter().filter(|(x, y)| !tiles.iter().any(|((z, tx, ty), _)| *z == pl.zoom && tx == x && ty == y)).count();
    if missing == pl.tiles.len() {
        return Err(bad("backgroundmap", "none of the tiles came: is the computer online, and the address right?"));
    }
    let (raster, cols, rows, pix) = warp(w, &pl, &tiles, pixels);
    clear(s)?;
    out::ensure_layer(s, &OutLayer::new(LAYER, 8))?;
    let path = format!("xpress-background-z{}.png", pl.zoom);
    s.doc_mut()?.rasters.insert(&path, Arc::new(raster));
    let image = Image {
        insert: Vec3::new(w[0], w[1], 0.0),
        u: Vec3::new(pix, 0.0, 0.0),
        v: Vec3::new(0.0, pix, 0.0),
        size: Vec2::new(cols as f64, rows as f64),
        path: path.clone(),
        name: "Background map".into(),
        ..Image::default()
    };
    let fields = [
        ("SOURCE".to_string(), src.url.clone()),
        ("CREDIT".to_string(), src.credit.clone()),
        ("ZOOM".to_string(), pl.zoom.to_string()),
        ("WINDOW".to_string(), format!("{},{},{},{}", w[0], w[1], w[2], w[3])),
    ];
    let h = add_on(s, LAYER, EntityKind::Image(image), attrs::write(&xdata("bg:map", &[]), &fields))?;
    let th = (w[2] - w[0]).max(w[3] - w[1]) / 120.0;
    add_on(s, LAYER, out::text((w[0] + th * 0.5, w[1] - th * 1.5), 0.0, th, src.credit.clone(), 0.0, true), xdata("bg:credit", &[]))?;
    // Behind everything.
    if let Some(store) = s.doc_mut()?.space_mut(&Space::Model) {
        store.send_to_back(h);
    }
    s.echo(format!(
        "Background map at zoom {} ({} tiles{}), {cols} × {rows} pixels, {pix:.3} drawing units a pixel. {}",
        pl.zoom,
        pl.tiles.len() - missing,
        if missing > 0 { format!("; {missing} did not come") } else { String::new() },
        src.credit
    ));
    Ok(json!({ "handle": h.hex(), "pixels": [cols, rows], "pixelSize": pix, "zoom": pl.zoom, "missing": missing, "window": window_json }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quadkeys_and_addresses() {
        assert_eq!(quadkey(3, 3, 5), "213");
        assert_eq!(tile_url("https://t/{z}/{y}/{x}", 4, 7, 9), "https://t/4/9/7");
        assert!(source("ftp://nope/{z}/{x}/{y}", None).is_err());
        assert!(source("https://ok/{z}/{x}/{y}.png", None).is_ok());
    }

    /// A site in Accra in UTM 30N; tiles coloured by their column, so the warp's sources can be checked.
    #[test]
    fn tiles_are_listed_then_warped_into_the_drawing_system() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        s.execute("crs", &json!({ "set": "EPSG:32630" })).unwrap();
        // About 400 m square near Accra (5.6° N, 0.19° W).
        let (e0, n0) = (812_500.0, 619_800.0);
        add_on(&mut s, "0", out::pline(&[(e0, n0), (e0 + 400.0, n0), (e0 + 400.0, n0 + 400.0), (e0, n0 + 400.0)], true, 0.0), Vec::new()).unwrap();
        assert!(run(&mut s, &json!({ "source": "osm", "pixels": 512 })).is_ok());
        let ask = run(&mut s, &json!({ "source": "osm", "pixels": 512 })).unwrap();
        let need = ask["need"].as_array().unwrap();
        assert!(!need.is_empty() && need.len() <= MAX_TILES, "{ask}");
        assert!(need[0]["url"].as_str().unwrap().starts_with("https://tile.openstreetmap.org/"));
        let z = ask["zoom"].as_u64().unwrap();
        assert!((15..=18).contains(&z), "zoom {z}");
        // Each tile one colour: red is its column's parity, green its row's.
        let tiles: Vec<Value> = need
            .iter()
            .map(|t| {
                let (x, y) = (t["x"].as_u64().unwrap(), t["y"].as_u64().unwrap());
                let px = [if x % 2 == 0 { 200 } else { 50 }, if y % 2 == 0 { 200 } else { 50 }, 0u8, 255u8];
                let rgba: Vec<u8> = px.iter().copied().cycle().take(4 * 4 * 4).collect();
                json!({ "z": z, "x": x, "y": y, "width": 4, "height": 4, "rgba": crate::cmd::file::base64_encode(&rgba) })
            })
            .collect();
        let r = run(&mut s, &json!({ "source": "osm", "pixels": 512, "tiles": tiles })).unwrap();
        assert_eq!(r["missing"], 0);
        let d = s.doc().unwrap();
        let first = d.model.iter().next().unwrap();
        assert!(matches!(first.kind, EntityKind::Image(_)), "the map is behind everything");
        let EntityKind::Image(img) = &first.kind else { unreachable!() };
        let raster = d.rasters.get(&img.path).unwrap();
        // Every pixel came from a tile.
        assert!(raster.rgba().chunks(4).all(|q| q[3] == 255));
        // A rerun replaces it; clear takes it away.
        run(&mut s, &json!({ "source": "osm", "pixels": 512, "tiles": tiles })).unwrap();
        let images = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Image(_))).count();
        assert_eq!(images, 1);
        let again = run(&mut s, &json!({ "refresh": true })).unwrap();
        assert_eq!(again["need"].as_array().unwrap().len(), need.len());
        run(&mut s, &json!({ "clear": true })).unwrap();
        assert!(s.doc().unwrap().model.iter().all(|e| !out::made_as(&e.common.xdata, "bg:")));
    }

    #[test]
    fn a_drawing_without_a_system_is_refused() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        add_on(&mut s, "0", out::pline(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)], true, 0.0), Vec::new()).unwrap();
        let e = run(&mut s, &json!({})).unwrap_err().to_string();
        assert!(e.contains("coordinate system"), "{e}");
    }
}
