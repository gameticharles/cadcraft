//! Coordinate systems (Spatial Manager's and Carlson's coordinate system tools).
//!
//! A drawing's system is kept in the description of a layer of its own, `XPRESS-CRS` (off, not plotted), as
//! `EPSG:2136 | Ghana National Grid … | +proj=…`. Layer descriptions are kept by DXF and DWG, AutoCAD included,
//! so the system goes wherever the drawing goes.
//!
//! The systems built in are Xpress Survey's, with the same proj4 definitions as its src/survey/crs.ts, so the
//! two place a point identically. Also built in: every WGS 84 UTM zone, and Web Mercator for map tiles. Any
//! other system is given by its proj4 definition. Heights are never changed by a transformation: they are
//! levels above mean sea level, not heights on an ellipsoid.

use proj4rs::Proj;
use serde_json::{Value, json};

use crate::cmd::{bad, bool_or, str_param, targets};
use crate::{Result, Session};

/// The layer whose description holds the drawing's coordinate system.
pub const CRS_LAYER: &str = "XPRESS-CRS";

const WAR_OFFICE: &str = "+a=6378300 +rf=296 +towgs84=-199,32,322,0,0,0,0";

#[derive(Clone, Debug, PartialEq)]
pub struct Crs {
    pub id: String,
    pub name: String,
    pub proj4: String,
}

impl Crs {
    fn new(id: &str, name: &str, proj4: String) -> Self {
        Self { id: id.into(), name: name.into(), proj4 }
    }
    pub fn is_geographic(&self) -> bool {
        self.proj4.contains("+proj=longlat") || self.proj4.contains("+proj=latlong")
    }
    pub fn json(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "proj4": self.proj4, "geographic": self.is_geographic() })
    }
}

/// Xpress Survey's systems and Web Mercator (the UTM zones are made on demand, [`lookup`]).
pub fn builtin() -> Vec<Crs> {
    vec![
        Crs::new(
            "EPSG:2136",
            "Accra / Ghana National Grid (Gold Coast feet)",
            format!("+proj=tmerc +lat_0=4.66666666666667 +lon_0=-1 +k=0.99975 +x_0=274319.7391633579 +y_0=0 {WAR_OFFICE} +to_meter=0.304799710181509 +no_defs"),
        ),
        Crs::new("EPSG:2137", "Accra / TM 1 NW (metres)", format!("+proj=tmerc +lat_0=0 +lon_0=-1 +k=0.9996 +x_0=500000 +y_0=0 {WAR_OFFICE} +units=m +no_defs")),
        Crs::new("EPSG:32630", "WGS 84 / UTM zone 30N", "+proj=utm +zone=30 +datum=WGS84 +units=m +no_defs".into()),
        Crs::new("EPSG:32631", "WGS 84 / UTM zone 31N", "+proj=utm +zone=31 +datum=WGS84 +units=m +no_defs".into()),
        Crs::new("EPSG:4168", "Accra (latitude, longitude)", format!("+proj=longlat {WAR_OFFICE} +no_defs")),
        Crs::new("EPSG:4326", "WGS 84 (latitude, longitude: GPS, Google Earth)", "+proj=longlat +datum=WGS84 +no_defs".into()),
        Crs::new(
            "EPSG:3857",
            "WGS 84 / Pseudo-Mercator (web maps)",
            "+proj=merc +a=6378137 +b=6378137 +lat_ts=0 +lon_0=0 +x_0=0 +y_0=0 +k=1 +units=m +nadgrids=@null +no_defs".into(),
        ),
    ]
}

/// A system by EPSG code (`EPSG:2136`, `2136`: the built-in ones and any WGS 84 UTM zone), or a proj4
/// definition (`+proj=…`, named `name` when given).
pub fn lookup(s: &str) -> Option<Crs> {
    let s = s.trim();
    if s.starts_with('+') {
        return Proj::from_proj_string(s).ok().map(|_| Crs::new("custom", "Custom (proj4)", s.to_string()));
    }
    let code: u32 = s.trim_start_matches("EPSG:").trim_start_matches("epsg:").parse().ok()?;
    let id = format!("EPSG:{code}");
    if let Some(c) = builtin().into_iter().find(|c| c.id == id) {
        return Some(c);
    }
    let (south, zone) = match code {
        32601..=32660 => (false, code - 32600),
        32701..=32760 => (true, code - 32700),
        _ => return None,
    };
    Some(Crs::new(
        &id,
        &format!("WGS 84 / UTM zone {zone}{}", if south { 'S' } else { 'N' }),
        format!("+proj=utm +zone={zone}{} +datum=WGS84 +units=m +no_defs", if south { " +south" } else { "" }),
    ))
}

/// A system from a Shapefile's `.prj` (well-known text): the systems this knows by name, else `None`.
pub fn from_wkt(wkt: &str) -> Option<Crs> {
    let w: String = wkt.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if let Some(i) = w.find("authorityepsg") {
        let digits: String = w[i + 13..].chars().take_while(char::is_ascii_digit).collect();
        // The last AUTHORITY in WKT 1 is the whole system's; take it when there are several.
        let last = w.rfind("authorityepsg").map(|j| w[j + 13..].chars().take_while(char::is_ascii_digit).collect::<String>());
        if let Some(c) = last.as_deref().and_then(lookup).or_else(|| lookup(&digits)) {
            return Some(c);
        }
    }
    if w.contains("ghananationalgrid") || w.contains("accraghanagrid") {
        return lookup("EPSG:2136");
    }
    if w.contains("tm1nw") {
        return lookup("EPSG:2137");
    }
    if let Some(i) = w.find("utmzone") {
        let rest = &w[i + 7..];
        let zone: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let hemi = rest.chars().nth(zone.len());
        let zone: u32 = zone.parse().ok()?;
        if w.contains("wgs84") || w.contains("wgs1984") {
            return lookup(&format!("EPSG:{}", if hemi == Some('s') { 32700 } else { 32600 } + zone));
        }
    }
    if w.starts_with("geogcs") && (w.contains("wgs84") || w.contains("wgs1984")) {
        return lookup("EPSG:4326");
    }
    if w.starts_with("geogcs") && w.contains("accra") {
        return lookup("EPSG:4168");
    }
    None
}

/// A `.prj` for a system written out (ESRI well-known text for the ones ESRI names, else none).
pub fn to_wkt(c: &Crs) -> Option<String> {
    let wgs = r#"GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]]"#;
    let accra = r#"GEOGCS["GCS_Accra",DATUM["D_Accra",SPHEROID["War_Office",6378300.0,296.0]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]]"#;
    Some(match c.id.as_str() {
        "EPSG:4326" => wgs.to_string(),
        "EPSG:4168" => accra.to_string(),
        "EPSG:2136" => format!(
            r#"PROJCS["Accra_Ghana_National_Grid",{accra},PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",900000.0],PARAMETER["False_Northing",0.0],PARAMETER["Central_Meridian",-1.0],PARAMETER["Scale_Factor",0.99975],PARAMETER["Latitude_Of_Origin",4.666666666666667],UNIT["Foot_Gold_Coast",0.3047997101815088]]"#
        ),
        "EPSG:2137" => format!(
            r#"PROJCS["Accra_TM_1_NW",{accra},PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],PARAMETER["False_Northing",0.0],PARAMETER["Central_Meridian",-1.0],PARAMETER["Scale_Factor",0.9996],PARAMETER["Latitude_Of_Origin",0.0],UNIT["Meter",1.0]]"#
        ),
        id if id.starts_with("EPSG:326") || id.starts_with("EPSG:327") => {
            let code: u32 = id[5..].parse().ok()?;
            let (south, zone) = if code > 32700 { (true, code - 32700) } else { (false, code - 32600) };
            format!(
                r#"PROJCS["WGS_1984_UTM_Zone_{zone}{}",{wgs},PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],PARAMETER["False_Northing",{}],PARAMETER["Central_Meridian",{}],PARAMETER["Scale_Factor",0.9996],PARAMETER["Latitude_Of_Origin",0.0],UNIT["Meter",1.0]]"#,
                if south { 'S' } else { 'N' },
                if south { "10000000.0" } else { "0.0" },
                f64::from(zone) * 6.0 - 183.0,
            )
        }
        _ => return None,
    })
}

/// From one system to another, point by point. Geographic systems are in degrees (longitude, latitude).
pub struct Xform {
    src: Proj,
    dst: Proj,
    src_geo: bool,
    dst_geo: bool,
}

impl Xform {
    pub fn new(from: &Crs, to: &Crs) -> std::result::Result<Self, String> {
        let p = |c: &Crs| Proj::from_proj_string(&c.proj4).map_err(|e| format!("{}: {e}", c.id));
        Ok(Self { src: p(from)?, dst: p(to)?, src_geo: from.is_geographic(), dst_geo: to.is_geographic() })
    }
    /// `[x, y, z]` in the other system; the height is kept.
    pub fn apply(&self, q: [f64; 3]) -> Option<[f64; 3]> {
        let (x, y) = if self.src_geo { (q[0].to_radians(), q[1].to_radians()) } else { (q[0], q[1]) };
        let mut pt = (x, y, 0.0);
        proj4rs::transform::transform(&self.src, &self.dst, &mut pt).ok()?;
        let (x, y) = if self.dst_geo { (pt.0.to_degrees(), pt.1.to_degrees()) } else { (pt.0, pt.1) };
        (x.is_finite() && y.is_finite()).then_some([x, y, q[2]])
    }
}

/// The drawing's system, when one was set.
pub fn drawing_crs(s: &Session) -> Option<Crs> {
    let d = s.doc().ok()?;
    let l = d.layer(CRS_LAYER)?;
    let mut parts = l.description.splitn(3, " | ");
    let (id, name, proj4) = (parts.next()?.trim(), parts.next()?.trim(), parts.next()?.trim());
    Proj::from_proj_string(proj4).ok()?;
    Some(Crs::new(id, name, proj4.to_string()))
}

pub fn set_drawing_crs(s: &mut Session, c: &Crs) -> Result<()> {
    let d = s.doc_mut()?;
    d.ensure_layer(CRS_LAYER);
    if let Some(l) = d.layer_mut(CRS_LAYER) {
        l.description = format!("{} | {} | {}", c.id, c.name, c.proj4);
        l.on = false;
        l.plot = false;
    }
    Ok(())
}

/// The system a parameter names (`crs`, a code or proj4 definition), or the drawing's.
pub fn param_or_drawing(s: &Session, p: &Value, key: &str, cmd: &str) -> Result<Crs> {
    match str_param(p, key) {
        Some(v) => lookup(v).ok_or_else(|| bad(cmd, format!("`{key}`: {v} is not a system this knows: give an EPSG code it has or a proj4 definition"))),
        None => drawing_crs(s).ok_or_else(|| bad(cmd, "the drawing has no coordinate system: set one (CRS) or give `{key}`".replace("{key}", key))),
    }
}

pub const CRS_PARAMS: &str = "{set?: \"EPSG:2136\" (the built-in systems, any WGS 84 UTM zone 326zz/327zz) or a proj4 definition, name?: for a proj4 definition, list?: true for the built-in systems} → {crs: {id, name, proj4, geographic} | null, systems?}";
pub const CONVERT_PARAMS: &str = "{points: [[x, y, z?], …], from?: system (default the drawing's), to?: system (default the drawing's), dms?: also give latitude and longitude as D°M'S\" (true for a geographic result)} → {points: [[x, y, z?]], dms?: [[lat, lon]]}";
pub const REPROJECT_PARAMS: &str = "{to: system, from?: (the drawing's), handles?: (default: everything in the space), setDrawing?: make `to` the drawing's system (true)} → {moved, skipped}";

pub fn run_crs(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(v) = str_param(p, "set") {
        let mut c = lookup(v).ok_or_else(|| bad("crs", format!("{v} is not a system this knows: give an EPSG code it has (CRS {{\"list\": true}}) or a proj4 definition")))?;
        if let Some(n) = str_param(p, "name").filter(|_| c.id == "custom") {
            c.name = n.to_string();
        }
        set_drawing_crs(s, &c)?;
        s.echo(format!("Coordinate system: {} ({})", c.name, c.id));
    }
    let cur = drawing_crs(s);
    if p.get("set").is_none() {
        s.echo(cur.as_ref().map_or_else(|| "The drawing has no coordinate system set.".to_string(), |c| format!("Coordinate system: {} ({})", c.name, c.id)));
    }
    let mut out = json!({ "crs": cur.as_ref().map(Crs::json) });
    if bool_or(p, "list", false) {
        out["systems"] = json!(builtin().iter().map(Crs::json).collect::<Vec<_>>());
    }
    Ok(out)
}

/// Latitude or longitude as `5°19'57.12"N`.
pub fn dms(v: f64, lat: bool) -> String {
    let (d, m, s) = super::angle::dms(v.abs(), 2);
    let hemi = match (lat, v < 0.0) {
        (true, false) => 'N',
        (true, true) => 'S',
        (false, false) => 'E',
        (false, true) => 'W',
    };
    format!("{d}°{m:02}'{s:05.2}\"{hemi}")
}

pub fn run_convert(s: &mut Session, p: &Value) -> Result<Value> {
    let from = param_or_drawing(s, p, "from", "crs.convert")?;
    let to = param_or_drawing(s, p, "to", "crs.convert")?;
    let x = Xform::new(&from, &to).map_err(|e| bad("crs.convert", e))?;
    let pts = p.get("points").and_then(Value::as_array).ok_or_else(|| bad("crs.convert", "`points` is a list of [x, y] or [x, y, z]"))?;
    let mut out = Vec::new();
    let mut dms_out = Vec::new();
    for q in pts {
        let a = q.as_array().ok_or_else(|| bad("crs.convert", "each point is [x, y] or [x, y, z]"))?;
        let v = |i: usize| a.get(i).and_then(Value::as_f64);
        let (Some(px), Some(py)) = (v(0), v(1)) else { return Err(bad("crs.convert", "each point is [x, y] or [x, y, z]")) };
        let r = x.apply([px, py, v(2).unwrap_or(f64::NAN)]).ok_or_else(|| bad("crs.convert", format!("[{px}, {py}] is outside what {} covers", from.id)))?;
        out.push(if r[2].is_finite() { json!([r[0], r[1], r[2]]) } else { json!([r[0], r[1]]) });
        if to.is_geographic() && bool_or(p, "dms", true) {
            dms_out.push(json!([dms(r[1], true), dms(r[0], false)]));
            s.echo(format!("{} {}  →  {}  {}", px, py, dms(r[1], true), dms(r[0], false)));
        } else {
            s.echo(format!("{px} {py}  →  E {:.3}  N {:.3}", r[0], r[1]));
        }
    }
    let mut v = json!({ "points": out, "from": from.id, "to": to.id });
    if !dms_out.is_empty() {
        v["dms"] = json!(dms_out);
    }
    Ok(v)
}

/// The scale of `f` at `q`: how long a unit east of `q` comes out.
fn scale_at(f: &dyn Fn([f64; 3]) -> Option<[f64; 3]>, q: [f64; 3]) -> Option<f64> {
    let (a, b) = (f(q)?, f([q[0] + 1.0, q[1], q[2]])?);
    let k = (b[0] - a[0]).hypot(b[1] - a[1]);
    (k.is_finite() && k > 0.0).then_some(k)
}

/// Every point of an entity moved by `f`, and its sizes (a circle's radius, a text's height, a block's scale)
/// scaled as `f` scales lengths where it is. Returns false for an entity it cannot move this way (an arc, an
/// ellipse, a spline, a hatch: they would need redrawing through their points).
pub fn map_entity(kind: &mut cadcraft_doc::EntityKind, f: &dyn Fn([f64; 3]) -> Option<[f64; 3]>) -> bool {
    use cadcraft_doc::EntityKind as K;
    use cadcraft_geom::{Vec2, Vec3};
    let m3 = |v: &mut Vec3| match f([v.x, v.y, v.z]) {
        Some(r) => {
            *v = Vec3::new(r[0], r[1], r[2]);
            true
        }
        None => false,
    };
    let k = |v: &Vec3| scale_at(f, [v.x, v.y, v.z]);
    match kind {
        K::Point(pt) => m3(&mut pt.p),
        K::Line(l) => m3(&mut l.a) & m3(&mut l.b),
        K::Polyline3d(pl) => pl.points.iter_mut().fold(true, |ok, q| m3(q) & ok),
        K::LwPolyline(pl) => {
            let z = pl.elevation;
            let mut ok = true;
            for v in &mut pl.vertices {
                // An arc segment's bulge is kept: it stays an arc through its moved ends.
                match f([v.p.x, v.p.y, z]) {
                    Some(r) => v.p = Vec2::new(r[0], r[1]),
                    None => ok = false,
                }
            }
            ok
        }
        K::Text(t) => {
            let Some(s) = k(&t.insert) else { return false };
            t.height *= s;
            let ok = m3(&mut t.insert);
            if let Some(a) = &mut t.align_pt { m3(a) & ok } else { ok }
        }
        K::MText(t) => {
            let Some(s) = k(&t.insert) else { return false };
            t.height *= s;
            t.width *= s;
            m3(&mut t.insert)
        }
        K::Insert(i) => {
            let Some(s) = k(&i.insert) else { return false };
            i.scale = cadcraft_geom::Vec3::new(i.scale.x * s, i.scale.y * s, i.scale.z * s);
            let mut ok = true;
            for at in &mut i.attribs {
                at.text.height *= s;
                ok &= m3(&mut at.text.insert);
                if let Some(a) = &mut at.text.align_pt {
                    ok &= m3(a);
                }
            }
            m3(&mut i.insert) & ok
        }
        K::Circle(c) => {
            let Some(s) = k(&c.center) else { return false };
            c.radius *= s;
            m3(&mut c.center)
        }
        _ => false,
    }
}

pub fn run_reproject(s: &mut Session, p: &Value) -> Result<Value> {
    let from = param_or_drawing(s, p, "from", "crs.reproject")?;
    let to = str_param(p, "to").and_then(lookup).ok_or_else(|| bad("crs.reproject", "`to` is the system to move the drawing into"))?;
    let x = Xform::new(&from, &to).map_err(|e| bad("crs.reproject", e))?;
    let picked = targets(s, p)?;
    let space = s.space();
    let d = s.doc_mut()?;
    let all: Vec<cadcraft_doc::Handle> =
        if picked.is_empty() { d.space(&space).map(|st| st.iter().map(|e| e.handle).collect()).unwrap_or_default() } else { picked };
    let (mut moved, mut skipped) = (0usize, 0usize);
    if let Some(store) = d.space_mut(&space) {
        for h in all {
            let Some(mut e) = store.get(h).map(|e| (**e).clone()) else { continue };
            if map_entity(&mut e.kind, &|q| x.apply(q)) {
                store.replace(e);
                moved += 1;
            } else {
                skipped += 1;
            }
        }
    }
    if bool_or(p, "setDrawing", true) {
        set_drawing_crs(s, &to)?;
    }
    s.echo(format!("Moved {moved} objects from {} to {}{}.", from.id, to.id, if skipped > 0 { format!("; {skipped} could not be moved point by point") } else { String::new() }));
    Ok(json!({ "moved": moved, "skipped": skipped, "from": from.id, "to": to.id }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// As Xpress Survey's proj4js gives them (src/survey/crs.ts), for WGS 84 longitude −1.6, latitude 6.7.
    #[test]
    fn places_points_as_xpress_survey_does() {
        let wgs = lookup("EPSG:4326").unwrap();
        for (id, e, n) in [
            ("EPSG:2136", 682_310.513_027, 736_648.324_387),
            ("EPSG:2137", 433_658.262_704, 740_301.632_011),
            ("EPSG:32630", 654_743.168_794, 740_805.718_361),
            ("EPSG:4168", -1.600_239, 6.697_239),
        ] {
            let r = Xform::new(&wgs, &lookup(id).unwrap()).unwrap().apply([-1.6, 6.7, 250.0]).unwrap();
            let tol = if id == "EPSG:4168" { 1e-6 } else { 1e-3 };
            assert!((r[0] - e).abs() < tol && (r[1] - n).abs() < tol, "{id}: {r:?} vs {e} {n}");
            assert_eq!(r[2], 250.0, "heights are kept");
        }
        let r = Xform::new(&lookup("2136").unwrap(), &lookup("EPSG:32630").unwrap()).unwrap().apply([2_280_000.0, 700_000.0, 0.0]).unwrap();
        assert!((r[0] - 1_142_455.034_8).abs() < 1e-3 && (r[1] - 731_595.405_4).abs() < 1e-3, "{r:?}");
    }

    #[test]
    fn utm_zones_wkt_and_dms() {
        assert_eq!(lookup("EPSG:32733").unwrap().name, "WGS 84 / UTM zone 33S");
        assert!(lookup("EPSG:9999").is_none());
        assert_eq!(from_wkt(r#"PROJCS["WGS_1984_UTM_Zone_30N",GEOGCS["GCS_WGS_1984"]]"#).unwrap().id, "EPSG:32630");
        assert_eq!(from_wkt(&to_wkt(&lookup("EPSG:2136").unwrap()).unwrap()).unwrap().id, "EPSG:2136");
        assert_eq!(from_wkt(&to_wkt(&lookup("EPSG:32731").unwrap()).unwrap()).unwrap().id, "EPSG:32731");
        assert_eq!(dms(-1.6, false), "1°36'00.00\"W");
        assert_eq!(dms(5.3325, true), "5°19'57.00\"N");
    }
}
