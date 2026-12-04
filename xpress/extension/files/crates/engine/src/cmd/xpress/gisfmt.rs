//! GIS file formats, read and written without the drawing: GeoJSON, KML and KMZ (Google Earth), ESRI Shapefiles
//! (.shp, .shx, .dbf, .prj, alone or zipped) and CSV points (as surveyors keep them: P,E,N,Z,code or with a
//! header). Everything goes through [`Feature`]s: one point, line or polygon each, with its fields.

use std::io::{Cursor, Read, Write};

use serde_json::{Map, Value, json};

/// A point, east north height (height NaN when there is none).
pub type P3 = [f64; 3];

#[derive(Clone, Debug, PartialEq)]
pub enum Geom {
    Point(P3),
    Line(Vec<P3>),
    /// Rings, the first the outer one, the rest holes; not repeating the first point at the end.
    Polygon(Vec<Vec<P3>>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feature {
    pub geom: Geom,
    pub attrs: Vec<(String, String)>,
    /// The layer, folder or file it came from (import), or goes to (export).
    pub layer: Option<String>,
    /// Its colour, when the format has one (KML styles, export).
    pub color: Option<[u8; 3]>,
}

impl Feature {
    pub fn new(geom: Geom) -> Self {
        Self { geom, attrs: Vec::new(), layer: None, color: None }
    }
    pub fn points_mut(&mut self) -> Vec<&mut P3> {
        match &mut self.geom {
            Geom::Point(p) => vec![p],
            Geom::Line(l) => l.iter_mut().collect(),
            Geom::Polygon(r) => r.iter_mut().flatten().collect(),
        }
    }
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// Most features one file brings in.
pub const MAX_FEATURES: usize = 500_000;

fn full(out: &[Feature]) -> Result<(), String> {
    if out.len() > MAX_FEATURES { Err(format!("more than {MAX_FEATURES} features: split the file")) } else { Ok(()) }
}

/// Drop a ring's closing point when it repeats the first.
fn open(mut ring: Vec<P3>) -> Vec<P3> {
    if ring.len() > 1 && ring.first().map(|p| (p[0], p[1])) == ring.last().map(|p| (p[0], p[1])) {
        ring.pop();
    }
    ring
}

// ---------------------------------------------------------------------------------------------------- GeoJSON

fn gj_pos(v: &Value) -> Option<P3> {
    let a = v.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2).and_then(Value::as_f64).unwrap_or(f64::NAN)])
}

fn gj_line(v: &Value) -> Option<Vec<P3>> {
    v.as_array()?.iter().map(gj_pos).collect()
}

fn gj_geoms(g: &Value, out: &mut Vec<Geom>) -> Result<(), String> {
    let c = &g["coordinates"];
    let bad = || format!("a {} with coordinates it can't read", g["type"].as_str().unwrap_or("geometry"));
    match g["type"].as_str().unwrap_or("") {
        "Point" => out.push(Geom::Point(gj_pos(c).ok_or_else(bad)?)),
        "MultiPoint" => out.extend(gj_line(c).ok_or_else(bad)?.into_iter().map(Geom::Point)),
        "LineString" => out.push(Geom::Line(gj_line(c).ok_or_else(bad)?)),
        "MultiLineString" => {
            for l in c.as_array().ok_or_else(bad)? {
                out.push(Geom::Line(gj_line(l).ok_or_else(bad)?));
            }
        }
        "Polygon" => out.push(Geom::Polygon(c.as_array().ok_or_else(bad)?.iter().map(|r| gj_line(r).map(open)).collect::<Option<_>>().ok_or_else(bad)?)),
        "MultiPolygon" => {
            for poly in c.as_array().ok_or_else(bad)? {
                out.push(Geom::Polygon(poly.as_array().ok_or_else(bad)?.iter().map(|r| gj_line(r).map(open)).collect::<Option<_>>().ok_or_else(bad)?));
            }
        }
        "GeometryCollection" => {
            for g in g["geometries"].as_array().into_iter().flatten() {
                gj_geoms(g, out)?;
            }
        }
        "" => {}
        other => return Err(format!("GeoJSON geometry {other} is not one this reads")),
    }
    Ok(())
}

/// The features of a GeoJSON text, and the system it names (`crs` member; GeoJSON's own is WGS 84).
pub fn read_geojson(text: &str) -> Result<(Vec<Feature>, Option<String>), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not GeoJSON: {e}"))?;
    let crs = v["crs"]["properties"]["name"].as_str().and_then(|n| {
        let digits: String = n.rsplit(|c: char| !c.is_ascii_digit()).next().unwrap_or("").to_string();
        if n.contains("CRS84") { Some("EPSG:4326".to_string()) } else { (!digits.is_empty()).then(|| format!("EPSG:{digits}")) }
    });
    let feats: Vec<&Value> = match v["type"].as_str() {
        Some("FeatureCollection") => v["features"].as_array().map(|a| a.iter().collect()).unwrap_or_default(),
        Some("Feature") => vec![&v],
        Some(_) => Vec::new(),
        None => return Err("not GeoJSON: no `type`".into()),
    };
    let mut out = Vec::new();
    if feats.is_empty() && v["type"].as_str() != Some("FeatureCollection") {
        let mut gs = Vec::new();
        gj_geoms(&v, &mut gs)?;
        out.extend(gs.into_iter().map(Feature::new));
    }
    for f in feats {
        let attrs: Vec<(String, String)> =
            f["properties"].as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), super::attrs::value_text(v))).collect()).unwrap_or_default();
        let mut gs = Vec::new();
        gj_geoms(&f["geometry"], &mut gs)?;
        for g in gs {
            out.push(Feature { geom: g, attrs: attrs.clone(), layer: None, color: None });
        }
        full(&out)?;
    }
    Ok((out, crs))
}

fn gj_coords(p: &P3, decimals: usize) -> Value {
    let r = |v: f64| {
        let f = 10f64.powi(decimals as i32);
        (v * f).round() / f
    };
    if p[2].is_finite() { json!([r(p[0]), r(p[1]), r(p[2])]) } else { json!([r(p[0]), r(p[1])]) }
}

/// A GeoJSON FeatureCollection; `crs` (an EPSG id) is named in it unless it is WGS 84.
pub fn write_geojson(feats: &[Feature], crs: Option<&str>, geographic: bool) -> String {
    let dec = if geographic { 8 } else { 3 };
    let features: Vec<Value> = feats
        .iter()
        .map(|f| {
            let mut props: Map<String, Value> = f.attrs.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
            if let Some(l) = &f.layer {
                props.entry("LAYER").or_insert_with(|| Value::String(l.clone()));
            }
            let geometry = match &f.geom {
                Geom::Point(p) => json!({ "type": "Point", "coordinates": gj_coords(p, dec) }),
                Geom::Line(l) => json!({ "type": "LineString", "coordinates": l.iter().map(|p| gj_coords(p, dec)).collect::<Vec<_>>() }),
                Geom::Polygon(rings) => json!({ "type": "Polygon", "coordinates": rings.iter().map(|r| {
                    let mut c: Vec<Value> = r.iter().map(|p| gj_coords(p, dec)).collect();
                    if let Some(first) = c.first().cloned() { c.push(first); }
                    c
                }).collect::<Vec<_>>() }),
            };
            json!({ "type": "Feature", "properties": props, "geometry": geometry })
        })
        .collect();
    let mut v = json!({ "type": "FeatureCollection", "features": features });
    if let Some(c) = crs.filter(|c| *c != "EPSG:4326") {
        v["crs"] = json!({ "type": "name", "properties": { "name": format!("urn:ogc:def:crs:EPSG::{}", c.trim_start_matches("EPSG:")) } });
    }
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------- KML

fn kml_coords(text: &str) -> Vec<P3> {
    text.split_whitespace()
        .filter_map(|t| {
            let mut it = t.split(',').map(|v| v.trim().parse::<f64>());
            let (x, y) = (it.next()?.ok()?, it.next()?.ok()?);
            let z = it.next().and_then(Result::ok).unwrap_or(f64::NAN);
            Some([x, y, z])
        })
        .collect()
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

fn text_of(n: Option<roxmltree::Node>) -> Option<String> {
    n.and_then(|n| n.text()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

fn kml_geoms(n: roxmltree::Node, out: &mut Vec<Geom>) {
    for g in n.children().filter(roxmltree::Node::is_element) {
        match g.tag_name().name() {
            "Point" => {
                if let Some(p) = text_of(child(g, "coordinates")).map(|t| kml_coords(&t)).and_then(|c| c.first().copied()) {
                    out.push(Geom::Point(p));
                }
            }
            "LineString" => {
                let c = text_of(child(g, "coordinates")).map(|t| kml_coords(&t)).unwrap_or_default();
                if c.len() >= 2 {
                    out.push(Geom::Line(c));
                }
            }
            "LinearRing" => {
                let c = open(text_of(child(g, "coordinates")).map(|t| kml_coords(&t)).unwrap_or_default());
                if c.len() >= 3 {
                    out.push(Geom::Polygon(vec![c]));
                }
            }
            "Polygon" => {
                let ring = |b: roxmltree::Node| open(child(b, "LinearRing").and_then(|r| text_of(child(r, "coordinates"))).map(|t| kml_coords(&t)).unwrap_or_default());
                let mut rings: Vec<Vec<P3>> = g.children().filter(|c| c.tag_name().name() == "outerBoundaryIs").map(ring).collect();
                rings.extend(g.children().filter(|c| c.tag_name().name() == "innerBoundaryIs").map(ring));
                rings.retain(|r| r.len() >= 3);
                if !rings.is_empty() {
                    out.push(Geom::Polygon(rings));
                }
            }
            "MultiGeometry" => kml_geoms(g, out),
            _ => {}
        }
    }
}

/// `aabbggrr` (KML's order) as rgb.
fn kml_color(s: &str) -> Option<[u8; 3]> {
    let s = s.trim();
    if s.len() != 8 {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([b(6)?, b(4)?, b(2)?])
}

/// The placemarks of a KML document (always WGS 84 longitude, latitude), each with the folder it is in as layer.
pub fn read_kml(text: &str) -> Result<Vec<Feature>, String> {
    let doc = roxmltree::Document::parse_with_options(text, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| format!("not KML: {e}"))?;
    // Styles by id, for the line colours.
    let mut styles: std::collections::HashMap<String, [u8; 3]> = std::collections::HashMap::new();
    for st in doc.descendants().filter(|n| n.tag_name().name() == "Style") {
        if let (Some(id), Some(c)) = (st.attribute("id"), st.descendants().find(|n| n.tag_name().name() == "color").and_then(|n| n.text()).and_then(kml_color)) {
            styles.insert(id.to_string(), c);
        }
    }
    let mut out = Vec::new();
    for pm in doc.descendants().filter(|n| n.tag_name().name() == "Placemark") {
        let mut attrs = Vec::new();
        if let Some(name) = text_of(child(pm, "name")) {
            attrs.push(("NAME".to_string(), name));
        }
        if let Some(d) = text_of(child(pm, "description")) {
            attrs.push(("DESCRIPTION".to_string(), d));
        }
        if let Some(ed) = child(pm, "ExtendedData") {
            for d in ed.descendants().filter(|n| matches!(n.tag_name().name(), "Data" | "SimpleData")) {
                let name = d.attribute("name").unwrap_or("").to_string();
                let value = if d.tag_name().name() == "Data" { text_of(child(d, "value")) } else { text_of(Some(d)) }.unwrap_or_default();
                if !name.is_empty() && !attrs.iter().any(|(k, _): &(String, String)| k.eq_ignore_ascii_case(&name)) {
                    attrs.push((name, value));
                }
            }
        }
        let layer = pm.ancestors().skip(1).find(|a| a.tag_name().name() == "Folder").and_then(|f| text_of(child(f, "name")));
        let color = text_of(child(pm, "styleUrl"))
            .and_then(|u| styles.get(u.trim_start_matches('#')).copied())
            .or_else(|| child(pm, "Style").and_then(|s| s.descendants().find(|n| n.tag_name().name() == "color")).and_then(|n| n.text()).and_then(kml_color));
        let mut gs = Vec::new();
        kml_geoms(pm, &mut gs);
        for g in gs {
            out.push(Feature { geom: g, attrs: attrs.clone(), layer: layer.clone(), color });
        }
        full(&out)?;
    }
    Ok(out)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn kml_pos(p: &P3) -> String {
    if p[2].is_finite() { format!("{:.8},{:.8},{:.3}", p[0], p[1], p[2]) } else { format!("{:.8},{:.8}", p[0], p[1]) }
}

/// A KML document of `feats` (in WGS 84 longitude, latitude), a folder per layer, styled with their colours.
pub fn write_kml(feats: &[Feature], title: &str, clamp: bool) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n<Document>\n");
    out.push_str(&format!("<name>{}</name>\n", esc(title)));
    let mut colors: Vec<[u8; 3]> = feats.iter().filter_map(|f| f.color).collect();
    colors.sort_unstable();
    colors.dedup();
    for c in &colors {
        let abgr = format!("ff{:02x}{:02x}{:02x}", c[2], c[1], c[0]);
        let fill = format!("55{:02x}{:02x}{:02x}", c[2], c[1], c[0]);
        out.push_str(&format!(
            "<Style id=\"c{:02x}{:02x}{:02x}\"><LineStyle><color>{abgr}</color><width>2</width></LineStyle><PolyStyle><color>{fill}</color></PolyStyle><IconStyle><color>{abgr}</color></IconStyle></Style>\n",
            c[0], c[1], c[2]
        ));
    }
    let mut layers: Vec<String> = feats.iter().map(|f| f.layer.clone().unwrap_or_default()).collect();
    layers.dedup();
    let mut seen = std::collections::BTreeSet::new();
    layers.retain(|l| seen.insert(l.clone()));
    let alt = if clamp { "clampToGround" } else { "absolute" };
    for layer in layers {
        out.push_str(&format!("<Folder><name>{}</name>\n", esc(if layer.is_empty() { "Drawing" } else { &layer })));
        for f in feats.iter().filter(|f| f.layer.clone().unwrap_or_default() == layer) {
            out.push_str("<Placemark>");
            if let Some(n) = f.attr("NAME").or_else(|| f.attr("TEXT")) {
                out.push_str(&format!("<name>{}</name>", esc(n)));
            }
            if let Some(c) = f.color {
                out.push_str(&format!("<styleUrl>#c{:02x}{:02x}{:02x}</styleUrl>", c[0], c[1], c[2]));
            }
            if !f.attrs.is_empty() {
                out.push_str("<ExtendedData>");
                for (k, v) in &f.attrs {
                    out.push_str(&format!("<Data name=\"{}\"><value>{}</value></Data>", esc(k), esc(v)));
                }
                out.push_str("</ExtendedData>");
            }
            match &f.geom {
                Geom::Point(p) => out.push_str(&format!("<Point><altitudeMode>{alt}</altitudeMode><coordinates>{}</coordinates></Point>", kml_pos(p))),
                Geom::Line(l) => out.push_str(&format!(
                    "<LineString><tessellate>1</tessellate><altitudeMode>{alt}</altitudeMode><coordinates>{}</coordinates></LineString>",
                    l.iter().map(kml_pos).collect::<Vec<_>>().join(" ")
                )),
                Geom::Polygon(rings) => {
                    out.push_str(&format!("<Polygon><tessellate>1</tessellate><altitudeMode>{alt}</altitudeMode>"));
                    for (i, r) in rings.iter().enumerate() {
                        let mut c: Vec<String> = r.iter().map(kml_pos).collect();
                        if let Some(first) = c.first().cloned() {
                            c.push(first);
                        }
                        let tag = if i == 0 { "outerBoundaryIs" } else { "innerBoundaryIs" };
                        out.push_str(&format!("<{tag}><LinearRing><coordinates>{}</coordinates></LinearRing></{tag}>", c.join(" ")));
                    }
                    out.push_str("</Polygon>");
                }
            }
            out.push_str("</Placemark>\n");
        }
        out.push_str("</Folder>\n");
    }
    out.push_str("</Document>\n</kml>\n");
    out
}

// ---------------------------------------------------------------------------------------------------- Zip

/// The files of a zip (name, contents), those `keep` wants.
pub fn unzip(bytes: &[u8], keep: impl Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a zip file: {e}"))?;
    let mut out = Vec::new();
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.to_string();
        if f.is_dir() || !keep(&name) {
            continue;
        }
        total += f.size();
        if total > 512 << 20 {
            return Err("the zip unpacks to more than 512 MB".into());
        }
        let mut buf = Vec::with_capacity(f.size().min(64 << 20) as usize);
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        out.push((name, buf));
    }
    Ok(out)
}

pub fn zip(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in files {
        z.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
        z.write_all(data).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

/// The KML inside a KMZ (its doc.kml, or the first .kml).
pub fn read_kmz(bytes: &[u8]) -> Result<Vec<Feature>, String> {
    let files = unzip(bytes, |n| n.to_ascii_lowercase().ends_with(".kml"))?;
    let (_, kml) = files.iter().find(|(n, _)| n.eq_ignore_ascii_case("doc.kml")).or_else(|| files.first()).ok_or("the KMZ holds no KML")?;
    read_kml(&String::from_utf8_lossy(kml))
}

// ---------------------------------------------------------------------------------------------------- Shapefile

fn field_text(v: &shapefile::dbase::FieldValue) -> String {
    use shapefile::dbase::FieldValue as F;
    match v {
        F::Character(s) => s.clone().unwrap_or_default().trim().to_string(),
        F::Numeric(n) => n.map_or_else(String::new, |n| if n.fract() == 0.0 && n.abs() < 1e15 { format!("{n:.0}") } else { format!("{n}") }),
        F::Logical(b) => b.map_or_else(String::new, |b| if b { "true".into() } else { "false".into() }),
        F::Float(f) => f.map_or_else(String::new, |f| f.to_string()),
        F::Integer(i) => i.to_string(),
        F::Double(d) | F::Currency(d) => d.to_string(),
        F::Memo(m) => m.trim().to_string(),
        F::Date(d) => d.map_or_else(String::new, |d| format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())),
        other => format!("{other:?}"),
    }
}

fn shp_point(x: f64, y: f64, z: Option<f64>) -> P3 {
    [x, y, z.unwrap_or(f64::NAN)]
}

fn shape_geoms(shape: shapefile::Shape) -> Vec<Geom> {
    use shapefile::{PolygonRing, Shape as S};
    fn rings<T>(rs: &[PolygonRing<T>], f: impl Fn(&T) -> P3) -> Vec<Geom> {
        // Each outer ring starts a polygon; the inner rings after it are its holes.
        let mut out: Vec<Vec<Vec<P3>>> = Vec::new();
        for r in rs {
            let pts = open(r.points().iter().map(&f).collect());
            match r {
                PolygonRing::Outer(_) => out.push(vec![pts]),
                PolygonRing::Inner(_) => match out.last_mut() {
                    Some(p) => p.push(pts),
                    None => out.push(vec![pts]),
                },
            }
        }
        out.into_iter().map(Geom::Polygon).collect()
    }
    match shape {
        S::NullShape | S::Multipatch(_) => Vec::new(),
        S::Point(p) => vec![Geom::Point(shp_point(p.x, p.y, None))],
        S::PointM(p) => vec![Geom::Point(shp_point(p.x, p.y, None))],
        S::PointZ(p) => vec![Geom::Point(shp_point(p.x, p.y, Some(p.z)))],
        S::Multipoint(m) => m.points().iter().map(|p| Geom::Point(shp_point(p.x, p.y, None))).collect(),
        S::MultipointM(m) => m.points().iter().map(|p| Geom::Point(shp_point(p.x, p.y, None))).collect(),
        S::MultipointZ(m) => m.points().iter().map(|p| Geom::Point(shp_point(p.x, p.y, Some(p.z)))).collect(),
        S::Polyline(l) => l.parts().iter().map(|p| Geom::Line(p.iter().map(|q| shp_point(q.x, q.y, None)).collect())).collect(),
        S::PolylineM(l) => l.parts().iter().map(|p| Geom::Line(p.iter().map(|q| shp_point(q.x, q.y, None)).collect())).collect(),
        S::PolylineZ(l) => l.parts().iter().map(|p| Geom::Line(p.iter().map(|q| shp_point(q.x, q.y, Some(q.z))).collect())).collect(),
        S::Polygon(p) => rings(p.rings(), |q| shp_point(q.x, q.y, None)),
        S::PolygonM(p) => rings(p.rings(), |q| shp_point(q.x, q.y, None)),
        S::PolygonZ(p) => rings(p.rings(), |q| shp_point(q.x, q.y, Some(q.z))),
    }
}

/// The features of a shapefile from its .shp and (when there is one) .dbf.
pub fn read_shp(shp: &[u8], dbf: Option<&[u8]>, layer: &str) -> Result<Vec<Feature>, String> {
    let mut sr = shapefile::ShapeReader::new(Cursor::new(shp)).map_err(|e| format!("{layer}.shp: {e}"))?;
    let shapes: Vec<shapefile::Shape> = sr.iter_shapes().collect::<Result<_, _>>().map_err(|e| format!("{layer}.shp: {e}"))?;
    let records: Vec<Vec<(String, String)>> = match dbf {
        Some(dbf) => {
            let mut dr = shapefile::dbase::Reader::new(Cursor::new(dbf)).map_err(|e| format!("{layer}.dbf: {e}"))?;
            let names: Vec<String> = dr.fields().iter().map(|f| f.name().to_string()).filter(|n| n != "DeletionFlag").collect();
            let recs = dr.read().map_err(|e| format!("{layer}.dbf: {e}"))?;
            recs.into_iter().map(|r| names.iter().map(|n| (n.clone(), r.get(n).map(field_text).unwrap_or_default())).collect()).collect()
        }
        None => Vec::new(),
    };
    let mut out = Vec::new();
    for (i, shape) in shapes.into_iter().enumerate() {
        let attrs = records.get(i).cloned().unwrap_or_default();
        for g in shape_geoms(shape) {
            out.push(Feature { geom: g, attrs: attrs.clone(), layer: Some(layer.to_string()), color: None });
        }
        full(&out)?;
    }
    Ok(out)
}

/// Every shapefile in a zip: (features, its .prj text).
pub fn read_shp_zip(bytes: &[u8]) -> Result<Vec<(Vec<Feature>, Option<String>)>, String> {
    let files = unzip(bytes, |n| {
        let l = n.to_ascii_lowercase();
        !l.starts_with("__macosx") && (l.ends_with(".shp") || l.ends_with(".dbf") || l.ends_with(".prj"))
    })?;
    let stem = |n: &str| n.rsplit_once('.').map_or(n, |(s, _)| s).to_ascii_lowercase();
    let mut out = Vec::new();
    for (name, shp) in files.iter().filter(|(n, _)| n.to_ascii_lowercase().ends_with(".shp")) {
        let st = stem(name);
        let find = |ext: &str| files.iter().find(|(n, _)| stem(n) == st && n.to_ascii_lowercase().ends_with(ext)).map(|(_, b)| b.as_slice());
        let layer = std::path::Path::new(name).file_stem().map_or_else(|| "shapefile".into(), |s| s.to_string_lossy().to_string());
        out.push((read_shp(shp, find(".dbf"), &layer)?, find(".prj").map(|b| String::from_utf8_lossy(b).to_string())));
    }
    if out.is_empty() {
        return Err("the zip holds no .shp".into());
    }
    Ok(out)
}

/// Shapefile field names: at most 10 characters, upper case, distinct.
fn dbf_names(names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in names {
        let base: String = n.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).take(10).collect();
        let base = if base.is_empty() { "FIELD".to_string() } else { base };
        let mut name = base.clone();
        let mut k = 1;
        while out.contains(&name) {
            let suffix = k.to_string();
            name = format!("{}{suffix}", &base[..base.len().min(10 - suffix.len())]);
            k += 1;
        }
        out.push(name);
    }
    out
}

/// One shapefile's files (`stem`.shp, .shx, .dbf and .prj when `prj` is given) for features of one kind.
pub fn write_shp(feats: &[&Feature], stem: &str, prj: Option<&str>) -> Result<Vec<(String, Vec<u8>)>, String> {
    use shapefile::dbase::{FieldName, FieldValue, Record, TableWriterBuilder};
    let mut names: Vec<String> = vec!["LAYER".into()];
    for f in feats {
        for (k, _) in &f.attrs {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(k)) {
                names.push(k.clone());
            }
        }
    }
    let short = dbf_names(&names);
    let value_of = |f: &Feature, i: usize| if i == 0 { f.layer.clone().unwrap_or_default() } else { f.attr(&names[i]).unwrap_or("").to_string() };
    let width: Vec<u8> = (0..names.len()).map(|i| feats.iter().map(|f| value_of(f, i).len()).max().unwrap_or(1).clamp(1, 254) as u8).collect();
    let mut builder = TableWriterBuilder::new();
    for (n, w) in short.iter().zip(&width) {
        builder = builder.add_character_field(FieldName::try_from(n.as_str()).map_err(|e| format!("{n}: {e:?}"))?, *w);
    }
    let (mut shp, mut shx, mut dbf) = (Cursor::new(Vec::new()), Cursor::new(Vec::new()), Cursor::new(Vec::new()));
    {
        let mut sw = shapefile::ShapeWriter::with_shx(&mut shp, &mut shx);
        let mut dw = builder.build_with_dest(&mut dbf);
        let has_z = feats.iter().any(|f| match &f.geom {
            Geom::Point(p) => p[2].is_finite(),
            Geom::Line(l) => l.iter().any(|p| p[2].is_finite()),
            Geom::Polygon(r) => r.iter().flatten().any(|p| p[2].is_finite()),
        });
        let z = |p: &P3| if p[2].is_finite() { p[2] } else { 0.0 };
        for f in feats {
            match &f.geom {
                Geom::Point(p) if has_z => sw.write_shape(&shapefile::PointZ::new(p[0], p[1], z(p), 0.0)),
                Geom::Point(p) => sw.write_shape(&shapefile::Point::new(p[0], p[1])),
                Geom::Line(l) if has_z => sw.write_shape(&shapefile::PolylineZ::new(l.iter().map(|p| shapefile::PointZ::new(p[0], p[1], z(p), 0.0)).collect())),
                Geom::Line(l) => sw.write_shape(&shapefile::Polyline::new(l.iter().map(|p| shapefile::Point::new(p[0], p[1])).collect())),
                Geom::Polygon(rings) if has_z => sw.write_shape(&shapefile::PolygonZ::with_rings(
                    rings
                        .iter()
                        .enumerate()
                        .map(|(i, r)| {
                            let pts = r.iter().map(|p| shapefile::PointZ::new(p[0], p[1], z(p), 0.0)).collect();
                            if i == 0 { shapefile::PolygonRing::Outer(pts) } else { shapefile::PolygonRing::Inner(pts) }
                        })
                        .collect(),
                )),
                Geom::Polygon(rings) => sw.write_shape(&shapefile::Polygon::with_rings(
                    rings
                        .iter()
                        .enumerate()
                        .map(|(i, r)| {
                            let pts = r.iter().map(|p| shapefile::Point::new(p[0], p[1])).collect();
                            if i == 0 { shapefile::PolygonRing::Outer(pts) } else { shapefile::PolygonRing::Inner(pts) }
                        })
                        .collect(),
                )),
            }
            .map_err(|e| e.to_string())?;
            let mut rec = Record::default();
            for (i, n) in short.iter().enumerate() {
                rec.insert(n.clone(), FieldValue::Character(Some(value_of(f, i))));
            }
            dw.write_record(&rec).map_err(|e| e.to_string())?;
        }
        sw.finalize().map_err(|e| e.to_string())?;
        dw.finalize().map_err(|e| e.to_string())?;
    }
    let mut out = vec![(format!("{stem}.shp"), shp.into_inner()), (format!("{stem}.shx"), shx.into_inner()), (format!("{stem}.dbf"), dbf.into_inner())];
    if let Some(prj) = prj {
        out.push((format!("{stem}.prj"), prj.as_bytes().to_vec()));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------- CSV

fn csv_split(line: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(std::mem::take(&mut cur).trim().to_string()),
            c => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

/// Points from CSV. With a header, the columns are found by name (E/EAST/EASTING/X, N/NORTH/NORTHING/Y,
/// Z/ELEV/HEIGHT/RL, and every other column kept as a field); without one, they are read as P,E,N,Z,code (or
/// E,N[,Z] when the first column is a number and there are two or three). `swap`: Y,X order (N before E).
pub fn read_csv(text: &str, swap: bool) -> Result<Vec<Feature>, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let Some(first) = lines.first() else { return Ok(Vec::new()) };
    let sep = [',', '\t', ';'].into_iter().max_by_key(|c| first.matches(*c).count()).unwrap_or(',');
    let head = csv_split(first, sep);
    let is_num = |s: &str| s.trim().parse::<f64>().is_ok();
    let header = head.iter().filter(|c| is_num(c)).count() < 2;
    let find = |names: &[&str]| head.iter().position(|h| names.iter().any(|n| h.eq_ignore_ascii_case(n)));
    let (ie, i_n, iz, names): (usize, usize, Option<usize>, Vec<String>) = if header {
        let ie = find(&["e", "east", "easting", "x", "eastings", "lon", "longitude", "long"]).ok_or("no easting (E, X or longitude) column")?;
        let i_n = find(&["n", "north", "northing", "y", "northings", "lat", "latitude"]).ok_or("no northing (N, Y or latitude) column")?;
        (ie, i_n, find(&["z", "elev", "elevation", "height", "rl", "h", "level", "alt"]), head.clone())
    } else if head.len() <= 3 && is_num(&head[0]) {
        (0, 1, (head.len() == 3).then_some(2), vec!["E".into(), "N".into(), "Z".into()])
    } else {
        (1, 2, (head.len() > 3).then_some(3), vec!["NAME".into(), "E".into(), "N".into(), "Z".into(), "CODE".into()])
    };
    let (ie, i_n) = if swap { (i_n, ie) } else { (ie, i_n) };
    let mut out = Vec::new();
    for (row, line) in lines.iter().enumerate().skip(usize::from(header)) {
        let c = csv_split(line, sep);
        let num = |i: usize| c.get(i).and_then(|v| v.parse::<f64>().ok());
        let (Some(e), Some(n)) = (num(ie), num(i_n)) else { return Err(format!("line {}: no easting and northing", row + 1)) };
        let z = iz.and_then(num).unwrap_or(f64::NAN);
        let mut f = Feature::new(Geom::Point([e, n, z]));
        for (i, v) in c.iter().enumerate() {
            if i == ie || i == i_n || Some(i) == iz || v.is_empty() {
                continue;
            }
            let name = names.get(i).cloned().unwrap_or_else(|| format!("FIELD{}", i + 1));
            f.attrs.push((name, v.clone()));
        }
        out.push(f);
        full(&out)?;
    }
    Ok(out)
}

/// Whether a CSV's header names latitude and longitude columns (WGS 84 then, unless told otherwise).
pub fn csv_geographic(text: &str) -> bool {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or("").to_ascii_lowercase();
    let cols: Vec<&str> = first.split([',', '\t', ';']).map(str::trim).collect();
    cols.iter().any(|c| matches!(*c, "lat" | "latitude")) && cols.iter().any(|c| matches!(*c, "lon" | "long" | "longitude"))
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// Points as CSV: NAME,E,N,Z,LAYER and their other fields.
pub fn write_csv(feats: &[Feature], geographic: bool) -> String {
    let mut fields: Vec<String> = Vec::new();
    for f in feats {
        for (k, _) in &f.attrs {
            if !k.eq_ignore_ascii_case("NAME") && !fields.iter().any(|x| x.eq_ignore_ascii_case(k)) {
                fields.push(k.clone());
            }
        }
    }
    let (xn, yn, dec) = if geographic { ("LONGITUDE", "LATITUDE", 8) } else { ("E", "N", 3) };
    let mut out = format!("NAME,{xn},{yn},Z,LAYER{}\r\n", fields.iter().map(|f| format!(",{}", csv_field(f))).collect::<String>());
    for f in feats {
        let Geom::Point(p) = &f.geom else { continue };
        out.push_str(&format!(
            "{},{:.dec$},{:.dec$},{},{}",
            csv_field(f.attr("NAME").unwrap_or("")),
            p[0],
            p[1],
            if p[2].is_finite() { format!("{:.3}", p[2]) } else { String::new() },
            csv_field(f.layer.as_deref().unwrap_or(""))
        ));
        for k in &fields {
            out.push(',');
            out.push_str(&csv_field(f.attr(k).unwrap_or("")));
        }
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::unreachable)]
mod tests {
    use super::*;

    fn sample() -> Vec<Feature> {
        let mut a = Feature::new(Geom::Point([-1.6, 6.7, 250.0]));
        a.attrs = vec![("NAME".into(), "BM 4".into()), ("CLASS".into(), "control".into())];
        a.layer = Some("Controls".into());
        a.color = Some([255, 0, 0]);
        let mut b = Feature::new(Geom::Line(vec![[-1.6, 6.7, f64::NAN], [-1.59, 6.71, f64::NAN]]));
        b.layer = Some("Roads".into());
        let mut c = Feature::new(Geom::Polygon(vec![vec![[-1.6, 6.7, f64::NAN], [-1.59, 6.7, f64::NAN], [-1.59, 6.71, f64::NAN]]]));
        c.attrs = vec![("NAME".into(), "Plot 12 & 13".into())];
        c.layer = Some("Plots".into());
        vec![a, b, c]
    }

    fn same_geom(a: &Geom, b: &Geom) -> bool {
        let pts = |g: &Geom| match g {
            Geom::Point(p) => vec![*p],
            Geom::Line(l) => l.clone(),
            Geom::Polygon(r) => r.concat(),
        };
        std::mem::discriminant(a) == std::mem::discriminant(b)
            && pts(a).iter().zip(pts(b)).all(|(p, q)| (p[0] - q[0]).abs() < 1e-7 && (p[1] - q[1]).abs() < 1e-7)
            && pts(a).len() == pts(b).len()
    }

    #[test]
    fn geojson_round_trips() {
        let text = write_geojson(&sample(), None, true);
        let (back, crs) = read_geojson(&text).unwrap();
        assert_eq!(crs, None);
        assert_eq!(back.len(), 3);
        for (a, b) in sample().iter().zip(&back) {
            assert!(same_geom(&a.geom, &b.geom), "{a:?} vs {b:?}");
        }
        assert_eq!(back[0].attr("CLASS"), Some("control"));
        assert_eq!(back[0].attr("LAYER"), Some("Controls"));
        let (_, crs) = read_geojson(&write_geojson(&sample(), Some("EPSG:2136"), false)).unwrap();
        assert_eq!(crs.as_deref(), Some("EPSG:2136"));
    }

    #[test]
    fn kml_and_kmz_round_trip() {
        let kml = write_kml(&sample(), "Job", true);
        let back = read_kml(&kml).unwrap();
        assert_eq!(back.len(), 3);
        for (a, b) in sample().iter().zip(&back) {
            assert!(same_geom(&a.geom, &b.geom), "{a:?} vs {b:?}");
            assert_eq!(a.layer, b.layer);
        }
        assert_eq!(back[0].color, Some([255, 0, 0]));
        assert_eq!(back[2].attr("NAME"), Some("Plot 12 & 13"));
        let kmz = zip(&[("doc.kml".into(), kml.into_bytes())]).unwrap();
        assert_eq!(read_kmz(&kmz).unwrap().len(), 3);
    }

    #[test]
    fn shapefiles_round_trip_through_a_zip() {
        let feats = sample();
        let mut files = Vec::new();
        for (i, kind) in ["points", "lines", "polygons"].iter().enumerate() {
            files.extend(write_shp(&[&feats[i]], kind, Some("GEOGCS[\"GCS_WGS_1984\"]")).unwrap());
        }
        let z = zip(&files).unwrap();
        let back = read_shp_zip(&z).unwrap();
        assert_eq!(back.len(), 3);
        let all: Vec<&Feature> = back.iter().flat_map(|(f, _)| f).collect();
        let pt = all.iter().find(|f| matches!(f.geom, Geom::Point(_))).unwrap();
        assert!(same_geom(&pt.geom, &feats[0].geom));
        let Geom::Point(p) = pt.geom else { unreachable!() };
        assert!((p[2] - 250.0).abs() < 1e-9, "heights kept");
        assert_eq!(pt.attr("NAME"), Some("BM 4"));
        assert_eq!(pt.attr("LAYER"), Some("Controls"));
        let poly = all.iter().find(|f| matches!(f.geom, Geom::Polygon(_))).unwrap();
        assert!(same_geom(&poly.geom, &feats[2].geom) || matches!(&poly.geom, Geom::Polygon(r) if r[0].len() == 3));
        assert!(back.iter().all(|(_, prj)| prj.is_some()));
    }

    #[test]
    fn csv_points() {
        let pts = read_csv("P,E,N,Z,CODE\n1,1000.5,2000.25,101.2,BM\n2,1010,2010,,TREE\n", false).unwrap();
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0].geom, Geom::Point([1000.5, 2000.25, 101.2]));
        assert_eq!(pts[0].attr("P"), Some("1"));
        assert_eq!(pts[1].attr("CODE"), Some("TREE"));
        let bare = read_csv("1,1000.5,2000.25,101.2,BM\n", false).unwrap();
        assert_eq!(bare[0].attr("NAME"), Some("1"));
        assert_eq!(bare[0].attr("CODE"), Some("BM"));
        let swapped = read_csv("2000,1000\n", true).unwrap();
        let Geom::Point(q) = swapped[0].geom else { unreachable!() };
        assert_eq!((q[0], q[1]), (1000.0, 2000.0));
        assert!(csv_geographic("Name,Latitude,Longitude\n"));
        assert!(!csv_geographic("P,E,N,Z\n"));
        let text = write_csv(&sample(), true);
        assert!(text.starts_with("NAME,LONGITUDE,LATITUDE,Z,LAYER,CLASS\r\n"));
        assert_eq!(read_csv(&text, false).unwrap().len(), 1);
    }
}
