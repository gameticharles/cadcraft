//! A terrain surface (TIN) from the drawing: the points it is made of, the breaklines it keeps, and its triangles.
//!
//! Points come from POINT objects, block references (their insertion point), 3D polyline vertices and the vertices
//! of polylines with an elevation, each at its Z. 3D polylines are also breaklines: their segments are edges of the
//! surface, as Carlson's and Civil 3D's surfaces keep them. The triangulation is constrained Delaunay (`spade`),
//! worked about the points' south-west corner so survey grid coordinates keep their precision. The long slivers a
//! triangulation leaves around a site's edge are peeled off from the outside in (never inside the site), as
//! Xpress Survey's own surfaces are (src/survey/topo-engine.ts).

use std::collections::HashMap;

use cadcraft_doc::{EntityKind, Handle};
use serde_json::{Value, json};
use spade::handles::FixedVertexHandle;
use spade::{ConstrainedDelaunayTriangulation, HasPosition, Point2, Triangulation};

use crate::cmd::{bad, f64_or, targets};
use crate::{Result, Session};

pub const INFO_PARAMS: &str = "{handles?: objects to read (default: the selection, or the whole drawing when nothing is selected), layers?: [names] to read from, maxEdge?: longest edge kept at the edge of the site (default: 5 × the median edge)} → {points, breaklines, triangles, minZ, maxZ, meanZ, area2d, area3d, interval: {minor, major} recommended}";

/// Most points a surface is made of.
pub const MAX_POINTS: usize = 500_000;
/// Points closer than this (drawing units) are one point: the first one read is kept.
const SAME_POINT: f64 = 1e-4;

/// A surface point, about the surface's origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl HasPosition for Station {
    type Scalar = f64;
    fn position(&self) -> Point2<f64> {
        Point2::new(self.x, self.y)
    }
}

/// What the surface is made from, in drawing coordinates.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub points: Vec<[f64; 3]>,
    pub breaklines: Vec<Vec<[f64; 3]>>,
}

/// The objects a surface command reads: with `layers`, every object on those layers (the selection is not used, so
/// two surfaces can be read in one command); else `handles`, else the selection, else every object of the space
/// being edited.
pub fn read_source(s: &Session, p: &Value) -> Result<Source> {
    read_layers(s, p, "layers")
}

/// [`read_source`] with the layer list under `key` (`designLayers` for a second surface).
pub fn read_layers(s: &Session, p: &Value, key: &str) -> Result<Source> {
    let layers: Option<Vec<String>> =
        p.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_ascii_lowercase).collect());
    let picked = if layers.is_some() { Vec::new() } else { targets(s, p)? };
    let d = s.doc()?;
    let space = s.space();
    let store = d.space(&space).ok_or_else(|| bad("surface", "no space to read"))?;
    let all: Vec<Handle> = if picked.is_empty() { store.iter().map(|e| e.handle).collect() } else { picked };
    let mut src = Source::default();
    for h in all {
        let Some(e) = d.entity(h) else { continue };
        if let Some(ls) = &layers
            && !ls.contains(&e.common.layer.to_ascii_lowercase())
        {
            continue;
        }
        // What the tools drew from a surface (contours, labels, reports) is never read back into one.
        if super::out::drawn_by_tools(&e.common.xdata) {
            continue;
        }
        // Layers that are off or frozen are not read, as nothing on them is seen.
        if d.layer(&e.common.layer).is_some_and(|l| !l.on || l.frozen) {
            continue;
        }
        match &e.kind {
            EntityKind::Point(pt) => src.points.push([pt.p.x, pt.p.y, pt.p.z]),
            EntityKind::Insert(i) => src.points.push([i.insert.x, i.insert.y, i.insert.z]),
            EntityKind::Polyline3d(pl) => {
                let line: Vec<[f64; 3]> = pl.points.iter().map(|q| [q.x, q.y, q.z]).collect();
                src.points.extend(line.iter().copied());
                let mut line = line;
                if pl.closed
                    && let Some(first) = line.first().copied()
                {
                    line.push(first);
                }
                if line.len() >= 2 {
                    src.breaklines.push(line);
                }
            }
            EntityKind::LwPolyline(pl) if pl.elevation != 0.0 => {
                src.points.extend(pl.vertices.iter().map(|v| [v.p.x, v.p.y, pl.elevation]));
            }
            _ => {}
        }
        if src.points.len() > MAX_POINTS {
            return Err(bad("surface", format!("more than {MAX_POINTS} points: select a part of the site")));
        }
    }
    src.points.retain(|q| q.iter().all(|v| v.is_finite()));
    Ok(src)
}

/// A triangulated surface.
pub struct Tin {
    /// Added to a station to give drawing coordinates.
    pub origin: [f64; 2],
    pub stations: Vec<Station>,
    /// Triangles as station indices, counter-clockwise.
    pub triangles: Vec<[usize; 3]>,
    pub breaklines: usize,
}

impl Tin {
    pub fn build(src: &Source, max_edge: Option<f64>) -> Result<Tin> {
        let finite = |q: &[f64; 3]| q.iter().all(|v| v.is_finite());
        let mut origin = [f64::INFINITY; 2];
        for q in src.points.iter().chain(src.breaklines.iter().flatten()).filter(|q| finite(q)) {
            origin = [origin[0].min(q[0]), origin[1].min(q[1])];
        }
        if !origin[0].is_finite() {
            return Err(bad("surface", "no points with an elevation to make a surface from"));
        }
        let local = |q: &[f64; 3]| Station { x: q[0] - origin[0], y: q[1] - origin[1], z: q[2] };
        let mut cdt: ConstrainedDelaunayTriangulation<Station> = ConstrainedDelaunayTriangulation::new();
        let mut seen: HashMap<(i64, i64), FixedVertexHandle> = HashMap::new();
        let key = |st: &Station| ((st.x / SAME_POINT).round() as i64, (st.y / SAME_POINT).round() as i64);
        let mut insert = |cdt: &mut ConstrainedDelaunayTriangulation<Station>, st: Station| -> Option<FixedVertexHandle> {
            if let Some(h) = seen.get(&key(&st)) {
                return Some(*h);
            }
            let h = cdt.insert(st).ok()?;
            seen.insert(key(&st), h);
            Some(h)
        };
        for q in src.points.iter().filter(|q| finite(q)) {
            insert(&mut cdt, local(q));
        }
        let mut breaklines = 0;
        for line in &src.breaklines {
            let mut kept = false;
            for w in line.windows(2) {
                let (Some(a), Some(b)) = (w.first(), w.get(1)) else { continue };
                if !finite(a) || !finite(b) {
                    continue;
                }
                let (Some(ha), Some(hb)) = (insert(&mut cdt, local(a)), insert(&mut cdt, local(b))) else { continue };
                if ha == hb {
                    continue;
                }
                let (pa, pb) = (local(a), local(b));
                // Where a breakline crosses another, the new vertex takes this breakline's height there.
                cdt.add_constraint_and_split(ha, hb, |at: Point2<f64>| {
                    let len2 = (pb.x - pa.x).powi(2) + (pb.y - pa.y).powi(2);
                    let t = if len2 > 0.0 { (((at.x - pa.x) * (pb.x - pa.x) + (at.y - pa.y) * (pb.y - pa.y)) / len2).clamp(0.0, 1.0) } else { 0.0 };
                    Station { x: at.x, y: at.y, z: pa.z + t * (pb.z - pa.z) }
                });
                kept = true;
            }
            breaklines += usize::from(kept);
        }
        if cdt.num_vertices() < 3 || cdt.num_inner_faces() == 0 {
            return Err(bad("surface", "a surface needs at least 3 points that are not in a line"));
        }
        let stations: Vec<Station> = cdt.vertices().map(|v| *v.data()).collect();
        let index: HashMap<FixedVertexHandle, usize> = cdt.vertices().enumerate().map(|(i, v)| (v.fix(), i)).collect();
        let mut triangles = Vec::with_capacity(cdt.num_inner_faces());
        for f in cdt.inner_faces() {
            let [a, b, c] = f.vertices().map(|v| index.get(&v.fix()).copied().unwrap_or(0));
            triangles.push([a, b, c]);
        }
        let mut tin = Tin { origin, stations, triangles, breaklines };
        tin.peel(max_edge);
        Ok(tin)
    }

    fn edge_len(&self, a: usize, b: usize) -> f64 {
        match (self.stations.get(a), self.stations.get(b)) {
            (Some(p), Some(q)) => (p.x - q.x).hypot(p.y - q.y),
            _ => 0.0,
        }
    }

    /// Peel triangles in from the outside while the edge they show outside is longer than `max_edge` (default:
    /// 5 × the median edge). When that would take more than half the surface, the default limit is used; when it
    /// would take all of it, nothing is peeled.
    fn peel(&mut self, max_edge: Option<f64>) {
        let n = self.triangles.len();
        if n == 0 {
            return;
        }
        let edge = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
        let mut by_edge: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (t, tri) in self.triangles.iter().enumerate() {
            for k in 0..3 {
                by_edge.entry(edge(tri[k], tri[(k + 1) % 3])).or_default().push(t);
            }
        }
        let mut lens: Vec<f64> = by_edge.keys().map(|&(a, b)| self.edge_len(a, b)).collect();
        lens.sort_by(f64::total_cmp);
        let median = lens.get(lens.len() / 2).copied().unwrap_or(0.0);
        let auto = 5.0 * median;
        let peel_at = |limit: f64| -> Vec<bool> {
            let mut gone = vec![false; n];
            if limit <= 0.0 {
                return gone;
            }
            let outside = |gone: &[bool], t: usize, a: usize, b: usize| {
                by_edge.get(&edge(a, b)).is_none_or(|ts| ts.iter().all(|&o| o == t || gone.get(o).copied().unwrap_or(true)))
            };
            let mut queue: Vec<usize> = (0..n)
                .filter(|&t| {
                    let tri = self.triangles[t];
                    (0..3).any(|k| outside(&gone, t, tri[k], tri[(k + 1) % 3]))
                })
                .collect();
            while let Some(t) = queue.pop() {
                if gone[t] {
                    continue;
                }
                let tri = self.triangles[t];
                let peel = (0..3).any(|k| {
                    let (a, b) = (tri[k], tri[(k + 1) % 3]);
                    outside(&gone, t, a, b) && self.edge_len(a, b) > limit
                });
                if !peel {
                    continue;
                }
                gone[t] = true;
                for k in 0..3 {
                    for &o in by_edge.get(&edge(tri[k], tri[(k + 1) % 3])).map(Vec::as_slice).unwrap_or_default() {
                        if !gone[o] {
                            queue.push(o);
                        }
                    }
                }
            }
            gone
        };
        let kept = |gone: &[bool]| gone.iter().filter(|g| !**g).count();
        let mut gone = match max_edge.filter(|m| m.is_finite() && *m > 0.0) {
            Some(limit) => {
                let g = peel_at(limit);
                if n >= 10 && kept(&g) * 2 < n { peel_at(auto) } else { g }
            }
            None => peel_at(auto),
        };
        if kept(&gone) == 0 {
            gone = vec![false; n];
        }
        let mut t = 0;
        self.triangles.retain(|_| {
            let keep = !gone[t];
            t += 1;
            keep
        });
    }

    /// The stations the triangles use: lowest, highest and mean Z, plane and surface areas.
    pub fn stats(&self) -> Stats {
        let mut used = vec![false; self.stations.len()];
        let (mut area2d, mut area3d) = (0.0, 0.0);
        for tri in &self.triangles {
            for &v in tri {
                if let Some(u) = used.get_mut(v) {
                    *u = true;
                }
            }
            let [a, b, c] = tri.map(|i| self.stations[i]);
            let (ux, uy, uz) = (b.x - a.x, b.y - a.y, b.z - a.z);
            let (vx, vy, vz) = (c.x - a.x, c.y - a.y, c.z - a.z);
            area2d += 0.5 * (ux * vy - uy * vx).abs();
            let (cx, cy, cz) = (uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx);
            area3d += 0.5 * (cx * cx + cy * cy + cz * cz).sqrt();
        }
        let zs: Vec<f64> = self.stations.iter().zip(&used).filter(|(_, u)| **u).map(|(s, _)| s.z).collect();
        let min_z = zs.iter().copied().fold(f64::INFINITY, f64::min);
        let max_z = zs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mean_z = if zs.is_empty() { 0.0 } else { zs.iter().sum::<f64>() / zs.len() as f64 };
        Stats { points: zs.len(), triangles: self.triangles.len(), min_z, max_z, mean_z, area2d, area3d }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Stats {
    pub points: usize,
    pub triangles: usize,
    pub min_z: f64,
    pub max_z: f64,
    pub mean_z: f64,
    pub area2d: f64,
    pub area3d: f64,
}

/// Cartographic minor and major contour intervals for a relief (Xpress Survey's `recommendContourIntervals`):
/// the candidate interval giving nearest 18 levels (5 on a near-flat site), the major five minors (1 m over
/// 0.25 m, 10 m over 2 m).
pub fn recommend_intervals(range: f64) -> (f64, f64) {
    if !range.is_finite() || range <= 1e-5 {
        return (0.25, 1.0);
    }
    const CANDIDATES: [f64; 15] = [0.01, 0.02, 0.05, 0.1, 0.2, 0.25, 0.5, 1.0, 2.0, 2.5, 5.0, 10.0, 20.0, 25.0, 50.0];
    let target = if range < 0.5 { 5.0 } else { 18.0 };
    let mut best = None::<(f64, f64)>;
    for c in CANDIDATES {
        let count = range / c;
        if (2.5..=50.0).contains(&count) {
            let score = (count / target).ln().abs();
            if best.is_none_or(|(_, s)| score < s) {
                best = Some((c, score));
            }
        }
    }
    let minor = best.map_or(if range < 0.05 { 0.01 } else { 50.0 }, |(c, _)| c);
    let major = if minor == 0.25 {
        1.0
    } else if minor == 2.0 {
        10.0
    } else {
        (minor * 5.0 * 10_000.0).round() / 10_000.0
    };
    (minor, major)
}

/// SURFACE.INFO: what a surface from these objects would be, for the panel to suggest intervals.
pub fn info(s: &Session, p: &Value) -> Result<Value> {
    let src = read_source(s, p)?;
    let tin = Tin::build(&src, p.get("maxEdge").and_then(Value::as_f64))?;
    let st = tin.stats();
    let (minor, major) = recommend_intervals(st.max_z - st.min_z);
    Ok(json!({
        "points": st.points, "breaklines": tin.breaklines, "triangles": st.triangles,
        "minZ": st.min_z, "maxZ": st.max_z, "meanZ": st.mean_z, "area2d": st.area2d, "area3d": st.area3d,
        "interval": { "minor": minor, "major": major },
        "maxEdge": f64_or(p, "maxEdge", 0.0),
    }))
}
