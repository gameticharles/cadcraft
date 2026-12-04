//! GIS import and export (Spatial Manager's Import and Export, and Google Earth):
//!
//! - GISIMPORT: GeoJSON, KML, KMZ, Shapefiles (a .shp with its .dbf and .prj beside it, or zipped) and CSV
//!   points into the drawing. Coordinates are moved from the file's system to the drawing's, and fields
//!   become the objects' attributes ([`super::attrs`]).
//! - GISEXPORT: the drawing's objects out to the same formats, with their attributes, layers and colours. KML and
//!   KMZ are in WGS 84 for Google Earth, and GeoJSON is too unless told otherwise. Shapefiles get a .prj.
//!
//! On the desktop a path is read or written. On the web the page gives the file's contents (`data`, base64, with
//! its `name`), and the file written goes back to the page as a download.

use cadcraft_color::Color;
use cadcraft_doc::{EntityKind, Handle};
use cadcraft_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::attrs;
use super::crs::{self, Crs, Xform};
use super::gisfmt::{self, Feature, Geom, P3};
use crate::cmd::{bad, bool_or, str_param, targets};
use crate::{Result, Session};

pub const IMPORT_PARAMS: &str = "{path? | data (base64) + name, format?: geojson | kml | kmz | shp | zip | csv (default: from the name), from?: the file's system (default: its .prj or crs, GeoJSON and KML WGS 84, CSV with latitude/longitude columns WGS 84, else the drawing's), layer?: put everything on this layer, layerField?: the field naming each object's layer, swapXY?: CSV columns are N,E (false), points?: block name to insert at points instead of point objects} → {objects, layers, skipped, from, to}";
pub const EXPORT_PARAMS: &str = "{format: geojson | kml | kmz | shp | csv, path?: (desktop; a .zip path zips a shapefile), name?: file name of the download (web), handles? | layers?: (default: every object on a layer that is on), to?: the file's system (KML and KMZ always WGS 84; GeoJSON default WGS 84; others default the drawing's), clamp?: KML on the ground rather than at the objects' heights (true)} → {features, files: [names], crs}";

/// Most bytes read from one file.
#[cfg(not(target_arch = "wasm32"))]
const MAX_BYTES: u64 = 256 << 20;

fn ext_of(name: &str) -> String {
    std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn stem_of(name: &str) -> String {
    std::path::Path::new(name).file_stem().map_or_else(|| "import".into(), |s| s.to_string_lossy().to_string())
}

fn read_path(path: &str) -> Result<Vec<u8>> {
    read_file("gisimport", path)
}

/// A file's bytes, its path held to the automation roots; errors name `cmd`.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn read_file(cmd: &str, path: &str) -> Result<Vec<u8>> {
    crate::file_access::check_read(path).map_err(|e| bad(cmd, e))?;
    let meta = std::fs::metadata(path).map_err(|e| bad(cmd, format!("{path}: {e}")))?;
    if meta.len() > MAX_BYTES {
        return Err(bad(cmd, format!("{path}: larger than 256 MB")));
    }
    std::fs::read(path).map_err(|e| bad(cmd, format!("{path}: {e}")))
}

#[cfg(target_arch = "wasm32")]
pub(super) fn read_file(cmd: &str, path: &str) -> Result<Vec<u8>> {
    Err(bad(cmd, format!("{path}: paths are not available on the web; give `data` and `name`")))
}

/// A sibling of a shapefile on disk (`.dbf`, `.prj`), when it is there (any case of the extension).
fn sibling(path: &str, ext: &str) -> Option<Vec<u8>> {
    for e in [ext.to_ascii_lowercase(), ext.to_ascii_uppercase()] {
        let p = std::path::Path::new(path).with_extension(&e);
        if p.exists() {
            return read_path(&p.to_string_lossy()).ok();
        }
    }
    None
}

/// A layer name the drawing can take.
fn clean_layer(s: &str) -> String {
    let t: String = s.trim().chars().map(|c| if "<>/\\\":;?*|=`,".contains(c) { '_' } else { c }).take(255).collect();
    if t.is_empty() { "GIS".into() } else { t }
}

/// The features of the file and the system it says it is in.
fn read_features(p: &Value) -> Result<(Vec<Feature>, Option<Crs>, String)> {
    let name = str_param(p, "name").or_else(|| str_param(p, "path")).unwrap_or("import").to_string();
    let bytes = match (str_param(p, "data"), str_param(p, "path")) {
        (Some(d), _) => crate::cmd::file::base64_decode(d).ok_or_else(|| bad("gisimport", "`data` is not base64"))?,
        (None, Some(path)) => read_path(path)?,
        _ => return Err(bad("gisimport", "give `path`, or `data` (base64) and `name`")),
    };
    let format = str_param(p, "format").map(str::to_ascii_lowercase).unwrap_or_else(|| ext_of(&name));
    let text = || String::from_utf8_lossy(&bytes).to_string();
    let e = |m: String| bad("gisimport", format!("{name}: {m}"));
    let wgs = crs::lookup("EPSG:4326");
    Ok(match format.as_str() {
        "geojson" | "json" => {
            let (f, c) = gisfmt::read_geojson(&text()).map_err(e)?;
            (f, c.as_deref().and_then(crs::lookup).or(wgs), name)
        }
        "kml" => (gisfmt::read_kml(&text()).map_err(e)?, wgs, name),
        "kmz" => (gisfmt::read_kmz(&bytes).map_err(e)?, wgs, name),
        "zip" => {
            let all = gisfmt::read_shp_zip(&bytes).map_err(e)?;
            let c = all.iter().find_map(|(_, prj)| prj.as_deref().and_then(crs::from_wkt));
            (all.into_iter().flat_map(|(f, _)| f).collect(), c, name)
        }
        "shp" => {
            let path = str_param(p, "path").unwrap_or("");
            let dbf = if path.is_empty() { None } else { sibling(path, "dbf") };
            let prj = if path.is_empty() { None } else { sibling(path, "prj") };
            let f = gisfmt::read_shp(&bytes, dbf.as_deref(), &stem_of(&name)).map_err(e)?;
            (f, prj.and_then(|b| crs::from_wkt(&String::from_utf8_lossy(&b))), name)
        }
        "csv" | "txt" => {
            let t = text();
            let geo = gisfmt::csv_geographic(&t);
            (gisfmt::read_csv(&t, bool_or(p, "swapXY", false)).map_err(e)?, if geo { wgs } else { None }, name)
        }
        other => return Err(bad("gisimport", format!("{name}: .{other} is not a format this reads (GeoJSON, KML, KMZ, SHP, zipped SHP, CSV)"))),
    })
}

/// The GIS files OPEN imports into the drawing rather than opening as one.
pub fn is_gis_name(name: &str) -> bool {
    matches!(ext_of(name).as_str(), "geojson" | "json" | "kml" | "kmz" | "shp" | "zip" | "csv")
}

/// OPEN of a GIS file (CADCraft's `open`, hooked by xpress/extension.toml): imported into the drawing shown, or a
/// new one when none is open. `None` for anything else, which OPEN opens as before.
pub fn open_gis(s: &mut Session, p: &Value) -> Option<Result<Value>> {
    let name = str_param(p, "path").or_else(|| str_param(p, "name"))?;
    if !is_gis_name(name) {
        return None;
    }
    if s.doc().is_err()
        && let Err(e) = s.execute("new", &json!({}))
    {
        return Some(Err(e));
    }
    Some(run_import(s, p))
}

/// The WGS 84 UTM zone the middle of `feats` (in longitude, latitude) lies in.
fn utm_for(feats: &mut [Feature]) -> Option<Crs> {
    let (mut lon, mut lat, mut n) = (0.0, 0.0, 0.0);
    for f in feats.iter_mut() {
        for q in f.points_mut() {
            lon += q[0];
            lat += q[1];
            n += 1.0;
        }
    }
    if n == 0.0 {
        return None;
    }
    let (lon, lat) = (lon / n, lat / n);
    if !(-180.0..=180.0).contains(&lon) || !(-84.0..=84.0).contains(&lat) {
        return None;
    }
    let zone = (((lon + 180.0) / 6.0).floor() as i32 + 1).clamp(1, 60);
    crs::lookup(&format!("EPSG:{}{zone:02}", if lat >= 0.0 { 326 } else { 327 }))
}

fn point_entity(p: P3) -> EntityKind {
    EntityKind::Point(cadcraft_doc::Point { p: Vec3::new(p[0], p[1], if p[2].is_finite() { p[2] } else { 0.0 }), angle: 0.0 })
}

/// A line or ring as a 2D polyline at one level, or a 3D polyline when its heights differ.
fn line_entity(pts: &[P3], closed: bool) -> EntityKind {
    let zs: Vec<f64> = pts.iter().map(|p| p[2]).filter(|z| z.is_finite()).collect();
    let flat = zs.windows(2).all(|w| (w[0] - w[1]).abs() < 1e-9);
    if flat || zs.len() != pts.len() {
        EntityKind::LwPolyline(cadcraft_doc::LwPolyline {
            vertices: pts.iter().map(|p| cadcraft_geom::PolyVertex::new(Vec2::new(p[0], p[1]))).collect(),
            closed,
            const_width: 0.0,
            elevation: zs.first().copied().unwrap_or(0.0),
            plinegen: false,
        })
    } else {
        EntityKind::Polyline3d(cadcraft_doc::Polyline3d { points: pts.iter().map(|p| Vec3::new(p[0], p[1], p[2])).collect(), closed })
    }
}

pub fn run_import(s: &mut Session, p: &Value) -> Result<Value> {
    let (mut feats, file_crs, name) = read_features(p)?;
    let from = match str_param(p, "from") {
        Some(v) => Some(crs::lookup(v).ok_or_else(|| bad("gisimport", format!("`from`: {v} is not a system this knows")))?),
        None => file_crs,
    };
    let mut to = crs::drawing_crs(s);
    // An empty drawing with no system, given latitudes and longitudes: it takes the WGS 84 UTM zone the data is in.
    let mut chose = None;
    if to.is_none()
        && from.as_ref().is_some_and(Crs::is_geographic)
        && s.doc()?.model.iter().next().is_none()
        && let Some(z) = utm_for(&mut feats)
    {
        crs::set_drawing_crs(s, &z)?;
        chose = Some(z.id.clone());
        to = Some(z);
    }
    // Into the drawing's system. A file in a system that isn't the drawing's needs the drawing's set.
    let moved = match (&from, &to) {
        (Some(f), Some(t)) if f.proj4 != t.proj4 => {
            let x = Xform::new(f, t).map_err(|e| bad("gisimport", e))?;
            for feat in &mut feats {
                for q in feat.points_mut() {
                    *q = x.apply(*q).ok_or_else(|| bad("gisimport", format!("{name}: a point lies outside what {} covers", f.id)))?;
                }
            }
            true
        }
        (Some(f), None) if f.is_geographic() => {
            return Err(bad(
                "gisimport",
                format!("{name} is in {}: set the drawing's coordinate system first (CRS), so it can be placed on the grid", f.name),
            ));
        }
        (Some(f), None) => {
            // The drawing takes the file's system.
            crs::set_drawing_crs(s, f)?;
            false
        }
        _ => false,
    };
    let fixed_layer = str_param(p, "layer").map(clean_layer);
    let layer_field = str_param(p, "layerField");
    let block = str_param(p, "points").map(str::to_string);
    let default_layer = clean_layer(&stem_of(&name));
    let space = s.space();
    let mut layers: Vec<String> = Vec::new();
    let (mut objects, mut skipped) = (0usize, 0usize);
    for f in feats {
        let layer = fixed_layer
            .clone()
            .or_else(|| layer_field.and_then(|k| f.attr(k)).filter(|v| !v.trim().is_empty()).map(clean_layer))
            .or_else(|| f.layer.as_deref().map(clean_layer))
            .unwrap_or_else(|| default_layer.clone());
        if !layers.contains(&layer) {
            s.doc_mut()?.ensure_layer(&layer);
            layers.push(layer.clone());
        }
        let kinds: Vec<EntityKind> = match &f.geom {
            Geom::Point(q) => vec![match &block {
                Some(b) => EntityKind::Insert(cadcraft_doc::Insert {
                    block: b.clone(),
                    insert: Vec3::new(q[0], q[1], if q[2].is_finite() { q[2] } else { 0.0 }),
                    scale: Vec3::new(1.0, 1.0, 1.0),
                    ..Default::default()
                }),
                None => point_entity(*q),
            }],
            Geom::Line(l) if l.len() >= 2 => vec![line_entity(l, false)],
            Geom::Polygon(rings) => rings.iter().filter(|r| r.len() >= 3).map(|r| line_entity(r, true)).collect(),
            Geom::Line(_) => Vec::new(),
        };
        if kinds.is_empty() {
            skipped += 1;
            continue;
        }
        let color = f.color.map_or(Color::ByLayer, |c| Color::True(cadcraft_color::Rgb(c[0], c[1], c[2])));
        for kind in kinds {
            let common = cadcraft_doc::Common { layer: layer.clone(), color, xdata: attrs::write(&[], &f.attrs), ..cadcraft_doc::Common::default() };
            s.doc_mut()?.add(&space, common, kind)?;
            objects += 1;
        }
    }
    let note = match (&from, &to, moved) {
        (Some(f), Some(t), true) if chose.is_some() => format!(" (moved from {} to {}, the UTM zone it is in, now the drawing's system)", f.id, t.id),
        (Some(f), Some(t), true) => format!(" (moved from {} to {})", f.id, t.id),
        (Some(f), None, _) => format!(" ({}, now the drawing's system)", f.id),
        (None, None, _) => " (no coordinate system: placed as the file has them)".into(),
        _ => String::new(),
    };
    s.echo(format!("Imported {objects} objects from {name} onto {} layers{note}.", layers.len()));
    Ok(json!({
        "objects": objects,
        "layers": layers,
        "skipped": skipped,
        "from": from.map(|c| c.id),
        "to": crs::drawing_crs(s).map(|c| c.id),
    }))
}

/// The colour an entity shows (its own, else its layer's).
fn shown_color(d: &cadcraft_doc::Drawing, e: &cadcraft_doc::Entity) -> Option<[u8; 3]> {
    let c = match e.common.color {
        Color::ByLayer | Color::ByBlock => d.layer(&e.common.layer).map(|l| l.color)?,
        c => c,
    };
    match c {
        Color::Index(i) => {
            let r = cadcraft_color::aci_rgb(i);
            Some([r.0, r.1, r.2])
        }
        Color::True(r) => Some([r.0, r.1, r.2]),
        _ => None,
    }
}

/// Strip MText formatting to its words.
fn plain(mtext: &str) -> String {
    let mut out = String::new();
    let mut chars = mtext.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('P' | 'p') => out.push(' '),
                Some('\\') => out.push('\\'),
                Some('{') => out.push('{'),
                Some('}') => out.push('}'),
                Some('~') => out.push(' '),
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k') => {}
                // \fArial|b0;  \H2.5;  \C1;  and the like run to a semicolon.
                Some(_) => {
                    for c in chars.by_ref() {
                        if c == ';' {
                            break;
                        }
                    }
                }
                None => {}
            },
            '{' | '}' => {}
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

/// A drawing object as features (none for one that has no place in GIS: a dimension, a hatch, an image…).
fn features_of(d: &cadcraft_doc::Drawing, e: &cadcraft_doc::Entity) -> Vec<Feature> {
    let z = |v: f64| if v != 0.0 { v } else { f64::NAN };
    let p3 = |v: &Vec3| [v.x, v.y, z(v.z)];
    let mut attrs = attrs::read(&e.common.xdata);
    let geoms: Vec<Geom> = match &e.kind {
        EntityKind::Point(pt) => vec![Geom::Point(p3(&pt.p))],
        EntityKind::Insert(i) => {
            if !attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case("BLOCK")) {
                attrs.push(("BLOCK".into(), i.block.clone()));
            }
            for a in &i.attribs {
                if !attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case(&a.tag)) {
                    attrs.push((a.tag.clone(), a.text.value.clone()));
                }
            }
            vec![Geom::Point(p3(&i.insert))]
        }
        EntityKind::Text(t) => {
            attrs.push(("TEXT".into(), t.value.clone()));
            vec![Geom::Point(p3(t.align_pt.as_ref().unwrap_or(&t.insert)))]
        }
        EntityKind::MText(t) => {
            attrs.push(("TEXT".into(), plain(&t.contents)));
            vec![Geom::Point(p3(&t.insert))]
        }
        EntityKind::Line(l) => vec![Geom::Line(vec![p3(&l.a), p3(&l.b)])],
        EntityKind::LwPolyline(pl) => {
            let (pts, closed) = super::sample::lw_points(pl);
            let pts: Vec<P3> = pts.into_iter().map(|(x, y)| [x, y, z(pl.elevation)]).collect();
            if closed && pts.len() >= 3 { vec![Geom::Polygon(vec![pts])] } else { vec![Geom::Line(pts)] }
        }
        EntityKind::Polyline3d(pl) => {
            let pts: Vec<P3> = pl.points.iter().map(|q| [q.x, q.y, q.z]).collect();
            if pl.closed && pts.len() >= 3 { vec![Geom::Polygon(vec![pts])] } else { vec![Geom::Line(pts)] }
        }
        EntityKind::Circle(c) => {
            let ring = (0..72).map(|k| {
                let a = std::f64::consts::TAU * f64::from(k) / 72.0;
                [c.center.x + c.radius * a.cos(), c.center.y + c.radius * a.sin(), z(c.center.z)]
            });
            vec![Geom::Polygon(vec![ring.collect()])]
        }
        EntityKind::Arc(a) => {
            let mut sweep = a.end - a.start;
            if sweep <= 0.0 {
                sweep += std::f64::consts::TAU;
            }
            let n = ((sweep / (std::f64::consts::PI / 36.0)).ceil() as usize).max(2);
            vec![Geom::Line(
                (0..=n)
                    .map(|k| {
                        let t = a.start + sweep * k as f64 / n as f64;
                        [a.center.x + a.radius * t.cos(), a.center.y + a.radius * t.sin(), z(a.center.z)]
                    })
                    .collect(),
            )]
        }
        _ => Vec::new(),
    };
    let color = shown_color(d, e);
    geoms
        .into_iter()
        .filter(|g| !matches!(g, Geom::Line(l) if l.len() < 2))
        .map(|g| Feature { geom: g, attrs: attrs.clone(), layer: Some(e.common.layer.clone()), color })
        .collect()
}

/// Write `bytes` as `name` (desktop: to the path; web: as a download).
pub(super) fn write_out_as(cmd: &str, path: &str, mime: &str, bytes: &[u8]) -> Result<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = mime;
        crate::file_access::check_write(path).map_err(|e| bad(cmd, e))?;
        std::fs::write(path, bytes).map_err(|e| bad(cmd, format!("{path}: {e}")))?;
        Ok(path.to_string())
    }
    #[cfg(target_arch = "wasm32")]
    {
        let name = std::path::Path::new(path).file_name().map_or_else(|| path.to_string(), |n| n.to_string_lossy().to_string());
        let deliver = crate::cmd::file::deliver().ok_or_else(|| bad(cmd, "files can't be written in this build"))?;
        deliver(&name, mime, bytes).map_err(|e| bad(cmd, format!("{name}: {e}")))?;
        Ok(name)
    }
}

fn write_out(path: &str, mime: &str, bytes: &[u8]) -> Result<String> {
    write_out_as("gisexport", path, mime, bytes)
}

pub fn run_export(s: &mut Session, p: &Value) -> Result<Value> {
    let format = str_param(p, "format").map(str::to_ascii_lowercase).ok_or_else(|| bad("gisexport", "`format` is geojson, kml, kmz, shp or csv"))?;
    if !["geojson", "kml", "kmz", "shp", "csv"].contains(&format.as_str()) {
        return Err(bad("gisexport", "`format` is geojson, kml, kmz, shp or csv"));
    }
    let title = s.state().map(|st| st.title.clone()).unwrap_or_default();
    let stem = std::path::Path::new(&title).file_stem().map_or_else(|| "drawing".into(), |n| n.to_string_lossy().to_string());
    let path = str_param(p, "path").or_else(|| str_param(p, "name")).map_or_else(|| format!("{stem}.{format}"), str::to_string);
    // What goes out.
    let picked = targets(s, p)?;
    let layers: Option<Vec<String>> = p.get("layers").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_lowercase).collect());
    let space = s.space();
    let d = s.doc()?;
    let store = d.space(&space).ok_or_else(|| bad("gisexport", "no space"))?;
    let handles: Vec<Handle> = if picked.is_empty() || layers.is_some() { store.iter().map(|e| e.handle).collect() } else { picked };
    let mut feats = Vec::new();
    for h in handles {
        let Some(e) = d.entity(h) else { continue };
        if e.common.layer.eq_ignore_ascii_case(crs::CRS_LAYER) {
            continue;
        }
        match &layers {
            Some(ls) if !ls.contains(&e.common.layer.to_lowercase()) => continue,
            None if d.layer(&e.common.layer).is_some_and(|l| !l.on || l.frozen) => continue,
            _ => {}
        }
        feats.extend(features_of(d, e));
        if feats.len() > gisfmt::MAX_FEATURES {
            return Err(bad("gisexport", "more than 500,000 features: export a part of the drawing"));
        }
    }
    if feats.is_empty() {
        return Err(bad("gisexport", "nothing to export: no points, lines, polylines, circles, arcs, texts or blocks"));
    }
    // Into the file's system.
    let drawing = crs::drawing_crs(s);
    let wgs = crs::lookup("EPSG:4326");
    let target = match (format.as_str(), str_param(p, "to")) {
        ("kml" | "kmz", _) => wgs.clone(),
        (_, Some(v)) => Some(crs::lookup(v).ok_or_else(|| bad("gisexport", format!("`to`: {v} is not a system this knows")))?),
        ("geojson", None) => wgs.clone().filter(|_| drawing.is_some()),
        _ => drawing.clone(),
    };
    if let Some(t) = &target {
        let from = drawing.as_ref().ok_or_else(|| bad("gisexport", format!("set the drawing's coordinate system first (CRS): it is needed to write {}", t.name)))?;
        if from.proj4 != t.proj4 {
            let x = Xform::new(from, t).map_err(|e| bad("gisexport", e))?;
            for f in &mut feats {
                for q in f.points_mut() {
                    *q = x.apply(*q).ok_or_else(|| bad("gisexport", format!("a point lies outside what {} covers", from.id)))?;
                }
            }
        }
    }
    let geographic = target.as_ref().is_some_and(Crs::is_geographic);
    let base = std::path::Path::new(&path).with_extension("").to_string_lossy().to_string();
    let file_stem = stem_of(&path);
    let mut files = Vec::new();
    match format.as_str() {
        "geojson" => files.push(write_out(&path, "application/geo+json", gisfmt::write_geojson(&feats, target.as_ref().map(|c| c.id.as_str()), geographic).as_bytes())?),
        "kml" => files.push(write_out(&path, "application/vnd.google-earth.kml+xml", gisfmt::write_kml(&feats, &stem, bool_or(p, "clamp", true)).as_bytes())?),
        "kmz" => {
            let kml = gisfmt::write_kml(&feats, &stem, bool_or(p, "clamp", true));
            let z = gisfmt::zip(&[("doc.kml".into(), kml.into_bytes())]).map_err(|e| bad("gisexport", e))?;
            files.push(write_out(&path, "application/vnd.google-earth.kmz", &z)?);
        }
        "csv" => {
            let pts: Vec<Feature> = feats.iter().filter(|f| matches!(f.geom, Geom::Point(_))).cloned().collect();
            if pts.is_empty() {
                return Err(bad("gisexport", "CSV holds points, and there are none to export"));
            }
            files.push(write_out(&path, "text/csv", gisfmt::write_csv(&pts, geographic).as_bytes())?);
        }
        _ => {
            let prj = target.as_ref().and_then(crs::to_wkt);
            let mut all = Vec::new();
            let kinds: [(&str, fn(&Geom) -> bool); 3] =
                [("points", |g| matches!(g, Geom::Point(_))), ("lines", |g| matches!(g, Geom::Line(_))), ("polygons", |g| matches!(g, Geom::Polygon(_)))];
            let present: Vec<_> = kinds.iter().filter(|(_, is)| feats.iter().any(|f| is(&f.geom))).collect();
            for (kind, is) in &present {
                let these: Vec<&Feature> = feats.iter().filter(|f| is(&f.geom)).collect();
                let name = if present.len() == 1 { file_stem.clone() } else { format!("{file_stem}_{kind}") };
                all.extend(gisfmt::write_shp(&these, &name, prj.as_deref()).map_err(|e| bad("gisexport", e))?);
            }
            let zipped = cfg!(target_arch = "wasm32") || ext_of(&path) == "zip";
            if zipped {
                let z = gisfmt::zip(&all).map_err(|e| bad("gisexport", e))?;
                files.push(write_out(&format!("{base}.zip"), "application/zip", &z)?);
            } else {
                let dir = std::path::Path::new(&path).parent().map(|d| d.to_path_buf()).unwrap_or_default();
                for (name, bytes) in &all {
                    files.push(write_out(&dir.join(name).to_string_lossy(), "application/octet-stream", bytes)?);
                }
            }
        }
    }
    s.echo(format!("Exported {} features to {}{}.", feats.len(), files.join(", "), target.as_ref().map_or_else(String::new, |t| format!(" ({})", t.id))));
    Ok(json!({ "features": feats.len(), "files": files, "crs": target.map(|t| t.id) }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn mtext_to_words() {
        assert_eq!(plain("{\\fArial|b1;PLOT} 12\\Pkumasi"), "PLOT 12 kumasi");
        assert_eq!(clean_layer("roads/main: 2"), "roads_main_ 2");
    }

    /// OPEN of a GIS file imports it (a new drawing when none is open); other files open as before.
    #[test]
    fn open_imports_a_gis_file() {
        let path = std::env::temp_dir().join(format!("xpress-open-{}.geojson", std::process::id()));
        let gj = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"NAME":"A"},"geometry":{"type":"Point","coordinates":[-1.6,6.7]}}]}"#;
        std::fs::write(&path, gj).unwrap();
        let mut s = Session::new();
        let r = s.execute("open", &json!({ "path": path.to_string_lossy() })).unwrap();
        // A new drawing, in the UTM zone of Kumasi, the point where proj4js puts it.
        assert_eq!((r["objects"].as_u64(), r["to"].as_str()), (Some(1), Some("EPSG:32630")), "{r}");
        let d = s.doc().unwrap();
        let p = d.model.iter().find_map(|e| if let EntityKind::Point(p) = &e.kind { Some(p.p) } else { None }).unwrap();
        assert!((p.x - 654_743.168_794).abs() < 1e-3 && (p.y - 740_805.718_361).abs() < 1e-3, "{p:?}");
        // A drawing that has objects and no system is not guessed for.
        let mut t = Session::new();
        t.execute("new", &json!({})).unwrap();
        t.execute("point", &json!({ "at": [1, 2] })).unwrap();
        assert!(t.execute("gisimport", &json!({ "path": path.to_string_lossy() })).is_err());
        assert!(open_gis(&mut s, &json!({ "path": "plan.dxf" })).is_none());
        std::fs::remove_file(&path).ok();
    }

    /// Drawing → GeoJSON in WGS 84 → a new drawing: the objects come back where they were, with their fields.
    #[test]
    fn export_then_import_comes_back_in_place() {
        let dir = std::env::temp_dir().join(format!("xpress-gis-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        s.execute("crs", &json!({ "set": "EPSG:2136" })).unwrap();
        let a = s.execute("pline", &json!({ "points": [[2_280_000, 700_000], [2_280_300, 700_000], [2_280_300, 700_200]], "closed": true })).unwrap();
        let ha = a["handle"].as_str().map(str::to_string).or_else(|| a["handles"][0].as_str().map(str::to_string)).unwrap();
        s.execute("attributes", &json!({ "handles": [ha], "set": { "NAME": "Plot 7" } })).unwrap();
        let b = s.execute("point", &json!({ "at": [2_280_100, 700_050] })).unwrap();
        let hb = b["handle"].as_str().or_else(|| b["handles"][0].as_str()).and_then(|h| u64::from_str_radix(h, 16).ok()).map(Handle).unwrap();
        {
            let space = s.space();
            let st = s.doc_mut().unwrap().space_mut(&space).unwrap();
            let mut e = (**st.get(hb).unwrap()).clone();
            if let EntityKind::Point(pt) = &mut e.kind {
                pt.p.z = 245.5;
            }
            st.replace(e);
        }
        for (format, ext) in [("geojson", "geojson"), ("kml", "kml"), ("kmz", "kmz"), ("shp", "zip")] {
            let path = dir.join(format!("out.{ext}")).to_string_lossy().to_string();
            let out = s.execute("gisexport", &json!({ "format": format, "path": path, "handles": [] })).unwrap();
            assert_eq!(out["features"], 2, "{format}");
            let mut t = Session::new();
            t.execute("new", &json!({})).unwrap();
            t.execute("crs", &json!({ "set": "EPSG:2136" })).unwrap();
            let r = t.execute("gisimport", &json!({ "path": path })).unwrap();
            assert_eq!(r["objects"], 2, "{format}: {r}");
            let d = t.doc().unwrap();
            let mut found_plot = false;
            for e in d.model.iter() {
                match &e.kind {
                    EntityKind::LwPolyline(pl) => {
                        // Shapefiles keep outer rings clockwise, so the order may turn; the corners are the same.
                        assert_eq!(pl.vertices.len(), 3, "{format}");
                        for (x, y) in [(2_280_000.0, 700_000.0), (2_280_300.0, 700_000.0), (2_280_300.0, 700_200.0)] {
                            assert!(pl.vertices.iter().any(|v| (v.p.x - x).abs() < 2e-3 && (v.p.y - y).abs() < 2e-3), "{format}: no corner at {x} {y}");
                        }
                        assert_eq!(attrs::read(&e.common.xdata).iter().find(|(k, _)| k == "NAME").map(|(_, v)| v.as_str()), Some("Plot 7"), "{format}");
                        found_plot = true;
                    }
                    EntityKind::Point(pt) => {
                        assert!((pt.p.x - 2_280_100.0).abs() < 2e-3 && (pt.p.y - 700_050.0).abs() < 2e-3, "{format}");
                        assert!((pt.p.z - 245.5).abs() < 1e-6, "{format}: heights kept, {}", pt.p.z);
                    }
                    _ => {}
                }
            }
            assert!(found_plot, "{format}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
