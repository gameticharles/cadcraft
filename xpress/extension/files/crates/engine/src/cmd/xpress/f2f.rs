//! Field to finish (Carlson's Field to Finish, Civil 3D's description keys): surveyed shots with field codes
//! become points on their layers, symbols, labels and linework, as Xpress Survey's own F2F draws them
//! (src/survey/f2f.ts for the codes, src/survey/topo.ts for the lines).
//!
//! - A code is matched to a description key (`KR*`, `BLD*`…: the longest matching prefix wins) giving the layer,
//!   whether the shots are points, lines or polygons, the symbol, and whether the lines are breaklines.
//! - Several codes on one shot are separated by `/` or `,` (`BND1/FENCE B`): the shot is on each code's layer.
//! - A number after the code is the line it belongs to (`KR1`, `KR-2`, `BLD#3`): shots of one code and number are
//!   joined in the order they were taken.
//! - Line commands after the code: `B`/`ST`/`BEG`/`START` begins a new line, `E`/`END`/`GAP`/`STOP` ends one,
//!   `C`/`CLO`/`CLS`/`CLOSE` closes it, `RECT` squares a building from three corners (the fourth computed),
//!   `JOG a b …` steps at right angles (negative turns left), `JPN p` joins to shot `p`, and `PC … (OC) … PT` or
//!   `3PT` runs are drawn as arcs through the shots.
//! - Codes for inverts, roofs, eaves and cables are never read into a surface.
//! - A code library file (`library`: Trimble .fxl, Carlson .fld, Xpress Survey .xscodes or .csv; see codelib.rs)
//!   replaces the built-in codes, and its own control codes (Trimble's BL, EL, CL, JP, R3…) work beside the usual.
//!
//! Shots are POINTs (xdata `pt:f2f:<name>`, read into surfaces), with their name and code as attributes. Breakline
//! layers' lines are 3D polylines (xdata `brk:f2f`), which CONTOURS and VOLUMES keep as edges; other lines are 2D.
//! Symbols are references to the `XS-SYM-<symbol>` blocks Xpress Survey's drawings use.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use cadcraft_color::{Color, Rgb};
use cadcraft_doc::{Block, Common, Entity, EntityKind, RawTag};
use cadcraft_geom::{PolyVertex, Vec2, Vec3};
use serde_json::{Value, json};

use super::attrs;
use super::gisfmt::{self, Geom};
use super::out;
use crate::cmd::{bad, bool_or, f64_or, str_param};
use crate::{Result, Session};

pub const PARAMS: &str = "{path? | data (base64) + name: a points file (P,E,N,Z,code, or with a header), or points?: [[name, e, n, z, code], …], swapXY?: the file is P,N,E (false), keys?: [{pattern: \"KR*|EP*\", layer, kind: points | line | polygon | both, symbol?, color?: \"#rrggbb\", breakline?, ground?: read into surfaces (true), closed?}] first, library?: a code library file (.xscodes, Trimble .fxl, Carlson .fld, Xpress Survey .csv) as a path or {data: base64, name}, its control codes too, controls?: {begin, end, close, rect, join, pc, pt: [the library's own words]}, builtIn?: the built-in keys after those (true, false with a library), labels?: {name, height, code} (name and height true), textHeight?, scale?: plan scale 1:n the symbols are sized for (500), replace?: erase what the last run drew (true)} → {shots, points, lines, symbols, layers: [{name, shots, lines}], squared, jogs, arcs, notGround}";

/// Rows read at most from one file.
const MAX_SHOTS: usize = 200_000;

// ---------------------------------------------------------------------------------------------------- keys

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Points,
    Line,
    Polygon,
    /// Points with symbols that are also joined (boundary beacons).
    Both,
}

#[derive(Clone, Debug)]
pub struct Key {
    pub patterns: Vec<String>,
    pub layer: String,
    pub kind: Kind,
    pub symbol: Option<String>,
    pub color: Rgb,
    pub breakline: bool,
    pub ground: bool,
    pub closed: bool,
    /// What the code is (a library's name for it).
    pub description: String,
    /// Xpress Survey's fields CAD Studio carries through unchanged (category, lineStyle, scaleParam).
    pub extra: BTreeMap<String, Value>,
}

/// The symbols F2F draws.
pub const SYMBOL_IDS: [&str; 8] = ["spot", "beacon", "benchmark", "tree", "palm", "pole", "manhole", "valve"];

/// A code library's own control codes, beside the usual ones (B, E, C, RECT, JPN, PC, PT…).
#[derive(Clone, Debug, Default)]
pub struct Controls {
    pub begin: Vec<String>,
    pub end: Vec<String>,
    pub close: Vec<String>,
    pub rect: Vec<String>,
    pub join: Vec<String>,
    pub pc: Vec<String>,
    pub pt: Vec<String>,
}

fn rgb(hex: &str) -> Rgb {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x0284c7);
    Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn key(pattern: &str, layer: &str, kind: Kind, symbol: Option<&str>, color: &str, breakline: bool, ground: bool, closed: bool) -> Key {
    Key {
        patterns: pattern.split('|').map(|p| p.trim().to_ascii_uppercase()).filter(|p| !p.is_empty()).collect(),
        layer: layer.into(),
        kind,
        symbol: symbol.map(str::to_string),
        color: rgb(color),
        breakline,
        ground,
        closed,
        description: String::new(),
        extra: BTreeMap::new(),
    }
}

/// Xpress Survey's code library (defaultF2FDescriptionKeys), with the same layers, colours and symbols.
pub fn default_keys() -> Vec<Key> {
    use Kind::*;
    vec![
        key("GL*|NGL*|GND*|GROUND*|SPOT*|DTM*|RL*|LVL*", "Ground Levels (NGL)", Points, Some("spot"), "#059669", false, true, false),
        key("BND*|BCN*|BEACON*|CORNER*|BP*|PEG*", "Boundary Points (Beacons)", Both, Some("beacon"), "#e11d48", true, true, true),
        key("BM*|TBM*|CP*|CORS*|SGA*|STN*|STATION*|STD*|PILLAR*", "Control Stations & Benchmarks", Points, Some("benchmark"), "#dc2626", false, true, false),
        key("ROAD*|CL*|C/L*|TRK*|TRACK*|PATH*|WAY*", "Roads & Tracks", Line, None, "#0284c7", true, true, false),
        key("EP*|EOP*|KERB*|CURB*|KB*|KR*|ASPH*|PAVE*", "Pavement & Kerb Edges", Line, None, "#0369a1", true, true, false),
        key("DRAIN*|DRN*|DITCH*|GUTTER*|CULV*|CULVERT*|STRM*|STREAM*|RIV*|RIVER*", "Drainage & Watercourses", Line, None, "#0891b2", true, true, false),
        key("BLD*|BLDG*|BUD*|HOUSE*|HS*|STR*|STRUCTURE*|SHED*|KIOSK*", "Buildings & Structures", Polygon, None, "#7c3aed", true, true, true),
        key("FNC*|FENCE*|WALL*|GATE*", "Fences & Walls", Line, None, "#475569", true, true, false),
        key("TR*|TREE*|DRL*|DECID*|BUSH*|WOOD*|FOREST*|HDG*|HEDGE*", "Vegetation & Trees", Points, Some("tree"), "#16a34a", false, true, false),
        key("PALM*|PT*|COCON*|COCONUT*|OIL_PALM*", "Palm Trees", Points, Some("palm"), "#15803d", false, true, false),
        key("POLE*|ELEC*|EPOLE*|LP*|LAMP*|LT*|LIGHT*|POST*|PYLON*|TRANS*|TELE*|TEL*", "Utilities & Poles", Points, Some("pole"), "#d97706", false, true, false),
        key("MH*|IC*|MANHOLE*|CHAMBER*|INSP*", "Manholes & Inspection Chambers", Points, Some("manhole"), "#b45309", false, true, false),
        key("VALVE*|HYD*|HYDRANT*|PIPE*|WATER*|METER*", "Water Valves & Hydrants", Points, Some("valve"), "#0284c7", false, true, false),
        key("MH_INV*|INV*|INVERT*|PIPE_INV*|CABLE*|ROOF*|EAVE*|TOP_WALL*", "Underground Inverts & Sub-Surface", Line, None, "#9333ea", false, false, false),
    ]
}

/// How well `code` matches the key: the length of its longest matching pattern (an exact pattern beats any
/// prefix), or `None`.
fn score(key: &Key, code: &str) -> Option<usize> {
    key.patterns
        .iter()
        .filter_map(|p| match p.strip_suffix('*') {
            Some(prefix) => code.starts_with(prefix).then_some(prefix.len()),
            None => (code == p).then_some(10_000 + p.len()),
        })
        .max()
}

/// The key for `code`: the most specific match (`TRK1` is a track, not a tree for `TR*`); the first on a tie.
pub fn match_key<'a>(code: &str, keys: &'a [Key]) -> Option<&'a Key> {
    let code = code.trim().to_ascii_uppercase();
    let mut best: Option<(usize, &Key)> = None;
    for k in keys {
        if let Some(s) = score(k, &code)
            && best.is_none_or(|(b, _)| s > b)
        {
            best = Some((s, k));
        }
    }
    best.map(|(_, k)| k)
}

/// The keys to code by: `keys`, then a `library` file's (or the built-in library unless `builtIn` is false;
/// with a library it is left out unless asked for), and the control codes they bring.
fn keys_from(p: &Value) -> Result<(Vec<Key>, Controls)> {
    let mut keys = Vec::new();
    for k in p.get("keys").and_then(Value::as_array).into_iter().flatten() {
        keys.push(super::codelib::key_from_json(k, "fieldtofinish")?);
    }
    let mut controls = super::codelib::controls_from_json(p.get("controls").unwrap_or(&Value::Null));
    let library = p.get("library").filter(|v| !v.is_null());
    if let Some(v) = library {
        let lib = super::codelib::from_param(v, "fieldtofinish")?;
        keys.extend(lib.keys);
        for (to, from) in [
            (&mut controls.begin, lib.controls.begin),
            (&mut controls.end, lib.controls.end),
            (&mut controls.close, lib.controls.close),
            (&mut controls.rect, lib.controls.rect),
            (&mut controls.join, lib.controls.join),
            (&mut controls.pc, lib.controls.pc),
            (&mut controls.pt, lib.controls.pt),
        ] {
            to.extend(from);
        }
    }
    if bool_or(p, "builtIn", library.is_none()) {
        keys.extend(default_keys());
    }
    Ok((keys, controls))
}

// ---------------------------------------------------------------------------------------------------- codes

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Begin,
    End,
    Close,
    Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    Pc,
    Pt,
    Oc,
    ThreePt,
}

/// One code of a shot's description.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    /// Its first word as written (`KR1`).
    pub code: String,
    /// The code without its line number (`KR`).
    pub base: String,
    pub line: Option<String>,
    pub action: Option<Action>,
    pub curve: Option<Curve>,
    pub join: Option<String>,
    pub jog: Vec<f64>,
    pub size: Option<f64>,
    pub not_ground: bool,
}

/// The words of `s` (letters, digits and `_`), as a regular expression's `\b…\b` sees them, upper-cased.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).map(str::to_ascii_uppercase).collect()
}

/// `KR1` → (`KR`, `1`); `EP-02` → (`EP`, `02`); `BLD#3` → (`BLD`, `3`); `TREE` → (`TREE`, none).
pub fn split_line_number(first: &str) -> (String, Option<String>) {
    let up = first.to_ascii_uppercase();
    let letters = up.find(|c: char| !(c.is_ascii_alphabetic() || c == '_' || c == '-')).unwrap_or(up.len());
    if letters == 0 {
        return (up, None);
    }
    let rest = &up[letters..];
    let digits = rest.trim_start_matches(['-', '_', '#']);
    let base = up[..letters].trim_end_matches(['-', '_']).to_string();
    if digits.is_empty() && rest.is_empty() {
        (base, None)
    } else if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        (base, Some(digits.to_string()))
    } else {
        (up, None)
    }
}

/// A shot's description as its codes (Xpress Survey's parsePointCodeTokens). Empty is a ground shot (`GL`).
#[cfg(test)]
pub fn parse_codes(raw: &str) -> Vec<Token> {
    parse_codes_with(raw, &Controls::default())
}

/// [`parse_codes`] with a library's own control codes too. Those are looked for after the code only, so a
/// library's CL (close) doesn't take the code CL (centre line).
pub fn parse_codes_with(raw: &str, c: &Controls) -> Vec<Token> {
    let parts: Vec<&str> = raw.split(['/', ',']).map(str::trim).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return vec![parse_part("GL", c)];
    }
    parts.into_iter().map(|p| parse_part(p, c)).collect()
}

fn parse_part(part: &str, c: &Controls) -> Token {
    let w = words(part);
    let after = w.get(1..).unwrap_or(&[]);
    let own = |list: &[String]| after.iter().any(|x| list.contains(x));
    let has = |names: &[&str]| w.iter().any(|x| names.contains(&x.as_str()));
    let action = if has(&["RECT", "REC"]) || own(&c.rect) {
        Some(Action::Rect)
    } else if has(&["CLO", "CLS", "CLOSE", "C"]) || own(&c.close) {
        Some(Action::Close)
    } else if has(&["GAP", "END", "STOP", "E"]) || own(&c.end) {
        Some(Action::End)
    } else if has(&["ST", "BEG", "START", "B"]) || own(&c.begin) {
        Some(Action::Begin)
    } else {
        None
    };
    let curve = if has(&["PC"]) || own(&c.pc) {
        Some(Curve::Pc)
    } else if (has(&["PT"]) && w.len() > 1) || own(&c.pt) {
        // A lone `PT` is the palm code; after a code it ends a curve.
        Some(Curve::Pt)
    } else if has(&["OC"]) {
        Some(Curve::Oc)
    } else if has(&["3PT"]) {
        Some(Curve::ThreePt)
    } else {
        None
    };
    // JPN 111, JPN111, JOIN 7
    let join = w.iter().enumerate().find_map(|(i, x)| {
        for kw in ["JPN", "JOIN"] {
            if let Some(rest) = x.strip_prefix(kw) {
                return if rest.is_empty() { w.get(i + 1).cloned() } else { Some(rest.to_string()) };
            }
        }
        // A library's own (JP 12, JP12), after the code.
        if i > 0 {
            for kw in &c.join {
                if let Some(rest) = x.strip_prefix(kw.as_str()) {
                    if rest.is_empty() {
                        return w.get(i + 1).cloned();
                    }
                    if rest.starts_with(|ch: char| ch.is_ascii_digit()) {
                        return Some(rest.to_string());
                    }
                }
            }
        }
        None
    });
    // JOG -20.03 16.67 29.91: the numbers after JOG.
    let up = part.to_ascii_uppercase();
    let jog: Vec<f64> = up
        .find("JOG")
        .map(|i| {
            let tail: String = up[i + 3..].chars().take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | ' ' | '\t')).collect();
            tail.split_whitespace().filter_map(|n| n.parse().ok()).collect()
        })
        .unwrap_or_default();
    let first = part.split_whitespace().next().unwrap_or("GL");
    let (base, line) = split_line_number(first);
    let code = first.to_ascii_uppercase();
    // A size after the code (TREE 0.45, DRL 7.5m), not with JOG or JPN.
    let size = if jog.is_empty() && join.is_none() {
        part.split_whitespace().skip(1).find_map(|t| t.trim_end_matches(['m', 'M']).parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0))
    } else {
        None
    };
    let lc = code.to_ascii_lowercase();
    let not_ground = ["inv", "roof", "eave", "cable", "wire"].iter().any(|k| lc.contains(k));
    Token { code, base, line, action, curve, join, jog, size, not_ground }
}

// ---------------------------------------------------------------------------------------------------- shots and lines

/// A shot as surveyed.
#[derive(Clone, Debug)]
pub struct Shot {
    pub name: String,
    pub e: f64,
    pub n: f64,
    pub z: f64,
    pub code: String,
}

/// A point on a layer: a shot (or a corner worked out from one) with the code that put it there.
#[derive(Clone, Debug)]
struct Pt {
    name: String,
    at: [f64; 3],
    /// Index into the shots; worked-out corners (RECT, JOG) are `None`.
    shot: Option<usize>,
    token: Token,
    key: usize,
}

/// Squares a building from three corners: the fourth is the first plus (third − second).
fn rect4(p1: [f64; 3], p2: [f64; 3], p3: [f64; 3]) -> [f64; 3] {
    [p1[0] + p3[0] - p2[0], p1[1] + p3[1] - p2[1], p1[2] + p3[2] - p2[2]]
}

/// Right-angle steps off the line `prev → cur` (Carlson JOG): each turns right (positive) or left (negative).
fn jog_corners(prev: [f64; 3], cur: [f64; 3], offsets: &[f64]) -> Vec<[f64; 3]> {
    let (de, dn) = (cur[0] - prev[0], cur[1] - prev[1]);
    if de.hypot(dn) < 1e-6 {
        return Vec::new();
    }
    let mut a = de.atan2(dn);
    let (mut e, mut n) = (cur[0], cur[1]);
    offsets
        .iter()
        .map(|&d| {
            a += if d < 0.0 { -std::f64::consts::FRAC_PI_2 } else { std::f64::consts::FRAC_PI_2 };
            e += d.abs() * a.sin();
            n += d.abs() * a.cos();
            [e, n, cur[2]]
        })
        .collect()
}

/// The arc through three points, as `segs` chords (heights straight from the first to the last).
fn arc3(a: [f64; 3], m: [f64; 3], b: [f64; 3], segs: usize) -> Vec<[f64; 3]> {
    let d = 2.0 * (a[0] * (m[1] - b[1]) + m[0] * (b[1] - a[1]) + b[0] * (a[1] - m[1]));
    if d.abs() < 1e-6 {
        return vec![a, m, b];
    }
    let sq = |p: [f64; 3]| p[0] * p[0] + p[1] * p[1];
    let ce = (sq(a) * (m[1] - b[1]) + sq(m) * (b[1] - a[1]) + sq(b) * (a[1] - m[1])) / d;
    let cn = (sq(a) * (b[0] - m[0]) + sq(m) * (a[0] - b[0]) + sq(b) * (m[0] - a[0])) / d;
    let r = (a[0] - ce).hypot(a[1] - cn);
    let a1 = (a[1] - cn).atan2(a[0] - ce);
    let mut a2 = (m[1] - cn).atan2(m[0] - ce);
    let mut a3 = (b[1] - cn).atan2(b[0] - ce);
    let ccw = (m[0] - a[0]) * (b[1] - m[1]) - (m[1] - a[1]) * (b[0] - m[0]) > 0.0;
    let tau = std::f64::consts::TAU;
    if ccw {
        while a2 < a1 {
            a2 += tau;
        }
        while a3 < a2 {
            a3 += tau;
        }
    } else {
        while a2 > a1 {
            a2 -= tau;
        }
        while a3 > a2 {
            a3 -= tau;
        }
    }
    (0..=segs)
        .map(|i| {
            let t = i as f64 / segs as f64;
            let g = a1 + (a3 - a1) * t;
            [ce + r * g.cos(), cn + r * g.sin(), a[2] + t * (b[2] - a[2])]
        })
        .collect()
}

/// A line's points with its PC … PT (or 3PT … PT) runs as arcs through the shots (applyCurveArcs). Returns the
/// points and how many arcs.
fn with_arcs(chain: &[Pt]) -> (Vec<[f64; 3]>, usize) {
    let mut out = Vec::new();
    let mut arcs = 0;
    let mut i = 0;
    while i < chain.len() {
        let mut j = None;
        if matches!(chain[i].token.curve, Some(Curve::Pc | Curve::ThreePt)) {
            for (k, p) in chain.iter().enumerate().skip(i + 1) {
                match p.token.curve {
                    Some(Curve::Pt) => {
                        j = Some(k);
                        break;
                    }
                    Some(Curve::Pc) => break,
                    _ => {}
                }
            }
        }
        let Some(j) = j.filter(|j| j - i >= 2) else {
            out.push(chain[i].at);
            i += 1;
            continue;
        };
        out.push(chain[i].at);
        let mut k = i;
        while k + 2 <= j {
            let (a, m, b) = (chain[k].at, chain[k + 1].at, chain[k + 2].at);
            let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
            let segs = ((chord / 0.5).ceil() as usize).clamp(4, 24);
            let arc = arc3(a, m, b, segs);
            out.extend_from_slice(&arc[1..arc.len() - 1]);
            out.push(b);
            arcs += 1;
            k += 2;
        }
        for p in &chain[k + 1..=j] {
            out.push(p.at);
        }
        i = j + 1;
    }
    (out, arcs)
}

/// Which line of its layer a point is on (stringKeyForPoint): code and number (`KR_1`), else the shot's name
/// before a `.n` or `-n` (`B1.2` → `B1`) or its letters (`R12` → `R`), else the code.
fn string_key(p: &Pt) -> String {
    if let Some(n) = &p.token.line {
        return format!("{}_{n}", p.token.base);
    }
    let name = p.name.split_once(".J").map_or(p.name.as_str(), |(a, _)| a);
    let name = name.strip_suffix(".4").unwrap_or(name);
    if let Some((a, b)) = name.rsplit_once(['.', '-'])
        && !a.is_empty()
        && a.chars().all(|c| c.is_ascii_alphanumeric())
        && !b.is_empty()
        && b.chars().all(|c| c.is_ascii_digit())
    {
        return a.to_ascii_uppercase();
    }
    let letters = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if !letters.is_empty() && letters.len() < name.len() && letters.chars().all(|c| c.is_ascii_alphabetic() || c == '_') {
        return letters.to_ascii_uppercase();
    }
    p.token.code.clone()
}

/// A line: its points, and whether it is closed.
struct Line {
    pts: Vec<[f64; 3]>,
    closed: bool,
}

/// The lines of one layer's points, in the order they were shot, as their codes run them (groupPointsIntoChains).
fn lines_of(points: &[Pt], by_name: &HashMap<String, [f64; 3]>, closes: bool, stats: &mut Stats) -> Vec<Line> {
    let mut groups: Vec<(String, Vec<&Pt>)> = Vec::new();
    for p in points {
        let k = string_key(p);
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some((_, v)) => v.push(p),
            None => groups.push((k, vec![p])),
        }
    }
    let mut out = Vec::new();
    for (_, pts) in groups {
        let key = pts[0].key;
        let mut cur: Vec<Pt> = Vec::new();
        let finish = |cur: &mut Vec<Pt>, close: bool, out: &mut Vec<Line>, stats: &mut Stats| {
            if cur.len() >= 2 {
                let (line, arcs) = with_arcs(cur);
                stats.arcs += arcs;
                out.push(Line { pts: line, closed: close && cur.len() >= 3 });
            }
            cur.clear();
        };
        for (i, p) in pts.iter().enumerate() {
            let mut action = p.token.action;
            // The RECT shot's fourth corner, or a JOG's corners, come next: close or end after them instead.
            if let Some(next) = pts.get(i + 1)
                && next.shot.is_none()
                && next.name.starts_with(&format!("{}.", p.name))
            {
                action = None;
            }
            if action == Some(Action::Begin) && cur.len() >= 2 {
                finish(&mut cur, false, &mut out, stats);
            }
            // JPN: a line starting here starts at the shot joined to; mid-line, an extra leg to it (Carlson).
            if let Some(target) = p.token.join.as_ref().and_then(|j| by_name.get(&j.to_ascii_uppercase())).filter(|t| **t != p.at) {
                if cur.is_empty() {
                    cur.push(Pt { name: String::new(), at: *target, shot: None, token: Token { curve: None, ..p.token.clone() }, key });
                } else if cur.last().is_some_and(|l| l.at != *target) {
                    out.push(Line { pts: vec![p.at, *target], closed: false });
                }
            }
            cur.push((*p).clone());
            match action {
                Some(Action::Close | Action::Rect) => finish(&mut cur, true, &mut out, stats),
                Some(Action::End) => finish(&mut cur, false, &mut out, stats),
                _ => {}
            }
        }
        finish(&mut cur, closes, &mut out, stats);
    }
    out
}

#[derive(Default)]
struct Stats {
    squared: usize,
    jogs: usize,
    arcs: usize,
    not_ground: usize,
}

/// The shots' points on their keys' layers, with RECT and JOG corners worked out (processFieldToFinish).
fn process(shots: &[Shot], keys: &mut Vec<Key>, controls: &Controls, stats: &mut Stats) -> Vec<Pt> {
    let mut pts: Vec<Pt> = Vec::new();
    // The line each code and number is on so far, for RECT's three corners and JOG's last leg.
    let mut running: HashMap<(usize, String), Vec<[f64; 3]>> = HashMap::new();
    for (i, s) in shots.iter().enumerate() {
        for token in parse_codes_with(&s.code, controls) {
            let k = match match_key(&token.code, keys).map(|k| k.layer.clone()) {
                Some(layer) => keys.iter().position(|k| k.layer == layer).unwrap_or(0),
                None => {
                    // A code no key knows: points on a layer of its own, or a line when the code asks for one.
                    let line = token.action.is_some() || token.line.is_some() || token.curve.is_some() || token.join.is_some() || !token.jog.is_empty();
                    let layer = format!("{} {}", token.base, if line { "Features" } else { "Points" });
                    match keys.iter().position(|k| k.layer == layer) {
                        Some(p) => p,
                        None => {
                            keys.push(Key {
                                patterns: vec![token.base.clone()],
                                layer,
                                kind: if line { Kind::Line } else { Kind::Points },
                                symbol: (!line).then(|| "spot".to_string()),
                                color: Rgb(0x02, 0x84, 0xc7),
                                breakline: line,
                                ground: true,
                                closed: false,
                                description: String::new(),
                                extra: BTreeMap::new(),
                            });
                            keys.len() - 1
                        }
                    }
                }
            };
            if token.not_ground || !keys[k].ground {
                stats.not_ground += 1;
            }
            let at = [s.e, s.n, s.z];
            let track = (k, format!("{}_{}", token.base, token.line.as_deref().unwrap_or("0")));
            let run = running.entry(track.clone()).or_default();
            if token.action == Some(Action::Begin) {
                run.clear();
            }
            run.push(at);
            let mut extra: Vec<(String, [f64; 3], Token)> = Vec::new();
            let mut tok = token.clone();
            if token.action == Some(Action::Rect) && run.len() >= 3 {
                let p4 = rect4(run[run.len() - 3], run[run.len() - 2], run[run.len() - 1]);
                tok.action = None;
                extra.push((format!("{}.4", s.name), p4, Token { action: Some(Action::Rect), jog: Vec::new(), join: None, ..token.clone() }));
                stats.squared += 1;
            }
            if !token.jog.is_empty() && run.len() >= 2 {
                let corners = jog_corners(run[run.len() - 2], at, &token.jog);
                let n = corners.len();
                for (j, c) in corners.into_iter().enumerate() {
                    let last = j + 1 == n;
                    let action = if last && matches!(token.action, Some(Action::Close | Action::End)) { token.action } else { None };
                    extra.push((format!("{}.J{}", s.name, j + 1), c, Token { action, jog: Vec::new(), join: None, curve: None, ..token.clone() }));
                    stats.jogs += 1;
                }
                if matches!(token.action, Some(Action::Close | Action::End)) {
                    tok.action = None;
                }
            }
            for (_, c, _) in &extra {
                run.push(*c);
            }
            if matches!(token.action, Some(Action::Close | Action::End | Action::Rect)) {
                running.remove(&track);
            }
            pts.push(Pt { name: s.name.clone(), at, shot: Some(i), token: tok, key: k });
            for (name, c, t) in extra {
                pts.push(Pt { name, at: c, shot: None, token: t, key: k });
            }
        }
    }
    pts
}

// ---------------------------------------------------------------------------------------------------- symbols

type Shape = (&'static str, &'static [f64]);

/// Xpress Survey's symbols the built-in codes use (src/survey/topo-symbols.ts), in a box from −1 to 1, with
/// the size in mm (half-width on the plan). Shapes: `c` circle (x, y, r), `d` dot (filled circle), `l` line,
/// `p` closed outline, `f` filled outline (flat x, y pairs).
pub const SYMBOLS: &[(&str, f64, &[Shape])] = &[
    ("spot", 0.8, &[("l", &[-1.0, 0.0, 1.0, 0.0]), ("l", &[0.0, -1.0, 0.0, 1.0])]),
    ("beacon", 1.0, &[("c", &[0.0, 0.0, 1.0]), ("d", &[0.0, 0.0, 0.3])]),
    ("benchmark", 1.2, &[("p", &[0.0, 1.0, -1.0, -0.7, 1.0, -0.7]), ("d", &[0.0, -0.1, 0.25])]),
    ("tree", 2.0, &[("c", &[0.0, 0.0, 1.0]), ("d", &[0.0, 0.0, 0.225])]),
    (
        "palm",
        2.2,
        &[
            ("l", &[0.0, 0.0, 1.0, 0.0]),
            ("l", &[0.0, 0.0, 0.5, 0.866_025_403_784_438_6]),
            ("l", &[0.0, 0.0, -0.5, 0.866_025_403_784_438_6]),
            ("l", &[0.0, 0.0, -1.0, 0.0]),
            ("l", &[0.0, 0.0, -0.5, -0.866_025_403_784_438_6]),
            ("l", &[0.0, 0.0, 0.5, -0.866_025_403_784_438_6]),
            ("d", &[0.0, 0.0, 0.23]),
        ],
    ),
    ("pole", 1.2, &[("c", &[0.0, 0.0, 1.0]), ("l", &[-1.0, 0.0, 1.0, 0.0]), ("l", &[0.0, -1.0, 0.0, 1.0])]),
    ("manhole", 1.5, &[("p", &[-1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, 1.0]), ("l", &[-1.0, 1.0, 1.0, -1.0])]),
    ("valve", 1.4, &[("f", &[-1.0, -1.0, 0.0, 0.0, -1.0, 1.0]), ("f", &[1.0, -1.0, 0.0, 0.0, 1.0, 1.0])]),
];

pub const SYMBOL_BLOCK: &str = "XS-SYM-";

/// A polyline in the block (layer 0, so it takes the reference's layer and colour).
fn lw(pts: &[f64], closed: bool, width: f64) -> EntityKind {
    let vertices = pts.chunks(2).map(|c| PolyVertex { start_width: width, end_width: width, ..PolyVertex::new(Vec2::new(c[0], c[1])) }).collect();
    EntityKind::LwPolyline(cadcraft_doc::LwPolyline { vertices, closed, const_width: width, elevation: 0.0, plinegen: false })
}

/// Make the symbol's block if the drawing hasn't got it (one the drawing has is the surveyor's: kept).
fn ensure_symbol(s: &mut Session, id: &str) -> Result<Option<(String, f64)>> {
    let Some((_, mm, shapes)) = SYMBOLS.iter().find(|(i, _, _)| *i == id) else { return Ok(None) };
    let name = format!("{SYMBOL_BLOCK}{id}");
    let d = s.doc_mut()?;
    if d.block(&name).is_none() {
        let mut b = Block::new(&name);
        for (t, v) in shapes.iter() {
            let kind = match *t {
                "c" => EntityKind::Circle(cadcraft_doc::Circle { center: Vec3::new(v[0], v[1], 0.0), radius: v[2] }),
                // A filled dot: a closed two-arc polyline as wide as its radius (DONUT).
                "d" => {
                    let r = v[2] / 2.0;
                    let mut a = PolyVertex::new(Vec2::new(v[0] - r, v[1]));
                    let mut b = PolyVertex::new(Vec2::new(v[0] + r, v[1]));
                    (a.bulge, b.bulge) = (1.0, 1.0);
                    (a.start_width, a.end_width, b.start_width, b.end_width) = (v[2], v[2], v[2], v[2]);
                    EntityKind::LwPolyline(cadcraft_doc::LwPolyline { vertices: vec![a, b], closed: true, const_width: v[2], elevation: 0.0, plinegen: false })
                }
                "f" => {
                    let c = |i: usize| Vec3::new(v[2 * i], v[2 * i + 1], 0.0);
                    EntityKind::Solid(cadcraft_doc::Solid { corners: [c(0), c(1), c(2), c(2)] })
                }
                "p" => lw(v, true, 0.0),
                _ => lw(v, false, 0.0),
            };
            let mut e = Entity::new(d.new_handle(), kind);
            e.common = Common { layer: "0".into(), color: Color::ByBlock, ..Common::default() };
            b.entities.push(e);
        }
        d.blocks.insert(name.clone(), Arc::new(b));
    }
    Ok(Some((name, *mm)))
}

// ---------------------------------------------------------------------------------------------------- the command

fn shots_from(p: &Value) -> Result<Vec<Shot>> {
    let mut shots = Vec::new();
    if let Some(rows) = p.get("points").and_then(Value::as_array) {
        for (i, r) in rows.iter().enumerate() {
            let a = r.as_array().ok_or_else(|| bad("fieldtofinish", "each point is [name, e, n, z, code]"))?;
            let num = |j: usize| a.get(j).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|t| t.trim().parse().ok())));
            let (Some(e), Some(n)) = (num(1), num(2)) else { return Err(bad("fieldtofinish", format!("point {}: no easting and northing", i + 1))) };
            let name = a.first().map(attrs::value_text).filter(|t| !t.is_empty()).unwrap_or_else(|| (i + 1).to_string());
            shots.push(Shot { name, e, n, z: num(3).unwrap_or(f64::NAN), code: a.get(4).map(attrs::value_text).unwrap_or_default() });
        }
        return Ok(shots);
    }
    let name = str_param(p, "name").or_else(|| str_param(p, "path")).unwrap_or("points").to_string();
    let bytes = match (str_param(p, "data"), str_param(p, "path")) {
        (Some(d), _) => crate::cmd::file::base64_decode(d).ok_or_else(|| bad("fieldtofinish", "`data` is not base64"))?,
        (None, Some(path)) => super::gis::read_file("fieldtofinish", path)?,
        _ => return Err(bad("fieldtofinish", "give `path`, `data` (base64) and `name`, or `points`")),
    };
    let feats = gisfmt::read_csv(&String::from_utf8_lossy(&bytes), bool_or(p, "swapXY", false)).map_err(|e| bad("fieldtofinish", format!("{name}: {e}")))?;
    for (i, f) in feats.iter().enumerate() {
        let Geom::Point(q) = f.geom else { continue };
        let pick = |names: &[&str]| names.iter().find_map(|n| f.attr(n)).map(str::to_string);
        shots.push(Shot {
            name: pick(&["NAME", "P", "PT", "POINT", "ID", "NO", "STN", "STATION", "LABEL"]).unwrap_or_else(|| (i + 1).to_string()),
            e: q[0],
            n: q[1],
            z: q[2],
            code: pick(&["CODE", "DESC", "DESCRIPTION", "D", "FEATURE", "REMARK", "REMARKS"]).unwrap_or_default(),
        });
    }
    Ok(shots)
}

fn ensure_layer(s: &mut Session, name: &str, color: Rgb) -> Result<()> {
    let d = s.doc_mut()?;
    if d.ensure_layer(name)
        && let Some(l) = d.layer_mut(name)
    {
        // White or black (a library's "white" layer) is ACI 7, which shows on dark and light backgrounds.
        l.color = if matches!(color, Rgb(255, 255, 255) | Rgb(0, 0, 0)) { Color::from_aci(7) } else { Color::True(color) };
    }
    Ok(())
}

fn tag(what: String) -> Vec<RawTag> {
    out::xdata(&what, &[])
}

pub fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let shots = shots_from(p)?;
    if shots.is_empty() {
        return Err(bad("fieldtofinish", "no points to process"));
    }
    if shots.len() > MAX_SHOTS {
        return Err(bad("fieldtofinish", format!("more than {MAX_SHOTS} points")));
    }
    let (mut keys, controls) = keys_from(p)?;
    let mut stats = Stats::default();
    let pts = process(&shots, &mut keys, &controls, &mut stats);

    if bool_or(p, "replace", true) {
        for what in ["pt:f2f", "brk:f2f", "f2f:"] {
            out::erase_made(s, what)?;
        }
    }
    let scale = f64_or(p, "scale", 500.0).max(1.0) / 1000.0; // drawing units per plan mm
    let th = f64_or(p, "textHeight", 1.8 * scale).max(1e-6);
    let labels = p.get("labels");
    let label_on = |k: &str, d: bool| labels.and_then(|l| l.get(k)).and_then(Value::as_bool).unwrap_or(d);
    let (lab_name, lab_z, lab_code) = (label_on("name", true), label_on("height", true), label_on("code", false));
    let by_name: HashMap<String, [f64; 3]> = pts.iter().filter(|p| p.shot.is_some()).map(|p| (p.name.to_ascii_uppercase(), p.at)).collect();

    let mut per_layer: Vec<(String, usize, usize)> = Vec::new();
    let (mut n_points, mut n_lines, mut n_symbols) = (0, 0, 0);
    for (ki, key) in keys.clone().iter().enumerate() {
        let on: Vec<Pt> = pts.iter().filter(|q| q.key == ki).cloned().collect();
        if on.is_empty() {
            continue;
        }
        ensure_layer(s, &key.layer, key.color)?;
        let symbol = match (&key.symbol, key.kind) {
            (Some(id), Kind::Points | Kind::Both) => ensure_symbol(s, id)?,
            _ => None,
        };
        let mut shots_here = 0;
        for q in on.iter().filter(|q| q.shot.is_some()) {
            shots_here += 1;
            let shot = &shots[q.shot.unwrap_or(0)];
            let ground = key.ground && !q.token.not_ground && q.at[2].is_finite();
            let z = if q.at[2].is_finite() { q.at[2] } else { 0.0 };
            // The shot: read into surfaces unless its code says not.
            let xd = if ground { tag(format!("pt:f2f:{}", q.name)) } else { tag(format!("f2f:point:{}", q.name)) };
            let mut fields = vec![("NAME".to_string(), q.name.clone()), ("CODE".to_string(), shot.code.clone())];
            if let Some(size) = q.token.size {
                fields.push(("SIZE".to_string(), format!("{size}")));
            }
            let xd = attrs::write(&xd, &fields);
            out::add_on(s, &key.layer, EntityKind::Point(cadcraft_doc::Point { p: Vec3::new(q.at[0], q.at[1], z), angle: 0.0 }), xd)?;
            n_points += 1;
            if let Some((block, mm)) = &symbol {
                let k = mm * scale;
                let ins = cadcraft_doc::Insert { block: block.clone(), insert: Vec3::new(q.at[0], q.at[1], z), scale: Vec3::new(k, k, k), ..Default::default() };
                out::add_on(s, &key.layer, EntityKind::Insert(ins), tag("f2f:symbol".into()))?;
                n_symbols += 1;
            }
            // Labels right of the shot, as plans have them: name above, height below, code under that.
            let dx = th * 0.8;
            let mut row = 0.5;
            for (on, text) in [(lab_name, q.name.clone()), (lab_z, if q.at[2].is_finite() { format!("{:.2}", q.at[2]) } else { String::new() }), (lab_code, shot.code.clone())] {
                if on && !text.is_empty() {
                    let at = (q.at[0] + dx, q.at[1] + th * row);
                    out::add_on(s, &key.layer, out::text(at, z, th, text, 0.0, true), tag("f2f:label".into()))?;
                    row -= 1.3;
                }
            }
        }
        let mut lines_here = 0;
        if key.kind != Kind::Points {
            let closes = key.closed || key.kind == Kind::Polygon;
            for line in lines_of(&on, &by_name, closes, &mut stats) {
                let all_z = line.pts.iter().all(|q| q[2].is_finite());
                let kind = if key.breakline && all_z {
                    EntityKind::Polyline3d(cadcraft_doc::Polyline3d { points: line.pts.iter().map(|q| Vec3::new(q[0], q[1], q[2])).collect(), closed: line.closed })
                } else {
                    let flat: Vec<(f64, f64)> = line.pts.iter().map(|q| (q[0], q[1])).collect();
                    out::pline(&flat, line.closed, 0.0)
                };
                let xd = if key.breakline && key.ground && all_z { tag("brk:f2f".into()) } else { tag("f2f:line".into()) };
                out::add_on(s, &key.layer, kind, xd)?;
                lines_here += 1;
            }
        }
        n_lines += lines_here;
        per_layer.push((key.layer.clone(), shots_here, lines_here));
    }
    let n = |count: usize, one: &str, many: &str| format!("{count} {}", if count == 1 { one } else { many });
    let mut said = format!(
        "Field to finish: {}, {}, {}, {} on {}",
        n(shots.len(), "shot", "shots"),
        n(n_points, "point", "points"),
        n(n_lines, "line", "lines"),
        n(n_symbols, "symbol", "symbols"),
        n(per_layer.len(), "layer", "layers"),
    );
    for (count, one, many) in [(stats.squared, "building squared", "buildings squared"), (stats.arcs, "arc", "arcs"), (stats.not_ground, "code kept out of surfaces", "codes kept out of surfaces")] {
        if count > 0 {
            said += &format!("; {}", n(count, one, many));
        }
    }
    s.echo(format!("{said}."));
    Ok(json!({
        "shots": shots.len(),
        "points": n_points,
        "lines": n_lines,
        "symbols": n_symbols,
        "layers": per_layer.iter().map(|(n, p, l)| json!({"name": n, "shots": p, "lines": l})).collect::<Vec<_>>(),
        "squared": stats.squared,
        "jogs": stats.jogs,
        "arcs": stats.arcs,
        "notGround": stats.not_ground,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_read_as_field_books_write_them() {
        let t = parse_codes("KR1 B");
        assert_eq!((t[0].base.as_str(), t[0].line.as_deref(), t[0].action), ("KR", Some("1"), Some(Action::Begin)));
        let t = parse_codes("BND1/FENCE E");
        assert_eq!(t.len(), 2);
        assert_eq!((t[1].base.as_str(), t[1].action), ("FENCE", Some(Action::End)));
        let t = parse_codes("BUD JOG-20.03 16.67 29.91 CLO");
        assert_eq!(t[0].jog, vec![-20.03, 16.67, 29.91]);
        assert_eq!(t[0].action, Some(Action::Close));
        assert_eq!(parse_codes("KR JPN111")[0].join.as_deref(), Some("111"));
        assert_eq!(parse_codes("KR JPN 7")[0].join.as_deref(), Some("7"));
        assert_eq!(parse_codes("TREE 0.45")[0].size, Some(0.45));
        assert_eq!(parse_codes("EP-02 PC")[0].curve, Some(Curve::Pc));
        assert_eq!(parse_codes("PT")[0].curve, None, "a lone PT is the palm code");
        assert_eq!(parse_codes("EP PT")[0].curve, Some(Curve::Pt));
        assert!(parse_codes("MH_INV")[0].not_ground);
        assert_eq!(parse_codes("")[0].code, "GL");
        assert_eq!(split_line_number("BLD#3"), ("BLD".into(), Some("3".into())));
        assert_eq!(split_line_number("TREE"), ("TREE".into(), None));
    }

    #[test]
    fn the_most_specific_key_wins() {
        let keys = default_keys();
        assert_eq!(match_key("TRK1", &keys).unwrap().layer, "Roads & Tracks");
        assert_eq!(match_key("TREE", &keys).unwrap().layer, "Vegetation & Trees");
        assert_eq!(match_key("MH_INV", &keys).unwrap().layer, "Underground Inverts & Sub-Surface");
        assert_eq!(match_key("MH", &keys).unwrap().layer, "Manholes & Inspection Chambers");
        assert!(match_key("XYZ", &keys).is_none());
    }

    fn shot(name: &str, e: f64, n: f64, code: &str) -> Shot {
        Shot { name: name.into(), e, n, z: 100.0, code: code.into() }
    }

    fn run_lines(shots: &[Shot]) -> (Vec<Line>, Stats) {
        let mut keys = default_keys();
        let mut st = Stats::default();
        let pts = process(shots, &mut keys, &Controls::default(), &mut st);
        let by: HashMap<String, [f64; 3]> = pts.iter().filter(|p| p.shot.is_some()).map(|p| (p.name.to_ascii_uppercase(), p.at)).collect();
        let mut all = Vec::new();
        for ki in 0..keys.len() {
            let on: Vec<Pt> = pts.iter().filter(|q| q.key == ki).cloned().collect();
            if !on.is_empty() && keys[ki].kind != Kind::Points {
                all.extend(lines_of(&on, &by, keys[ki].closed || keys[ki].kind == Kind::Polygon, &mut st));
            }
        }
        (all, st)
    }

    #[test]
    fn rect_squares_a_building_from_three_corners() {
        let (lines, st) = run_lines(&[shot("1", 0.0, 0.0, "BLD"), shot("2", 10.0, 0.0, "BLD"), shot("3", 10.0, 6.0, "BLD RECT")]);
        assert_eq!(st.squared, 1);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].closed);
        assert_eq!(lines[0].pts.len(), 4);
        assert_eq!(lines[0].pts[3], [0.0, 6.0, 100.0]);
    }

    #[test]
    fn numbered_strings_and_begin_end_keep_lines_apart() {
        let (lines, _) = run_lines(&[
            shot("1", 0.0, 0.0, "KR1"),
            shot("2", 0.0, 10.0, "KR2"),
            shot("3", 5.0, 0.0, "KR1"),
            shot("4", 5.0, 10.0, "KR2"),
            shot("5", 10.0, 0.0, "KR1 E"),
            shot("6", 15.0, 0.0, "KR1"),
            shot("7", 20.0, 0.0, "KR1"),
        ]);
        let lens: Vec<usize> = lines.iter().map(|l| l.pts.len()).collect();
        assert_eq!(lens, vec![3, 2, 2], "{lens:?}");
        assert!(lines.iter().all(|l| !l.closed));
    }

    #[test]
    fn jog_steps_at_right_angles_and_closes_after_its_last_corner() {
        // North 10 then JOG 4 (right: east) then 10 (right: south): a closed 4×10 box.
        let (lines, st) = run_lines(&[shot("1", 0.0, 0.0, "BLD"), shot("2", 0.0, 10.0, "BLD JOG 4 10 CLO")]);
        assert_eq!(st.jogs, 2);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].closed);
        let last = lines[0].pts[3];
        assert!((last[0] - 4.0).abs() < 1e-9 && last[1].abs() < 1e-9, "{last:?}");
    }

    #[test]
    fn pc_mid_pt_is_an_arc_through_the_shots() {
        let r = 10.0f64;
        let mid = (r * std::f64::consts::FRAC_1_SQRT_2, r * std::f64::consts::FRAC_1_SQRT_2);
        let (lines, st) = run_lines(&[shot("1", r, 0.0, "EP PC"), shot("2", mid.0, mid.1, "EP"), shot("3", 0.0, r, "EP PT")]);
        assert_eq!(st.arcs, 1);
        assert!(lines[0].pts.len() > 3);
        assert!(lines[0].pts.iter().all(|q| (q[0].hypot(q[1]) - r).abs() < 1e-9));
    }

    #[test]
    fn jpn_joins_to_a_shot_taken_before() {
        let (lines, _) = run_lines(&[shot("111", 0.0, 0.0, "FENCE"), shot("2", 50.0, 50.0, "GL"), shot("3", 10.0, 0.0, "WALL1 JPN111"), shot("4", 20.0, 0.0, "WALL1")]);
        let wall = lines.iter().find(|l| l.pts.len() == 3).expect("the wall starts at 111");
        assert_eq!(wall.pts[0], [0.0, 0.0, 100.0]);
    }

    #[test]
    fn the_command_draws_points_symbols_lines_and_labels_and_a_rerun_replaces_them() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let p = json!({ "points": [
            ["1", 0.0, 0.0, 100.0, "BLD"], ["2", 10.0, 0.0, 100.5, "BLD"], ["3", 10.0, 6.0, 101.0, "BLD RECT"],
            ["4", 20.0, 0.0, 99.0, "TREE 0.5"], ["5", 25.0, 0.0, 99.2, "GL"], ["6", 30.0, 0.0, 98.0, "MH_INV E"],
        ]});
        let r = run(&mut s, &p).unwrap();
        assert_eq!(r["shots"], 6);
        assert_eq!(r["points"], 6);
        assert_eq!(r["squared"], 1);
        assert!(s.doc().unwrap().block("XS-SYM-tree").is_some());
        let again = run(&mut s, &p).unwrap();
        assert_eq!(again["points"], 6);
        let d = s.doc().unwrap();
        let space = s.space();
        let points = d.space(&space).unwrap().iter().filter(|e| matches!(e.kind, EntityKind::Point(_))).count();
        assert_eq!(points, 6, "a rerun replaces what the last drew");
        let bld = d.space(&space).unwrap().iter().find(|e| matches!(e.kind, EntityKind::Polyline3d(_))).expect("the building is a breakline");
        assert!(out::made_as(&bld.common.xdata, "brk:f2f"));
    }

    #[test]
    fn a_trimble_library_codes_the_shots_with_its_own_control_codes() {
        let fxl = r#"<FeatureCodingDefinitions xmlns="http://trimble.com/schema/fxl">
  <ControlCodeDefinitions>
    <ControlCodeDefinition Type="Start" Code="BL" /><ControlCodeDefinition Type="End" Code="EL" />
    <ControlCodeDefinition Type="Close" Code="CL" /><ControlCodeDefinition Type="JoinToPoint" Code="JP" />
  </ControlCodeDefinitions>
  <FeatureDefinitions>
    <LineFeatureDefinition Code="FENCL" Name="Fence" Color="FFA52A2A" Layer="Fences" />
    <PolygonFeatureDefinition Code="BLDG" Name="Building" Layer="Buildings" BorderColor="FF7C3AED" />
    <LineFeatureDefinition Code="CL" Name="Centre line" Color="FF0000FF" Layer="Centre lines" />
    <PointFeatureDefinition Code="TREE" Name="Tree" Color="FF008000" Layer="Trees" />
  </FeatureDefinitions>
</FeatureCodingDefinitions>"#;
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let lib = json!({ "data": crate::cmd::file::base64_encode(fxl.as_bytes()), "name": "site.fxl" });
        let p = json!({ "library": lib, "points": [
            ["1", 0.0, 0.0, 10.0, "FENCL1 BL"], ["2", 10.0, 0.0, 10.0, "FENCL1"], ["3", 10.0, 5.0, 10.0, "FENCL1 EL"],
            ["4", 20.0, 0.0, 10.0, "BLDG1 BL"], ["5", 30.0, 0.0, 10.0, "BLDG1"], ["6", 30.0, 8.0, 10.0, "BLDG1 CL"],
            ["7", 40.0, 0.0, 10.0, "CL1"], ["8", 50.0, 0.0, 10.0, "CL1 JP 1"],
            ["9", 5.0, 5.0, 10.0, "TREE"], ["10", 6.0, 6.0, 10.0, "GL"],
        ]});
        let r = run(&mut s, &p).unwrap();
        let layers: Vec<&str> = r["layers"].as_array().unwrap().iter().filter_map(|l| l["name"].as_str()).collect();
        assert!(layers.contains(&"Fences") && layers.contains(&"Buildings") && layers.contains(&"Trees") && layers.contains(&"Centre lines"), "{layers:?}");
        assert!(!layers.iter().any(|l| l.contains("Ground Levels")), "a library replaces the built-in codes: {layers:?}");
        assert!(layers.contains(&"GL Points"), "a code the library lacks gets its own layer: {layers:?}");
        let d = s.doc().unwrap();
        let on = |layer: &str| d.model.iter().filter(|e| e.common.layer == layer && !matches!(e.kind, EntityKind::Point(_) | EntityKind::Text(_) | EntityKind::Insert(_))).cloned().collect::<Vec<_>>();
        // CL after BLDG1 closes it; CL as the code is the centre line, which JP 1 joins to shot 1.
        let bld = on("Buildings");
        assert!(bld.iter().any(|e| match &e.kind { EntityKind::Polyline3d(p) => p.closed, EntityKind::LwPolyline(p) => p.closed, _ => false }), "{bld:?}");
        let cl = on("Centre lines");
        let pts: Vec<(f64, f64)> = cl.iter().flat_map(|e| match &e.kind { EntityKind::Polyline3d(p) => p.points.iter().map(|q| (q.x, q.y)).collect::<Vec<_>>(), EntityKind::LwPolyline(p) => p.vertices.iter().map(|v| (v.p.x, v.p.y)).collect(), _ => vec![] }).collect();
        assert!(pts.contains(&(0.0, 0.0)), "JP 1 joins the centre line to shot 1: {pts:?}");
        assert_eq!(on("Fences").len(), 1);
    }

    #[test]
    fn a_surface_reads_the_shots_but_not_inverts_symbols_or_labels() {
        let mut s = Session::new();
        s.execute("new", &json!({})).unwrap();
        let p = json!({ "points": [
            ["1", 0.0, 0.0, 100.0, "GL"], ["2", 10.0, 0.0, 100.5, "GL"], ["3", 10.0, 10.0, 101.0, "TREE"],
            ["4", 0.0, 10.0, 100.2, "GL"], ["5", 5.0, 5.0, 95.0, "MH_INV"],
        ]});
        run(&mut s, &p).unwrap();
        let info = s.execute("surface.info", &json!({})).unwrap();
        assert_eq!(info["points"], 4, "{info}");
        assert_eq!(info["minZ"], 100.0, "{info}");
    }
}
