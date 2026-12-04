//! Field-code libraries for FIELDTOFINISH: the codes a field crew uses, the layer and kind each goes to, and
//! the library's own control codes (its words for begin, end, close…).
//!
//! Read: Trimble feature libraries (.fxl, Trimble Business Center / Access), Carlson field-to-finish files
//! (.fld, the text format of Carlson 2010 and later), Xpress Survey's CSV export, and Xpress Survey code
//! libraries (.xscodes). Written: .xscodes, our own JSON format, which keeps everything Xpress Survey's library
//! has (patterns, layers, kinds, symbols, colours, breaklines, ground, closed, line style, category,
//! description) and the control codes. Xpress Survey reads and writes the same files.
//!
//! What a format doesn't say is worked out the way Xpress Survey's importer does: the symbol from the code and
//! its name (TREE, PALM, MH…), inverts, roofs and cables kept out of surfaces.

use std::collections::BTreeMap;

use cadcraft_color::Rgb;
use serde_json::{Map, Value, json};

use super::f2f::{Controls, Key, Kind, SYMBOL_IDS};
use crate::cmd::{bad, str_param};
use crate::{Result, Session};

pub const PARAMS: &str = "{path? | data (base64) + name: a library file (.xscodes, .fxl, .fld, or Xpress Survey's .csv) (none: the built-in library), save?: path of an .xscodes file to write (what was read, or `keys` + `controls`, or the built-in library), keys?, controls?, name?: the library's name} → {format, name, count, keys: [{pattern, layer, kind, symbol, color, breakline, ground, closed, description, …}], controls: {begin, end, close, rect, join, pc, pt}, skipped, saved?}";

/// The format's name in .xscodes files.
pub const FORMAT: &str = "xpress-survey-code-library";
const DEFAULT_COLOR: Rgb = Rgb(0x02, 0x84, 0xc7);

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub name: String,
    pub format: &'static str,
    pub keys: Vec<Key>,
    pub controls: Controls,
    /// Entries that could not be read (no code), or control codes of kinds F2F doesn't have.
    pub skipped: usize,
}

// ---------------------------------------------------------------------------------------------------- keys as JSON

pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

pub fn parse_hex(h: &str) -> Option<Rgb> {
    let h = h.trim().trim_start_matches('#');
    (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(|v| Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Points => "points",
        Kind::Line => "line",
        Kind::Polygon => "polygon",
        Kind::Both => "both",
    }
}

fn kind_of(s: &str) -> Kind {
    match s.trim().to_ascii_lowercase().as_str() {
        "line" | "polyline" | "lines" => Kind::Line,
        "polygon" | "area" => Kind::Polygon,
        "both" => Kind::Both,
        _ => Kind::Points,
    }
}

/// The fields Xpress Survey's library has that CAD Studio carries through unchanged.
const EXTRA: [&str; 3] = ["category", "lineStyle", "scaleParam"];

pub fn key_to_json(k: &Key) -> Value {
    let mut o = Map::new();
    o.insert("pattern".into(), json!(k.patterns.join("|")));
    o.insert("layer".into(), json!(k.layer));
    o.insert("kind".into(), json!(kind_name(k.kind)));
    if let Some(s) = &k.symbol {
        o.insert("symbol".into(), json!(s));
    }
    o.insert("color".into(), json!(hex(k.color)));
    o.insert("breakline".into(), json!(k.breakline));
    o.insert("ground".into(), json!(k.ground));
    o.insert("closed".into(), json!(k.closed));
    if !k.description.is_empty() {
        o.insert("description".into(), json!(k.description));
    }
    for (name, v) in &k.extra {
        o.insert(name.clone(), v.clone());
    }
    Value::Object(o)
}

/// A key as `fieldtofinish`'s `keys` give it (and .xscodes files keep it).
pub fn key_from_json(k: &Value, cmd: &str) -> Result<Key> {
    let pattern = k["pattern"].as_str().filter(|p| !p.trim().is_empty()).ok_or_else(|| bad(cmd, "each key needs a `pattern`"))?;
    let patterns: Vec<String> = pattern.split('|').map(|p| p.trim().to_ascii_uppercase()).filter(|p| !p.is_empty()).collect();
    let layer = k["layer"].as_str().filter(|l| !l.trim().is_empty()).map_or_else(|| patterns[0].trim_end_matches('*').to_string(), str::to_string);
    let kind = kind_of(k["kind"].as_str().unwrap_or("points"));
    let line = kind != Kind::Points;
    let mut extra = BTreeMap::new();
    for name in EXTRA {
        if let Some(v) = k.get(name).filter(|v| !v.is_null()) {
            extra.insert(name.to_string(), v.clone());
        }
    }
    Ok(Key {
        patterns,
        layer,
        kind,
        symbol: k["symbol"].as_str().filter(|s| SYMBOL_IDS.contains(s)).map(str::to_string),
        color: k["color"].as_str().and_then(parse_hex).unwrap_or(DEFAULT_COLOR),
        breakline: k["breakline"].as_bool().unwrap_or(line),
        ground: k["ground"].as_bool().unwrap_or(true),
        closed: k["closed"].as_bool().unwrap_or(kind == Kind::Polygon),
        description: k["description"].as_str().unwrap_or("").to_string(),
        extra,
    })
}

pub fn controls_to_json(c: &Controls) -> Value {
    json!({ "begin": c.begin, "end": c.end, "close": c.close, "rect": c.rect, "join": c.join, "pc": c.pc, "pt": c.pt })
}

pub fn controls_from_json(v: &Value) -> Controls {
    let words = |k: &str| -> Vec<String> {
        v.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|w| w.trim().to_ascii_uppercase()).filter(|w| !w.is_empty() && !w.contains(char::is_whitespace)).collect()
    };
    Controls { begin: words("begin"), end: words("end"), close: words("close"), rect: words("rect"), join: words("join"), pc: words("pc"), pt: words("pt") }
}

/// An .xscodes file's text.
pub fn write_xscodes(lib: &Library) -> String {
    let v = json!({
        "format": FORMAT,
        "version": 1,
        "name": lib.name,
        "keys": lib.keys.iter().map(key_to_json).collect::<Vec<_>>(),
        "controls": controls_to_json(&lib.controls),
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------- what formats leave out

/// The symbol a point code draws, from the code and its name (Xpress Survey's inferSymbol, by word).
fn symbol_for(code: &str, name: &str) -> &'static str {
    let text = format!("{code} {name}").to_ascii_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| text.split(|c: char| !c.is_ascii_alphanumeric()).any(|t| t == *w || (w.len() > 3 && t.starts_with(w))));
    if has(&["palm"]) {
        "palm"
    } else if has(&["tree", "tr", "bush", "shrub", "hedge"]) {
        "tree"
    } else if has(&["mh", "manhole", "chamber", "inlet", "ic", "sump"]) {
        "manhole"
    } else if has(&["valve", "hydrant", "hyd", "meter", "wv", "sv"]) {
        "valve"
    } else if has(&["pole", "elec", "lamp", "light", "lp", "post", "pylon"]) {
        "pole"
    } else if has(&["bm", "tbm", "benchmark", "control", "cp", "station", "stn", "trig"]) {
        "benchmark"
    } else if has(&["beacon", "bcn", "bnd", "boundary", "corner", "monument", "pin", "iron", "peg"]) {
        "beacon"
    } else {
        "spot"
    }
}

/// Codes surveyed under or over the ground: kept out of surfaces.
fn not_ground(code: &str, name: &str) -> bool {
    let text = format!("{code} {name}").to_ascii_lowercase();
    ["inv", "invert", "roof", "eave", "cable", "wire", "soffit", "overhead"].iter().any(|w| text.contains(w))
}

fn new_key(code: &str, name: &str, layer: &str, kind: Kind, color: Option<Rgb>, breakline: bool, ground: bool) -> Key {
    let code = code.trim().to_ascii_uppercase();
    let pattern = if code.ends_with('*') { code.clone() } else { format!("{code}*") };
    let points = matches!(kind, Kind::Points | Kind::Both);
    Key {
        patterns: vec![pattern],
        layer: if layer.trim().is_empty() { code.clone() } else { layer.trim().to_string() },
        kind,
        symbol: points.then(|| symbol_for(&code, name).to_string()),
        color: color.unwrap_or(DEFAULT_COLOR),
        breakline: breakline && !points,
        ground: ground && !not_ground(&code, name),
        closed: kind == Kind::Polygon,
        description: name.trim().to_string(),
        extra: BTreeMap::new(),
    }
}

// ---------------------------------------------------------------------------------------------------- Trimble .fxl

/// `FFrrggbb` (opaque) is the colour; `FE……` is by layer.
fn argb(v: &str) -> Option<Option<Rgb>> {
    let v = v.trim();
    if v.len() != 8 || !v.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if v[..2].eq_ignore_ascii_case("FE") {
        return Some(None);
    }
    Some(parse_hex(&v[2..]))
}

fn read_fxl(text: &str) -> std::result::Result<Library, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| format!("not a Trimble feature library: {e}"))?;
    let child_text = |n: roxmltree::Node, name: &str| n.children().find(|c| c.tag_name().name() == name).and_then(|c| c.text()).map(str::trim).map(str::to_string);
    let mut layers: BTreeMap<String, Rgb> = BTreeMap::new();
    for n in doc.descendants().filter(|n| n.tag_name().name() == "LayerDefinition") {
        if let (Some(name), Some(Some(Some(c)))) = (child_text(n, "Name"), child_text(n, "Color").map(|c| argb(&c))) {
            layers.insert(name.to_ascii_lowercase(), c);
        }
    }
    let mut lib = Library { format: "trimble_fxl", ..Library::default() };
    for n in doc.descendants().filter(|n| n.tag_name().name() == "ControlCodeDefinition") {
        let (Some(t), Some(code)) = (n.attribute("Type"), n.attribute("Code")) else { continue };
        let code = code.trim().to_ascii_uppercase();
        let list = match t {
            "Start" | "StartJoinSequence" => &mut lib.controls.begin,
            "End" | "EndJoinSequence" => &mut lib.controls.end,
            "Close" | "CloseJoinSequence" => &mut lib.controls.close,
            "StartRectangle" => &mut lib.controls.rect,
            "JoinToPoint" | "JoinToNamedPoint" => &mut lib.controls.join,
            "StartCurve" | "StartTangentialArc" | "StartNonTangentialArc" => &mut lib.controls.pc,
            "EndCurve" | "EndTangentialArc" | "EndNonTangentialArc" => &mut lib.controls.pt,
            _ => {
                lib.skipped += 1;
                continue;
            }
        };
        if !code.is_empty() && !list.contains(&code) {
            list.push(code);
        }
    }
    for n in doc.descendants() {
        let kind = match n.tag_name().name() {
            "PointFeatureDefinition" => Kind::Points,
            "LineFeatureDefinition" => Kind::Line,
            "PolygonFeatureDefinition" => Kind::Polygon,
            _ => continue,
        };
        let Some(code) = n.attribute("Code").map(str::trim).filter(|c| !c.is_empty()) else {
            lib.skipped += 1;
            continue;
        };
        let name = n.attribute("Name").unwrap_or(code);
        let layer = n.attribute("Layer").unwrap_or(name);
        let own = n.attribute(if kind == Kind::Polygon { "BorderColor" } else { "Color" }).and_then(argb).flatten();
        let color = own.or_else(|| layers.get(&layer.to_ascii_lowercase()).copied());
        let ground = n.attribute("IncludeInSurface").is_none_or(|v| !v.eq_ignore_ascii_case("false"));
        let mut k = new_key(code, name, layer, kind, color, true, ground);
        // A symbol the library names (Circle, Tree…) says more than the code.
        if kind == Kind::Points
            && let Some(sym) = n.descendants().find(|c| c.tag_name().name() == "SymbolName").and_then(|c| c.text())
            && symbol_for("", sym) != "spot"
        {
            k.symbol = Some(symbol_for("", sym).to_string());
        }
        lib.keys.push(k);
    }
    Ok(lib)
}

// ---------------------------------------------------------------------------------------------------- Carlson .fld

/// The text format of Carlson 2010 and later: `#2010V#Code|Description|Symbol|…` then a row a code.
fn read_fld(text: &str) -> std::result::Result<Library, String> {
    let mut lines = text.lines().map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty());
    let head = lines.next().ok_or("the file is empty")?;
    let labels = head.strip_prefix('#').and_then(|h| h.split_once('#')).map(|(_, rest)| rest).ok_or("not a Carlson field-to-finish file: its first line is not `#<version>#Code|…`")?;
    let cols: Vec<String> = labels.split('|').map(|c| c.trim().to_ascii_lowercase()).collect();
    let at = |name: &str| cols.iter().position(|c| c == name);
    let code_at = at("code").ok_or("the file's header has no Code column")?;
    let (layer_at, type_at, color_at, desc_at, full_at, non_at) = (at("layer"), at("entity type"), at("color"), at("description"), at("full name"), at("non-surface"));
    let mut lib = Library { format: "carlson_fld", ..Library::default() };
    for row in lines {
        let v: Vec<&str> = row.split('|').collect();
        let get = |i: Option<usize>| i.and_then(|i| v.get(i)).map(|s| s.trim()).unwrap_or("");
        let code = get(Some(code_at));
        if code.is_empty() {
            lib.skipped += 1;
            continue;
        }
        let name = [get(full_at), get(desc_at)].into_iter().find(|s| !s.is_empty()).unwrap_or(code);
        // Entity type: 0 points only, 1 a 2D polyline, 2 (and the rest) a 3D polyline, which is a breakline.
        let (kind, breakline) = match get(type_at) {
            "" | "0" => (Kind::Points, false),
            "1" => (Kind::Line, false),
            _ => (Kind::Line, true),
        };
        let color = get(color_at).parse::<u16>().ok().filter(|c| (1..=255).contains(c)).map(|c| cadcraft_color::aci_rgb(c as u8));
        let ground = get(non_at) != "1";
        lib.keys.push(new_key(code, name, get(layer_at), kind, color, breakline, ground));
    }
    Ok(lib)
}

// ---------------------------------------------------------------------------------------------------- Xpress Survey's CSV and .xscodes

fn csv_fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut cur, mut quoted) = (String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|f| f.trim().to_string()).collect()
}

/// Xpress Survey's "Export CSV" of its library (Code Pattern, Target Layer, Category, Geometry, Color, In DTM
/// Surface, Is Breakline, Description).
fn read_xpress_csv(text: &str) -> std::result::Result<Library, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let head: Vec<String> = csv_fields(lines.next().unwrap_or("")).iter().map(|h| h.to_ascii_lowercase()).collect();
    let at = |name: &str| head.iter().position(|h| h == name);
    let pat = at("code pattern").ok_or("not Xpress Survey's code library CSV (no Code Pattern column)")?;
    let mut lib = Library { format: "xpress_csv", ..Library::default() };
    for line in lines {
        let f = csv_fields(line);
        let get = |i: Option<usize>| i.and_then(|i| f.get(i)).map_or("", String::as_str);
        if get(Some(pat)).is_empty() {
            lib.skipped += 1;
            continue;
        }
        let kind = match get(at("geometry")) {
            "polyline" => "line",
            g => g,
        };
        let v = json!({
            "pattern": get(Some(pat)), "layer": get(at("target layer")), "kind": kind, "color": get(at("color")),
            "ground": !get(at("in dtm surface")).eq_ignore_ascii_case("false"),
            "breakline": get(at("is breakline")).eq_ignore_ascii_case("true"),
            "category": get(at("category")), "description": get(at("description")),
        });
        let mut k = key_from_json(&v, "codelibrary").map_err(|e| e.to_string())?;
        if matches!(k.kind, Kind::Points | Kind::Both) {
            k.symbol = Some(symbol_for(&k.patterns[0], &k.description).to_string());
        }
        lib.keys.push(k);
    }
    Ok(lib)
}

fn read_xscodes(text: &str) -> std::result::Result<Library, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not an Xpress Survey code library: {e}"))?;
    if v["format"].as_str() != Some(FORMAT) {
        return Err(format!("not an Xpress Survey code library (its format is not \"{FORMAT}\")"));
    }
    let mut lib = Library { format: "xscodes", name: v["name"].as_str().unwrap_or("").to_string(), ..Library::default() };
    for k in v["keys"].as_array().into_iter().flatten() {
        match key_from_json(k, "codelibrary") {
            Ok(k) => lib.keys.push(k),
            Err(_) => lib.skipped += 1,
        }
    }
    lib.controls = controls_from_json(&v["controls"]);
    Ok(lib)
}

/// A library file's codes, by its name and, failing that, its content.
pub fn read(name: &str, bytes: &[u8]) -> std::result::Result<Library, String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    if bytes.iter().take(4096).any(|b| *b == 0) {
        return Err("a binary file: a Carlson .fld from before 2010 can't be read; save it from Carlson as a 2010 or later file".into());
    }
    let lower = name.to_ascii_lowercase();
    let trimmed = text.trim_start();
    let mut lib = if lower.ends_with(".xscodes") || (trimmed.starts_with('{') && trimmed.contains(FORMAT)) {
        read_xscodes(text)?
    } else if lower.ends_with(".fxl") || trimmed.starts_with('<') {
        read_fxl(text)?
    } else if lower.ends_with(".fld") || trimmed.starts_with('#') {
        read_fld(text)?
    } else {
        read_xpress_csv(text)?
    };
    if lib.keys.is_empty() {
        return Err("no codes in the file".into());
    }
    if lib.name.is_empty() {
        lib.name = std::path::Path::new(name).file_stem().map_or_else(|| name.to_string(), |s| s.to_string_lossy().to_string());
    }
    Ok(lib)
}

/// The library a command's `library` (a path, or {data, name}) names.
pub fn from_param(v: &Value, cmd: &str) -> Result<Library> {
    let (name, bytes) = match v {
        Value::String(path) => (path.clone(), super::gis::read_file(cmd, path)?),
        Value::Object(o) => {
            let data = o.get("data").and_then(Value::as_str).ok_or_else(|| bad(cmd, "`library` is a path, or {data: base64, name}"))?;
            let name = o.get("name").and_then(Value::as_str).unwrap_or("library").to_string();
            (name, crate::cmd::file::base64_decode(data).ok_or_else(|| bad(cmd, "the library's `data` is not base64"))?)
        }
        _ => return Err(bad(cmd, "`library` is a path, or {data: base64, name}")),
    };
    read(&name, &bytes).map_err(|e| bad(cmd, format!("{name}: {e}")))
}

fn answer(lib: &Library) -> Value {
    json!({
        "format": lib.format,
        "name": lib.name,
        "count": lib.keys.len(),
        "keys": lib.keys.iter().map(key_to_json).collect::<Vec<_>>(),
        "controls": controls_to_json(&lib.controls),
        "skipped": lib.skipped,
    })
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let mut lib = if p.get("path").is_some() || p.get("data").is_some() {
        let v = match str_param(p, "data") {
            Some(d) => json!({ "data": d, "name": str_param(p, "name").unwrap_or("library") }),
            None => json!(str_param(p, "path").unwrap_or("")),
        };
        from_param(&v, "codelibrary")?
    } else if let Some(keys) = p.get("keys").and_then(Value::as_array) {
        let keys = keys.iter().map(|k| key_from_json(k, "codelibrary")).collect::<Result<Vec<_>>>()?;
        Library { format: "xscodes", keys, controls: controls_from_json(&p["controls"]), ..Library::default() }
    } else {
        Library { format: "built_in", name: "Xpress Survey".into(), keys: super::f2f::default_keys(), ..Library::default() }
    };
    if let Some(n) = str_param(p, "name").filter(|n| !n.trim().is_empty())
        && p.get("data").is_none()
    {
        lib.name = n.trim().to_string();
    }
    let mut out = answer(&lib);
    if let Some(path) = str_param(p, "save") {
        let path = if path.to_ascii_lowercase().ends_with(".xscodes") { path.to_string() } else { format!("{path}.xscodes") };
        if lib.name.is_empty() {
            lib.name = std::path::Path::new(&path).file_stem().map_or_else(String::new, |s| s.to_string_lossy().to_string());
        }
        let saved = super::gis::write_out_as("codelibrary", &path, "application/json", write_xscodes(&lib).as_bytes())?;
        out["saved"] = json!(saved);
        s.echo(format!("Code library {}: {} codes saved to {saved}.", lib.name, lib.keys.len()));
    } else {
        s.echo(format!("Code library {} ({}): {} codes{}.", lib.name, lib.format, lib.keys.len(), if lib.skipped > 0 { format!(", {} entries skipped", lib.skipped) } else { String::new() }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FXL: &str = r#"<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<FeatureCodingDefinitions SchemaVersion="9" xmlns="http://trimble.com/schema/fxl">
  <LayerDefinitions>
    <LayerDefinition><Name>Vegetation</Name><Color>FF008000</Color></LayerDefinition>
  </LayerDefinitions>
  <ControlCodeDefinitions>
    <ControlCodeDefinition Type="Start" Description="begin line" Code="BL" />
    <ControlCodeDefinition Type="End" Description="end line" Code="EL" />
    <ControlCodeDefinition Type="Close" Description="close line" Code="CL" />
    <ControlCodeDefinition Type="JoinToPoint" Description="join to point" Code="JP" />
    <ControlCodeDefinition Type="StartRectangle" Code="R3" />
    <ControlCodeDefinition Type="Teleport" Code="TP" />
  </ControlCodeDefinitions>
  <FeatureDefinitions>
    <LineFeatureDefinition Code="FENCL" Name="Fence_Line" Color="FFA52A2A" Layer="Roadside" IncludeInSurface="false" />
    <PolygonFeatureDefinition Code="BLDG" Name="Building" Layer="Structures" BorderColor="FF7C3AED" />
    <PointFeatureDefinition Code="TREE" Name="Tree" Color="FE000000" Layer="Vegetation">
      <Symbols><Symbol><Name>Tree</Name><SymbolName>Circle</SymbolName></Symbol></Symbols>
    </PointFeatureDefinition>
    <PointFeatureDefinition Code="SWV" Name="Sewer Invert" Color="FE000000" Layer="Sewer" />
  </FeatureDefinitions>
</FeatureCodingDefinitions>"#;

    #[test]
    fn a_trimble_library_gives_its_features_layers_colours_and_control_codes() {
        let lib = read("site.fxl", FXL.as_bytes()).unwrap();
        assert_eq!(lib.format, "trimble_fxl");
        assert_eq!(lib.keys.len(), 4);
        let fence = &lib.keys[0];
        assert_eq!((fence.patterns[0].as_str(), fence.layer.as_str(), fence.kind), ("FENCL*", "Roadside", Kind::Line));
        assert_eq!(fence.color, Rgb(0xa5, 0x2a, 0x2a));
        assert!(!fence.ground, "IncludeInSurface=false");
        let bldg = &lib.keys[1];
        assert!(bldg.kind == Kind::Polygon && bldg.closed && bldg.color == Rgb(0x7c, 0x3a, 0xed));
        let tree = &lib.keys[2];
        assert_eq!(tree.color, Rgb(0, 0x80, 0), "by layer: the layer's colour");
        assert_eq!(tree.symbol.as_deref(), Some("tree"));
        assert!(!lib.keys[3].ground, "an invert stays out of surfaces");
        assert_eq!(lib.controls.begin, vec!["BL"]);
        assert_eq!(lib.controls.close, vec!["CL"]);
        assert_eq!(lib.controls.join, vec!["JP"]);
        assert_eq!(lib.controls.rect, vec!["R3"]);
        assert_eq!(lib.skipped, 1, "Teleport isn't an F2F control");
    }

    const FLD: &str = "#2010V# Code|Description|Symbol|Symbol Size|Layer|Entity Type|Tie|Linetype|Text Size|Line Width|Processing On|Nearest Found|Full Name|Distinct Pt Layer|Separate Layers|Smooth|Hard|Color|Precision|Real Z\n\
CPAD||SPT10|0.1000|EX_CONC|2|1|BYLAYER|0.0100|0.0000|1|0|CONCRETE PAD|0|0|0|0|256|2|0|\n\
FNL||SPT10|0.1000|EX_FENCE|1|1|BYLAYER|0.0100|0.0000|1|0|FENCE LINE|0|0|0|0|1|2|0|\n\
SP||SITE-01|0.1000|SYMBOL|0|1|BYLAYER|0.0100|0.0000|1|0|SIGN POST|0|0|0|0|256|2|0|\n\
MH||SPT10|0.1000|EX_SAN|0|1|BYLAYER|0.0100|0.0000|1|0|SANITARY MANHOLE|0|0|0|0|256|2|0|\n";

    #[test]
    fn a_carlson_file_gives_its_codes_layers_and_kinds() {
        let lib = read("MLS.fld", FLD.as_bytes()).unwrap();
        assert_eq!(lib.format, "carlson_fld");
        assert_eq!(lib.keys.len(), 4);
        let k = |c: &str| lib.keys.iter().find(|k| k.patterns[0] == c).unwrap();
        assert!(k("CPAD*").kind == Kind::Line && k("CPAD*").breakline, "entity type 2: a 3D polyline");
        assert!(k("FNL*").kind == Kind::Line && !k("FNL*").breakline, "entity type 1: a 2D polyline");
        assert_eq!(k("FNL*").color, cadcraft_color::aci_rgb(1));
        assert_eq!(k("SP*").kind, Kind::Points);
        assert_eq!(k("SP*").description, "SIGN POST");
        assert_eq!(k("SP*").symbol.as_deref(), Some("pole"));
        assert_eq!(k("MH*").symbol.as_deref(), Some("manhole"));
        assert_eq!(k("MH*").layer, "EX_SAN");
        assert!(read("old.fld", b"\x01\x00\x02binary").unwrap_err().contains("2010"));
    }

    #[test]
    fn our_library_keeps_everything_through_a_round_trip() {
        let mut lib = read("site.fxl", FXL.as_bytes()).unwrap();
        lib.keys[0].extra.insert("lineStyle".into(), json!("dashed"));
        let text = write_xscodes(&lib);
        let back = read("site.xscodes", text.as_bytes()).unwrap();
        assert_eq!(back.keys.len(), lib.keys.len());
        for (a, b) in lib.keys.iter().zip(&back.keys) {
            assert_eq!(key_to_json(a), key_to_json(b));
        }
        assert_eq!(controls_to_json(&back.controls), controls_to_json(&lib.controls));
        assert_eq!(back.name, "site");
        // The built-in library survives too.
        let built = Library { name: "Xpress Survey".into(), keys: super::super::f2f::default_keys(), ..Library::default() };
        let again = read("x.xscodes", write_xscodes(&built).as_bytes()).unwrap();
        assert_eq!(again.keys.iter().map(key_to_json).collect::<Vec<_>>(), built.keys.iter().map(key_to_json).collect::<Vec<_>>());
    }

    #[test]
    fn xpress_survey_csv_is_read() {
        let csv = "\"Code Pattern\",\"Target Layer\",\"Category\",\"Geometry\",\"Color\",\"In DTM Surface\",\"Is Breakline\",\"Description\"\n\
\"KR*|EP*\",\"Kerbs\",\"feature\",\"polyline\",\"#0369a1\",\"True\",\"True\",\"Kerb, edge\"\n\
\"TREE*\",\"Trees\",\"vegetation\",\"points\",\"#16a34a\",\"True\",\"False\",\"\"\n";
        let lib = read("xpress_survey_f2f_codes.csv", csv.as_bytes()).unwrap();
        assert_eq!(lib.keys.len(), 2);
        assert_eq!(lib.keys[0].patterns, vec!["KR*", "EP*"]);
        assert_eq!(lib.keys[0].kind, Kind::Line);
        assert_eq!(lib.keys[0].description, "Kerb, edge");
        assert_eq!(lib.keys[1].symbol.as_deref(), Some("tree"));
        assert_eq!(lib.keys[1].extra.get("category"), Some(&json!("vegetation")));
    }
}
